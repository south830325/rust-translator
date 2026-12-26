// 朗讀（TTS）：主視窗和遮罩共用。
// 優先用 Rust 端的 Windows 語音合成（本機、免金鑰）；沒有時退回瀏覽器內建的 Web Speech。
// 設定存在 localStorage "ttsSettings"：{ voice: ""（自動）, rate: 1, volume: 1 }
(() => {
  const T = window.__TAURI__;
  const invoke = T ? T.core.invoke : null;
  const KEY = "ttsSettings";
  const DEF = { voice: "", rate: 1, volume: 1 };

  const settings = () => {
    try { return { ...DEF, ...JSON.parse(localStorage.getItem(KEY) || "{}") }; } catch (e) { return { ...DEF }; }
  };
  const saveSettings = (patch) => localStorage.setItem(KEY, JSON.stringify({ ...settings(), ...patch }));

  let audio = null;     // 目前播放中的 <audio>
  let audioUrl = "";
  let token = 0;        // 每次 speak / stop 加一，晚到的合成結果就丟掉
  let native = !!invoke; // Windows 語音合成可用（失敗一次「沒有這個 API」就改用 Web Speech）

  function stop() {
    token++;
    if (audio) { audio.pause(); audio = null; }
    if (audioUrl) { URL.revokeObjectURL(audioUrl); audioUrl = ""; }
    if (window.speechSynthesis) speechSynthesis.cancel();
  }

  const webVoices = () => (window.speechSynthesis ? speechSynthesis.getVoices() : []);

  // 依語言代碼挑 Web Speech 語音（和 Rust 端 tts::pick 同樣的順序）
  function pickWeb(code) {
    const list = webVoices();
    const lc = (v) => (v.lang || "").toLowerCase().replace("_", "-");
    const c = (code || "").toLowerCase();
    const prefer = c === "zh-tw" ? ["zh-tw", "zh-hk"] : c === "zh-cn" ? ["zh-cn", "zh-sg"] : [c];
    for (const p of prefer) {
      const v = list.find((x) => lc(x).startsWith(p));
      if (v) return v;
    }
    const base = c.split("-")[0];
    return list.find((x) => lc(x).split("-")[0] === base) || null;
  }

  function speakWeb(text, lang, s) {
    if (!window.speechSynthesis) return Promise.reject("這個系統沒有可用的朗讀語音");
    return new Promise((resolve, reject) => {
      const u = new SpeechSynthesisUtterance(text.slice(0, 3000));
      const v = (s.voice.startsWith("web:") && webVoices().find((x) => "web:" + x.voiceURI === s.voice)) || pickWeb(lang);
      if (v) { u.voice = v; u.lang = v.lang; } else if (lang && lang !== "auto") u.lang = lang;
      u.rate = s.rate;
      u.volume = s.volume;
      u.onend = () => resolve();
      u.onerror = (e) => (e.error === "interrupted" || e.error === "canceled" ? resolve() : reject("朗讀失敗：" + e.error));
      speechSynthesis.speak(u);
    });
  }

  /** 朗讀文字；lang 是翻譯語言代碼（zh-TW、ja…），用來自動挑語音。回傳的 Promise 在念完時結束 */
  async function speak(text, lang) {
    stop();
    text = (text || "").trim();
    if (!text) throw "沒有可以朗讀的文字";
    const my = token;
    const s = settings();
    if (native && !s.voice.startsWith("web:")) {
      try {
        const buf = await invoke("tts_speak", { text, lang: lang || "", voice: s.voice, rate: s.rate, volume: s.volume });
        if (my !== token) return; // 合成期間又按了停止或換一段
        audioUrl = URL.createObjectURL(new Blob([buf], { type: "audio/wav" }));
        audio = new Audio(audioUrl);
        const a = audio;
        await new Promise((resolve, reject) => {
          a.onended = resolve;
          a.onpause = resolve; // 被 stop() 中斷
          a.onerror = () => reject("播放語音失敗");
          a.play().catch(reject);
        }).finally(() => { if (audio === a) audio = null; }); // 念完了：speaking() 才會是 false
        return;
      } catch (e) {
        if (!String(e).includes("瀏覽器內建語音")) throw e; // 真正的錯誤（例如沒有這個語言的語音）
        native = false;
      }
    }
    if (my !== token) return;
    return speakWeb(text, lang, s);
  }

  /** 所有可用語音：[{ id, name, lang, female?, source: "windows" | "web" }] */
  async function voices() {
    let out = [];
    if (native) {
      try {
        out = (await invoke("tts_voices")).map((v) => ({ ...v, source: "windows" }));
      } catch (e) {
        native = false;
      }
    }
    if (!out.length) {
      // Web Speech 的語音清單會晚一點才載入
      if (window.speechSynthesis && !webVoices().length) {
        await new Promise((res) => {
          speechSynthesis.addEventListener("voiceschanged", res, { once: true });
          setTimeout(res, 1500);
        });
      }
      out = webVoices().map((v) => ({ id: "web:" + v.voiceURI, name: v.name, lang: v.lang, source: "web" }));
    }
    return out;
  }

  const speaking = () => !!audio || !!(window.speechSynthesis && speechSynthesis.speaking);

  window.TTS = { speak, stop, voices, speaking, settings, saveSettings };
})();
