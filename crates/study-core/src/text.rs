//! 学习通脚本的文本/答案纯函数。
//!
//! 逐条对应 `chaoxing-auto-study.user.js` 的：
//!   norm() / parseAiAnswer() / pickIndexes()

use regex::Regex;
use std::sync::LazyLock;

/// 去空白 → 去中英文标点 → 转小写。用于题库模糊匹配。
///
/// JS 的 `\s` 含 `\u3000` 与 `\uFEFF`；Rust 的 `char::is_whitespace` 不含 FEFF，
/// 所以显式补上。
pub fn norm(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        if ch.is_whitespace() || ch == '\u{3000}' || ch == '\u{FEFF}' {
            continue;
        }
        if is_question_punct(ch) {
            continue;
        }
        for lc in ch.to_lowercase() {
            out.push(lc);
        }
    }
    out
}

fn is_question_punct(ch: char) -> bool {
    matches!(
        ch,
        '，' | '。' | '；' | '：' | '、' | '“' | '”' | '‘' | '’' | '（' | '）' | '(' | ')' | '【'
            | '】' | '[' | ']' | '<' | '>' | '《' | '》' | '?' | '!' | '？' | '！' | '.' | ','
            | ';' | ':' | '\'' | '"' | '-' | '_' | '/' | '\\'
    )
}

static PREFIX_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(答案|正确答案|答)\s*[:：]?\s*").expect("valid prefix regex"));
static RUN_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[A-H]{1,8}").expect("valid run regex"));

/// 解析 AI 返回的答案文本。
///
/// `options` 为 `None` 或空时只做前缀清理后原样返回（对应 JS 的 `options && options.length`）。
/// 多选按出现顺序去重；越界字母整串回落原文。
pub fn parse_ai_answer(text: &str, options: Option<&[String]>) -> String {
    let stripped: String = text
        .chars()
        .filter(|c| !matches!(c, '*' | '`' | '#'))
        .collect();
    let mut t = stripped.trim().to_string();
    if t.is_empty() {
        return String::new();
    }
    t = PREFIX_RE.replace(&t, "").trim().to_string();
    if t.is_empty() {
        return t;
    }

    let options_len = options.map(|o| o.len()).unwrap_or(0);
    if options_len > 0 {
        // compact：全角/半角分隔符与"和/与"都剥掉，再整体当字母串看
        let compact: String = t
            .to_uppercase()
            .chars()
            .filter(|c| {
                !(c.is_whitespace()
                    || matches!(c, ',' | '，' | '、' | ';' | '；' | '/' | '和' | '与'))
            })
            .collect();
        if is_letter_run(&compact) && !compact.is_empty() {
            let letters = unique_letters(&compact);
            if letters
                .chars()
                .all(|c| ((c as u32 - 'A' as u32) as usize) < options_len)
            {
                return letters;
            }
        }
        if let Some(m) = RUN_RE.find(&t.to_uppercase()) {
            let letters = unique_letters(m.as_str());
            if letters
                .chars()
                .all(|c| ((c as u32 - 'A' as u32) as usize) < options_len)
            {
                return letters;
            }
        }
        let lower = t.to_lowercase();
        if starts_with_any(&lower, &["错", "错误", "否", "×", "✗", "false", "f"]) {
            return "错".to_string();
        }
        if starts_with_any(&lower, &["对", "正确", "是", "√", "✓", "true", "t"]) {
            return "对".to_string();
        }
    }
    t
}

fn is_letter_run(s: &str) -> bool {
    !s.is_empty() && s.len() <= 8 && s.chars().all(|c| ('A'..='H').contains(&c))
}

fn unique_letters(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if ('A'..='H').contains(&c) && !out.contains(c) {
            out.push(c);
        }
    }
    out
}

fn starts_with_any(s: &str, prefixes: &[&str]) -> bool {
    prefixes.iter().any(|p| s.starts_with(p))
}

