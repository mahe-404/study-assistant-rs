//! 中国大学 MOOC（icourse163）脚本的纯逻辑：弹题接口解析、题干匹配、选项定位。
//!
//! 对应 `icourse163-auto-study.user.js`：
//!   stripTags / qKey / optKey / cleanText / truthyLike / pick /
//!   blankAnswersFrom / parseApiQuestion / looksLikeQuestion / digQuizQuestions /
//!   coverage / matchQuestion / popupCorrectIndexes / idTokens

use crate::jsval::{js_string, js_truthy};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::sync::LazyLock;

pub const OPT_TEXT_KEYS: [&str; 6] = [
    "content",
    "label",
    "title",
    "optionContent",
    "text",
    "optionTitle",
];
/// 填空题答案候选字段，顺序与 JS 的 BLANK_KEYS 一致。
pub const BLANK_KEYS: [&str; 9] = [
    "correctOptionList",
    "correctAnswers",
    "answerList",
    "answers",
    "blankAnswers",
    "blankList",
    "standardAnswer",
    "correctAnswer",
    "answer",
];

static TAG_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]*>").expect("tag regex"));
static NBSP_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)&nbsp;").expect("nbsp regex"));
static LT_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)&lt;").expect("lt regex"));
static GT_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)&gt;").expect("gt regex"));
static AMP_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)&amp;").expect("amp regex"));
static WS_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").expect("ws regex"));
static OPT_PREFIX_LETTER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^[\s\(（\[【]*[A-Ha-h][\s\)）\]】\.、,，:：．]*").expect("opt letter regex")
});
static OPT_PREFIX_DIGIT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^[\s\(（\[【]*[0-9]{1,2}[\s\)）\]】\.、,，:：．]+").expect("opt digit regex")
});
static BLANK_JUDGE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^[【\[\(（]?\s*(解析|分析|说明|点评|答案)").expect("blank judge regex")
});
static NON_ID_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^0-9]+").expect("id split"));
static ID_SPLIT_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[,\s]+").expect("id list split"));

/// 去 HTML 标签并还原常见实体（顺序与 JS 一致）。
pub fn strip_tags(s: &str) -> String {
    let t = TAG_RE.replace_all(s, " ");
    let t = NBSP_RE.replace_all(&t, " ");
    let t = LT_RE.replace_all(&t, "<");
    let t = GT_RE.replace_all(&t, ">");
    let t = AMP_RE.replace_all(&t, "&");
    t.into_owned()
}

/// 折叠空白并修剪。
pub fn clean_text(s: &str) -> String {
    WS_RE.replace_all(s, " ").trim().to_string()
}

fn is_cjk_or_alnum(c: char) -> bool {
    ('\u{4e00}'..='\u{9fff}').contains(&c) || c.is_ascii_alphanumeric()
}

/// 题干匹配键：去标签 → 只留汉字/ASCII 字母数字 → 小写。
pub fn q_key(s: &str) -> String {
    strip_tags(s)
        .chars()
        .filter(|c| is_cjk_or_alnum(*c))
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// 选项匹配键：去标签 → 去前导 "A." / "1." 编号 → 只留汉字/字母数字 → 小写。
pub fn opt_key(s: &str) -> String {
    let t = strip_tags(s);
    let t = OPT_PREFIX_LETTER.replace(&t, "").into_owned();
    let t = OPT_PREFIX_DIGIT.replace(&t, "").into_owned();
    t.chars()
        .filter(|c| is_cjk_or_alnum(*c))
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// `pick(o, keys, dft)` 的语义：第一个非 null、非缺失、非空串的值。
pub fn pick_key<'a>(o: &'a Map<String, Value>, keys: &[&str]) -> Option<&'a Value> {
    for k in keys {
        if let Some(v) = o.get(*k) {
            match v {
                Value::Null => continue,
                Value::String(s) if s.is_empty() => continue,
                _ => return Some(v),
            }
        }
    }
    None
}

