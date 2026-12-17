import js from "@eslint/js";
import tseslint from "typescript-eslint";

const IMPERATIVE_TIMER_MESSAGE =
  "Imperative timers cause GC jitter and race conditions. Drive updates synchronously from input events or engine state transitions, rather than patching timing with timers.";

const RAF_MESSAGE =
  "Do not scatter requestAnimationFrame inside UI or draw routines. Coalesce frame scheduling only in src/renderer/frame_loop.ts.";

const IMPERATIVE_TIMER_GLOBALS = [
  { name: "setTimeout", message: IMPERATIVE_TIMER_MESSAGE },
  { name: "setInterval", message: IMPERATIVE_TIMER_MESSAGE },
  { name: "requestIdleCallback", message: IMPERATIVE_TIMER_MESSAGE },
];

const RAF_GLOBALS = [{ name: "requestAnimationFrame", message: RAF_MESSAGE }];

export default tseslint.config(
  {
    ignores: ["dist/**", "pkg/**"],
  },
  js.configs.recommended,
  ...tseslint.configs.recommended,
  {
    files: ["src/**/*.ts", "tests/**/*.ts", "tests/**/*.mjs"],
    rules: {
      "no-undef": "off",
      "@typescript-eslint/no-explicit-any": "error",
      "@typescript-eslint/ban-ts-comment": [
        "error",
        {
          "ts-ignore": true,
          "ts-expect-error": true,
          "ts-nocheck": true,
        },
      ],
      "no-warning-comments": [
        "error",
        {
          terms: ["todo", "fixme", "hack", "xxx"],
          location: "anywhere",
        },
      ],
    },
  },
  {
    files: ["src/renderer/**/*.ts"],
    ignores: ["src/renderer/frame_loop.ts"],
    rules: {
      "no-restricted-imports": [
        "error",
        {
          patterns: [
            {
              group: ["**/bridge/engine*", "*engine*"],
              message:
                "Renderer is read-only. Import only types from '../bridge/protocol' and receive snapshots via renderScene().",
            },
          ],
        },
      ],
      "no-restricted-globals": [
        "error",
        ...IMPERATIVE_TIMER_GLOBALS,
        ...RAF_GLOBALS,
        {
          name: "WebSocket",
          message: "Renderer cannot perform networking. Route sync through src/bridge/.",
        },
        {
          name: "fetch",
          message: "Renderer cannot perform networking. Route I/O through src/bridge/.",
        },
        {
          name: "localStorage",
          message: "Renderer cannot access storage directly. Keep persistence in src/bridge/.",
        },
        {
          name: "document",
          message: "Renderer should draw purely onto the passed CanvasRenderingContext2D.",
        },
        {
          name: "window",
          message: "Renderer should stay pure and avoid touching global window state.",
        },
      ],
    },
  },
  {
    files: ["src/bridge/protocol.ts"],
    rules: {
      "no-restricted-globals": [
        "error",
        {
          name: "document",
          message: "Protocol types must stay pure data contracts without DOM dependencies.",
        },
        {
          name: "window",
          message: "Protocol types must stay pure data contracts without Window dependencies.",
        },
        {
          name: "WebSocket",
          message: "Protocol types must not instantiate or reference WebSocket directly.",
        },
      ],
    },
  },
  {
    files: ["src/ui/**/*.ts"],
    rules: {
      "no-restricted-globals": ["error", ...IMPERATIVE_TIMER_GLOBALS, ...RAF_GLOBALS],
    },
  },
  {
    files: ["src/ui/**/*.ts", "src/renderer/**/*.ts"],
    ignores: ["src/renderer/frame_loop.ts"],
    rules: {
      "no-restricted-syntax": [
        "error",
        {
          selector:
            "MemberExpression[property.name=/^(setTimeout|setInterval|requestAnimationFrame|requestIdleCallback)$/]",
          message: IMPERATIVE_TIMER_MESSAGE,
        },
      ],
    },
  },
  {
    files: ["src/renderer/frame_loop.ts"],
    rules: {
      "no-restricted-imports": [
        "error",
        {
          patterns: [
            {
              group: ["**/bridge/engine*", "*engine*"],
              message:
                "Frame loop is read-only. Import only types from '../bridge/protocol'.",
            },
          ],
        },
      ],
      "no-restricted-globals": [
        "error",
        ...IMPERATIVE_TIMER_GLOBALS,
        { name: "WebSocket", message: "Frame loop cannot perform networking." },
        { name: "fetch", message: "Frame loop cannot perform networking." },
        { name: "localStorage", message: "Frame loop cannot access storage directly." },
        { name: "document", message: "Frame loop should stay decoupled from DOM queries." },
      ],
    },
  },
);
