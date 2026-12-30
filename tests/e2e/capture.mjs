// Visual capture harness for FrostGauge UI review screenshots.
// Reuses the mocked Tauri IPC from e2e.spec.mjs so captures are deterministic and never
// touch real CLIs, credentials, or user data.
//
// Usage: node capture.mjs --out docs/ui-redesign/before|after [--only <substr>]

import fs from "node:fs";
import http from "node:http";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(HERE, "../..");
const UI_DIR = path.join(ROOT, "ui");
const SPEC = path.join(HERE, "e2e.spec.mjs");

const args = process.argv.slice(2);
const outArgIdx = args.indexOf("--out");
const onlyIdx = args.indexOf("--only");
const OUT_DIR = path.resolve(ROOT, outArgIdx >= 0 ? args[outArgIdx + 1] : "docs/ui-redesign/before");
const ONLY = onlyIdx >= 0 ? args[onlyIdx + 1] : "";
const MODE = OUT_DIR.includes(`${path.sep}after`) ? "after" : "before";

const MIME = {
  ".html": "text/html; charset=utf-8",
  ".js": "application/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".svg": "image/svg+xml",
  ".png": "image/png",
  ".json": "application/json; charset=utf-8",
};

function startStaticServer(rootDir) {
  return new Promise((resolve) => {
    const server = http.createServer((req, res) => {
      const reqPath = decodeURIComponent((req.url || "/").split("?")[0]);
      if (reqPath === "/favicon.ico") {
        res.writeHead(204);
        res.end();
        return;
      }
      const safeRel = reqPath === "/" ? "index.html" : reqPath.replace(/^\/+/, "");
      const filePath = path.resolve(rootDir, safeRel);
      if (!filePath.startsWith(rootDir) || !fs.existsSync(filePath) || fs.statSync(filePath).isDirectory()) {
        res.writeHead(404);
        res.end("Not found");
        return;
      }
      const ext = path.extname(filePath).toLowerCase();
      res.writeHead(200, { "Content-Type": MIME[ext] || "application/octet-stream" });
      fs.createReadStream(filePath).pipe(res);
    });
    server.listen(0, "127.0.0.1", () => {
      const addr = server.address();
      resolve({ server, baseUrl: `http://127.0.0.1:${addr.port}` });
    });
  });
}

function extractMock() {
  const spec = fs.readFileSync(SPEC, "utf8");
  const start = spec.indexOf("function installMockTauriInitScript");
  const end = spec.indexOf('\ndescribe("FrostGauge UI Headless Chromium E2E"');
  if (start < 0 || end < 0) throw new Error("Could not extract mock from e2e.spec.mjs");
  const src = spec.slice(start, end);
  // eslint-disable-next-line no-new-func
  return new Function(`${src}; return installMockTauriInitScript;`)();
}

const now = new Date().toISOString();
const mkSnap = (provider, pct, resetsIn, plan = "Pro", fivePct = null, fiveResetsIn = "") => ({
  provider,
  source: "official_cli",
  agy_binary: "",
  cli_version: "1.4.2",
  account: "demo@frostgauge.dev",
  plan,
  fetched_at: now,
  cached: false,
  groups: [
    {
      name: provider === "codex" ? "Codex" : provider === "antigravity" ? "Gemini" : "Claude",
      models: [],
      weekly: { remaining_percent: pct, used_percent: 100 - pct, status_text: "", resets_in: resetsIn },
      five_hour:
        fivePct == null
          ? null
          : {
              remaining_percent: fivePct,
              used_percent: 100 - fivePct,
              status_text: "",
              resets_in: fiveResetsIn,
            },
    },
  ],
});

