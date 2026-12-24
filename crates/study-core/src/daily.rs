//! 每日任务点本地计数。对应学习通脚本的 `DAILY` 对象（load / state / markSection / reset / limitOf）。
//!
//! 存储由 JS 壳负责；这里只做记录的形状归一化、去重与限额判定。
//! 日期边界用本地日期 `YYYY-MM-DD`（由壳按本地时间生成），不用 UTC。

use crate::jsval::js_number;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DailyRecord {
    pub date: String,
    pub count: u32,
    pub sections: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MarkResult {
    pub counted: bool,
    pub reason: String,
    pub record: DailyRecord,
}

/// 本地日期键（月/日补零）。`month` 是 1-12。
pub fn today_key(year: i32, month: u32, day: u32) -> String {
    format!("{:04}-{:02}-{:02}", year, month, day)
}

/// 对应 `DAILY.load(now)`：记录缺失或不是今天的 → 归零重建。
pub fn load(raw: Option<&Value>, date: &str) -> DailyRecord {
    let fresh = || DailyRecord {
        date: date.to_string(),
        count: 0,
        sections: Vec::new(),
    };
    let Some(obj) = raw.and_then(|v| v.as_object()) else {
        return fresh();
    };
    if obj.get("date").and_then(|v| v.as_str()) != Some(date) {
        return fresh();
    }
    let count = obj
        .get("count")
        .map(js_number)
        .filter(|n| n.is_finite() && *n > 0.0)
        .map(|n| n as u32)
        .unwrap_or(0);
    let sections = obj
        .get("sections")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .map(|x| x.as_str().map(|s| s.to_string()).unwrap_or_else(|| crate::jsval::js_string(x)))
                .collect()
        })
        .unwrap_or_default();
    DailyRecord {
        date: date.to_string(),
        count,
        sections,
    }
}

/// `limitOf()`：配置里的本地软限。非有限或 ≤0 → 0（关闭）；否则向下取整。
pub fn limit_of(setting: &Value) -> u32 {
    let n = js_number(setting);
    if n.is_finite() && n > 0.0 {
        n.floor().min(u32::MAX as f64) as u32
    } else {
        0
    }
}

/// `state(now)`：`{date, count, limit, reached}`。
pub fn state(rec: &DailyRecord, setting: &Value) -> Value {
    let limit = limit_of(setting);
    json!({
        "date": rec.date,
        "count": rec.count,
        "limit": limit,
        "reached": limit > 0 && rec.count >= limit,
    })
}

/// `limitReached(now)`。
pub fn limit_reached(rec: &DailyRecord, setting: &Value) -> bool {
    let limit = limit_of(setting);
    limit > 0 && rec.count >= limit
}

/// `markSection(sectionId)`：同一节只计一次，按章节标识去重。
pub fn mark_section(rec: &mut DailyRecord, section_id: Option<&str>) -> MarkResult {
    let Some(sid) = section_id.filter(|s| !s.is_empty()) else {
        return MarkResult {
            counted: false,
            reason: "no-id".into(),
            record: rec.clone(),
        };
    };
    if rec.sections.iter().any(|s| s == sid) {
        return MarkResult {
            counted: false,
            reason: "dup".into(),
            record: rec.clone(),
        };
    }
    rec.sections.push(sid.to_string());
    rec.count += 1;
    MarkResult {
        counted: true,
        reason: "ok".into(),
        record: rec.clone(),
    }
}

/// `reset(now)`。
pub fn reset(date: &str) -> DailyRecord {
    DailyRecord {
        date: date.to_string(),
        count: 0,
        sections: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn cross_day_resets() {
        let raw = json!({"date": "2026-12-23", "count": 5, "sections": ["a"]});
        let rec = load(Some(&raw), "2026-12-24");
        assert_eq!(rec.count, 0);
        assert!(rec.sections.is_empty());
        assert_eq!(rec.date, "2026-12-24");
    }

    #[test]
    fn same_day_keeps_and_normalizes() {
        let raw = json!({"date": "2026-12-24", "count": "3", "sections": ["a", "b"]});
        let rec = load(Some(&raw), "2026-12-24");
        assert_eq!(rec.count, 3);
        assert_eq!(rec.sections, vec!["a", "b"]);
        let bad = load(Some(&json!({"date": "2026-12-24", "count": null})), "2026-12-24");
        assert_eq!(bad.count, 0);
    }

    #[test]
    fn marking_is_idempotent() {
        let mut rec = reset("2026-12-24");
        let r1 = mark_section(&mut rec, Some("sec:1"));
        assert!(r1.counted);
        assert_eq!(r1.reason, "ok");
        assert_eq!(rec.count, 1);
        let r2 = mark_section(&mut rec, Some("sec:1"));
        assert!(!r2.counted);
        assert_eq!(r2.reason, "dup");
        assert_eq!(rec.count, 1);
        let r3 = mark_section(&mut rec, None);
        assert!(!r3.counted);
        assert_eq!(r3.reason, "no-id");
    }

    #[test]
    fn limits() {
        assert_eq!(limit_of(&json!(0)), 0);
        assert_eq!(limit_of(&json!(null)), 0);
        assert_eq!(limit_of(&json!(8)), 8);
        assert_eq!(limit_of(&json!("12")), 12);
        assert_eq!(limit_of(&json!(-3)), 0);
        assert_eq!(limit_of(&json!(8.9)), 8);
        let rec = DailyRecord { date: "d".into(), count: 8, sections: vec![] };
        assert!(limit_reached(&rec, &json!(8)));
        assert!(!limit_reached(&rec, &json!(0)));
        assert_eq!(state(&rec, &json!(8))["reached"], json!(true));
        assert_eq!(state(&rec, &json!(0))["limit"], json!(0));
    }
}
