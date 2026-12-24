//! 用法：
//!   study-core <op> '<payload-json>'      例：study-core cx.norm '{"text":" 中国， 人民。"}'
//!   echo '<payload-json>' | study-core <op> -
//!   study-core parse-cmap <font.ttf>      输出码位 JSON 数组
//!   study-core ops                        列出可用的 op

use std::io::Read;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(op) = args.first().map(|s| s.as_str()) else {
        eprintln!("usage: study-core <op> [payload-json|-] | parse-cmap <file> | ops");
        return ExitCode::from(2);
    };

    if op == "ops" {
        println!("{}", OPS.join("\n"));
        return ExitCode::SUCCESS;
    }

    if op == "parse-cmap" {
        let Some(path) = args.get(1) else {
            eprintln!("parse-cmap needs a font file path");
            return ExitCode::from(2);
        };
        match std::fs::read(path) {
            Ok(data) => {
                let codes = study_core::api::parse_cmap_bytes(&data);
                println!("{}", serde_json::to_string(&codes).unwrap_or_else(|_| "[]".into()));
                return ExitCode::SUCCESS;
            }
            Err(e) => {
                eprintln!("read failed: {e}");
                return ExitCode::from(1);
            }
        }
    }

    let payload = match args.get(1).map(|s| s.as_str()) {
        Some("-") | None => {
            let mut buf = String::new();
            let _ = std::io::stdin().read_to_string(&mut buf);
            buf
        }
        Some(s) => s.to_string(),
    };

    let envelope: serde_json::Value =
        serde_json::from_str(&study_core::api::dispatch(op, &payload))
            .unwrap_or_else(|e| serde_json::json!({"ok": false, "error": e.to_string()}));
    if envelope.get("ok").and_then(|v| v.as_bool()) == Some(true) {
        println!(
            "{}",
            serde_json::to_string_pretty(&envelope["data"]).unwrap_or_default()
        );
        ExitCode::SUCCESS
    } else {
        eprintln!("error: {}", envelope["error"].as_str().unwrap_or("unknown error"));
        ExitCode::from(1)
    }
}

const OPS: &[&str] = &[
    "version",
    "cx.norm",
    "cx.parseAiAnswer",
    "cx.pickIndexes",
    "cx.sanitizeConfig",
    "cx.parseActiveHours",
    "cx.fmtHour",
    "cx.inActiveHours",
    "cx.dailyLoad",
    "cx.dailyState",
    "cx.dailyMarkSection",
    "cx.dailyReset",
    "cx.flapStep",
    "cx.flapLimitFromConfig",
    "mooc.stripTags",
    "mooc.cleanText",
    "mooc.qKey",
    "mooc.optKey",
    "mooc.truthyLike",
    "mooc.coverage",
    "mooc.matchQuestion",
    "mooc.parseApiQuestion",
    "mooc.digQuizQuestions",
    "mooc.blankAnswersFrom",
    "mooc.looksLikeQuestion",
    "mooc.popupCorrectIndexes",
    "mooc.idTokens",
    "mooc.clampCfg",
    "parse-cmap",
];