const poolAccounts = [
  { id: "claude:work", provider: "claude", label: "Work", config_dir: "/Users/demo/Library/Application Support/frostgauge/accounts/claude/work", enabled: true, main: true },
  { id: "codex:personal", provider: "codex", label: "Personal", config_dir: "/Users/demo/Library/Application Support/frostgauge/accounts/codex/personal", enabled: true, main: false },
  { id: "claude:backup", provider: "claude", label: "Backup", config_dir: "/Users/demo/.claude-backup", enabled: true, main: false },
  { id: "antigravity:login", provider: "antigravity", label: "Agy Work", config_dir: "/Users/demo/.gemini-work", enabled: true, main: false },
  { id: "codex:old", provider: "codex", label: "Old", config_dir: "/Users/demo/.codex-old", enabled: false, main: false },
];
const poolRuntime = {
  "claude:work": { snapshot: mkSnap("claude", 82, "3d 4h", "Pro", 46, "2h 15m"), refreshing: false, last_error: null, last_attempt_at: now },
  "codex:personal": { snapshot: mkSnap("codex", 8, "5h 10m", "Pro", 64, "4h 50m"), refreshing: false, last_error: null, last_attempt_at: now },
  "claude:backup": { snapshot: mkSnap("claude", 0, "1h 2m", "Pro", 12, "1h 2m"), refreshing: false, last_error: null, last_attempt_at: now },
  "antigravity:login": { snapshot: null, refreshing: false, last_error: "Not logged in. Run agy login.", last_attempt_at: now },
  "codex:old": { snapshot: mkSnap("codex", 60, "2d 1h"), refreshing: false, last_error: null, last_attempt_at: now },
};
const accountsNextRefreshAt = new Date(Date.now() + 25 * 60000).toISOString();

const trayPanelAccounts = [
  { id: "claude:work", provider: "claude", label: "Work", config_dir: "/Users/demo/Library/Application Support/frostgauge/accounts/claude/work", enabled: true, main: true, refreshing: false, last_error: null, last_attempt_at: now, fetched_at: now, weekly: { remaining_percent: 82, resets_in: "3d 4h" }, five_hour: { remaining_percent: 46, resets_in: "2h 15m" }, balance: null },
  { id: "claude:backup", provider: "claude", label: "Backup", config_dir: "/Users/demo/.claude-backup", enabled: true, main: false, refreshing: false, last_error: null, last_attempt_at: now, fetched_at: now, weekly: { remaining_percent: 0, resets_in: "1h 2m" }, five_hour: { remaining_percent: 12, resets_in: "1h 2m" }, balance: null },
  { id: "codex:personal", provider: "codex", label: "Personal", config_dir: "/Users/demo/Library/Application Support/frostgauge/accounts/codex/personal", enabled: true, main: false, refreshing: false, last_error: null, last_attempt_at: now, fetched_at: now, weekly: { remaining_percent: 8, resets_in: "5h 10m" }, five_hour: { remaining_percent: 64, resets_in: "4h 50m" }, balance: null },
  { id: "codex:old", provider: "codex", label: "Old", config_dir: "/Users/demo/.codex-old", enabled: false, main: false, refreshing: false, last_error: null, last_attempt_at: now, fetched_at: now, weekly: { remaining_percent: 60, resets_in: "2d 1h" }, five_hour: null, balance: null },
  { id: "antigravity:login", provider: "antigravity", label: "Agy Work", config_dir: "/Users/demo/.gemini-work", enabled: true, main: false, refreshing: false, last_error: "Not signed in. Run agy login.", last_attempt_at: now, fetched_at: null, weekly: null, five_hour: null, balance: null },
  { id: "provider:dsh", provider: "dsh", label: "", is_default: true, enabled: true, main: false, refreshing: false, last_error: null, last_attempt_at: now, fetched_at: now, weekly: null, five_hour: null, balance: { recharge: [{ currency: "CNY", balance: "7.87" }], bonus: [] } },
];

const mkPanelAccount = (provider, label, opts = {}) => {
  const {
    id = `${provider}:${label || "default"}`,
    enabled = true,
    main = false,
    is_default = false,
    refreshing = false,
    lastError = null,
    weekly = null,
    five = null,
    balance = null,
    fetchedAt = now,
  } = opts;
  return {
    id,
    provider,
    label,
    is_default,
    enabled,
    main,
    refreshing,
    last_error: lastError,
    last_attempt_at: now,
    fetched_at: fetchedAt,
    weekly:
      weekly == null
        ? null
        : { remaining_percent: weekly[0], resets_in: weekly[1] },
    five_hour: five == null ? null : { remaining_percent: five[0], resets_in: five[1] },
    balance,
  };
};

