// ---------- 離線翻譯引擎視窗（隱藏）----------
// Rust（offline.rs）下載好模型後送 offline-translate 事件過來；這裡讀模型檔交給 Worker 翻譯，再回報 offline_done。
// 引擎和模型第一次用到才載入，之後留在記憶體裡（切換語言組合也不用重載）。
(() => {
  const { invoke } = window.__TAURI__.core;
  const { listen } = window.__TAURI__.event;

  let worker = null;
  let ready = null; // 引擎初始化的 Promise
  const loaded = new Map(); // key → Promise（載入中或已載入）
  const waiting = new Map(); // 等 Worker 回覆：id 或 "load:key" / "ready"

  function wait(tag) {
    return new Promise((resolve, reject) => waiting.set(tag, { resolve, reject }));
  }
  function settle(tag, ok, value) {
    const w = waiting.get(tag);
    if (!w) return;
    waiting.delete(tag);
    if (ok) w.resolve(value);
    else w.reject(new Error(value));
  }

  function engine() {
    return (ready ||= (async () => {
      const wasm = await invoke("offline_file", { key: "engine", kind: "wasm" });
      worker = new Worker("engine-worker.js");
      worker.onmessage = ({ data }) => {
        if (data.type === "ready") settle("ready", true);
        else if (data.type === "loaded") settle("load:" + data.key, true);
        else if (data.type === "done") settle(data.id, true, data.lines);
        else if (data.type === "error") {
          if (data.id !== undefined) settle(data.id, false, data.message);
          else if (data.key) settle("load:" + data.key, false, data.message);
          else settle("ready", false, data.message);
        }
      };
      worker.onerror = (e) => settle("ready", false, "離線翻譯引擎無法啟動：" + (e.message || e));
      const p = wait("ready");
      worker.postMessage({ type: "init", wasm }, [wasm]);
      await p;
    })().catch((e) => { ready = null; worker?.terminate(); worker = null; throw e; }));
  }

  async function model(key) {
    if (!loaded.has(key)) {
      loaded.set(key, (async () => {
        const meta = (await invoke("offline_list")).find((m) => m.key === key);
        if (!meta) throw new Error(`模型 ${key} 還沒下載`);
        const files = { modelName: meta.files.model || "" };
        const buffers = [];
        for (const kind of ["model", "lex", "vocab", "srcvocab", "trgvocab"]) {
          if (!meta.files[kind]) continue;
          files[kind] = await invoke("offline_file", { key, kind });
          buffers.push(files[kind]);
        }
        const p = wait("load:" + key);
        worker.postMessage({ type: "load", key, files }, buffers);
        await p;
      })().catch((e) => { loaded.delete(key); throw e; }));
    }
    return loaded.get(key);
  }

  listen("offline-translate", async ({ payload }) => {
    const { id, route, lines } = payload;
    try {
      await engine();
      for (const key of route) await model(key);
      const p = wait(id);
      worker.postMessage({ type: "translate", id, route, lines });
      invoke("offline_done", { id, lines: await p });
    } catch (e) {
      invoke("offline_done", { id, error: String(e?.message || e) });
    }
  });

  // 主視窗刪除了某個語言：從記憶體移除
  listen("offline-unload", ({ payload }) => {
    if (payload === "engine") {
      worker?.terminate();
      worker = null;
      ready = null;
      loaded.clear();
    } else if (loaded.has(payload)) {
      worker?.postMessage({ type: "unload", key: payload });
      loaded.delete(payload);
    }
  });
})();
