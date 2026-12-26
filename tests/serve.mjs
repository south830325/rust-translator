// 介面預覽：外層是 tests/preview/（模擬桌面和 Rust 後端），/app/ 直接用 src/ 的檔案。
//   node tests/serve.mjs                    → http://localhost:8765
//   node tests/serve.mjs --build <資料夾>   → 輸出成可以獨立放上網的檔案
import http from "node:http";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const PREVIEW = path.join(here, "preview");
const SRC = path.join(here, "..", "src");
const TYPES = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".svg": "image/svg+xml" };

// 在視窗自己的程式之前載入模擬的 window.__TAURI__
const inject = (html) => html.replace("<head>", '<head>\n  <script src="tauri-mock.js"></script>');

function load(url) {
  const name = url.replace(/^\/app\//, "");
  if (url === "/" || url === "/index.html") return fs.readFileSync(path.join(PREVIEW, "index.html"));
  if (url === "/app/tauri-mock.js") return fs.readFileSync(path.join(PREVIEW, "tauri-mock.js"));
  const file = path.join(SRC, name);
  if (!url.startsWith("/app/") || !file.startsWith(SRC + path.sep) || !fs.existsSync(file)) return null;
  const body = fs.readFileSync(file);
  return file.endsWith(".html") ? inject(body.toString()) : body;
}

const at = process.argv.indexOf("--build");
if (at > 0) {
  const out = path.resolve(process.argv[at + 1]);
  const files = fs.readdirSync(SRC, { recursive: true }).map((f) => f.split(path.sep).join("/"))
    .filter((f) => TYPES[path.extname(f)] && !/^(vendor|engine)/.test(f));
  for (const url of ["/index.html", "/app/tauri-mock.js", ...files.map((f) => "/app/" + f)]) {
    fs.mkdirSync(path.dirname(out + url), { recursive: true });
    fs.writeFileSync(out + url, load(url));
  }
} else {
  http.createServer((req, res) => {
    const url = decodeURIComponent(req.url.split("?")[0]);
    const body = load(url);
    res.writeHead(body ? 200 : 404, { "content-type": (TYPES[path.extname(url)] || "text/html") + "; charset=utf-8", "cache-control": "no-store" });
    res.end(body ?? "");
  }).listen(8765, () => console.log("http://localhost:8765"));
}