const compactPanelAccounts = [
  mkPanelAccount("claude", "Work", {
    id: "claude:work",
    main: true,
    weekly: [82, "3d 4h"],
    five: [46, "2h 15m"],
  }),
];

const fullPanelAccounts = [
  mkPanelAccount("claude", "", {
    id: "provider:claude",
    is_default: true,
    weekly: [64, "5d 2h"],
    five: [30, "3h 12m"],
  }),
  mkPanelAccount("claude", "Personal (Plus) Enterprise Workspace", {
    id: "claude:enterprise",
    main: true,
    weekly: [100, "6d 23h"],
    five: [8, "45m"],
  }),
  mkPanelAccount("codex", "", {
    id: "provider:codex",
    is_default: true,
    weekly: [92, "4d 8h"],
    five: [55, "1h 30m"],
  }),
  mkPanelAccount("codex", "Old", {
    id: "codex:old",
    enabled: false,
    weekly: [60, "2d 1h"],
  }),
  mkPanelAccount("antigravity", "", {
    id: "provider:antigravity",
    is_default: true,
    weekly: [40, "6h 45m"],
    five: [59, "27m"],
  }),
  mkPanelAccount("antigravity", "jqbuilds", {
    id: "antigravity:jqbuilds",
    weekly: [15, "18h 29m"],
    five: [100, "5h"],
  }),
  mkPanelAccount("antigravity", "mmjjqq", {
    id: "antigravity:mmjjqq",
    weekly: [3, "22h 31m"],
    five: [100, "4h 58m"],
  }),
  mkPanelAccount("antigravity", "Agy Work", {
    id: "antigravity:login",
    lastError: "Not signed in. Run agy login.",
    fetchedAt: null,
  }),
  mkPanelAccount("grok", "", { id: "provider:grok", is_default: true, weekly: [94, "3d 2h"] }),
  mkPanelAccount("kimi", "", { id: "provider:kimi", is_default: true, weekly: [63, "5d 4h"] }),
  mkPanelAccount("minimax", "", { id: "provider:minimax", is_default: true, weekly: [78, "2d 9h"] }),
  mkPanelAccount("codebuddy", "", { id: "provider:codebuddy", is_default: true, weekly: [55, "4d 1h"] }),
  mkPanelAccount("qoder", "", { id: "provider:qoder", is_default: true, weekly: [77, "14d 2h"] }),
  mkPanelAccount("trae", "", { id: "provider:trae", is_default: true, weekly: [44, "6d 12h"] }),
  mkPanelAccount("commandcode", "", { id: "provider:commandcode", is_default: true, weekly: [88, "3d 5h"] }),
  mkPanelAccount("workbuddy", "", { id: "provider:workbuddy", is_default: true, weekly: [20, "1d 3h"] }),
  mkPanelAccount("doubaowork", "", { id: "provider:doubaowork", is_default: true, weekly: [0, "9h 15m"] }),
  mkPanelAccount("dsh", "", {
    id: "provider:dsh",
    is_default: true,
    balance: { recharge: [{ currency: "CNY", balance: "7.87" }], bonus: [{ currency: "CNY", balance: "2.00" }] },
  }),
  mkPanelAccount("opencode", "", { id: "provider:opencode", is_default: true, weekly: [71, "2d 4h"] }),
];

