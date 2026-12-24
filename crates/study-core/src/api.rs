//! JSON 调度层：wasm 导出与原生 CLI 共用同一个入口。
//!
//! 约定：`dispatch(op, payload_json) -> envelope_json`
//!   * 成功 `{"ok":true,"data":<结果>}`
//!   * 失败 `{"ok":false,"error":"..."}`
//!
//! 所有函数只接受字符串/JSON，不持有全局状态；状态（如熔断计时表）由调用方
//! 作为 JSON 传进传出，方便在浏览器里持久化或放进闭包。

use crate::{cmap, config, daily, flap, jsval, mooc, schedule, text};
use serde_json::{json, Map, Value};

fn err<T>(msg: impl Into<String>) -> Result<T, String> {
    Err(msg.into())
}

/// 取字符串参数：字符串原样，其它标量按 JS String(v)。
fn str_any(p: &Value, key: &str) -> String {
    match p.get(key) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Null) | None => String::new(),
        Some(other) => jsval::js_string(other),
    }
}

fn f64_arg(p: &Value, key: &str, default: f64) -> f64 {
    match p.get(key) {
        Some(v) => {
            let n = jsval::js_number(v);
            if n.is_finite() {
                n
            } else {
                default
            }
        }
        None => default,
    }
}

fn options_arg(p: &Value, key: &str) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(Value::Array(a)) = p.get(key) {
        for item in a {
            match item {
                Value::String(s) => out.push(s.clone()),
                Value::Object(o) => match o.get("text") {
                    Some(Value::String(s)) => out.push(s.clone()),
                    Some(other) => out.push(jsval::js_string(other)),
                    None => out.push(String::new()),
                },
                other => out.push(jsval::js_string(other)),
            }
        }
    }
    out
}

fn from_json<T: serde::de::DeserializeOwned>(v: Option<&Value>, what: &str) -> Result<T, String> {
    match v {
        Some(v) => serde_json::from_value(v.clone()).map_err(|e| format!("bad {what}: {e}")),
        None => err(format!("missing {what}")),
    }
}

