//! JS 值语义的小工具：Number(v)、!!v、String(v)。
//!
//! 原脚本大量依赖 JS 的隐式转换（`Number(CFG.x) || 默认值`、`!!CFG.x`）。
//! 配置从浏览器存储读回来是任意 JSON，这里把转换规则固定下来，避免
//! Rust 侧用 `as_f64().unwrap_or(...)` 静默改变边界行为。

use serde_json::Value;

/// JS `Number(v)`。对象/数组按 JS 的 ToPrimitive 太复杂，这里只覆盖配置里
/// 实际会出现的标量；其它类型按 NaN 处理。
pub fn js_number(v: &Value) -> f64 {
    match v {
        Value::Null => 0.0,
        Value::Bool(b) => {
            if *b {
                1.0
            } else {
                0.0
            }
        }
        Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
        Value::String(s) => {
            let t = s.trim();
            if t.is_empty() {
                return 0.0;
            }
            // JS 接受 Infinity；Rust 的 parse 也接受 "inf"/"infinity"（不分大小写）
            if let Ok(n) = t.parse::<f64>() {
                return n;
            }
            if t.eq_ignore_ascii_case("infinity") || t.eq_ignore_ascii_case("+infinity") {
                return f64::INFINITY;
            }
            if t.eq_ignore_ascii_case("-infinity") {
                return f64::NEG_INFINITY;
            }
            // 0x 前缀的十六进制
            if let Some(hex) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
                if let Ok(n) = u64::from_str_radix(hex, 16) {
                    return n as f64;
                }
            }
            f64::NAN
        }
        _ => f64::NAN,
    }
}

/// JS `!!v`。
pub fn js_truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().map(|x| x != 0.0 && !x.is_nan()).unwrap_or(false),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// JS `Number(v) || d`：NaN 或 0 都回落到 d。
pub fn number_or(v: Option<&Value>, d: f64) -> f64 {
    match v {
        None => d,
        Some(v) => {
            let n = js_number(v);
            if n.is_nan() || n == 0.0 {
                d
            } else {
                n
            }
        }
    }
}

/// JS `Number(v)`，非有限值回落 d（对应 `isFinite(n) ? n : d`）。
pub fn finite_or(v: Option<&Value>, d: f64) -> f64 {
    match v {
        None => d,
        Some(v) => {
            let n = js_number(v);
            if n.is_finite() {
                n
            } else {
                d
            }
        }
    }
}

/// JS `String(v)` 的标量部分。
pub fn js_string(v: &Value) -> String {
    match v {
        Value::Null => "null".to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => number_to_js_string(n),
        Value::String(s) => s.clone(),
        Value::Array(a) => a
            .iter()
            .map(|x| match x {
                Value::Null => String::new(),
                other => js_string(other),
            })
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".to_string(),
    }
}

fn number_to_js_string(n: &serde_json::Number) -> String {
    if let Some(i) = n.as_i64() {
        return i.to_string();
    }
    if let Some(u) = n.as_u64() {
        return u.to_string();
    }
    let f = n.as_f64().unwrap_or(0.0);
    if f.is_finite() && f.fract() == 0.0 && f.abs() < 1e21 {
        return format!("{}", f as i64);
    }
    // ryu（serde_json 内部）与 JS 的最短表示基本一致
    n.to_string()
}

/// 把 f64 装回 JSON 数字：整数写成整数，避免 98 变成 98.0。
pub fn json_num(f: f64) -> Value {
    if f.is_finite() && f.fract() == 0.0 && f.abs() <= 9_007_199_254_740_992.0 {
        Value::from(f as i64)
    } else if f.is_finite() {
        serde_json::Number::from_f64(f)
            .map(Value::Number)
            .unwrap_or(Value::Null)
    } else {
        Value::Null
    }
}