const trayPanelMock = (theme, language, frosted = true, accounts = trayPanelAccounts, nativeLiquidGlass = false) => ({
  platform: "MacIntel",
  language,
  initialSettings: { theme, frosted_glass: false },
  trayPanelState: {
    seq: 1,
    language,
    theme,
    resolved_theme: theme,
    frosted,
    native_liquid_glass: nativeLiquidGlass,
    updated_at: now,
    next_refresh_at: accountsNextRefreshAt,
    auto_refresh_minutes: 30,
    height_mode: "auto",
    max_height: 900,
    today_tokens: language === "zh" ? 153_000_000 : 1_157_000,
    today_tokens_formatted: language === "zh" ? "1.53亿" : "1.16M",
    today_turns: language === "zh" ? 788 : 48,
    today_cache_hit_percent: 96.9,
    today_cache_hit_formatted: "96.9%",
    radar: {
      unread_count: 4,
      healthy_count: 3,
      issue_count: 0,
      forecast: {
        provider: "codex",
        prob_24h: 11,
        prob_48h: 21,
        confidence: "medium",
        last_reset_at: new Date(Date.now() - 2 * 3600000).toISOString(),
        median_days: 1.1,
        accelerating: true,
        time_window: "10 PM – 1 AM UTC",
        source_name: "codex-reset.com",
      },
      highlight: {
        category: "reset",
        provider: "antigravity",
        kind: "reset",
        title: "Gemini quota reset for all Antigravity users",
        published_at: new Date(Date.now() - 2 * 3600000).toISOString(),
        usable_until: null,
        source_name: "claude-resets.com",
      },
    },
    accounts,
  },
});

const WALLPAPER_LIGHT =
  "radial-gradient(120% 90% at 18% 8%, #b9d2ff 0%, transparent 58%), radial-gradient(110% 90% at 88% 92%, #f3bfe6 0%, transparent 60%), linear-gradient(150deg, #dfe8fb 0%, #e9e4f8 100%)";
const WALLPAPER_DARK =
  "radial-gradient(120% 90% at 18% 8%, #24346a 0%, transparent 60%), radial-gradient(110% 90% at 88% 92%, #4a2347 0%, transparent 60%), linear-gradient(150deg, #0d1320 0%, #141a2a 100%)";

const base = { platform: "MacIntel", language: "zh" };
const lowQuotaGroups = [
  {
    name: "Gemini",
    models: [],
    weekly: { remaining_percent: 8, used_percent: 92, status_text: "", resets_in: "1d 4h" },
    five_hour: { remaining_percent: 3, used_percent: 97, status_text: "", resets_in: "45m" },
  },
];