fn handle(op: &str, p: &Value) -> Result<Value, String> {
    match op {
        "version" => Ok(json!({
            "name": "study-core",
            "version": env!("CARGO_PKG_VERSION"),
            "modules": ["text", "config", "schedule", "daily", "flap", "cmap", "mooc"],
        })),

        // ───────────── 学习通 ─────────────
        "cx.norm" => Ok(Value::String(text::norm(&str_any(p, "text")))),
        "cx.parseAiAnswer" => {
            let opts = options_arg(p, "options");
            let has_opts = p
                .get("options")
                .map(|v| matches!(v, Value::Array(a) if !a.is_empty()))
                .unwrap_or(false);
            let ans = text::parse_ai_answer(
                &str_any(p, "text"),
                if has_opts { Some(&opts) } else { None },
            );
            Ok(Value::String(ans))
        }
        "cx.pickIndexes" => {
            let opts = options_arg(p, "options");
            let answer = match p.get("answer") {
                Some(Value::String(s)) => Some(s.clone()),
                Some(Value::Null) | None => None,
                Some(other) => Some(jsval::js_string(other)),
            };
            let idx = text::pick_indexes(&opts, answer.as_deref());
            Ok(json!(idx))
        }
        "cx.sanitizeConfig" => {
            let cfg = p.get("cfg").cloned().unwrap_or_else(|| json!({}));
            Ok(config::sanitize_chaoxing(&cfg))
        }
        "cx.parseActiveHours" => {
            let v = p.get("value").cloned().unwrap_or(Value::Null);
            match schedule::parse_active_hours(&v) {
                Some(r) => Ok(json!({"start": r.start, "end": r.end})),
                None => Ok(Value::Null),
            }
        }
        "cx.fmtHour" => Ok(Value::String(schedule::fmt_hour(f64_arg(p, "x", 0.0)))),
        "cx.inActiveHours" => {
            let range: Option<schedule::ActiveRange> = match p.get("range") {
                Some(Value::Null) | None => None,
                Some(v) => Some(from_json(Some(v), "range")?),
            };
            let hour = f64_arg(p, "hour", 0.0);
            Ok(Value::Bool(schedule::in_active_hours(range, hour)))
        }
        "cx.dailyLoad" => {
            let date = str_any(p, "date");
            let rec = daily::load(p.get("raw"), &date);
            Ok(json!(rec))
        }
        "cx.dailyState" => {
            let rec: daily::DailyRecord = from_json(p.get("record"), "record")?;
            let limit = p.get("limit").cloned().unwrap_or(Value::from(0));
            Ok(daily::state(&rec, &limit))
        }
        "cx.dailyMarkSection" => {
            let mut rec: daily::DailyRecord = from_json(p.get("record"), "record")?;
            let sid = match p.get("sectionId") {
                Some(Value::String(s)) => Some(s.as_str()),
                _ => None,
            };
            let r = daily::mark_section(&mut rec, sid);
            let limit = p.get("limit").cloned().unwrap_or(Value::from(0));
            Ok(json!({
                "counted": r.counted,
                "reason": r.reason,
                "record": r.record,
                "state": daily::state(&rec, &limit),
            }))
        }
        "cx.dailyReset" => Ok(json!(daily::reset(&str_any(p, "date")))),
        "cx.flapStep" => {
            let mut st: flap::FlapState = match p.get("state") {
                Some(v) => serde_json::from_value(v.clone()).map_err(|e| format!("bad state: {e}"))?,
                None => flap::FlapState::default(),
            };
            let window = f64_arg(p, "windowMs", 60000.0).max(1.0) as i64;
            let limit = f64_arg(p, "limit", 12.0);
            let limit = if limit > 0.0 { limit as usize } else { 12 };
            let now = f64_arg(p, "now", 0.0) as i64;
            let outcome = flap::note_flap_event(&mut st, now, window, limit);
            Ok(json!({"state": st, "outcome": outcome}))
        }
        "cx.flapLimitFromConfig" => {
            Ok(json!(flap::limit_from_config(p.get("raw"))))
        }

        // ───────────── MOOC ─────────────
        "mooc.stripTags" => Ok(Value::String(mooc::strip_tags(&str_any(p, "text")))),
        "mooc.cleanText" => Ok(Value::String(mooc::clean_text(&str_any(p, "text")))),
        "mooc.qKey" => Ok(Value::String(mooc::q_key(&str_any(p, "text")))),
        "mooc.optKey" => Ok(Value::String(mooc::opt_key(&str_any(p, "text")))),
        "mooc.truthyLike" => Ok(Value::Bool(
            p.get("value").map(mooc::truthy_like).unwrap_or(false),
        )),
        "mooc.coverage" => Ok(json!(mooc::coverage(&str_any(p, "shorter"), &str_any(p, "longer")))),
        "mooc.matchQuestion" => {
            let mut questions: Vec<mooc::ParsedQuestion> = Vec::new();
            if let Some(Value::Array(a)) = p.get("questions") {
                for item in a {
                    match item {
                        Value::String(s) => questions.push(mooc::ParsedQuestion {
                            title: s.clone(),
                            ..Default::default()
                        }),
                        Value::Object(_) => {
                            questions.push(from_json(Some(item), "question")?);
                        }
                        _ => {}
                    }
                }
            }
            let txt = str_any(p, "text");
            match mooc::match_question_index(&questions, &txt) {
                Some(i) => Ok(json!({"index": i, "question": questions[i]})),
                None => Ok(Value::Null),
            }
        }
        "mooc.parseApiQuestion" => {
            let q = p.get("question").cloned().unwrap_or(Value::Null);
            Ok(match mooc::parse_api_question(&q) {
                Some(parsed) => json!(parsed),
                None => Value::Null,
            })
        }
        "mooc.digQuizQuestions" => {
            let root = p.get("json").cloned().unwrap_or(Value::Null);
            Ok(json!(mooc::dig_quiz_questions(&root)))
        }
        "mooc.blankAnswersFrom" => {
            let empty = Map::new();
            let obj = p.get("question").and_then(|v| v.as_object()).unwrap_or(&empty);
            Ok(json!(mooc::blank_answers_from(obj)))
        }
        "mooc.looksLikeQuestion" => Ok(Value::Bool(
            p.get("value").map(mooc::looks_like_question).unwrap_or(false),
        )),
        "mooc.popupCorrectIndexes" => {
            let opts: Vec<mooc::MatchOption> =
                from_json(p.get("options"), "options").unwrap_or_default();
            let q: mooc::ParsedQuestion = from_json(p.get("question"), "question")?;
            Ok(json!(mooc::popup_correct_indexes(&opts, &q)))
        }
        "mooc.idTokens" => {
            let values: Vec<String> = match p.get("values") {
                Some(Value::Array(a)) => a.iter().map(jsval::js_string).collect(),
                _ => Vec::new(),
            };
            Ok(json!(mooc::id_tokens(&values)))
        }
        "mooc.clampCfg" => {
            let cfg = p.get("cfg").cloned().unwrap_or_else(|| json!({}));
            Ok(config::clamp_icourse(&cfg))
        }

        _ => err(format!("unknown op: {op}")),
    }
}