/// 依次尝试多个 key，取第一个 JS 真值（对应 `o.a || o.b || ...`）。
fn first_truthy<'a>(o: &'a Map<String, Value>, keys: &[&str]) -> Option<&'a Value> {
    keys.iter()
        .filter_map(|k| o.get(*k))
        .find(|v| js_truthy(v))
}

/// `truthyLike(v)`：布尔、数字、'true'/'t'/'y'/'yes'/'1'。
pub fn truthy_like(v: &Value) -> bool {
    match v {
        Value::Bool(b) => *b,
        Value::Null => false,
        Value::Number(n) => n.as_f64().map(|x| x != 0.0).unwrap_or(false),
        Value::String(s) => matches!(
            s.trim().to_lowercase().as_str(),
            "true" | "t" | "y" | "yes" | "1"
        ),
        _ => false,
    }
}

/// JS `String(input)` 后按非数字切出 ≥6 位的数字令牌，去重保序。
/// 对应 `idTokens(input)` 里对 id/name/value/data-* 的值做的部分（属性抓取在 JS 壳）。
pub fn id_tokens(values: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for val in values {
        for part in NON_ID_RE.split(val) {
            if part.len() >= 6 && !out.iter().any(|x| x == part) {
                out.push(part.to_string());
            }
        }
    }
    out
}

// ───────────────────────── 填空题答案 ─────────────────────────

fn push_blank(out: &mut Vec<String>, v: Option<&Value>, depth: u32) {
    if depth > 3 {
        return;
    }
    let Some(v) = v else { return };
    match v {
        Value::Null => return,
        Value::Array(arr) => {
            for x in arr {
                push_blank(out, Some(x), depth + 1);
            }
            return;
        }
        Value::Object(o) => {
            let fallback = Value::String(String::new());
            let picked = pick_key(o, &["label", "text", "content", "answer", "value", "title", "blank"])
                .unwrap_or(&fallback);
            push_blank(out, Some(picked), depth + 1);
            return;
        }
        _ => {}
    }
    let s = clean_text(&strip_tags(&js_string(v)));
    if s.is_empty() {
        return;
    }
    for seg_raw in s.split('#') {
        let seg = clean_text(seg_raw);
        if seg.is_empty() {
            continue;
        }
        if BLANK_JUDGE_RE.is_match(&seg) {
            continue;
        }
        out.push(seg);
    }
}

/// 从题目的 `correctOptionList` / `answers` / ... 里抽填空答案；命中第一组非空即止。
pub fn blank_answers_from(q: &Map<String, Value>) -> Vec<String> {
    for k in BLANK_KEYS {
        let mut out = Vec::new();
        push_blank(&mut out, q.get(k), 0);
        if !out.is_empty() {
            return out;
        }
    }
    Vec::new()
}

// ───────────────────────── 题目解析 ─────────────────────────

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct ParsedQuestion {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub ids: Vec<String>,
    #[serde(default)]
    pub labels: Vec<String>,
    #[serde(default, rename = "allLabels", alias = "all_labels")]
    pub all_labels: Vec<String>,
    #[serde(default)]
    pub blanks: Vec<String>,
}

fn opts_of(o: &Map<String, Value>) -> Vec<&Value> {
    match first_truthy(o, &["options", "optionList", "optionVoList", "choices"]) {
        Some(Value::Array(a)) => a.iter().collect(),
        _ => Vec::new(),
    }
}

fn raw_ids_value<'a>(o: &'a Map<String, Value>) -> Option<&'a Value> {
    first_truthy(o, &["correctOptionIds", "correctOptionId", "answerIds"])
}

