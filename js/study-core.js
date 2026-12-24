/*
 * study-core.js — Rust 内核（study_core_wasm.wasm）的浏览器/Node 薄胶水。
 *
 * 用法（浏览器，wasm 以 base64 内嵌或从扩展资源加载）：
 *   const { StudyCore, createChaoxingAdapter, createMoocAdapter } = window.StudyCore;
 *   const core = await StudyCore.fromBase64(WASM_BASE64);
 *   const cx = createChaoxingAdapter(core);      // cx.norm / cx.parseAiAnswer / ...
 *   const mooc = createMoocAdapter(core);        // mooc.qKey / mooc.matchQuestion / ...
 *
 * 用法（Node 测试）：
 *   const { StudyCore } = require('./study-core.js');
 *   const core = await StudyCore.fromBytes(fs.readFileSync('study_core_wasm.wasm'));
 *
 * 所有计算都在 Rust/wasm 里；这里只做 UTF-8 搬运、DOM 值抽取与少量本地时间换算。
 * ABI 见 crates/study-wasm/src/lib.rs。
 */
(function (root, factory) {
  if (typeof module === 'object' && module.exports) module.exports = factory();
  else root.StudyCore = factory();
})(typeof globalThis !== 'undefined' ? globalThis : this, function () {
  'use strict';

  const TE = new TextEncoder();
  const TD = new TextDecoder('utf-8');

  function toU8(bytes) {
    if (bytes instanceof Uint8Array) return bytes;
    if (bytes instanceof ArrayBuffer) return new Uint8Array(bytes);
    if (ArrayBuffer.isView(bytes)) return new Uint8Array(bytes.buffer, bytes.byteOffset, bytes.byteLength);
    return new Uint8Array(bytes);
  }

  class StudyCore {
    constructor(instance) {
      this._x = instance.exports;
      if (typeof this._x.dispatch !== 'function') throw new Error('study-core: bad wasm module (no dispatch export)');
    }

    /** 从字节实例化（WebAssembly.instantiate 返回的 instance）。 */
    static async fromBytes(bytes) {
      const res = await WebAssembly.instantiate(toU8(bytes), {});
      return new StudyCore(res.instance);
    }

    /** 从 base64 实例化（userscript 内嵌 wasm 时用）。 */
    static async fromBase64(b64) {
      const s = String(b64).replace(/\s+/g, '');
      let bin;
      if (typeof atob === 'function') bin = atob(s);
      else bin = Buffer.from(s, 'base64').toString('binary');
      const out = new Uint8Array(bin.length);
      for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
      return StudyCore.fromBytes(out);
    }

    _write(str) {
      const bytes = TE.encode(str);
      if (!bytes.length) return { ptr: 0, len: 0 };
      const ptr = this._x.alloc_bytes(bytes.length);
      if (!ptr) throw new Error('study-core: wasm alloc failed');
      new Uint8Array(this._x.memory.buffer, ptr, bytes.length).set(bytes);
      return { ptr, len: bytes.length };
    }

    _read(ptr, len) {
      if (!len) return '';
      return TD.decode(new Uint8Array(this._x.memory.buffer, ptr, len));
    }

    /** 调一个 op：返回 data；出错抛 Error。payload 省略按 {}。 */
    call(op, payload) {
      const body = JSON.stringify(payload === undefined ? {} : payload);
      const a = this._write(String(op));
      let b = { ptr: 0, len: 0 };
      let outPtr = 0;
      let outLen = 0;
      try {
        b = this._write(body);
        outPtr = this._x.dispatch(a.ptr, a.len, b.ptr, b.len);
        outLen = this._x.result_len();
        const text = this._read(outPtr, outLen);
        const env = JSON.parse(text);
        if (!env || env.ok !== true) throw new Error((env && env.error) || 'study-core: unknown error');
        return env.data;
      } finally {
        if (outLen && outPtr) this._x.dealloc_bytes(outPtr, outLen);
        if (a.len) this._x.dealloc_bytes(a.ptr, a.len);
        if (b.len) this._x.dealloc_bytes(b.ptr, b.len);
      }
    }

    /** 解析 TTF/OTF cmap，返回码位数组（number[]）。 */
    parseCmap(bytes) {
      const u8 = toU8(bytes);
      if (!u8.length) return [];
      const inPtr = this._x.alloc_bytes(u8.length);
      if (!inPtr) throw new Error('study-core: wasm alloc failed');
      try {
        new Uint8Array(this._x.memory.buffer, inPtr, u8.length).set(u8);
        const outPtr = this._x.parse_cmap_buf(inPtr, u8.length);
        const outLen = this._x.u32_result_len();
        if (!outLen) return [];
        const out = Array.from(new Uint32Array(this._x.memory.buffer, outPtr, outLen));
        this._x.dealloc_u32(outPtr, outLen);
        return out;
      } finally {
        this._x.dealloc_bytes(inPtr, u8.length);
      }
    }

    version() {
      return this.call('version');
    }
  }

  // ───────────────────────── 学习通适配层 ─────────────────────────

  function pad2(n) { return (n < 10 ? '0' : '') + n; }

  function localDateKey(now) {
    const d = new Date(now === undefined || now === null ? Date.now() : now);
    return d.getFullYear() + '-' + pad2(d.getMonth() + 1) + '-' + pad2(d.getDate());
  }

  function localHour(now) {
    const d = new Date(now === undefined || now === null ? Date.now() : now);
    return d.getHours() + d.getMinutes() / 60 + d.getSeconds() / 3600;
  }

  function optionTexts(options) {
    return (options || []).map((o) => String(o && o.text != null ? o.text : o == null ? '' : o));
  }

  function createChaoxingAdapter(core) {
    const cfgView = (cfg) => core.call('cx.sanitizeConfig', { cfg: cfg || {} });

    function dailyLoad(raw, now) {
      return core.call('cx.dailyLoad', { raw: raw === undefined ? null : raw, date: localDateKey(now) });
    }
    function dailyState(raw, now, limitSetting) {
      return core.call('cx.dailyState', { record: dailyLoad(raw, now), limit: limitSetting === undefined ? 0 : limitSetting });
    }

    return {
      core,
      norm(s) { return core.call('cx.norm', { text: s == null || s === '' || s === false || s === 0 ? '' : String(s) }); },

      parseAiAnswer(text, options) {
        const has = Array.isArray(options) && options.length > 0;
        return core.call('cx.parseAiAnswer', {
          text: text == null ? '' : String(text),
          options: has ? optionTexts(options) : [],
        });
      },

      pickIndexes(options, answer) {
        const idx = core.call('cx.pickIndexes', {
          options: optionTexts(options),
          answer: answer === undefined || answer === null || answer === '' ? null : String(answer),
        });
        return new Set(idx);
      },

      sanitizeConfig(cfg) { return cfgView(cfg); },

      parseActiveHours(v) { return core.call('cx.parseActiveHours', { value: v === undefined ? null : v }); },
      fmtHour(x) { return core.call('cx.fmtHour', { x: Number(x) }); },
      inActiveHours(range, at) {
        return core.call('cx.inActiveHours', {
          range: range === undefined || range === null ? null : { start: Number(range.start), end: Number(range.end) },
          hour: localHour(at),
        });
      },

      dailyTodayKey(now) { return localDateKey(now); },
      dailyLoad,
      dailyState,
      dailyLimitReached(raw, now, limitSetting) { return !!dailyState(raw, now, limitSetting).reached; },
      dailyMarkSection(raw, sectionId, now, limitSetting) {
        const out = core.call('cx.dailyMarkSection', {
          record: dailyLoad(raw, now),
          sectionId: sectionId ? String(sectionId) : null,
          limit: limitSetting === undefined ? 0 : limitSetting,
        });
        // 与原 DAILY.markSection 返回形状对齐：{counted, reason, rec}
        return { counted: out.counted, reason: out.reason, rec: out.record, state: out.state };
      },
      dailyReset(now) { return core.call('cx.dailyReset', { date: localDateKey(now) }); },

      /** 抖动熔断器：state 存于闭包，每次 note 后即持久化到 state。 */
      createFlapGuard(options) {
        const o = options || {};
        const windowMs = o.windowMs === undefined ? 60000 : Number(o.windowMs);
        let limit = o.limit === undefined ? null : Number(o.limit);
        let state = { times: [], tripped: false };
        return {
          note(now) {
            if (limit === null || !isFinite(limit) || limit <= 0) limit = 12;
            const t = now === undefined ? Date.now() : Number(now);
            const out = core.call('cx.flapStep', { state, windowMs, limit, now: t });
            state = out.state;
            return out.outcome; // null（未熔断/已熔断）或 {just_tripped, tripped, count}
          },
          get tripped() { return !!state.tripped; },
          get count() { return state.times.length; },
          get state() { return JSON.parse(JSON.stringify(state)); },
        };
      },
    };
  }

  // ───────────────────────── 中国大学 MOOC 适配层 ─────────────────────────

  function createMoocAdapter(core) {
    function idTokensOfInput(input) {
      if (!input) return [];
      const vals = [input.id, input.name, input.value];
      const attrs = ['data-option-id', 'data-optionid', 'data-id', 'data-value'];
      for (const a of attrs) {
        let v = null;
        try { v = input.getAttribute ? input.getAttribute(a) : null; } catch (e) { v = null; }
        if (v) vals.push(v);
      }
      return core.call('mooc.idTokens', { values: vals.map((x) => (x == null ? '' : String(x))) });
    }

    return {
      core,
      stripTags(s) { return core.call('mooc.stripTags', { text: s == null ? '' : String(s) }); },
      cleanText(s) { return core.call('mooc.cleanText', { text: s == null ? '' : String(s) }); },
      qKey(s) { return core.call('mooc.qKey', { text: s == null ? '' : String(s) }); },
      optKey(s) { return core.call('mooc.optKey', { text: s == null ? '' : String(s) }); },
      truthyLike(v) { return core.call('mooc.truthyLike', { value: v === undefined ? null : v }); },
      coverage(a, b) { return core.call('mooc.coverage', { shorter: a == null ? '' : String(a), longer: b == null ? '' : String(b) }); },
      matchQuestion(questions, text) {
        const res = core.call('mooc.matchQuestion', { questions: questions || [], text: text == null ? '' : String(text) });
        return res ? res.question : null;
      },
      parseApiQuestion(q) { return core.call('mooc.parseApiQuestion', { question: q === undefined ? null : q }); },
      digQuizQuestions(json) { return core.call('mooc.digQuizQuestions', { json: json === undefined ? null : json }); },
      blankAnswersFrom(q) { return core.call('mooc.blankAnswersFrom', { question: q || {} }); },
      looksLikeQuestion(o) { return core.call('mooc.looksLikeQuestion', { value: o === undefined ? null : o }); },
      idTokens: idTokensOfInput,
      popupCorrectIndexes(options, q) {
        const opts = (options || []).map((o) => ({
          text: String(o && o.text != null ? o.text : ''),
          tokens: idTokensOfInput(o && o.input),
          elId: o && o.el && o.el.id ? String(o.el.id) : null,
        }));
        return core.call('mooc.popupCorrectIndexes', { options: opts, question: q || {} });
      },
      clampCfg(cfg) { return core.call('mooc.clampCfg', { cfg: cfg || {} }); },
    };
  }

  return { StudyCore, createChaoxingAdapter, createMoocAdapter };
});