const scenarios = [
  { name: "overview-light-zh-1040x640", viewport: { width: 1040, height: 640 }, mock: { ...base, initialSettings: { frosted_glass: false } } },
  { name: "overview-dark-zh-1040x640", viewport: { width: 1040, height: 640 }, mock: { ...base, initialSettings: { theme: "dark", frosted_glass: false } } },
  { name: "overview-low-light-zh-1040x640", viewport: { width: 1040, height: 640 }, mock: { ...base, initialSettings: { frosted_glass: false }, staleProviders: { antigravity: { groups: lowQuotaGroups } } } },
  { name: "overview-low-dark-zh-1040x640", viewport: { width: 1040, height: 640 }, mock: { ...base, initialSettings: { theme: "dark", frosted_glass: false }, staleProviders: { antigravity: { groups: lowQuotaGroups } } } },
  { name: "overview-light-zh-1280x800", viewport: { width: 1280, height: 800 }, mock: { ...base, initialSettings: { frosted_glass: false } } },
  { name: "overview-dark-zh-1280x800", viewport: { width: 1280, height: 800 }, mock: { ...base, initialSettings: { theme: "dark", frosted_glass: false } } },
  { name: "overview-frosted-light-zh-1040x640", viewport: { width: 1040, height: 640 }, mock: { ...base, initialSettings: { frosted_glass: true } } },
  { name: "overview-frosted-dark-zh-1040x640", viewport: { width: 1040, height: 640 }, mock: { ...base, initialSettings: { theme: "dark", frosted_glass: true } } },
  { name: "overview-light-en-1040x640", viewport: { width: 1040, height: 640 }, mock: { ...base, language: "en", initialSettings: { frosted_glass: false } } },
  { name: "overview-30d-light-zh-1040x640", viewport: { width: 1040, height: 640 }, mock: { ...base, initialSettings: { frosted_glass: false } }, click: '#analytics-card .range-btn[data-range="last_30d"]', wait: "#analytics-card .capsule-chart-svg" },
  { name: "overview-30d-dark-zh-1040x640", viewport: { width: 1040, height: 640 }, mock: { ...base, initialSettings: { theme: "dark", frosted_glass: false } }, click: '#analytics-card .range-btn[data-range="last_30d"]', wait: "#analytics-card .capsule-chart-svg" },
  { name: "settings-light-zh-1040x640", viewport: { width: 1040, height: 640 }, mock: { ...base, initialSettings: { frosted_glass: false } }, click: "#nav-settings", wait: "#view-settings:not(.hidden)" },
  { name: "settings-menubar-light-zh-1040x640", viewport: { width: 1040, height: 640 }, mock: { ...base, initialSettings: { frosted_glass: false, tray_quota_providers: ["codex", "claude", "minimax"], show_tray_tokens: true } }, click: "#nav-settings", click2: "#tab-settings-menubar", wait: "#tray-preview-strip .tray-preview-item" },
  { name: "settings-menubar-dark-zh-1040x640", viewport: { width: 1040, height: 640 }, mock: { ...base, initialSettings: { theme: "dark", frosted_glass: false, tray_quota_providers: ["codex", "claude", "minimax"], show_tray_tokens: true } }, click: "#nav-settings", click2: "#tab-settings-menubar", wait: "#tray-preview-strip .tray-preview-item" },
  { name: "models-light-zh-1040x640", viewport: { width: 1040, height: 640 }, mock: { ...base, initialSettings: { frosted_glass: false } }, click: "#nav-models", wait: "#pools-card .card-head, #pools-card .pool-box" },
  { name: "models-dark-zh-1040x640", viewport: { width: 1040, height: 640 }, mock: { ...base, initialSettings: { theme: "dark", frosted_glass: false } }, click: "#nav-models", wait: "#pools-card .card-head, #pools-card .pool-box" },
  { name: "requests-dark-zh-1040x640", viewport: { width: 1040, height: 640 }, mock: { ...base, initialSettings: { theme: "dark", frosted_glass: false } }, click: "#nav-requests", wait: "#req-table-card table, #req-table-card .req-empty" },
  { name: "overview-dark-zh-1040x640", viewport: { width: 1040, height: 640 }, mock: { ...base, initialSettings: { theme: "dark", frosted_glass: false } } },
  { name: "requests-light-zh-1040x640", viewport: { width: 1040, height: 640 }, mock: { ...base, initialSettings: { frosted_glass: false } }, click: "#nav-requests", wait: "#req-table-card table, #req-table-card .req-empty" },
  { name: "share-light-zh-1040x640", viewport: { width: 1040, height: 640 }, mock: { ...base, initialSettings: { frosted_glass: false } }, click: "#nav-share", wait: "#view-share:not(.hidden)" },
  { name: "share-dark-zh-1040x640", viewport: { width: 1040, height: 640 }, mock: { ...base, initialSettings: { theme: "dark", frosted_glass: false } }, click: "#nav-share", wait: "#view-share:not(.hidden)" },
  { name: "toast-light-zh-1040x640", viewport: { width: 1040, height: 640 }, mock: { ...base, initialSettings: { frosted_glass: false } }, evalBefore: `window.__VIBEBAR_E2E_EMIT_QUOTA_ALERT__({ is_test: true, items: [{ severity: "warning", threshold_percent: 5, remaining_percent: 3.8, provider: "codex", group_name: "Codex", window: "weekly", resets_in: "1h 42m" }] })` },
  { name: "toast-dark-zh-1040x640", viewport: { width: 1040, height: 640 }, mock: { ...base, initialSettings: { theme: "dark", frosted_glass: false } }, evalBefore: `window.__VIBEBAR_E2E_EMIT_QUOTA_ALERT__({ is_test: true, items: [{ severity: "critical", threshold_percent: 5, remaining_percent: 3.8, provider: "codex", group_name: "Codex", window: "weekly", resets_in: "1h 42m" }] })` },
  { name: "accounts-light-zh-1040x720", viewport: { width: 1040, height: 720 }, mock: { ...base, initialSettings: { frosted_glass: false, active_provider: "claude", accounts: poolAccounts }, accountRuntime: poolRuntime, accountsNextRefreshAt }, click: "#nav-settings", click2: "#tab-settings-clis", wait: "#accounts-list .account-row", scrollTo: "#accounts-group" },
  { name: "accounts-dark-zh-1040x720", viewport: { width: 1040, height: 720 }, mock: { ...base, initialSettings: { theme: "dark", frosted_glass: false, active_provider: "claude", accounts: poolAccounts }, accountRuntime: poolRuntime, accountsNextRefreshAt }, click: "#nav-settings", click2: "#tab-settings-clis", wait: "#accounts-list .account-row", scrollTo: "#accounts-group" },
  { name: "tray-panel-light-zh", page: "tray-panel.html", autoHeight: true, viewport: { width: 376, height: 620 }, wallpaper: WALLPAPER_LIGHT, mock: trayPanelMock("light", "zh", true) },
  { name: "tray-panel-dark-zh", page: "tray-panel.html", autoHeight: true, viewport: { width: 376, height: 620 }, wallpaper: WALLPAPER_DARK, mock: trayPanelMock("dark", "zh", true) },
  { name: "tray-panel-native-light-zh", page: "tray-panel.html", autoHeight: true, viewport: { width: 376, height: 620 }, wallpaper: WALLPAPER_LIGHT, mock: trayPanelMock("light", "zh", true, trayPanelAccounts, true) },
  { name: "tray-panel-native-dark-zh", page: "tray-panel.html", autoHeight: true, viewport: { width: 376, height: 620 }, wallpaper: WALLPAPER_DARK, mock: trayPanelMock("dark", "zh", true, trayPanelAccounts, true) },
  { name: "tray-panel-light-en", page: "tray-panel.html", autoHeight: true, viewport: { width: 376, height: 620 }, wallpaper: WALLPAPER_LIGHT, mock: trayPanelMock("light", "en", true) },
  { name: "tray-panel-fixed-light-zh", page: "tray-panel.html", autoHeight: true, viewport: { width: 376, height: 620 }, wallpaper: WALLPAPER_LIGHT, mock: (() => { const m = trayPanelMock("light", "zh", true); m.trayPanelState = { ...m.trayPanelState, height_mode: "fixed", max_height: 620 }; return m; })() },
  { name: "tray-panel-solid-dark-zh", page: "tray-panel.html", autoHeight: true, viewport: { width: 376, height: 620 }, wallpaper: "#0f1622", mock: trayPanelMock("dark", "zh", false) },
  { name: "tray-panel-compact-light-zh", page: "tray-panel.html", autoHeight: true, viewport: { width: 376, height: 420 }, wallpaper: WALLPAPER_LIGHT, mock: trayPanelMock("light", "zh", true, compactPanelAccounts) },
  { name: "tray-panel-compact-dark-en", page: "tray-panel.html", autoHeight: true, viewport: { width: 376, height: 420 }, wallpaper: WALLPAPER_DARK, mock: trayPanelMock("dark", "en", true, compactPanelAccounts) },
  { name: "tray-panel-full-light-zh", page: "tray-panel.html", autoHeight: true, viewport: { width: 376, height: 620 }, wallpaper: WALLPAPER_LIGHT, mock: trayPanelMock("light", "zh", true, fullPanelAccounts) },
  { name: "tray-panel-full-dark-zh", page: "tray-panel.html", autoHeight: true, viewport: { width: 376, height: 620 }, wallpaper: WALLPAPER_DARK, mock: trayPanelMock("dark", "zh", true, fullPanelAccounts) },
  { name: "tray-panel-full-dark-zh-bottom", page: "tray-panel.html", autoHeight: true, scrollListBottom: true, viewport: { width: 376, height: 620 }, wallpaper: WALLPAPER_DARK, mock: trayPanelMock("dark", "zh", true, fullPanelAccounts) },
  { name: "radar-light-zh-1040x640", viewport: { width: 1040, height: 640 }, mock: { ...base, initialSettings: { frosted_glass: false, radar_enabled: true } }, click: "#nav-radar", wait: "#radar-feed-list .radar-item-card" },
  { name: "radar-dark-zh-1040x640", viewport: { width: 1040, height: 640 }, mock: { ...base, initialSettings: { theme: "dark", frosted_glass: false, radar_enabled: true } }, click: "#nav-radar", wait: "#radar-feed-list .radar-item-card" },
  { name: "radar-light-en-720x560", viewport: { width: 720, height: 560 }, mock: { ...base, language: "en", initialSettings: { frosted_glass: false, radar_enabled: true } }, click: "#nav-radar", wait: "#radar-feed-list .radar-item-card" },
];

