// ---------- 離線翻譯的 Worker：在背景執行 Mozilla 的 Bergamot 翻譯引擎（WASM）----------
// 和 Firefox 翻譯用同一套引擎與模型（toolkit/components/translations/content/translations-engine.worker.js）。
// 主執行緒（engine.js）負責讀檔，這裡只負責翻譯：
//   { type: "init", wasm: ArrayBuffer }                         → { type: "ready" }
//   { type: "load", key: "ja-en", files: { model, lex?, vocab | srcvocab+trgvocab } } → { type: "loaded", key }
//   { type: "translate", id, route: ["ja-en", "en-zh-Hant"], lines: [...] } → { type: "done", id, lines } / { type: "error", id, message }
/* global loadBergamot */
importScripts("vendor/bergamot-translator.js");

// 模型檔要放在對齊的記憶體裡（和 Firefox 一樣）
const ALIGN = { model: 256, lex: 64, vocab: 64, srcvocab: 64, trgvocab: 64 };

let bergamot = null;
let service = null;
const models = new Map(); // "ja-en" → TranslationModel

function initWasm(wasmBinary) {
  return new Promise((resolve, reject) => {
    const mod = loadBergamot({
      INITIAL_MEMORY: 41_943_040,
      print: () => {},
      printErr: () => {},
      onAbort: () => reject(new Error("離線翻譯引擎載入失敗")),
      onRuntimeInitialized: async () => {
        await Promise.resolve();
        resolve(mod);
      },
      wasmBinary,
    });
  });
}

function config(gemm) {
  // Marian 的設定要特定的縮排（和 Firefox 一樣）
  const opts = {
    "beam-size": "1", normalize: "1.0", "word-penalty": "0", "max-length-break": "128",
    "mini-batch-words": "1024", workspace: "128", "max-length-factor": "2.0", "skip-cost": "true",
    "cpu-threads": "0", quiet: "true", "quiet-translation": "true", "gemm-precision": gemm, alignment: "soft",
  };
  const indent = "            ";
  return "\n" + Object.entries(opts).map(([k, v]) => `${indent}${k}: ${v}\n`).join("") + indent;
}

function loadModel(key, files) {
  const [src, ...rest] = key.split("-");
  const tgt = rest.join("-");
  const mem = {};
  for (const [type, buf] of Object.entries(files)) {
    if (!ALIGN[type]) continue;
    const m = new bergamot.AlignedMemory(buf.byteLength, ALIGN[type]);
    m.getByteArrayView().set(new Uint8Array(buf));
    mem[type] = m;
  }
  const vocabs = new bergamot.AlignedMemoryList();
  if (mem.vocab) vocabs.push_back(mem.vocab);
  else if (mem.srcvocab && mem.trgvocab) { vocabs.push_back(mem.srcvocab); vocabs.push_back(mem.trgvocab); }
  else throw new Error(`模型 ${key} 缺少字典檔`);
  const gemm = files.modelName?.endsWith("intgemm8.bin") ? "int8shiftAll" : "int8shiftAlphaAll";
  models.set(key, new bergamot.TranslationModel(src, tgt, config(gemm), mem.model, mem.lex ?? null, vocabs, null));
}

function translate(route, lines) {
  const messages = new bergamot.VectorString();
  const options = new bergamot.VectorResponseOptions();
  // 每一行分開翻譯，行數才會對得上（覆蓋原文要一行對一行）；空行原樣保留
  const idx = [];
  lines.forEach((l, i) => {
    if (!l.trim()) return;
    messages.push_back(l);
    options.push_back({ qualityScores: false, alignment: false, html: false });
    idx.push(i);
  });
  let responses = null;
  try {
    if (!idx.length) return lines.map(() => "");
    const m = route.map((k) => models.get(k));
    if (m.some((x) => !x)) throw new Error("模型還沒載入");
    responses = m.length === 1
      ? service.translate(m[0], messages, options)
      : service.translateViaPivoting(m[0], m[1], messages, options);
    const out = lines.map(() => "");
    idx.forEach((lineNo, j) => { out[lineNo] = responses.get(j).getTranslatedText(); });
    return out;
  } finally {
    messages.delete();
    options.delete();
    responses?.delete();
  }
}

onmessage = async ({ data }) => {
  try {
    if (data.type === "init") {
      bergamot = await initWasm(data.wasm);
      service = new bergamot.BlockingService({ cacheSize: 0 });
      postMessage({ type: "ready" });
    } else if (data.type === "load") {
      if (!models.has(data.key)) loadModel(data.key, data.files);
      postMessage({ type: "loaded", key: data.key });
    } else if (data.type === "unload") {
      models.get(data.key)?.delete();
      models.delete(data.key);
    } else if (data.type === "translate") {
      postMessage({ type: "done", id: data.id, lines: translate(data.route, data.lines) });
    }
  } catch (e) {
    postMessage({ type: "error", id: data.id, key: data.key, message: String(e?.message || e) });
  }
};
