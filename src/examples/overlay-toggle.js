plugin({
  id: "overlay-toggle",
  name: "遮罩快速切換",
  version: "1.0.1",
  description: "不開視窗：按一下就在「鎖定顯示」和「隱藏」之間切換",
  icon: "target",
  color: "#22c55e",
  permissions: ["overlay"],
  panel: false,

  async open(api) {
    if ((await api.overlay.mode()) === "hidden") {
      await api.overlay.lock();
      await api.notify("遮罩已顯示並鎖定");
    } else {
      await api.overlay.hide();
      await api.notify("遮罩已隱藏");
    }
  },
});
