// Measures main-thread cost of the Aurora Flow background in headless Chromium using
// CDP Performance metrics (aurora on vs off). This is a renderer proxy measurement — it is
// NOT a WKWebView process-level CPU/GPU soak test (see docs/UI_REDESIGN_QUIET_INSTRUMENT.md).
//
// Usage: node measure-aurora.mjs [secondsPerPhase=60]

import fs from "node:fs";
import http from "node:http";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(HERE, "../..");
const UI_DIR = path.join(ROOT, "ui");
const SPEC = path.join(HERE, "e2e.spec.mjs");
const SECONDS = Number(process.argv[2] || 60);

const MIME = { ".html": "text/html", ".js": "application/javascript", ".css": "text/css", ".svg": "image/svg+xml", ".png": "image/png" };

function startStaticServer(rootDir) {
  return new Promise((resolve) => {
    const server = http.createServer((req, res) => {
      const p = decodeURIComponent((req.url || "/").split("?")[0]);
      const f = path.resolve(rootDir, p === "/" ? "index.html" : p.replace(/^\/+/, ""));
      if (!f.startsWith(rootDir) || !fs.existsSync(f) || fs.statSync(f).isDirectory()) {
        res.writeHead(404);
        res.end();
        return;
      }
      res.writeHead(200, { "Content-Type": MIME[path.extname(f)] || "application/octet-stream" });
      fs.createReadStream(f).pipe(res);
    });
    server.listen(0, "127.0.0.1", () => resolve({ server, baseUrl: `http://127.0.0.1:${server.address().port}` }));
  });
}

function extractMock() {
  const spec = fs.readFileSync(SPEC, "utf8");
  const s = spec.indexOf("function installMockTauriInitScript");
  const e = spec.indexOf('\ndescribe("FrostGauge UI Headless Chromium E2E"');
  return new Function(`${spec.slice(s, e)}; return installMockTauriInitScript;`)();
}

const METRICS = ["TaskDuration", "ScriptDuration", "LayoutDuration", "RecalcStyleDuration", "LayoutCount", "RecalcStyleCount", "JSHeapUsedSize"];

async function measure(browser, baseUrl, mock, aurora, label) {
  const context = await browser.newContext({ viewport: { width: 1040, height: 640 } });
  const page = await context.newPage();
  await page.addInitScript(mock, {
    platform: "MacIntel",
    language: "zh",
    initialSettings: { frosted_glass: false, aurora_enabled: aurora },
  });
  await page.goto(`${baseUrl}/index.html`, { waitUntil: "networkidle" });
  await page.waitForSelector("#view-overview:not(.hidden)");
  await page.waitForTimeout(2500);
  const cdp = await context.newCDPSession(page);
  await cdp.send("Performance.enable");
  const snap = async () => {
    const { metrics } = await cdp.send("Performance.getMetrics");
    const map = {};
    for (const m of metrics) map[m.name] = m.value;
    return map;
  };
  const start = await snap();
  const startedAt = Date.now();
  await page.waitForTimeout(SECONDS * 1000);
  const end = await snap();
  const elapsedSec = (Date.now() - startedAt) / 1000;
  const delta = {};
  for (const k of METRICS) delta[k] = (end[k] || 0) - (start[k] || 0);
  const animationName = await page.$eval(".aurora-blob-a", (el) => getComputedStyle(el).animationName).catch(() => "n/a");
  await context.close();
  return {
    label,
    aurora,
    seconds: Number(elapsedSec.toFixed(1)),
    mainThreadCpuMsPerMin: Number(((delta.TaskDuration * 1000) / elapsedSec * 60).toFixed(1)),
    scriptMsPerMin: Number(((delta.ScriptDuration * 1000) / elapsedSec * 60).toFixed(1)),
    layoutMsPerMin: Number(((delta.LayoutDuration * 1000) / elapsedSec * 60).toFixed(1)),
    styleMsPerMin: Number(((delta.RecalcStyleDuration * 1000) / elapsedSec * 60).toFixed(1)),
    layoutCountPerMin: Number((delta.LayoutCount / elapsedSec * 60).toFixed(1)),
    styleRecalcCountPerMin: Number((delta.RecalcStyleCount / elapsedSec * 60).toFixed(1)),
    jsHeapMB: Number(((end.JSHeapUsedSize || 0) / 1048576).toFixed(2)),
    animationName,
  };
}

async function main() {
  const { server, baseUrl } = await startStaticServer(UI_DIR);
  const browser = await chromium.launch({ headless: true });
  const mock = extractMock();
  const results = [];
  try {
    results.push(await measure(browser, baseUrl, mock, false, "aurora-off"));
    results.push(await measure(browser, baseUrl, mock, true, "aurora-on"));
  } finally {
    await browser.close();
    await new Promise((r) => server.close(r));
  }
  console.log(JSON.stringify({ phaseSeconds: SECONDS, results }, null, 2));
  const outDir = path.join(ROOT, "docs/aurora-flow");
  fs.mkdirSync(outDir, { recursive: true });
  fs.writeFileSync(path.join(outDir, "aurora-measurement.json"), JSON.stringify({ measuredAt: new Date().toISOString(), phaseSeconds: SECONDS, results }, null, 2));
}

main();
