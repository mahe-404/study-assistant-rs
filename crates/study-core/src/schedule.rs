//! 拟人化：作息时段。对应学习通脚本的 parseActiveHours / fmtHour / inActiveHours。

use crate::jsval::{js_number, js_string};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::LazyLock;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ActiveRange {
    pub start: f64,
    pub end: f64,
}

static HMS_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^([0-9]{1,2})(?::([0-9]{1,2}))?\s*[-~—]\s*([0-9]{1,2})(?::([0-9]{1,2}))?$")
        .expect("valid active-hours regex")
});

/// 解析作息时段。
///
/// * `null` / `false` / `""` → `None`（全天）
/// * 支持 `"7-23"`、`"7:30-23:00"`、`"22-6"`（跨午夜）
/// * `{start, end}` 对象也接受
/// * 解析失败一律回退全天（`None`），绝不让脚本静默停摆
pub fn parse_active_hours(v: &Value) -> Option<ActiveRange> {
    let (start, end) = match v {
        Value::Null | Value::Bool(false) => return None,
        Value::String(s) if s.is_empty() => return None,
        Value::Object(_) => {
            let get = |k: &str| {
                v.get(k)
                    .map(js_number)
                    .unwrap_or(f64::NAN)
            };
            (get("start"), get("end"))
        }
        Value::Array(_) => (f64::NAN, f64::NAN),
        other => {
            let s = js_string(other);
            let t = s.trim();
            let m = HMS_RE.captures(t)?;
            let num = |i: usize| -> f64 {
                m.get(i)
                    .and_then(|x| x.as_str().parse::<f64>().ok())
                    .unwrap_or(f64::NAN)
            };
            let h1 = num(1);
            let m1 = m.get(2).map(|_| num(2)).unwrap_or(0.0);
            let h2 = num(3);
            let m2 = m.get(4).map(|_| num(4)).unwrap_or(0.0);
            (h1 + m1 / 60.0, h2 + m2 / 60.0)
        }
    };
    if !start.is_finite() || !end.is_finite() {
        return None;
    }
    if !(0.0..=24.0).contains(&start) || !(0.0..=24.0).contains(&end) {
        return None;
    }
    if start == 0.0 && end == 24.0 {
        return None;
    }
    if start == end {
        return None;
    }
    Some(ActiveRange {
        start: start % 24.0,
        end: end % 24.0,
    })
}

/// 小时数 → `HH:MM`（与 JS 的取整方式一致：分四舍五入）。
pub fn fmt_hour(x: f64) -> String {
    let h = (x.floor() as i64) % 24;
    let m = ((x - x.floor()) * 60.0).round() as i64;
    format!("{:02}:{:02}", h, m)
}

/// 把本地时间 h/m/s 转成带小数的钟点。
pub fn hour_of_day(hour: f64, minute: f64, second: f64) -> f64 {
    hour + minute / 60.0 + second / 3600.0
}

/// 判断钟点是否在允许区间内。`None` 区间 = 全天。
/// 跨午夜（start > end）走 `h >= start || h < end`。
pub fn in_active_hours(range: Option<ActiveRange>, hour: f64) -> bool {
    let Some(r) = range else { return true };
    if r.start < r.end {
        hour >= r.start && hour < r.end
    } else {
        hour >= r.start || hour < r.end
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parse_forms() {
        assert_eq!(parse_active_hours(&json!(null)), None);
        assert_eq!(parse_active_hours(&json!(false)), None);
        assert_eq!(parse_active_hours(&json!("")), None);
        assert_eq!(
            parse_active_hours(&json!("7-23")),
            Some(ActiveRange { start: 7.0, end: 23.0 })
        );
        assert_eq!(
            parse_active_hours(&json!("7:30 - 23:00")),
            Some(ActiveRange { start: 7.5, end: 23.0 })
        );
        assert_eq!(
            parse_active_hours(&json!("22-6")),
            Some(ActiveRange { start: 22.0, end: 6.0 })
        );
        assert_eq!(
            parse_active_hours(&json!({"start": 22, "end": 6})),
            Some(ActiveRange { start: 22.0, end: 6.0 })
        );
        assert_eq!(parse_active_hours(&json!("0-24")), None);
        assert_eq!(parse_active_hours(&json!("7-7")), None);
        assert_eq!(parse_active_hours(&json!("25-3")), None);
        assert_eq!(parse_active_hours(&json!("garbage")), None);
        assert_eq!(parse_active_hours(&json!({"start": "x", "end": 6})), None);
    }

    #[test]
    fn windows() {
        let day = parse_active_hours(&json!("7-23"));
        assert!(!in_active_hours(day, 6.99));
        assert!(in_active_hours(day, 7.0));
        assert!(in_active_hours(day, 22.99));
        assert!(!in_active_hours(day, 23.0));
        let night = parse_active_hours(&json!("22-6"));
        assert!(in_active_hours(night, 23.5));
        assert!(in_active_hours(night, 0.5));
        assert!(!in_active_hours(night, 6.0));
        assert!(!in_active_hours(night, 12.0));
        assert!(in_active_hours(None, 3.0));
    }

    #[test]
    fn format() {
        assert_eq!(fmt_hour(7.0), "07:00");
        assert_eq!(fmt_hour(7.5), "07:30");
        assert_eq!(fmt_hour(23.75), "23:45");
        assert_eq!(hour_of_day(7.0, 30.0, 0.0), 7.5);
    }
}
