//! study-core — 刷课脚本的纯逻辑内核。
//!
//! 所有模块都不碰 DOM / 浏览器 API / 存储，只做可独立测试的计算：
//!   * [`text`]      学习通：题目归一化、AI 答案解析、选项落点
//!   * [`config`]    两个脚本的配置硬边界纠正（倍速 ≤2 等）
//!   * [`schedule`]  作息时段解析与判定
//!   * [`daily`]     每日任务点本地计数
//!   * [`flap`]      播放抖动自检熔断
//!   * [`cmap`]      TTF/OTF cmap 解析（font-cxsecret 反爬的字形码位表）
//!   * [`mooc`]      中国大学 MOOC：弹题接口解析、匹配、选项定位
//!   * [`api`]       JSON 调度层（wasm / CLI 共用）

pub mod api;
pub mod cmap;
pub mod config;
pub mod daily;
pub mod flap;
pub mod jsval;
pub mod mooc;
pub mod schedule;
pub mod text;