/// 主入口：永不 panic 地把 `(op, payload)` 变成一个 JSON 信封字符串。
pub fn dispatch(op: &str, payload: &str) -> String {
    let parsed: Result<Value, String> = if payload.trim().is_empty() {
        Ok(json!({}))
    } else {
        serde_json::from_str(payload).map_err(|e| format!("bad payload json: {e}"))
    };
    let envelope = match parsed {
        Ok(p) => {
            if !p.is_object() {
                json!({"ok": false, "error": "payload must be a JSON object"})
            } else {
                match handle(op, &p) {
                    Ok(data) => json!({"ok": true, "data": data}),
                    Err(e) => json!({"ok": false, "error": e}),
                }
            }
        }
        Err(e) => json!({"ok": false, "error": e}),
    };
    envelope.to_string()
}

/// 二进制入口：解析 TTF cmap（wasm / CLI 专用，不走 JSON）。
pub fn parse_cmap_bytes(data: &[u8]) -> Vec<u32> {
    cmap::parse_cmap(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(op: &str, payload: Value) -> Value {
        let env: Value = serde_json::from_str(&dispatch(op, &payload.to_string())).unwrap();
        assert_eq!(env["ok"], json!(true), "{op}: {env}");
        env["data"].clone()
    }

    #[test]
    fn envelope_roundtrip() {
        assert_eq!(call("cx.norm", json!({"text": " 中国， 人民。 "})), json!("中国人民"));
        let bad: Value = serde_json::from_str(&dispatch("nope", "{}")).unwrap();
        assert_eq!(bad["ok"], json!(false));
        let bad2: Value = serde_json::from_str(&dispatch("cx.norm", "{not json")).unwrap();
        assert_eq!(bad2["ok"], json!(false));
    }

    #[test]
    fn flap_step_keeps_state() {
        let mut state = json!({"times": [], "tripped": false});
        let mut last = Value::Null;
        for i in 0..12 {
            let out = call(
                "cx.flapStep",
                json!({"state": state, "windowMs": 60000, "limit": 12, "now": i}),
            );
            state = out["state"].clone();
            last = out["outcome"].clone();
        }
        assert_eq!(last["just_tripped"], json!(true));
        let after = call(
            "cx.flapStep",
            json!({"state": state, "windowMs": 60000, "limit": 12, "now": 99}),
        );
        assert_eq!(after["outcome"], Value::Null);
    }

    #[test]
    fn mooc_ops() {
        let parsed = call(
            "mooc.parseApiQuestion",
            json!({"question": {"title": "1+1?", "options": [{"label": "2", "answer": true}, {"label": "3"}]}}),
        );
        assert_eq!(parsed["labels"], json!(["2"]));
        let matched = call(
            "mooc.matchQuestion",
            json!({"questions": [parsed.clone()], "text": "1 + 1？"}),
        );
        assert_eq!(matched["index"], json!(0));
    }

    #[test]
    fn cmap_bytes() {
        assert!(parse_cmap_bytes(&[]).is_empty());
    }
}