/// 根据答案文本挑选选项下标（0 基，按命中顺序去重）。
///
/// `options` 是选项的纯文本（或带 `<option>` 前缀的标签——这里只按文本匹配）。
pub fn pick_indexes(options: &[String], answer: Option<&str>) -> Vec<usize> {
    let mut picked: Vec<usize> = Vec::new();
    let raw = match answer {
        Some(a) if !a.is_empty() => a.trim(),
        _ => return picked,
    };
    if raw.is_empty() {
        return picked;
    }
    let is_letter_soup = raw
        .chars()
        .next()
        .map(|c| ('A'..='H').contains(&c) || ('a'..='h').contains(&c))
        .unwrap_or(false)
        && raw.chars().all(|c| {
            ('A'..='H').contains(&c)
                || ('a'..='h').contains(&c)
                || c.is_whitespace()
                || matches!(c, ',' | '，' | '、' | ';' | '；' | '/')
        });
    if is_letter_soup {
        for ch in raw.to_uppercase().chars() {
            if ('A'..='H').contains(&ch) {
                let i = ch as usize - 'A' as usize;
                if i < options.len() && !picked.contains(&i) {
                    picked.push(i);
                }
            }
        }
        if !picked.is_empty() {
            return picked;
        }
    }

    let lower = raw.to_lowercase();
    if starts_with_any(&lower, &["对", "正确", "是", "√", "✓", "t", "true"]) {
        for (i, o) in options.iter().enumerate() {
            if contains_any(o, &["对", "正确", "是", "√", "✓"]) {
                picked.push(i);
            }
        }
        if !picked.is_empty() {
            return picked;
        }
    }
    if starts_with_any(&lower, &["错", "错误", "否", "×", "✗", "f", "false"]) {
        for (i, o) in options.iter().enumerate() {
            if contains_any(o, &["错", "错误", "否", "×", "✗"]) {
                picked.push(i);
            }
        }
        if !picked.is_empty() {
            return picked;
        }
    }

    let na = norm(raw);
    for (i, o) in options.iter().enumerate() {
        let no = norm(o);
        if !no.is_empty() && (no == na || no.contains(&na) || na.contains(&no)) {
            picked.push(i);
        }
    }
    picked
}

fn contains_any(s: &str, needles: &[&str]) -> bool {
    needles.iter().any(|n| s.contains(n))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opts(xs: &[&str]) -> Vec<String> {
        xs.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn norm_cases() {
        assert_eq!(norm(" 中国， 人民。 "), "中国人民");
        assert_eq!(norm("a\u{3000}b"), "ab");
        assert_eq!(norm("ABC"), "abc");
    }

    #[test]
    fn parse_ai_answer_cases() {
        let o4 = opts(&["甲", "乙", "丙", "丁"]);
        let p = |t: &str| parse_ai_answer(t, Some(&o4));
        assert_eq!(p("A"), "A");
        assert_eq!(p("答案：B"), "B");
        assert_eq!(p("ABD"), "ABD");
        assert_eq!(p("A、C"), "AC");
        assert_eq!(p("Z"), "Z");
        assert_eq!(p("对"), "对");
        assert_eq!(p("错误"), "错");
        assert_eq!(p(""), "");
        assert_eq!(p("E"), "E");
    }

    #[test]
    fn parse_ai_answer_without_options() {
        assert_eq!(parse_ai_answer("**答案：B**", None), "B");
        assert_eq!(parse_ai_answer("", None), "");
    }

    #[test]
    fn pick_indexes_cases() {
        let o4 = opts(&["甲", "乙", "丙", "丁"]);
        assert_eq!(pick_indexes(&o4, Some("A")), vec![0]);
        let mut ab = pick_indexes(&o4, Some("AB"));
        ab.sort();
        assert_eq!(ab, vec![0, 1]);
        let judge = opts(&["正确", "错误"]);
        assert_eq!(pick_indexes(&judge, Some("对")), vec![0]);
        assert_eq!(pick_indexes(&judge, Some("错")), vec![1]);
        let two = opts(&["计算机网络", "操作系统"]);
        assert_eq!(pick_indexes(&two, Some("操作系统")), vec![1]);
        assert_eq!(pick_indexes(&o4, None), Vec::<usize>::new());
    }
}
