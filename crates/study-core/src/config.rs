//! 配置的硬边界纠正。
//!
//! 两份配置的默认值由 JS 壳在合并 `DEFAULTS` 后传入（这里对缺失键按同样的默认值补齐），
//! 本模块只负责“任何历史配置都不能突破安全边界”的那部分。

use crate::jsval::{finite_or, js_number, js_truthy, json_num, number_or};
use serde_json::{Map, Value};

fn clamp(n: f64, lo: f64, hi: f64) -> f64 {
    n.max(lo).min(hi)
}

// ─────────────────────────── 学习通 ───────────────────────────

/// 对应 `chaoxing-auto-study.user.js` 里 `Object.assign({}, DEFAULTS, store.get('cfg'))`
/// 之后的硬性纠正段落。`cfg` 必须是对象；返回纠正后的对象（原地修改的克隆）。
pub fn sanitize_chaoxing(cfg: &Value) -> Value {
    let mut map = cfg.as_object().cloned().unwrap_or_default();

    // 硬性纠正：倍速上限写死 2
    map.insert("maxSpeed".into(), json_num(2.0));
    let speed = number_or(map.get("speed"), 1.0);
    map.insert("speed".into(), json_num(clamp(speed.max(1.0), 1.0, 2.0)));

    let pct = number_or(map.get("nextAtPercent"), 98.0);
    map.insert(
        "nextAtPercent".into(),
        json_num(clamp(pct.max(50.0), 50.0, 100.0)),
    );

    // 拟人化参数兜底
    let chance = number_or(map.get("humanizePauseChance"), 0.0);
    map.insert(
        "humanizePauseChance".into(),
        json_num(clamp(chance, 0.0, 0.05)),
    );
    let pmin = number_or(map.get("humanizePauseMin"), 3.0);
    let pmin = clamp(pmin, 1.0, 600.0);
    map.insert("humanizePauseMin".into(), json_num(pmin));
    let pmax = number_or(map.get("humanizePauseMax"), 15.0);
    let pmax = clamp(pmax, pmin, 600.0).max(pmin);
    map.insert("humanizePauseMax".into(), json_num(pmax));

    let hp = !matches!(map.get("humanizePause"), Some(Value::Bool(false)));
    map.insert("humanizePause".into(), Value::Bool(hp));

    let budget = finite_or(map.get("humanizePauseBudget"), 0.05);
    map.insert(
        "humanizePauseBudget".into(),
        json_num(clamp(budget, 0.0, 0.5)),
    );
    let gap = finite_or(map.get("humanizeMinGapSec"), 180.0);
    map.insert(
        "humanizeMinGapSec".into(),
        json_num(clamp(gap, 0.0, 3600.0)),
    );
    let check = finite_or(map.get("humanizeResumeCheckMs"), 2500.0);
    map.insert(
        "humanizeResumeCheckMs".into(),
        json_num(clamp(check, 200.0, 15000.0)),
    );

    Value::Object(map)
}

// ───────────────────────── 中国大学 MOOC ─────────────────────────

fn icourse_defaults() -> Map<String, Value> {
    let mut m = Map::new();
    m.insert("enabled".into(), Value::Bool(true));
    m.insert("autoPlay".into(), Value::Bool(true));
    m.insert("speed".into(), json_num(2.0));
    m.insert("maxSpeed".into(), json_num(2.0));
    m.insert(
        "speedList".into(),
        Value::Array(vec![
            json_num(1.0),
            json_num(1.25),
            json_num(1.5),
            json_num(1.75),
            json_num(2.0),
        ]),
    );
    m.insert("mute".into(), Value::Bool(true));
    m.insert("autoNext".into(), Value::Bool(true));
    m.insert("requireEnded".into(), Value::Bool(true));
    m.insert("nextAtPercent".into(), json_num(98.0));
    m.insert("endedFallbackMs".into(), json_num(20000.0));
    m.insert("completeDelay".into(), json_num(4000.0));
    m.insert("settleMs".into(), json_num(3000.0));
    m.insert("docTask".into(), Value::Bool(true));
    m.insert("docPageWaitMs".into(), json_num(1500.0));
    m.insert("docScrollRatio".into(), json_num(0.9));
    m.insert("docScrollIntervalMs".into(), json_num(1500.0));
    m.insert("docMaxStale".into(), json_num(3.0));
    m.insert("docMaxFlips".into(), json_num(200.0));
    m.insert("quizPolicy".into(), Value::String("pause".into()));
    m.insert("quizSkipWaitMs".into(), json_num(3000.0));
    m.insert("otherWaitMs".into(), json_num(8000.0));
    m.insert("controlGapMs".into(), json_num(4000.0));
    m.insert("flapWindowMs".into(), json_num(60000.0));
    m.insert("flapMaxPerMin".into(), json_num(12.0));
    m
}

