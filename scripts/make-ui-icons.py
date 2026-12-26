"""由 Lucide（npm 套件 lucide-static）產生 src/icons.js：
    npm pack lucide-static && tar xzf lucide-static-*.tgz && python3 scripts/make-ui-icons.py package"""
import re, sys
from pathlib import Path

NAMES = """languages scan-text lock lock-open eye eye-off refresh-cw puzzle user-round keyboard settings power
sliders-horizontal volume-2 book-open pin copy arrow-left-right pencil x check triangle-alert bug grip-vertical
clipboard target sticky-note palette message-square-quote log-in panel-right droplet maximize-2""".split()
src = Path(sys.argv[1])
rows = []
for n in NAMES:
    s = (src / f"icons/{n}.svg").read_text()
    body = re.sub(r"\s+", " ", re.search(r"<svg[^>]*>(.*)</svg>", s, re.S)[1]).strip().replace(" />", "/>").replace("> <", "><")
    rows.append(f"    \"{n}\": '{body}',")
lic = "\n".join(("// " + l).rstrip() for l in (src / "LICENSE").read_text().strip().split("\n"))
Path(__file__).resolve().parent.parent.joinpath("src/icons.js").write_text(f'''// ---------- 介面圖示（三個視窗共用）：全部來自 Lucide，24×24、同樣的線條粗細 ----------
// 由 scripts/make-ui-icons.py 產生，不要手動改。HTML 寫 <i data-icon="lock"></i>，程式用 Icons.svg("lock")。
//
{lic}
(() => {{
  const PATHS = {{
{chr(10).join(rows)}
  }};
  const has = (name) => Object.hasOwn(PATHS, name);
  const svg = (name, cls = "") =>
    has(name) ? `<svg class="ic ${{cls}}" viewBox="0 0 24 24" aria-hidden="true">${{PATHS[name]}}</svg>` : "";
  const fill = (root = document) => {{
    for (const el of root.querySelectorAll("i[data-icon]")) el.outerHTML = svg(el.dataset.icon);
  }};
  // 圖示名稱 → SVG；其他文字（插件作者用的 emoji）照原樣顯示
  const put = (el, icon) => {{
    if (has(icon)) el.innerHTML = svg(icon);
    else el.textContent = icon;
  }};
  window.Icons = {{ has, svg, fill, put }};
  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", () => fill());
  else fill();
}})();
''', encoding="utf-8")