for (const sc of scenarios) {
  sc.mock.initialSettings = { ...(sc.mock.initialSettings || {}), aurora_enabled: MODE === "after" };
}

async function main() {
  fs.mkdirSync(OUT_DIR, { recursive: true });
  const { server, baseUrl } = await startStaticServer(UI_DIR);
  const browser = await chromium.launch({ headless: true });
  const installMock = extractMock();
  const results = [];
  try {
    for (const sc of scenarios) {
      if (ONLY && !sc.name.includes(ONLY)) continue;
      const context = await browser.newContext({
        viewport: sc.viewport,
        deviceScaleFactor: 2,
        reducedMotion: sc.reducedMotion || "no-preference",
      });
      const page = await context.newPage();
      const errors = [];
      page.on("pageerror", (err) => errors.push(`pageerror: ${err.message}`));
      page.on("console", (msg) => {
        if (msg.type() === "error") errors.push(`console.error: ${msg.text()}`);
      });
      try {
        await page.addInitScript(installMock, sc.mock);
        const target = sc.page || "index.html";
        await page.goto(`${baseUrl}/${target}`, { waitUntil: "networkidle" });
        if (sc.page) {
          await page.waitForTimeout(500);
          if (sc.wallpaper) {
            await page.evaluate((bg) => {
              document.documentElement.style.background = bg;
            }, sc.wallpaper);
            await page.waitForTimeout(120);
          }
          if (sc.scrollListBottom) {
            await page.evaluate(() => {
              const list = document.getElementById("tp-list");
              if (list) list.scrollTop = list.scrollHeight;
            });
            await page.waitForTimeout(120);
          }
          if (sc.autoHeight) {
            const h = await page.evaluate(() => {
              const shell = document.getElementById("tp-shell");
              return shell ? Math.ceil(shell.getBoundingClientRect().height) : 0;
            });
            if (h > 0) {
              await page.setViewportSize({ width: sc.viewport.width, height: h });
              await page.waitForTimeout(160);
            }
          }
        } else {
          await page.waitForSelector("#view-overview:not(.hidden), #app .sidebar", { timeout: 15000 });
          await page.waitForTimeout(350);
          if (sc.click) {
            await page.click(sc.click);
            await page.waitForTimeout(250);
          }
          if (sc.click2) {
            await page.click(sc.click2);
            await page.waitForTimeout(250);
          }
          if (sc.wait) {
            await page.waitForSelector(sc.wait, { timeout: 10000 }).catch(() => {});
          }
          await page.waitForTimeout(450);
          if (sc.evalBefore) {
            await page.evaluate(sc.evalBefore);
            await page.waitForTimeout(650);
          }
          if (sc.scrollTo) {
            await page.evaluate((sel) => {
              const el = document.querySelector(sel);
              if (el && el.scrollIntoView) el.scrollIntoView({ block: "start" });
            }, sc.scrollTo);
            await page.waitForTimeout(300);
          }
        }
        const file = path.join(OUT_DIR, `${sc.name}.png`);
        await page.screenshot({ path: file });
        results.push({ name: sc.name, ok: errors.length === 0, errors, file });
      } catch (err) {
        results.push({ name: sc.name, ok: false, errors: [...errors, String(err)] });
      } finally {
        await context.close();
      }
    }
  } finally {
    await browser.close();
    await new Promise((r) => server.close(r));
  }
  for (const r of results) {
    console.log(`${r.ok ? "OK " : "ERR"} ${r.name}${r.errors.length ? ` :: ${r.errors.join(" | ")}` : ""}`);
  }
  console.log(`Captured ${results.filter((r) => r.ok).length}/${results.length} to ${OUT_DIR}`);
  if (results.some((r) => !r.ok)) process.exitCode = 1;
}

main();