/// 对应 `icourse163-auto-study.user.js` 的 `clampCfg()`（先合并 DEFAULTS 再纠正）。
/// 输入是存储里读到的任意配置对象；输出是纠正后的完整配置。
pub fn clamp_icourse(cfg: &Value) -> Value {
    let mut map = icourse_defaults();
    if let Some(obj) = cfg.as_object() {
        for (k, v) in obj {
            map.insert(k.clone(), v.clone());
        }
    }

    // speedList：只保留 (0, 2]，去非法值、排序、为空回落默认
    let default_list = vec![1.0, 1.25, 1.5, 1.75, 2.0];
    let mut list: Vec<f64> = match map.get("speedList") {
        Some(Value::Array(a)) => a
            .iter()
            .map(js_number)
            .filter(|n| n.is_finite() && *n > 0.0 && *n <= 2.0)
            .collect(),
        _ => default_list.clone(),
    };
    list.sort_by(|a, b| a.total_cmp(b));
    if list.is_empty() {
        list = default_list;
    }
    map.insert(
        "speedList".into(),
        Value::Array(list.into_iter().map(json_num).collect()),
    );

    let max_speed = clamp(
        finite_or(map.get("maxSpeed"), 2.0),
        0.5,
        2.0,
    );
    map.insert("maxSpeed".into(), json_num(max_speed));
    let speed = clamp(finite_or(map.get("speed"), 2.0).max(0.5), 0.5, max_speed);
    map.insert("speed".into(), json_num(speed));

    for key in [
        "autoPlay",
        "autoNext",
        "mute",
        "requireEnded",
        "docTask",
        "enabled",
    ] {
        let b = map.get(key).map(js_truthy).unwrap_or(false);
        map.insert(key.into(), Value::Bool(b));
    }

    map.insert(
        "nextAtPercent".into(),
        json_num(clamp(finite_or(map.get("nextAtPercent"), 98.0), 50.0, 100.0)),
    );
    map.insert(
        "endedFallbackMs".into(),
        json_num(finite_or(map.get("endedFallbackMs"), 20000.0).max(2000.0)),
    );
    map.insert(
        "completeDelay".into(),
        json_num(finite_or(map.get("completeDelay"), 4000.0).max(0.0)),
    );
    map.insert(
        "settleMs".into(),
        json_num(finite_or(map.get("settleMs"), 3000.0).max(0.0)),
    );
    map.insert(
        "docPageWaitMs".into(),
        json_num(finite_or(map.get("docPageWaitMs"), 1500.0).max(300.0)),
    );
    map.insert(
        "docScrollRatio".into(),
        json_num(clamp(finite_or(map.get("docScrollRatio"), 0.9), 0.2, 1.0)),
    );
    map.insert(
        "docScrollIntervalMs".into(),
        json_num(finite_or(map.get("docScrollIntervalMs"), 1500.0).max(300.0)),
    );
    map.insert(
        "docMaxStale".into(),
        json_num(finite_or(map.get("docMaxStale"), 3.0).max(1.0)),
    );
    map.insert(
        "docMaxFlips".into(),
        json_num(finite_or(map.get("docMaxFlips"), 200.0).max(1.0)),
    );
    map.insert(
        "quizSkipWaitMs".into(),
        json_num(finite_or(map.get("quizSkipWaitMs"), 3000.0).max(0.0)),
    );
    map.insert(
        "otherWaitMs".into(),
        json_num(finite_or(map.get("otherWaitMs"), 8000.0).max(0.0)),
    );
    map.insert(
        "controlGapMs".into(),
        json_num(finite_or(map.get("controlGapMs"), 4000.0).max(500.0)),
    );
    map.insert(
        "flapWindowMs".into(),
        json_num(finite_or(map.get("flapWindowMs"), 60000.0).max(5000.0)),
    );
    map.insert(
        "flapMaxPerMin".into(),
        json_num(finite_or(map.get("flapMaxPerMin"), 12.0).max(2.0)),
    );

    let policy_ok = matches!(
        map.get("quizPolicy"),
        Some(Value::String(s)) if s == "pause" || s == "skip"
    );
    if !policy_ok {
        map.insert("quizPolicy".into(), Value::String("pause".into()));
    }

    Value::Object(map)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn chaoxing_hard_limits() {
        let out = sanitize_chaoxing(&json!({
            "maxSpeed": 16, "speed": 99, "nextAtPercent": 120,
            "humanizePauseChance": 0.9, "humanizePauseMin": 0.5, "humanizePauseMax": 2,
            "humanizePause": false, "humanizePauseBudget": 9, "humanizeMinGapSec": "abc",
            "humanizeResumeCheckMs": 1
        }));
        assert_eq!(out["maxSpeed"], json!(2));
        assert_eq!(out["speed"], json!(2));
        assert_eq!(out["nextAtPercent"], json!(100));
        assert_eq!(out["humanizePauseChance"].as_f64().unwrap(), 0.05);
        assert_eq!(out["humanizePauseMin"], json!(1));
        assert_eq!(out["humanizePauseMax"], json!(2));
        assert_eq!(out["humanizePause"], json!(false));
        assert_eq!(out["humanizePauseBudget"].as_f64().unwrap(), 0.5);
        assert_eq!(out["humanizeMinGapSec"], json!(180));
        assert_eq!(out["humanizeResumeCheckMs"], json!(200));
    }

    #[test]
    fn chaoxing_zero_budget_is_kept() {
        let out = sanitize_chaoxing(&json!({"humanizePauseBudget": 0, "humanizeMinGapSec": 0}));
        assert_eq!(out["humanizePauseBudget"].as_f64().unwrap(), 0.0);
        assert_eq!(out["humanizeMinGapSec"].as_f64().unwrap(), 0.0);
    }

    #[test]
    fn icourse_clamps() {
        let out = clamp_icourse(&json!({
            "speed": 9, "maxSpeed": 8, "speedList": [0, 2, 3, 1.5, "x"],
            "nextAtPercent": 10, "docScrollRatio": 5, "quizPolicy": "weird",
            "enabled": 0, "controlGapMs": 1
        }));
        assert_eq!(out["maxSpeed"], json!(2));
        assert_eq!(out["speed"], json!(2));
        assert_eq!(out["speedList"], json!([1.5, 2]));
        assert_eq!(out["nextAtPercent"], json!(50));
        assert_eq!(out["docScrollRatio"], json!(1));
        assert_eq!(out["quizPolicy"], json!("pause"));
        assert_eq!(out["enabled"], json!(false));
        assert_eq!(out["controlGapMs"], json!(500));
        assert_eq!(out["flapWindowMs"], json!(60000));
    }

    #[test]
    fn icourse_defaults_are_kept() {
        let out = clamp_icourse(&json!({}));
        assert_eq!(out["speed"], json!(2));
        assert_eq!(out["nextAtPercent"], json!(98));
        assert_eq!(out["docTask"], json!(true));
        assert_eq!(out["speedList"], json!([1, 1.25, 1.5, 1.75, 2]));
    }
}
