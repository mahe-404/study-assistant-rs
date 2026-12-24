# study-assistant-rs — 两个刷课脚本的 Rust 内核

`D:\脚本项目\chaoxing-auto-study.user.js`（学习通，v4.0.1）和
`D:\脚本项目\icourse163-auto-study.user.js`（中国大学 MOOC，v1.1.0）的
**纯逻辑部分** 已抽出来重写成 Rust：一份 `study-core` 库，编译成 WebAssembly 给浏览器用，
同时可以编成原生 CLI 在本机调试。

> 边界要说清楚：浏览器 DOM 那一层（选择器、点击、面板、定时器、GM 存储、网络请求、AI 调用、
> 重试编排）仍然留在原来的 userscript 里，**两个原脚本文件没有被改动**。
> 这个仓库是内核层重构：把两套脚本里「不需要 DOM 就能判定」的规则全部 Rust 化了，
> 并用原仓库测试里的同一批用例做了对照验收。接入方式见文末。

## 目录

```
study-assistant-rs/
├─ Cargo.toml                     workspace
├─ build.ps1                      一键：cargo test → 编 wasm → 编 CLI → 内嵌 → wasm 对照测试
├─ crates/
│  ├─ study-core/                 纯逻辑库（无 DOM/无 IO，可独立单测）
│  │  ├─ src/lib.rs
│  │  ├─ src/text.rs              学习通：norm / parseAiAnswer / pickIndexes
│  │  ├─ src/config.rs            两份配置的硬边界纠正
│  │  ├─ src/schedule.rs          作息时段：parseActiveHours / fmtHour / inActiveHours
│  │  ├─ src/daily.rs             每日任务点本地计数：load / limitOf / state / markSection / reset
│  │  ├─ src/flap.rs              播放抖动熔断：noteFlapEvent 状态机
│  │  ├─ src/cmap.rs              TTF/OTF cmap 解析（format 4/12/6）+ hashBuf
│  │  ├─ src/mooc.rs              MOOC 弹题：接口解析、题干匹配、选项定位
│  │  ├─ src/jsval.rs             JS 值语义：Number(v) / !!v / String(v)
│  │  └─ src/api.rs               JSON 调度层（wasm 与 CLI 共用）
│  ├─ study-wasm/                 wasm32-unknown-unknown 导出（裸 ABI，无 wasm-bindgen）
│  └─ study-cli/                  原生命令行 study-core.exe
├─ js/study-core.js               JS 胶水：UTF-8 搬运 + 两个适配器（cx.* / mooc.*）
├─ tools/embed.cjs                wasm → base64 内嵌成 dist/study-core.embedded.js
├─ tests/wasm-parity.cjs          加载真实 wasm 的端到端对照测试
└─ dist/
   ├─ study_core_wasm.wasm        1,105,750 字节
   ├─ study-core.embedded.js      1,485,898 字节（wasm 已内嵌，浏览器直接用）
   ├─ study-core.js               胶水副本
   └─ study-core.exe              原生 CLI（约 1.3MB）
```

## 移植对照

### 学习通（chaoxing-auto-study.user.js）

