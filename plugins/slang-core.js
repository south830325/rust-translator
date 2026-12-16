// 翻譯品質核心（俚語與網路用語）
// - 情境詞庫包：勾選領域標籤（二次元/動漫、歐美遊戲圈、Reddit/推特迷因、日文網路流行語）
// - AI 潤飾提示詞：開啟「俚語模式」後，用 AI 引擎翻譯時自動在後台附加指示
// 只會把「這段文字裡真的有出現」的詞送給 AI（由主程式過濾），不會每次都塞整本詞庫。
let refreshSlang = null; // setup 裡設定，open 時呼叫

plugin({
  id: "slang-core",
  name: "翻譯品質核心",
  version: "1.0.1",
  description: "俚語模式：情境詞庫包 + AI 潤飾提示詞，讓迷因、遊戲黑話、網路流行語翻得道地",
  icon: "💬",
  color: "#a855f7",
  permissions: ["style"],

  setup(api) {
    const PACKS = [
      {
        id: "anime", icon: "🎌", name: "二次元/動漫", hint: "二次元、動漫、輕小說與宅圈用語",
        terms: {
          "推し": "本命／推（最支持的角色或偶像）",
          "推し活": "推活（應援本命的各種活動）",
          "ツンデレ": "傲嬌", "tsundere": "傲嬌",
          "ヤンデレ": "病嬌", "yandere": "病嬌",
          "クーデレ": "冷嬌",
          "萌え": "萌", "moe": "萌",
          "尊い": "太神聖了／好尊",
          "てぇてぇ": "好尊好香",
          "waifu": "老婆（最愛的女角色）",
          "husbando": "老公（最愛的男角色）",
          "isekai": "異世界轉生作品", "異世界転生": "異世界轉生",
          "senpai": "學長／學姊（前輩）",
          "notice me senpai": "學長看我一眼",
          "chuunibyou": "中二病", "中二病": "中二病",
          "神回": "神回（超精彩的一集）",
          "作画崩壊": "作畫崩壞",
          "聖地巡礼": "聖地巡禮",
          "オタク": "阿宅／宅宅", "otaku": "阿宅",
          "weeb": "哈日宅（略帶嘲諷）",
          "filler": "填充回（原作沒有的原創劇情）",
          "best girl": "我婆（本作最佳女角）",
          "plot armor": "主角光環",
          "fanservice": "福利鏡頭（賣肉）",
          "shipping": "嗑 CP", "ship them": "嗑他們這對",
          "OTP": "本命 CP",
          "canon": "官方設定（官配）",
          "light novel": "輕小說",
        },
      },
      {
        id: "gaming", icon: "🎮", name: "歐美遊戲圈", hint: "歐美遊戲社群、電競與實況的黑話",
        terms: {
          "GG": "GG（打得好／認輸）",
          "GG EZ": "GG 太簡單了（嘲諷）",
          "nerf": "削弱", "buff": "加強",
          "OP": "超強、太超過（論壇中則是「原 PO」）",
          "meta": "版本強勢套路",
          "noob": "菜鳥", "n00b": "菜鳥", "newbie": "新手",
          "carry": "帶飛（Carry）",
          "gank": "抓人（Gank）",
          "aggro": "仇恨（吸引火力）",
          "tank": "坦（坦克）",
          "DPS": "輸出",
          "kite": "風箏（邊打邊拉開距離）",
          "clutch": "關鍵時刻逆轉",
          "smurf": "開小號炸魚",
          "camping": "蹲點",
          "rage quit": "氣到直接退出",
          "grind": "肝（重複刷）",
          "farm": "刷（農）",
          "loot": "戰利品（掉寶）",
          "respawn": "重生",
          "AFK": "掛機",
          "lag": "延遲（Lag）",
          "one-shot": "一招秒殺",
          "speedrun": "速通",
          "P2W": "課金才能贏", "pay-to-win": "課金才能贏",
          "skill issue": "技術問題（就是你太菜）",
          "git gud": "練好再來",
          "cheese": "逃課打法",
          "tryhard": "認真魔人",
          "throwing": "送頭（把優勢玩掉）", "feed": "送頭",
          "backseat": "指揮大師（在旁邊亂指揮）",
        },
      },
      {
        id: "memes", icon: "🐸", name: "Reddit/推特迷因", hint: "Reddit、推特（X）上的英文迷因與網路用語",
        terms: {
          "based": "說得好、有種",
          "cringe": "尷尬到腳趾摳地",
          "cope": "嘴硬、自我安慰", "copium": "自我安慰劑",
          "seethe": "氣噗噗",
          "ratio": "回覆比原文還多讚（被打臉）",
          "no cap": "不騙你、認真的", "cap": "唬爛",
          "sus": "可疑、很怪",
          "mid": "普普通通",
          "W": "贏麻了、讚", "L": "輸了、遜",
          "lowkey": "其實有點", "highkey": "超級、明著",
          "IYKYK": "懂的都懂",
          "TL;DR": "太長不看",
          "FOMO": "錯失恐懼",
          "ELI5": "用最簡單的方式解釋",
          "main character energy": "主角氣場",
          "rent free": "在腦中揮之不去",
          "touch grass": "去外面走走（別再上網了）",
          "simp": "舔狗",
          "NPC": "路人（像 NPC 一樣）",
          "it's giving": "很有…的感覺",
          "slay": "殺瘋了、太強了",
          "stan": "死忠粉",
          "ok boomer": "好喔老人家",
          "delulu": "幻想過頭",
          "rizz": "撩人功力",
          "the ick": "突然下頭",
          "vibe check": "氣氛檢查",
          "GOAT": "史上最強（GOAT）",
          "this is fine": "沒事沒事（其實一團糟）",
          "doomscrolling": "停不下來地滑負面新聞",
          "shitpost": "廢文",
          "karma farming": "洗讚",
        },
      },
      {
        id: "jpnet", icon: "🇯🇵", name: "日文網路流行語", hint: "日本網路（2ch、推特、實況）的流行語",
        terms: {
          "草": "笑死（網路用語「草」＝大笑；一般的「草」照常翻譯）",
          "www": "哈哈哈（笑死）",
          "ワロタ": "笑死我了", "ワロス": "笑死",
          "おつ": "辛苦了",
          "乙": "辛苦了（網路用語「乙」；乙女等一般詞不適用）",
          "リア充": "現充",
          "ぼっち": "邊緣人",
          "陰キャ": "邊緣宅（陰沉角色）", "陽キャ": "社交咖（現充）",
          "炎上": "炎上（被網友圍攻）",
          "オワコン": "過氣了、已經涼了",
          "エモい": "好有感覺（好 emo）",
          "ガチ勢": "認真派（硬派玩家）", "ガチ": "認真的、真的",
          "ヤバい": "超扯／不妙（依語氣）",
          "詰んだ": "完蛋了（GG 了）",
          "ググれカス": "自己去 Google 啦",
          "ドヤ顔": "得意臉",
          "メシウマ": "別人倒楣我超爽",
          "しか勝たん": "只有…最棒",
          "それな": "就是說啊",
          "あざす": "謝啦",
          "パリピ": "派對咖",
          "沼": "坑（入坑）",
          "ネタバレ": "劇透（爆雷）",
          "神ゲー": "神作遊戲", "クソゲー": "糞作",
          "中の人": "中之人（配音員／真人）",
          "kwsk": "詳細說說",
          "ktkr": "來了來了！",
          "wktk": "期待到心跳加速",
          "orz": "跪了（orz）",
        },
      },
    ];

    const LANG = {
      "zh-TW": "台灣繁體中文", "zh-CN": "簡體中文（中國大陸用語）", en: "英文", ja: "日文",
      ko: "韓文", fr: "法文", de: "德文", es: "西班牙文",
    };
    const DEFAULT_PROMPT =
      "請將以下內容翻譯為{目標語言}，保留網路迷因、遊戲黑話與口語語氣，不要直譯；" +
      "用該社群實際會說的講法，語氣跟原文一樣輕鬆或嗆。";

    let cfg = { on: false, tags: ["anime", "gaming", "memes", "jpnet"], custom: "", prompt: DEFAULT_PROMPT };
    let target = "zh-TW";
    let aiEngine = true;

    const esc = (s) => String(s).replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);

    document.body.innerHTML = `
      <style>
        h3 { margin: 0 0 6px; font-size: 13px; color: #c4b5fd; }
        .switch { display: flex; align-items: center; justify-content: space-between; gap: 10px; margin-bottom: 8px; }
        .switch b { font-size: 14px; }
        .tog { position: relative; width: 42px; height: 24px; border-radius: 12px; background: #475569; border: none; padding: 0; cursor: pointer; flex: none; }
        .tog::after { content: ""; position: absolute; top: 3px; left: 3px; width: 18px; height: 18px; border-radius: 50%; background: #fff; transition: left .15s; }
        .tog.on { background: #a855f7; } .tog.on::after { left: 21px; }
        .tags { display: grid; grid-template-columns: 1fr 1fr; gap: 6px; margin-bottom: 10px; }
        .tag { display: flex; gap: 6px; align-items: center; padding: 6px 8px; border-radius: 8px; cursor: pointer;
               background: rgba(255,255,255,.05); border: 1px solid rgba(255,255,255,.1); font-size: 12px; }
        .tag input { margin: 0; accent-color: #a855f7; }
        .tag.on { border-color: #a855f7; background: rgba(168,85,247,.15); }
        .tag small { color: #94a3b8; margin-left: auto; }
        textarea { font-size: 12px; }
        .sec { margin-bottom: 10px; }
        .warn { color: #fbbf24; font-size: 12px; margin: 0 0 8px; }
        .ok { color: #86efac; font-size: 12px; margin: 0 0 8px; }
        details { font-size: 12px; } summary { cursor: pointer; color: #94a3b8; }
        pre { white-space: pre-wrap; margin: 6px 0 0; max-height: 140px; overflow: auto; font: 11px/1.45 ui-monospace, Consolas, monospace; }
        .linkbtn { background: none; border: none; color: #93c5fd; padding: 0; font-size: 12px; }
      </style>
      <div class="switch">
        <div><b>俚語模式</b><div class="muted">AI 翻譯時自動附加下面的指示和詞庫</div></div>
        <button id="tog" class="tog" title="開／關俚語模式"></button>
      </div>
      <p id="state" class="muted"></p>
      <div class="sec">
        <h3>情境詞庫包（領域標籤）</h3>
        <div id="tags" class="tags"></div>
      </div>
      <div class="sec">
        <h3>自訂詞庫 <span class="muted">每行一個：原文 = 譯法（會蓋過詞庫包）</span></h3>
        <textarea id="custom" rows="3" placeholder="例如：&#10;copium = 精神勝利法&#10;推し = 我推"></textarea>
      </div>
      <div class="sec">
        <h3>AI 潤飾提示詞 <button id="reset" class="linkbtn">還原預設</button></h3>
        <textarea id="prompt" rows="3"></textarea>
        <div class="muted">{目標語言} 會自動換成主視窗選的目標語言</div>
      </div>
      <details><summary>預覽會附加給 AI 的內容</summary><pre id="preview"></pre></details>
    `;
    const $ = (id) => document.getElementById(id);

    function renderTags() {
      $("tags").innerHTML = PACKS.map((p) => `
        <label class="tag ${cfg.tags.includes(p.id) ? "on" : ""}" title="${esc(p.hint)}">
          <input type="checkbox" data-id="${p.id}" ${cfg.tags.includes(p.id) ? "checked" : ""}>
          ${p.icon} ${esc(p.name)} <small>${Object.keys(p.terms).length}</small>
        </label>`).join("");
    }

    function parseCustom() {
      return cfg.custom.split("\n")
        .map((l) => l.split("="))
        .filter((p) => p.length >= 2)
        .map(([a, ...b]) => [a.trim(), b.join("=").trim()])
        .filter(([a, b]) => a && b);
    }

    // 詞庫的譯法是台灣繁中用語：目標是繁中直接用、簡中請 AI 換成大陸說法、其他語言就不附詞庫
    function build() {
      const lang = LANG[target] || target;
      const packs = PACKS.filter((p) => cfg.tags.includes(p.id));
      let prompt = (cfg.prompt.trim() || DEFAULT_PROMPT).split("{目標語言}").join(lang);
      if (packs.length) {
        prompt += `\n這段文字可能來自：${packs.map((p) => p.hint).join("、")}。遇到這些圈子的用語，請用${lang}玩家或網友實際會說的講法。`;
      }
      const useGlossary = target === "zh-TW" || target === "zh-CN";
      if (target === "zh-CN") prompt += "\n詞庫的譯法是台灣用語，請換成中國大陸網路上的常用說法。";
      const map = new Map();
      if (useGlossary) {
        for (const p of packs) {
          for (const [k, v] of Object.entries(p.terms)) {
            const key = k.toLowerCase();
            const old = map.get(key);
            map.set(key, old && old[1] !== v ? [old[0], `${old[1]}；${v}`] : [k, v]);
          }
        }
      }
      for (const [k, v] of parseCustom()) map.set(k.toLowerCase(), [k, v]); // 自訂優先
      return { label: "俚語模式", prompt, glossary: [...map.values()] };
    }

    function render() {
      $("tog").classList.toggle("on", cfg.on);
      const st = $("state");
      if (!cfg.on) { st.className = "muted"; st.textContent = "目前關閉：翻譯照一般方式進行。"; }
      else if (!aiEngine) { st.className = "warn"; st.textContent = "⚠ 已開啟，但主視窗的翻譯引擎不是 AI 引擎（「AI 翻譯（OpenAI 相容）」或「Google Gemini」），一般引擎無法接受指示，所以不會生效。"; }
      else { st.className = "ok"; st.textContent = "✓ 已開啟：AI 翻譯時會自動附加指示，詞庫只會送出這段文字裡有出現的詞。"; }
      const s = build();
      const n = s.glossary.length;
      $("preview").textContent = `【指示】\n${s.prompt}\n\n【詞庫】共 ${n} 個詞${n ? "，例如：\n" + s.glossary.slice(0, 8).map(([a, b]) => `- ${a} → ${b}`).join("\n") : (target === "zh-TW" || target === "zh-CN" ? "" : "（目標語言不是中文，只附加指示）")}`;
    }

    let timer = 0;
    async function apply() {
      clearTimeout(timer);
      await api.storage.set("cfg", cfg);
      if (cfg.on) await api.style.set(build());
      else await api.style.clear();
    }
    const applySoon = () => { render(); clearTimeout(timer); timer = setTimeout(apply, 400); };

    async function refresh() {
      const s = await api.settings();
      target = s.target;
      aiEngine = (await api.style.get()).aiEngine; // 主程式判斷（OpenAI 相容、Gemini…）
      render();
      if (cfg.on) await api.style.set(build()); // 目標語言可能改了
    }

    $("tog").onclick = async () => {
      cfg.on = !cfg.on;
      render();
      await apply();
      api.notify(cfg.on ? "俚語模式已開啟" : "俚語模式已關閉");
    };
    $("tags").onchange = (e) => {
      const id = e.target.dataset.id;
      if (!id) return;
      cfg.tags = e.target.checked ? [...new Set([...cfg.tags, id])] : cfg.tags.filter((t) => t !== id);
      renderTags();
      applySoon();
    };
    $("custom").oninput = (e) => { cfg.custom = e.target.value; applySoon(); };
    $("prompt").oninput = (e) => { cfg.prompt = e.target.value; applySoon(); };
    $("reset").onclick = () => { cfg.prompt = DEFAULT_PROMPT; $("prompt").value = cfg.prompt; applySoon(); };

    refreshSlang = refresh;
    (async () => {
      const saved = await api.storage.get("cfg");
      if (saved) cfg = { ...cfg, ...saved };
      renderTags();
      $("custom").value = cfg.custom;
      $("prompt").value = cfg.prompt;
      await refresh();
    })();
  },

  // 每次打開時重新讀主視窗設定（目標語言、引擎可能改了）
  open() {
    if (refreshSlang) refreshSlang();
  },
});
