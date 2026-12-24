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
    ignores: ["dist/**", "dist-join/**", "dist-pad/**", "dist-rooms/**", "dist-play/**", "node_modules/**", "src-tauri/**", "coverage/**", "vite.config.ts", "vite.*.config.ts", "vite.page*.ts", "postcss/**", "public/**", "eslint-rules/**"],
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
        // No lookbehind in a pattern, also not in one built from text: Safari before 16.4 (macOS 11
        // to 13, iOS 15) throws, and while a module loads that stops the whole app: a black window.
        ...["Literal[regex.pattern=/\\(\\?<[=!]/]", "Literal[value=/\\(\\?<[=!]/]", "TemplateElement[value.raw=/\\(\\?<[=!]/]"].map((selector) => ({
          selector,
          message: "Safari before 16.4 has no lookbehind, (?<=…) or (?<!…). Keep the text before it in a group and put it back with $1.",
        })),
      ],
      // Every user-visible string goes through useTr()/tr() (eslint-rules/no-untranslated-jsx.mjs).
      "local/no-untranslated-jsx": "error",
      "@typescript-eslint/no-unused-vars": [
        "error",
        { argsIgnorePattern: "^_", varsIgnorePattern: "^_" },
      ],
    },
  },
  // The guest pages (join, pad) and the stream code they share, ported from PS5Upload as they
  // are: components there write the page's one shared input object, and a few call shapes are
  // untyped. PS5Upload's own lint settings hold for these files.
  {
    files: ["src/join/**/*.{ts,tsx}", "src/pad/**/*.{ts,tsx}", "src/screens/Play/TouchControls.tsx"],
    rules: {
      "react-hooks/immutability": "off",
      "@typescript-eslint/no-explicit-any": "off",
    },
  },
  // The browser suite and its fixtures run in Node (the page's own code is in src/).
  {
    files: ["e2e/**/*.{ts,mjs}", "site-shots/**/*.{ts,mjs}", "playwright.config.ts", "site-shots.config.ts"],
    languageOptions: {
      ecmaVersion: "latest",
      sourceType: "module",
      globals: { ...nodeGlobals, window: "readonly" },
    },
  },
);
