/**
 * Paved roads for the desktop check. The test job runs this file. There is
 * no separate CI job.
 *
 * `$effect` is allowed only in syncOutside.svelte.ts. Timers are allowed
 * only in windowClose.ts. Adding a file to either list fails review.
 *
 * `{@html}` is not allowed anywhere.
 *
 * Controls come from @ui-sdk/svelte. A raw control in markup fails, with no
 * allowlist. Inline eslint-disable comments are off.
 */
import svelte from "eslint-plugin-svelte";
import tseslint from "typescript-eslint";
import paved from "./apps/desktop/eslint/paved-roads.js";

/** The only `$effect`. Adding a file here fails review. */
const effectAllow = ["apps/desktop/src/lib/shell/syncOutside.svelte.ts"];

/** The only timer. Adding a file here fails review. */
const timerAllow = ["apps/desktop/src/lib/shell/windowClose.ts"];

const parserOptions = {
  projectService: true,
  extraFileExtensions: [".svelte"],
  parser: tseslint.parser,
  tsconfigRootDir: import.meta.dirname,
};

const pavedRules = {
  "@typescript-eslint/no-floating-promises": "error",
  "@typescript-eslint/no-misused-promises": "error",
  "paved/no-effect": "error",
  "paved/no-timer": "error",
};

export default tseslint.config(
  { ignores: ["**/node_modules/**"] },
  { linterOptions: { noInlineConfig: true } },
  ...svelte.configs.base,
  // The Svelte plugin honors <!-- eslint-disable --> through this rule, past noInlineConfig.
  { rules: { "svelte/comment-directive": "off" } },
  {
    files: ["apps/desktop/src/**/*.test.ts"],
    languageOptions: {
      parser: tseslint.parser,
    },
    plugins: { paved },
    rules: {
      "paved/no-effect": "error",
      "paved/no-timer": "error",
    },
  },
  {
    files: ["apps/desktop/src/**/*.ts", "packages/nw-language/src/**/*.ts"],
    ignores: ["apps/desktop/src/**/*.test.ts"],
    languageOptions: {
      parser: tseslint.parser,
      parserOptions,
    },
    plugins: {
      "@typescript-eslint": tseslint.plugin,
      paved,
    },
    rules: pavedRules,
  },
  {
    files: ["apps/desktop/src/**/*.svelte"],
    languageOptions: { parserOptions },
    plugins: {
      "@typescript-eslint": tseslint.plugin,
      paved,
    },
    rules: {
      ...pavedRules,
      "paved/no-raw-html": "error",
      "paved/ui-sdk-controls": "error",
    },
  },
  {
    files: effectAllow,
    rules: { "paved/no-effect": "off" },
  },
  {
    files: timerAllow,
    rules: { "paved/no-timer": "off" },
  },
);
