import js from "@eslint/js";
import reactHooks from "eslint-plugin-react-hooks";
import tseslint from "typescript-eslint";
import localRules from "./eslint-rules/no-untranslated-jsx.mjs";

const nodeGlobals = {
  URL: "readonly",
  console: "readonly",
  process: "readonly",
};

const browserGlobals = {
  AbortController: "readonly",
  Event: "readonly",
  HTMLElement: "readonly",
  HTMLInputElement: "readonly",
  KeyboardEvent: "readonly",
  MouseEvent: "readonly",
  RequestInit: "readonly",
  Response: "readonly",
  URL: "readonly",
  URLSearchParams: "readonly",
  console: "readonly",
  document: "readonly",
  fetch: "readonly",
  localStorage: "readonly",
  navigator: "readonly",
  setInterval: "readonly",
  setTimeout: "readonly",
  clearInterval: "readonly",
  clearTimeout: "readonly",
  window: "readonly",
};

export default tseslint.config(
  {
    ignores: ["dist/**", "node_modules/**", "src-tauri/**", "coverage/**", "vite.config.ts", "public/**", "eslint-rules/**"],
  },
  js.configs.recommended,
  ...tseslint.configs.recommended,
  {
    files: ["src/**/*.{ts,tsx}"],
    languageOptions: {
      ecmaVersion: "latest",
      sourceType: "module",
      globals: browserGlobals,
    },
    plugins: { "react-hooks": reactHooks, local: { rules: localRules.rules } },
    rules: {
      ...reactHooks.configs.recommended.rules,
      "react-hooks/set-state-in-effect": "off",
      // No BigInt literals: the build targets safari13 (vite.config.ts) for old Android WebViews.
      "no-restricted-syntax": [
        "error",
        {
          selector: "Literal[bigint]",
          message: "BigInt literals break old WebViews (build target safari13).",
        },
      ],
      // Every user-visible string goes through useTr()/tr() (eslint-rules/no-untranslated-jsx.mjs).
      "local/no-untranslated-jsx": "error",
      "@typescript-eslint/no-unused-vars": [
        "error",
        { argsIgnorePattern: "^_", varsIgnorePattern: "^_" },
      ],
    },
  },
  // The browser suite and its fixtures run in Node (the page's own code is in src/).
  {
    files: ["e2e/**/*.{ts,mjs}", "playwright.config.ts"],
    languageOptions: {
      ecmaVersion: "latest",
      sourceType: "module",
      globals: { ...nodeGlobals, window: "readonly" },
    },
  },
);
