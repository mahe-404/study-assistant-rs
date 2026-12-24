//! 播放抖动自检熔断。对应学习通脚本 v4.0 的 `flapTimes` / `flapTripped` / `noteFlapEvent`。
//!
//! 语义（照抄原实现，别自作聪明改）：
//!   * 每次 play/pause 事件记一个时间戳；
//!   * 丢掉窗口外的旧记录（严格 `now - t > window`）；
//!   * 窗口内次数达到上限 → 熔断（tripped）；
//!   * 熔断后不再计数、也不自动恢复：自动恢复会让「抖动→熔断→恢复→再抖动」成环。

use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FlapState {
    #[serde(default)]
    pub times: Vec<i64>,
    #[serde(default)]
    pub tripped: bool,
}

impl Default for FlapState {
    fn default() -> Self {
        FlapState {
            times: Vec::new(),
            tripped: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FlapOutcome {
    /// 这一次调用刚刚触发的熔断（调用方据此关总开关、写存储、更新文案）。
    pub just_tripped: bool,
    /// 调用结束时是否处于熔断态（含之前已熔断）。
    pub tripped: bool,
    /// 熔断时窗口内的切换次数（未熔断时为当前窗口计数）。
    pub count: usize,
}

/// 窗口内上限：`Number(CFG.flapMaxPerMin)`，非有限或 ≤0 → 12。
pub fn limit_from_config(raw: Option<&serde_json::Value>) -> usize {
    let Some(v) = raw else { return 12 };
    let n = crate::jsval::js_number(v);
    if n.is_finite() && n > 0.0 {
        n.floor() as usize
    } else {
        12
    }
}

/// 记一次 play/pause 切换。`now_ms` 为毫秒时间戳。
///
/// 已经熔断时直接返回 `None`（原函数 `if (flapTripped) return;`）。
pub fn note_flap_event(
    state: &mut FlapState,
    now_ms: i64,
    window_ms: i64,
    limit: usize,
) -> Option<FlapOutcome> {
    if state.tripped {
        return None;
    }
    state.times.push(now_ms);
    // 保持与原实现一致的顺序：先 push 再按窗口裁剪队首
    while let Some(&front) = state.times.first() {
        if now_ms - front > window_ms {
            state.times.remove(0);
        } else {
            break;
        }
    }
    if state.times.len() < limit {
        return Some(FlapOutcome {
            just_tripped: false,
            tripped: false,
            count: state.times.len(),
        });
    }
    state.tripped = true;
    Some(FlapOutcome {
        just_tripped: true,
        tripped: true,
        count: state.times.len(),
    })
}

/// 占位：VecDeque 版本供需要 O(1) 出队的调用方用（与 Vec 版语义相同）。
pub fn note_flap_event_deque(
    times: &mut VecDeque<i64>,
    tripped: &mut bool,
    now_ms: i64,
    window_ms: i64,
    limit: usize,
) -> Option<FlapOutcome> {
    if *tripped {
        return None;
    }
    times.push_back(now_ms);
    while let Some(&front) = times.front() {
        if now_ms - front > window_ms {
            times.pop_front();
        } else {
            break;
        }
    }
    if times.len() < limit {
        return Some(FlapOutcome {
            just_tripped: false,
            tripped: false,
            count: times.len(),
        });
    }
    *tripped = true;
    Some(FlapOutcome {
        just_tripped: true,
        tripped: true,
        count: times.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trips_at_limit_inside_window() {
        let mut st = FlapState::default();
        for i in 0..11 {
            let o = note_flap_event(&mut st, 1000 + i, 60000, 12).unwrap();
            assert!(!o.just_tripped);
            assert!(!o.tripped);
        }
        let o = note_flap_event(&mut st, 2000, 60000, 12).unwrap();
        assert!(o.just_tripped);
        assert!(o.tripped);
        assert_eq!(o.count, 12);
        assert!(st.tripped);
        // 熔断后不再计数
        assert!(note_flap_event(&mut st, 3000, 60000, 12).is_none());
        assert_eq!(st.times.len(), 12);
    }

    #[test]
    fn old_events_expire() {
        let mut st = FlapState::default();
        // 11 次发生在很久以前，到 now 时都已滑出窗口
        for i in 0..11 {
            note_flap_event(&mut st, i, 1000, 12).unwrap();
        }
        let o = note_flap_event(&mut st, 100000, 1000, 12).unwrap();
        assert!(!o.just_tripped);
        assert_eq!(o.count, 1);
        assert_eq!(st.times, vec![100000]);
    }

    #[test]
    fn boundary_is_strictly_greater() {
        let mut st = FlapState::default();
        note_flap_event(&mut st, 0, 1000, 12).unwrap();
        // now - 0 == window → 不淘汰
        let o = note_flap_event(&mut st, 1000, 1000, 12).unwrap();
        assert_eq!(o.count, 2);
    }

    #[test]
    fn limit_defaults_to_12() {
        use serde_json::json;
        assert_eq!(limit_from_config(None), 12);
        assert_eq!(limit_from_config(Some(&json!(0))), 12);
        assert_eq!(limit_from_config(Some(&json!("x"))), 12);
        assert_eq!(limit_from_config(Some(&json!(5))), 5);
    }

    #[test]
    fn deque_version_matches() {
        let mut times = VecDeque::new();
        let mut tripped = false;
        let mut last = None;
        for i in 0..12 {
            last = note_flap_event_deque(&mut times, &mut tripped, i, 60000, 12);
        }
        assert!(last.unwrap().just_tripped);
        assert!(tripped);
    }
}