| 原 JS | Rust | 说明 |
|---|---|---|
| `norm()` | `text::norm` | 去空白（含 `\u3000`/`\uFEFF`）、去中英文标点、小写 |
| `parseAiAnswer(text, options)` | `text::parse_ai_answer` | `*`/`` ` ``/`#` 清理、答案前缀、字母串/多选去重、越界回落原文、判断 对/错 |
| `pickIndexes(options, answer)` | `text::pick_indexes` | 字母选项、判断词、原文模糊匹配；返回下标 |
| `Object.assign(DEFAULTS, cfg)` 之后的硬纠正段 | `config::sanitize_chaoxing` | `maxSpeed` 锁 2、`speed` 夹 [1,2]、`nextAtPercent` 夹 [50,100]、拟人化参数夹取（0 是合法值） |
| `parseActiveHours` / `fmtHour` / `inActiveHours` | `schedule::*` | 支持 `7-23`、`7:30-23:00`、`22-6` 跨午夜、`{start,end}`；解析失败回退全天 |
| `DAILY.load / limitOf / state / markSection / reset` | `daily::*` | 记录归一化、跨天归零、同一节只计一次、软限 0=关闭 |
| `flapTimes`/`flapTripped`/`noteFlapEvent` | `flap::note_flap_event` | 窗口内达上限即熔断；熔断后不计数、不自动恢复 |
| `parseCmap` / `readFormat4` / `readFormat12` / `readFormat6` | `cmap::parse_cmap` | 子表优先级 3/1 → 3/10 → 0/* → 其它；只取第一个产出非空码位的子表 |
| `hashBuf` | `cmap::hash_buf` | FNV-1a 抽样 + 长度 |

### 中国大学 MOOC（icourse163-auto-study.user.js）

| 原 JS | Rust |
|---|---|
| `clampCfg()` | `config::clamp_icourse`（合并 DEFAULTS 后全套夹取） |
| `stripTags` / `cleanText` / `qKey` / `optKey` / `truthyLike` | `mooc::*` |
| `blankAnswersFrom` / `parseApiQuestion` / `looksLikeQuestion` | `mooc::*` |
| `digQuizQuestions`（递归扫描 unit-page  JSON，深度 ≤6、数组前 60 项、最多 40 题、预算 20000） | `mooc::dig_quiz_questions` |
| `coverage` / `matchQuestion` | `mooc::coverage` / `mooc::match_question_index` |
| `popupCorrectIndexes`（先 id 令牌，后文案 1000/500/300 打分）/ `idTokens` | `mooc::popup_correct_indexes` / `mooc::id_tokens` |

### 仍在 JS 壳里的部分（未改）

DOM 可见性/选择器、真实点击、目录与下拉导航、视频/音频/文档控制、HUD 面板、
GM_getValue/GM_setValue、`GM_xmlhttpRequest`/`fetch`、AI 答题请求与题库、
章节测验/作业的采集-作答-提交编排、拒绝重试中间件、审批旁路、插件注册。

## 验收

```
cargo test -p study-core --release          # 35 passed
node tests/wasm-parity.cjs                  # 通过 88 / 失败 0
```

- Rust 单测 35 条：原 `tests/pure.test.js` 的全部用例 + 新增配置/时段/计数/熔断/cmap/MOOC 用例。
- wasm 端到端 88 条：加载真实的 `dist/study_core_wasm.wasm`，走 `js/study-core.js` 适配器，
  用例与原 `pure.test.js` 一一对应；`cmap` 部分用同样的系统字体 `C:/Windows/Fonts/arial.ttf`
  跑原 JS `parseCmap` 与 Rust `parse_cmap`，码位数 3414 且逐个相等。
- 另外用 `dist/study-core.embedded.js` 做了内嵌加载冒烟（`StudyCore.load()` → `cx.norm` / `parseAiAnswer` / cmap）。

## 构建

本机工具链：rustc/cargo 1.100.1（rustup，minimal），target `wasm32-unknown-unknown`。
（本次安装走清华镜像；crates.io 直连，若有残留代理环境变量需清掉。）

```powershell
pwsh -NoProfile -File .\build.ps1
# 或指定 node：
pwsh -NoProfile -File .\build.ps1 -Node "D:\tools\node24\node-v24.21.0-win-x64\node.exe"
```

手工：

```powershell
cargo test -p study-core --release
cargo build --release -p study-wasm --target wasm32-unknown-unknown
cargo build --release -p study-cli
Copy-Item target\wasm32-unknown-unknown\release\study_core_wasm.wasm dist\
node tools\embed.cjs
node tests\wasm-parity.cjs
```

## 用法

### 浏览器 / userscript

```js
// 把 dist/study-core.embedded.js 全文拼进 userscript 开头（或 @require 本地文件）
// 之后：
const core = await window.StudyCore.load();          // 解 base64 → 实例化 wasm
const { createChaoxingAdapter, createMoocAdapter } = window.StudyCore;
const cx = createChaoxingAdapter(core);
cx.norm(' 中国， 人民。 ');                           // "中国人民"
cx.parseAiAnswer('答案：B', [{text:'甲'},{text:'乙'}]); // "B"
cx.pickIndexes(opts, 'AB');                           // Set([0,1])
cx.parseActiveHours('7:30-23:00');                    // {start:7.5,end:23}
const g = cx.createFlapGuard({ windowMs: 60000, limit: 12 });
g.note(Date.now());                                   // null 或 {just_tripped,tripped,count}
const m = createMoocAdapter(core);
m.matchQuestion(questions, '这道题题干');              // 匹配到的题目对象或 null
m.popupCorrectIndexes(options, q);                    // [下标...]
core.parseCmap(fontBytes);                            // [码位...]
```

接入原脚本时的替换方式：把对应函数体改为委托给适配器（例如
`function norm(s){ return cx.norm(s); }`、`parseCmap = (buf) => core.parseCmap(new Uint8Array(buf));`、
`DAILY.load = (now) => cx.dailyLoad(rawOf(now), now)` 等）。`createChaoxingAdapter` 的函数名、
入参、返回形状按原脚本保留（`pickIndexes` 返回 `Set`、`dailyMarkSection` 返回 `{counted,reason,rec,state}`）。
因为 wasm 实例化是异步的，接入时要保证脚本主体在 `await StudyCore.load()` 之后才执行相关分支。

### Node

```js
const { StudyCore, createChaoxingAdapter } = require('./js/study-core.js');
const core = await StudyCore.fromBytes(require('fs').readFileSync('dist/study_core_wasm.wasm'));
```

### CLI

```powershell
dist\study-core.exe ops
dist\study-core.exe cx.norm '{"text":" 中国， 人民。 "}'
dist\study-core.exe cx.parseAiAnswer '{"text":"答案：B","options":["甲","乙"]}'
dist\study-core.exe mooc.qKey '{"text":"【单选题】 计算机网络、OS"}'
dist\study-core.exe parse-cmap C:\Windows\Fonts\arial.ttf
```

所有 op 走同一个 JSON 信封：成功 `{"ok":true,"data":...}`，失败 `{"ok":false,"error":"..."}`。

## 设计说明

- **零 wasm-bindgen**：wasm 只导出 `alloc_bytes / dispatch / result_len / dealloc_bytes /
  parse_cmap_buf / u32_result_len / dealloc_u32`，JS 胶水 60 行。构建链只有 `cargo`，没有
  `wasm-pack` / `wasm-bindgen-cli`。
- **状态不留在 wasm 里**：熔断计时表、日计数记录都由 JS 以 JSON 传入传出（`cx.flapStep`、
  `cx.dailyLoad` 等），方便持久化和在多个 iframe 之间同步；wasm 实例本身无全局可变状态。
- **无 panic 入口**：`cmap` 用 `Option` 代替 DataView 异常；`dispatch` 把解析错误收进信封。
  原 JS 里 `parseCmap` 对空/垃圾/过短 buffer 的容错行为保持不变。
- **JS 值语义**：`Number(v)||默认值`、`isFinite(v)?v:默认值`、`!!v` 在 `jsval.rs` 里固定成函数，
  避免 Rust 侧 `as_f64().unwrap_or(...)` 悄悄改变边界（例如 `0` 在 `humanizePauseBudget` 是合法值，
  在 `humanizePauseMin` 会回落默认 3）。
- **序列化顺序**：`serde_json` 开了 `preserve_order`，`ParsedQuestion` 的 `allLabels` 字段名与
  JS 对象一致（`all_labels` 为 alias），与原脚本返回的对象形状可直接互换。
