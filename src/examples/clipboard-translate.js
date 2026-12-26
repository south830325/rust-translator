plugin({
  id: "clipboard-translate",
  name: "剪貼簿翻譯",
  version: "1.0.1",
  description: "打開時自動翻譯剪貼簿裡的文字，可以一鍵複製結果",
  icon: "clipboard",
  color: "#0ea5e9",
  permissions: ["translate", "clipboard"],

  setup() {
    document.body.innerHTML = `
      <div class="muted">原文（可以直接修改）</div>
      <textarea id="src" rows="4" placeholder="複製一段文字後再打開這個插件"></textarea>
      <div class="row" style="margin:8px 0">
        <button id="read">讀取剪貼簿</button>
        <button id="go" class="primary">翻譯</button>
      </div>
      <div class="muted">譯文</div>
      <div id="out" class="box" style="min-height:60px;white-space:pre-wrap"></div>
      <div class="row" style="margin-top:8px">
        <button id="copy">複製譯文</button>
        <span id="msg" class="muted"></span>
      </div>`;
  },

  async open(api) {
    const $ = (id) => document.getElementById(id);
    const msg = (t) => ($("msg").textContent = t);
    const read = async () => {
      try { $("src").value = await api.clipboard.readText(); }
      catch (e) { msg("讀不到剪貼簿：" + e.message); }
    };
    const go = async () => {
      if (!$("src").value.trim()) return msg("沒有文字");
      msg("翻譯中…");
      try {
        const r = await api.translate($("src").value);
        $("out").textContent = r.text;
        msg("完成 · " + r.engine);
      } catch (e) { msg(e.message); }
    };
    $("read").onclick = read;
    $("go").onclick = go;
    $("copy").onclick = async () => {
      try { await api.clipboard.writeText($("out").textContent); msg("已複製"); }
      catch (e) { msg(e.message); }
    };
    await read();
    if ($("src").value.trim()) await go();
  },
});