/// `parseApiQuestion(q)`。`q` 不是对象时返回全空结构（JS 只对 falsy 返回 null）。
pub fn parse_api_question(q: &Value) -> Option<ParsedQuestion> {
    if !js_truthy(q) {
        return None;
    }
    let empty = Map::new();
    let o = q.as_object().unwrap_or(&empty);
    let opts = opts_of(o);

    let raw_ids = raw_ids_value(o);
    let mut id_list: Vec<Value> = match raw_ids {
        Some(Value::Array(a)) => a.clone(),
        Some(other) => ID_SPLIT_RE
            .split(&js_string(other))
            .map(|s| Value::String(s.to_string()))
            .collect(),
        None => Vec::new(),
    };

    let mut ids: Vec<String> = Vec::new();
    let mut labels: Vec<String> = Vec::new();
    let mut all_labels: Vec<String> = Vec::new();

    for opt in &opts {
        if let Some(oo) = opt.as_object() {
            let text = match pick_key(oo, &OPT_TEXT_KEYS) {
                Some(v) => strip_tags(&js_string(v)),
                None => String::new(),
            };
            if !clean_text(&text).is_empty() {
                all_labels.push(text);
            }
        }
    }

    for id in id_list.drain(..) {
        if !matches!(id, Value::Null) {
            let s = js_string(&id);
            if !s.is_empty() {
                ids.push(s);
            }
        }
    }

    for id in &ids {
        for opt in &opts {
            let Some(oo) = opt.as_object() else { continue };
            if let Some(oid) = oo.get("id") {
                if !matches!(oid, Value::Null) && js_string(oid) == *id {
                    let text = match pick_key(oo, &OPT_TEXT_KEYS) {
                        Some(v) => strip_tags(&js_string(v)),
                        None => String::new(),
                    };
                    labels.push(text);
                    break;
                }
            }
        }
    }

    if labels.is_empty() {
        for opt in &opts {
            let Some(oo) = opt.as_object() else { continue };
            let flag = pick_key(
                oo,
                &["answer", "isAnswer", "correct", "right", "correctFlag", "isCorrect"],
            );
            let is_answer = flag.map(truthy_like).unwrap_or(false);
            if !is_answer {
                continue;
            }
            let text = match pick_key(oo, &OPT_TEXT_KEYS) {
                Some(v) => strip_tags(&js_string(v)),
                None => String::new(),
            };
            labels.push(text);
            if let Some(oid) = oo.get("id") {
                if js_truthy(oid) {
                    ids.push(js_string(oid));
                }
            }
        }
    }

    let title = match first_truthy(o, &["title", "plainTextTitle", "questionTitle", "content"]) {
        Some(v) => strip_tags(&js_string(v)),
        None => String::new(),
    };

    Some(ParsedQuestion {
        title,
        ids,
        labels,
        all_labels,
        blanks: blank_answers_from(o),
    })
}

/// `looksLikeQuestion(o)`：有选项、首项有文案、且带答案线索。
pub fn looks_like_question(o: &Value) -> bool {
    let Some(obj) = o.as_object() else {
        return false;
    };
    let opts = match first_truthy(obj, &["options", "optionList", "optionVoList", "choices"]) {
        Some(Value::Array(a)) if !a.is_empty() => a,
        _ => return false,
    };
    let Some(first) = opts[0].as_object() else {
        return false;
    };
    let has_text = ["label", "content", "text", "optionContent"]
        .iter()
        .any(|k| first.get(*k).map(js_truthy).unwrap_or(false));
    if !has_text {
        return false;
    }
    if ["correctOptionIds", "correctOptionId", "answerIds", "correctAnswer"]
        .iter()
        .any(|k| obj.get(*k).map(js_truthy).unwrap_or(false))
    {
        return true;
    }
    for p in opts {
        if let Some(po) = p.as_object() {
            let hit = ["answer", "isAnswer", "correct"]
                .iter()
                .any(|k| matches!(po.get(*k), Some(Value::Bool(true))));
            if hit {
                return true;
            }
        }
    }
    false
}

struct Digger {
    budget: i64,
    out: Vec<ParsedQuestion>,
}

