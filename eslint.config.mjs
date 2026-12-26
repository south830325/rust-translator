import js from "@eslint/js";
import globals from "globals";

export default [
  { ignores: ["src/vendor/**", "src-tauri/**", "test-results/**", "dist-preview/**"] },
  js.configs.recommended,
  { rules: { "no-unused-vars": ["error", { args: "none", caughtErrors: "none" }] } },
  { files: ["src/**/*.js", "tests/preview/*.js"], languageOptions: { sourceType: "script", globals: globals.browser } },
  { files: ["src/examples/*.js"], languageOptions: { globals: { plugin: "readonly" } } },
  { files: ["src/engine-worker.js"], languageOptions: { globals: globals.worker } },
  { files: ["tests/**/*.mjs", "*.mjs"], languageOptions: { globals: { ...globals.node, ...globals.browser, state: "readonly", render: "readonly" } } },
];
