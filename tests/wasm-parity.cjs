// wasm 端到端对照测试：加载真实的 study_core_wasm.wasm，走 js/study-core.js 胶水，
// 用例来自原仓库 tests/pure.test.js、tests/cmap.test.js 的契约，并补上作息/熔断/日计数/MOOC 弹题。
// 运行：node tests/wasm-parity.cjs   （在 study-assistant-rs 目录下）

const fs = require('fs');
const path = require('path');
const { StudyCore, createChaoxingAdapter, createMoocAdapter } = require('../js/study-core.js');

let pass = 0, fail = 0;
function ok(name, cond, extra) {
  if (cond) { pass++; console.log('  ok   ' + name); }
  else { fail++; console.log('  FAIL ' + name + (extra !== undefined ? '  [' + extra + ']' : '')); }
}
function eq(name, got, want) {
  const g = JSON.stringify(got), w = JSON.stringify(want);
  ok(name, g === w, 'got ' + g + ' want ' + w);
}

(async () => {
  const wasmPath = path.join(__dirname, '..', 'dist', 'study_core_wasm.wasm');
  const core = await StudyCore.fromBytes(fs.readFileSync(wasmPath));
  const cx = createChaoxingAdapter(core);
  const mooc = createMoocAdapter(core);

  console.log('\n[version]');
  const ver = core.version();
  eq('内核版本', ver.version, '0.1.0');
  ok('模块清单', ver.modules.includes('cmap') && ver.modules.includes('mooc'));

  console.log('\n[学习通 · norm]');
  eq('去空白标点', cx.norm(' 中国， 人民。 '), '中国人民');
  eq('全角空格', cx.norm('a\u3000b'), 'ab');
  eq('小写', cx.norm('ABC'), 'abc');

  console.log('\n[学习通 · parseAiAnswer]');
  const opts4 = [{ text: '甲' }, { text: '乙' }, { text: '丙' }, { text: '丁' }];
  eq('单字母', cx.parseAiAnswer('A', opts4), 'A');
  eq('带答案前缀', cx.parseAiAnswer('答案：B', opts4), 'B');
  eq('多选连写', cx.parseAiAnswer('ABD', opts4), 'ABD');
  eq('多选带分隔', cx.parseAiAnswer('A、C', opts4), 'AC');
  eq('越界字母', cx.parseAiAnswer('Z', opts4), 'Z');
  eq('判断题对', cx.parseAiAnswer('对', opts4), '对');
  eq('判断题错', cx.parseAiAnswer('错误', opts4), '错');
  eq('空输入', cx.parseAiAnswer('', opts4), '');
  eq('超范围多选', cx.parseAiAnswer('E', opts4), 'E');

  console.log('\n[学习通 · pickIndexes]');
  eq('单选 A', [...cx.pickIndexes(opts4, 'A')], [0]);
  eq('多选 AB', [...cx.pickIndexes(opts4, 'AB')].sort(), [0, 1]);
  eq('判断题对', [...cx.pickIndexes([{ text: '正确' }, { text: '错误' }], '对')], [0]);
  eq('判断题错', [...cx.pickIndexes([{ text: '正确' }, { text: '错误' }], '错')], [1]);
  eq('原文匹配', [...cx.pickIndexes([{ text: '计算机网络' }, { text: '操作系统' }], '操作系统')], [1]);
  eq('无答案', [...cx.pickIndexes(opts4, null)], []);

  console.log('\n[学习通 · 配置硬边界]');
  const sc = cx.sanitizeConfig({ maxSpeed: 16, speed: 99, nextAtPercent: 120, humanizePauseChance: 0.9 });
  eq('maxSpeed 锁 2', sc.maxSpeed, 2);
  eq('speed 夹到 2', sc.speed, 2);
  eq('nextAtPercent 夹到 100', sc.nextAtPercent, 100);
  ok('pauseChance 夹到 0.05', Math.abs(sc.humanizePauseChance - 0.05) < 1e-9);

  console.log('\n[学习通 · 作息时段]');
  eq('7-23', cx.parseActiveHours('7-23'), { start: 7, end: 23 });
  eq('7:30-23:00', cx.parseActiveHours('7:30-23:00'), { start: 7.5, end: 23 });
  eq('22-6 跨午夜', cx.parseActiveHours('22-6'), { start: 22, end: 6 });
  eq('0-24 全天', cx.parseActiveHours('0-24'), null);
  eq('垃圾回退全天', cx.parseActiveHours('garbage'), null);
  eq('fmtHour(7.5)', cx.fmtHour(7.5), '07:30');
  const day = cx.parseActiveHours('7-23');
  eq('7:00 在范围内（左闭）', cx.inActiveHours(day, new Date(2026, 0, 1, 7, 0, 0).getTime()), true);
  eq('23:00 不在范围内（右开）', cx.inActiveHours(day, new Date(2026, 0, 1, 23, 0, 0).getTime()), false);
  const night = cx.parseActiveHours('22-6');
  eq('23:30 跨午夜在内', cx.inActiveHours(night, new Date(2026, 0, 1, 23, 30, 0).getTime()), true);
  eq('12:00 跨午夜不在', cx.inActiveHours(night, new Date(2026, 0, 1, 12, 0, 0).getTime()), false);
  eq('null 区间 = 全天', cx.inActiveHours(null, new Date(2026, 0, 1, 3, 0, 0).getTime()), true);

  console.log('\n[学习通 · 每日计数]');
  const t0 = new Date(2026, 11, 24, 10, 0, 0).getTime();
  eq('本地日期键', cx.dailyTodayKey(t0), '2026-12-24');
  eq('无记录 → 今天 0 条', cx.dailyLoad(null, t0), { date: '2026-12-24', count: 0, sections: [] });
  eq('昨天的记录归零', cx.dailyLoad({ date: '2026-12-23', count: 9, sections: ['x'] }, t0).count, 0);
  let raw = { date: '2026-12-24', count: 0, sections: [] };
  const m1 = cx.dailyMarkSection(raw, 'sec:1', t0, 8);
  eq('第一次计 1', [m1.counted, m1.reason, m1.rec.count], [true, 'ok', 1]);
  raw = m1.rec;
  const m2 = cx.dailyMarkSection(raw, 'sec:1', t0, 8);
  eq('重复节不计', [m2.counted, m2.reason, m2.rec.count], [false, 'dup', 1]);
  const m3 = cx.dailyMarkSection(raw, '', t0, 8);
  eq('空标识不计', [m3.counted, m3.reason], [false, 'no-id']);
  eq('限额未到', cx.dailyLimitReached({ date: '2026-12-24', count: 7, sections: [] }, t0, 8), false);
  eq('限额达到', cx.dailyLimitReached({ date: '2026-12-24', count: 8, sections: [] }, t0, 8), true);
  eq('限额 0 = 关闭', cx.dailyLimitReached({ date: '2026-12-24', count: 999, sections: [] }, t0, 0), false);

  console.log('\n[学习通 · 抖动熔断]');
  const guard = cx.createFlapGuard({ windowMs: 60000, limit: 12 });
  let last = null;
  for (let i = 0; i < 12; i++) last = guard.note(1000 + i);
  eq('第 12 次熔断', [last.just_tripped, last.tripped, last.count], [true, true, 12]);
  eq('熔断后 note 返回 null', guard.note(2000), null);
  eq('熔断后 tripped 保持', guard.tripped, true);
  eq('熔断后不再计数', guard.count, 12);
  const guard2 = cx.createFlapGuard({ windowMs: 1000, limit: 12 });
  for (let i = 0; i < 11; i++) guard2.note(i);
  const o2 = guard2.note(100000);
  eq('旧事件滑出窗口', [o2.tripped, o2.count], [false, 1]);

  console.log('\n[MOOC · 文本与键]');
  eq('stripTags', mooc.stripTags('<b>题</b>&nbsp;&lt;x&gt;&amp;'), ' 题  <x>&');
  eq('qKey', mooc.qKey('【单选题】 计算机网络、OS'), '单选题计算机网络os');
  eq('optKey 字母前缀', mooc.optKey('A. 操作系统'), '操作系统');
  eq('optKey 数字前缀', mooc.optKey('(2) 计算机网络'), '计算机网络');
  eq('cleanText', mooc.cleanText('  a   b \n c '), 'a b c');
  eq('truthyLike yes', mooc.truthyLike(' YES '), true);
  eq('truthyLike no', mooc.truthyLike('no'), false);
  eq('coverage 全中', mooc.coverage('abcde', 'xxabcdexx'), 1);
  eq('coverage 半中', mooc.coverage('abcde12345', 'abcdeXXXXX'), 0.5);

  console.log('\n[MOOC · 弹题解析/匹配/定位]');
  const payload = {
    data: { units: [{ page: { title: '视频弹题', questions: [
      { title: '中国的首都是哪里？', options: [{ label: '北京' }, { label: '上海' }], correctOptionIds: ['o1'] },
      { title: '1+1=?', options: [{ content: '2', answer: true }, { content: '3' }], correctOptionList: ['2'] },
    ] } }] },
  };
  const qs = mooc.digQuizQuestions(payload);
  eq('挖到 2 道题', qs.length, 2);
  eq('题 1 标题', qs[0].title, '中国的首都是哪里？');
  eq('题 1 全部选项', qs[0].allLabels, ['北京', '上海']);
  eq('题 2 标签答案', qs[1].labels, ['2']);
  eq('题 2 填空答案', qs[1].blanks, ['2']);
  eq('精确匹配', mooc.matchQuestion(qs, '中国的首都是哪里').title, '中国的首都是哪里？');
  eq('无关文本不匹配', mooc.matchQuestion(qs, '完全无关的题目文本'), null);
  const pq = mooc.parseApiQuestion({ title: '1+1?', options: [{ id: 'opt-1', content: 'A. 2' }, { id: 'opt-2', content: 'B. 3' }], correctOptionIds: ['opt-1'] });
  eq('parseApiQuestion ids', pq.ids, ['opt-1']);
  eq('parseApiQuestion labels', pq.labels, ['A. 2']);
  const picked = mooc.popupCorrectIndexes(
    [
      { text: 'A. 计算机网络', input: { id: 'opt-111111' } },
      { text: 'B. 操作系统', input: { id: 'opt-123456' } },
      { text: 'C. 数据库', input: { id: 'opt-222222' } },
    ],
    { ids: ['123456'], labels: [], allLabels: [], blanks: [] }
  );
  eq('按 id 令牌定位选项', picked, [1]);
  const picked2 = mooc.popupCorrectIndexes(
    [{ text: '计算机网络', input: null }, { text: 'B. 操作系统', input: null }],
    { ids: [], labels: ['A. 操作系统'], allLabels: [], blanks: [] }
  );
  eq('按文案打分定位选项', picked2, [1]);
  eq('idTokens 取 ≥6 位数字', mooc.idTokens({ id: 'opt-123456-name' }), ['123456']);

  console.log('\n[MOOC · clampCfg]');
  const c = mooc.clampCfg({ speed: 9, maxSpeed: 8, speedList: [0, 2, 3, 1.5, 'x'], nextAtPercent: 10, quizPolicy: 'weird', enabled: 0 });
  eq('maxSpeed', c.maxSpeed, 2);
  eq('speed', c.speed, 2);
  eq('speedList 过滤排序', c.speedList, [1.5, 2]);
  eq('nextAtPercent 下限', c.nextAtPercent, 50);
  eq('quizPolicy 回落', c.quizPolicy, 'pause');
  eq('enabled 转 bool', c.enabled, false);
  eq('补默认值', [c.docTask, c.flapWindowMs, c.controlGapMs], [true, 60000, 4000]);

  console.log('\n[字体 · cmap 与原 JS 逐项对照]');
  const arialPath = 'C:/Windows/Fonts/arial.ttf';
  if (fs.existsSync(arialPath)) {
    const buf = fs.readFileSync(arialPath);
    const rustCodes = core.parseCmap(buf);
    ok('解析出 >100 码位', rustCodes.length > 100, rustCodes.length);
    ok('含 A', rustCodes.includes(0x41));
    ok('含 a', rustCodes.includes(0x61));
    ok('含 0', rustCodes.includes(0x30));
    ok('含空格', rustCodes.includes(0x20));
    const ascii = rustCodes.filter((x) => x >= 0x20 && x <= 0x7e).length;
    ok('ASCII 可打印 ≥90', ascii >= 90, ascii);
    // 原 JS 实现（从 chaoxing 脚本抽取）跑同一份字体，结果必须完全一致
    const jsSrc = fs.readFileSync(path.join(__dirname, '..', '..', 'chaoxing-auto-study.user.js'), 'utf8');
    const extract = (name) => {
      const re = new RegExp('function ' + name + '\\s*\\([^)]*\\)\\s*\\{', 'm');
      const m = re.exec(jsSrc);
      if (!m) throw new Error('missing ' + name);
      let i = m.index + m[0].length, depth = 1;
      while (i < jsSrc.length && depth > 0) { const ch = jsSrc[i]; if (ch === '{') depth++; else if (ch === '}') depth--; i++; }
      return jsSrc.slice(m.index, i);
    };
    const jsParse = new Function([extract('parseCmap'), extract('readFormat4'), extract('readFormat12'), extract('readFormat6'), 'return parseCmap;'].join('\n'))();
    const jsCodes = jsParse(buf.buffer.slice(buf.byteOffset, buf.byteOffset + buf.byteLength));
    eq('与 JS 码位数一致', rustCodes.length, jsCodes.length);
    eq('与 JS 前 200 个一致', rustCodes.slice(0, 200), jsCodes.slice(0, 200));
    ok('与 JS 集合完全一致', rustCodes.length === jsCodes.length && rustCodes.every((v, i) => v === jsCodes[i]));
  } else {
    console.log('  skip  arial.ttf 不存在');
  }
  eq('空字体 → []', core.parseCmap(new Uint8Array(0)), []);
  ok('垃圾字体 → []', core.parseCmap(new Uint8Array(64).fill(0xAB)).length === 0);

  console.log(`\n通过 ${pass} / 失败 ${fail}`);
  process.exit(fail ? 1 : 0);
})().catch((e) => { console.error('CRASH', e); process.exit(1); });
