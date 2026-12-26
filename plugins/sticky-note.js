plugin({
  id: "sticky-note",
  name: "便利貼",
  version: "1.0.1",
  description: "隨手記事，內容自動儲存（不需要任何權限）",
  icon: "sticky-note",
  color: "#f59e0b",
  permissions: [],

  async setup(api) {
    document.body.innerHTML = `
      <textarea id="note" rows="10" placeholder="寫點什麼…"></textarea>
      <div id="saved" class="muted" style="margin-top:6px">&nbsp;</div>`;
    const note = document.getElementById("note");
    note.value = (await api.storage.get("text")) || "";
    let t;
    note.oninput = () => {
      clearTimeout(t);
      t = setTimeout(async () => {
        await api.storage.set("text", note.value);
        document.getElementById("saved").textContent = "已儲存 " + new Date().toLocaleTimeString();
      }, 400);
    };
  },

  open() {
    document.getElementById("note").focus();
  },
});