impl Digger {
    fn dig(&mut self, node: &Value, depth: u32) {
        if !js_truthy(node) || depth > 6 || self.out.len() >= 40 || self.budget <= 0 {
            return;
        }
        self.budget -= 1;
        match node {
            Value::Array(arr) => {
                for x in arr.iter().take(60) {
                    self.dig(x, depth + 1);
                }
                return;
            }
            Value::Object(o) => {
                if looks_like_question(node) {
                    // 与 JS 一致：dig 时只拷这些字段进解析器
                    let mut sub = Map::new();
                    if let Some(v) = o.get("type") {
                        sub.insert("type".into(), v.clone());
                    }
                    let title = first_truthy(o, &["title", "plainTextTitle", "questionTitle", "content"])
                        .cloned()
                        .unwrap_or_else(|| Value::String(String::new()));
                    sub.insert("title".into(), title);
                    let options = first_truthy(o, &["options", "optionList", "optionVoList", "choices"])
                        .cloned()
                        .unwrap_or_else(|| Value::Array(Vec::new()));
                    sub.insert("options".into(), options);
                    let cids = raw_ids_value(o)
                        .cloned()
                        .unwrap_or_else(|| Value::Array(Vec::new()));
                    sub.insert("correctOptionIds".into(), cids);
                    for k in ["correctAnswer", "correctOptionList", "answers", "answerList"] {
                        if let Some(v) = o.get(k) {
                            if !js_truthy(v) {
                                continue;
                            }
                            sub.insert(k.into(), v.clone());
                        }
                    }
                    if let Some(parsed) = parse_api_question(&Value::Object(sub)) {
                        if !parsed.title.is_empty() {
                            self.out.push(parsed);
                        }
                    }
                }
                for (_k, v) in o {
                    if matches!(v, Value::Object(_) | Value::Array(_)) && js_truthy(v) {
                        self.dig(v, depth + 1);
                    }
                }
            }
            _ => {}
        }
    }
}

/// `digQuizQuestions(root)`：递归扫描整份接口 JSON，收集带答案的题。
pub fn dig_quiz_questions(root: &Value) -> Vec<ParsedQuestion> {
    let mut d = Digger {
        budget: 20000,
        out: Vec::new(),
    };
    d.dig(root, 0);
    d.out
}

// ───────────────────────── 匹配与定位 ─────────────────────────

fn contains_window(longer: &[char], win: &[char]) -> bool {
    if win.is_empty() || win.len() > longer.len() {
        return false;
    }
    longer.windows(win.len()).any(|w| w == win)
}

/// 5 字滑窗覆盖率（短串按每 5 字切块，看有多少块出现在长串里）。
pub fn coverage(shorter: &str, longer: &str) -> f64 {
    if shorter.is_empty() || longer.is_empty() {
        return 0.0;
    }
    let a: Vec<char> = shorter.chars().collect();
    let b: Vec<char> = longer.chars().collect();
    let (short, long) = if a.len() > b.len() { (b, a) } else { (a, b) };
    let mut hit = 0usize;
    let mut total = 0usize;
    let mut s = 0usize;
    while s + 5 <= short.len() {
        total += 1;
        if contains_window(&long, &short[s..s + 5]) {
            hit += 1;
        }
        s += 5;
    }
    if total == 0 {
        0.0
    } else {
        hit as f64 / total as f64
    }
}

/// `matchQuestion(questions, text)`：返回最佳匹配的下标。
pub fn match_question_index(questions: &[ParsedQuestion], text: &str) -> Option<usize> {
    let key = q_key(text);
    if key.is_empty() {
        return None;
    }
    let key_len = key.chars().count();
    let mut best: Option<usize> = None;
    let mut best_score: i64 = 0;
    for (i, q) in questions.iter().enumerate() {
        let k = q_key(&q.title);
        if k.is_empty() {
            continue;
        }
        let k_len = k.chars().count();
        let score: i64 = if k == key {
            100000 + k_len as i64
        } else if key.contains(&k) {
            50000 + k_len as i64
        } else if k.contains(&key) {
            40000 + key_len as i64
        } else if k_len >= 10 || key_len >= 10 {
            let ratio = coverage(&k, &key);
            if ratio >= 0.85 {
                10000 + (ratio * 100.0).round() as i64
            } else {
                0
            }
        } else {
            0
        };
        if score > best_score {
            best_score = score;
            best = Some(i);
        }
    }
    best
}

