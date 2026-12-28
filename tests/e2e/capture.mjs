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

const base = { platform: "MacIntel", language: "zh" };

const scenarios = [
  { name: "overview-light-zh-1040x640", viewport: { width: 1040, height: 640 }, mock: { ...base, initialSettings: { frosted_glass: false } } },
  { name: "overview-dark-zh-1040x640", viewport: { width: 1040, height: 640 }, mock: { ...base, initialSettings: { theme: "dark", frosted_glass: false } } },
  { name: "overview-light-zh-1280x800", viewport: { width: 1280, height: 800 }, mock: { ...base, initialSettings: { frosted_glass: false } } },
  { name: "overview-dark-zh-1280x800", viewport: { width: 1280, height: 800 }, mock: { ...base, initialSettings: { theme: "dark", frosted_glass: false } } },
  { name: "overview-frosted-light-zh-1040x640", viewport: { width: 1040, height: 640 }, mock: { ...base, initialSettings: { frosted_glass: true } } },
  { name: "overview-frosted-dark-zh-1040x640", viewport: { width: 1040, height: 640 }, mock: { ...base, initialSettings: { theme: "dark", frosted_glass: true } } },
  { name: "overview-light-en-1040x640", viewport: { width: 1040, height: 640 }, mock: { ...base, language: "en", initialSettings: { frosted_glass: false } } },
  { name: "settings-light-zh-1040x640", viewport: { width: 1040, height: 640 }, mock: { ...base, initialSettings: { frosted_glass: false } }, click: "#nav-settings", wait: "#view-settings:not(.hidden)" },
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