/// 弹题 DOM 选项的纯数据形态（DOM 抓取留在 JS 壳）。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MatchOption {
    #[serde(default)]
    pub text: String,
    /// 从选项 input/el 上抓到的 ≥6 位数字令牌。
    #[serde(default)]
    pub tokens: Vec<String>,
    #[serde(default, alias = "elId")]
    pub el_id: Option<String>,
}

/// `popupCorrectIndexes(options, q)`：先按 id 令牌，再按文案打分；返回选项下标（去重）。
pub fn popup_correct_indexes(options: &[MatchOption], q: &ParsedQuestion) -> Vec<usize> {
    let mut picked: Vec<usize> = Vec::new();
    if !q.ids.is_empty() {
        for (i, opt) in options.iter().enumerate() {
            let mut tokens: Vec<String> = opt.tokens.clone();
            if tokens.is_empty() {
                if let Some(id) = &opt.el_id {
                    if !id.is_empty() {
                        tokens.push(id.clone());
                    }
                }
            }
            if q.ids.iter().any(|id| tokens.iter().any(|t| t == id)) {
                picked.push(i);
            }
        }
    }
    if picked.is_empty() && !q.labels.is_empty() {
        for lab in &q.labels {
            let target = opt_key(lab);
            if target.is_empty() {
                continue;
            }
            let tlen = target.chars().count();
            let mut best: Option<usize> = None;
            let mut best_score: i64 = 0;
            for (i, opt) in options.iter().enumerate() {
                if picked.contains(&i) {
                    continue;
                }
                let t = opt_key(&opt.text);
                if t.is_empty() {
                    continue;
                }
                let tl = t.chars().count();
                let score: i64 = if t == target {
                    1000 + tl as i64
                } else if t.contains(&target) {
                    500 + tlen as i64
                } else if target.contains(&t) && tl >= 2 {
                    300 + tl as i64
                } else {
                    0
                };
                if score > best_score {
                    best_score = score;
                    best = Some(i);
                }
            }
            if let Some(i) = best {
                if !picked.contains(&i) {
                    picked.push(i);
                }
            }
        }
    }
    picked
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn strip_and_keys() {
        assert_eq!(strip_tags("<b>题</b>&nbsp;&lt;x&gt;&amp;"), " 题  <x>&");
        assert_eq!(q_key("【单选题】 计算机网络、OS"), "单选题计算机网络os");
        assert_eq!(opt_key("A. 操作系统"), "操作系统");
        assert_eq!(opt_key("(2) 计算机网络"), "计算机网络");
        assert_eq!(clean_text("  a   b \n c "), "a b c");
    }

    #[test]
    fn truthy_cases() {
        assert!(truthy_like(&json!(true)));
        assert!(!truthy_like(&json!(false)));
        assert!(!truthy_like(&json!(0)));
        assert!(truthy_like(&json!(2)));
        assert!(truthy_like(&json!(" YES ")));
        assert!(!truthy_like(&json!("no")));
        assert!(!truthy_like(&json!(null)));
    }

    #[test]
    fn parse_by_ids_and_flags() {
        let q = json!({
            "title": "<p>1+1=?</p>",
            "options": [
                {"id": "opt-1", "content": "A. 2"},
                {"id": "opt-2", "content": "B. 3"}
            ],
            "correctOptionIds": ["opt-1"]
        });
        let p = parse_api_question(&q).unwrap();
        assert_eq!(p.title, " 1+1=? ");
        assert_eq!(p.ids, vec!["opt-1"]);
        assert_eq!(p.labels, vec!["A. 2"]);
        assert_eq!(p.all_labels.len(), 2);

        let q2 = json!({
            "title": "判断",
            "options": [{"label": "对", "answer": true}, {"label": "错", "answer": "false"}],
            "correctOptionList": ["对", "##解析：不算"]
        });
        assert!(looks_like_question(&q2));
        let p2 = parse_api_question(&q2).unwrap();
        assert_eq!(p2.labels, vec!["对"]);
        assert_eq!(p2.blanks, vec!["对"]);
    }

    #[test]
    fn blanks_variants() {
        let q = json!({"answer": "x#y#解析：不算"});
        let m = q.as_object().unwrap();
        // BLANK_KEYS 顺序：... "answer" 在最后；q 没有前面的键，命中 answer
        let b = blank_answers_from(m);
        assert_eq!(b, vec!["x", "y"]);
        let q2 = json!({"correctOptionList": [{"label": "填空1"}, "填空2", ""]});
        assert_eq!(
            blank_answers_from(q2.as_object().unwrap()),
            vec!["填空1", "填空2"]
        );
    }

    #[test]
    fn dig_and_match() {
        let payload = json!({
            "data": {"units": [{"page": {
                "title": "视频弹题",
                "questions": [
                    {"title": "中国的首都是哪里？", "options": [{"label": "北京"}, {"label": "上海"}], "correctOptionIds": ["o1"], "id": "q"},
                    {"title": "1+1=?", "options": [{"content": "2", "answer": true}, {"content": "3"}], "correctOptionList": ["2"]}
                ]
            }}]}
        });
        // 注意第一题 correctOptionIds 没有对应 option.id
        let qs = dig_quiz_questions(&payload);
        assert_eq!(qs.len(), 2, "{:?}", qs);
        assert_eq!(qs[0].title, "中国的首都是哪里？");
        assert_eq!(qs[1].labels, vec!["2"]);

        let idx = match_question_index(&qs, "中国的首都是哪里").unwrap();
        assert_eq!(idx, 0);
        assert_eq!(match_question_index(&qs, ""), None);
        assert_eq!(match_question_index(&qs, "完全无关的题目文本"), None);
    }

    #[test]
    fn coverage_ratio() {
        assert_eq!(coverage("", "abc"), 0.0);
        assert_eq!(coverage("abcde", "xxabcdexx"), 1.0);
        assert_eq!(coverage("abcde12345", "abcdeXXXXX"), 0.5);
    }

    #[test]
    fn popup_choice_by_id_and_label() {
        let q = ParsedQuestion {
            title: String::new(),
            ids: vec!["123456".into()],
            labels: vec!["B. 操作系统".into()],
            all_labels: vec![],
            blanks: vec![],
        };
        let options = vec![
            MatchOption { text: "A. 计算机网络".into(), tokens: vec![], el_id: None },
            MatchOption { text: "B. 操作系统".into(), tokens: vec!["123456".into()], el_id: None },
            MatchOption { text: "C. 数据库".into(), tokens: vec![], el_id: None },
        ];
        assert_eq!(popup_correct_indexes(&options, &q), vec![1]);

        // ids 不命中任何令牌 → 走 label 打分
        let q2 = ParsedQuestion {
            ids: vec![],
            labels: vec!["A. 操作系统".into()],
            ..Default::default()
        };
        let options2 = vec![
            MatchOption { text: "计算机网络".into(), tokens: vec![], el_id: None },
            MatchOption { text: "B. 操作系统".into(), tokens: vec![], el_id: None },
        ];
        assert_eq!(popup_correct_indexes(&options2, &q2), vec![1]);
    }

    #[test]
    fn tokens() {
        let out = id_tokens(&["opt-123456-name".into(), "123456".into(), "123".into()]);
        assert_eq!(out, vec!["123456"]);
    }
}
