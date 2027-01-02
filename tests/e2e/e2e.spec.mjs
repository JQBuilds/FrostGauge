import assert from "node:assert/strict";
import fs from "node:fs";
import http from "node:http";
import path from "node:path";
import { after, before, describe, it } from "node:test";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const UI_DIR = path.resolve(HERE, "../../ui");

const MIME = {
  ".html": "text/html; charset=utf-8",
  ".js": "application/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".svg": "image/svg+xml",
  ".png": "image/png",
  ".mp3": "audio/mpeg",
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

/**
 * Injected before page scripts run: provides a deterministic in-memory mock of
 * `window.__TAURI__.core.invoke` and `window.__TAURI__.event.listen` matching
 * VibeBar's exact Rust command signatures.
 */
function installMockTauriInitScript(mockOptions = {}) {
  const opts = mockOptions || {};
  if (opts.platform) Object.defineProperty(navigator, "platform", { value: opts.platform });
  const nowMs = Date.now();
  const nowIso = new Date(nowMs).toISOString();
  const pad = (n) => String(n).padStart(2, "0");
  const todayStr = (() => {
    const d = new Date(nowMs);
    return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
  })();

  const makeTotals = (input, cached, output, reasoning, turns, sessions) => ({
    input_tokens: input,
    cached_input_tokens: cached,
    output_tokens: output,
    reasoning_tokens: reasoning,
    total_tokens: input + cached + output + reasoning,
    turns,
    sessions,
  });

  const makeProviderSnapshot = (provider, plan, weeklyPct, fiveHourPct, groupName, models) => ({
    provider,
    source: `official_${provider}_cli`,
    agy_binary: `/usr/local/bin/${provider}`,
    cli_version: "1.4.2",
    account: `${provider}@vibebar.dev`,
    plan,
    fetched_at: nowIso,
    cached: false,
    groups: [
      {
        name: groupName,
        models,
        weekly: {
          remaining_percent: weeklyPct,
          used_percent: 100 - weeklyPct,
          status_text: "OK",
          resets_in: "4d 6h",
        },
        five_hour: {
          remaining_percent: fiveHourPct,
          used_percent: 100 - fiveHourPct,
          status_text: "OK",
          resets_in: "2h 15m",
        },
      },
    ],
  });

  const providers = {
    antigravity: {
      provider: "antigravity",
      snapshot: makeProviderSnapshot(
        "antigravity",
        "AI Ultra",
        78,
        84,
        "Gemini 4",
        ["Gemini 4 Neon (High)", "Gemini 4 Carbon (High)"],
      ),
      refreshing: false,
      last_error: null,
      cooldown_remaining_secs: null,
      detected_path: "/usr/local/bin/agy",
    },
    codex: {
      provider: "codex",
      snapshot: makeProviderSnapshot("codex", "Pro", 80, 91, "Codex", ["gpt-5.4-codex"]),
      refreshing: false,
      last_error: null,
      cooldown_remaining_secs: null,
      detected_path: "/usr/local/bin/codex",
    },
    claude: {
      provider: "claude",
      snapshot: makeProviderSnapshot("claude", "Max 5x", 64, 72, "Claude", ["claude-opus-4-6"]),
      refreshing: false,
      last_error: null,
      cooldown_remaining_secs: null,
      detected_path: "/usr/local/bin/claude",
    },
    grok: {
      provider: "grok",
      snapshot: makeProviderSnapshot("grok", "SuperGrok", 95, 100, "Grok", ["grok-4"]),
      refreshing: false,
      last_error: null,
      cooldown_remaining_secs: null,
      detected_path: "/usr/local/bin/grok",
    },
    kimi: {
      provider: "kimi",
      snapshot: makeProviderSnapshot("kimi", "Kimi Pro", 88, 92, "Kimi", ["kimi-k2.5"]),
      refreshing: false,
      last_error: null,
      cooldown_remaining_secs: null,
      detected_path: "/usr/local/bin/kimi",
    },
    minimax: {
      provider: "minimax",
      snapshot: makeProviderSnapshot("minimax", "Token Plan", 92, 96, "MiniMax", ["MiniMax-M2.5"]),
      refreshing: false,
      last_error: null,
      cooldown_remaining_secs: null,
      detected_path: "/usr/local/bin/mmx",
    },
    codebuddy: {
      provider: "codebuddy",
      snapshot: {
        provider: "codebuddy",
        source: "official_codebuddy_cli_local",
        agy_binary: "/usr/local/bin/codebuddy",
        cli_version: "1.1.0",
        account: null,
        plan: "Local Tokens",
        fetched_at: nowIso,
        cached: false,
        groups: [],
      },
      refreshing: false,
      last_error: null,
      cooldown_remaining_secs: null,
      detected_path: "/usr/local/bin/codebuddy",
    },
    qoder: {
      provider: "qoder",
      snapshot: {
        provider: "qoder",
        source: "official_qoder_cli_local",
        agy_binary: "/usr/local/bin/qodercli",
        cli_version: "1.1.109",
        account: null,
        plan: "Local Tokens",
        fetched_at: nowIso,
        cached: false,
        groups: [],
      },
      refreshing: false,
      last_error: null,
      cooldown_remaining_secs: null,
      detected_path: "/usr/local/bin/qodercli",
    },
    trae: {
      provider: "trae",
      snapshot: {
        provider: "trae",
        source: "official_trae_cli_local",
        agy_binary: "/usr/local/bin/traecli",
        cli_version: "0.221.0",
        account: null,
        plan: "Local Tokens",
        fetched_at: nowIso,
        cached: false,
        groups: [],
      },
      refreshing: false,
      last_error: null,
      cooldown_remaining_secs: null,
      detected_path: "/usr/local/bin/traecli",
    },
    commandcode: {
      provider: "commandcode",
      snapshot: {
        provider: "commandcode",
        source: "official_commandcode_cli_local",
        agy_binary: "/usr/local/bin/command-code",
        cli_version: "1.96.1",
        account: null,
        plan: "Local Tokens",
        fetched_at: nowIso,
        cached: false,
        groups: [],
      },
      refreshing: false,
      last_error: null,
      cooldown_remaining_secs: null,
      detected_path: "/usr/local/bin/command-code",
    },
    dsh: {
      provider: "dsh",
      snapshot: {
        provider: "dsh",
        source: opts.dshSignedOut ? "official_dsh_cli_local" : "official_dsh_cli",
        agy_binary: "/usr/local/bin/dsh",
        cli_version: "0.3.0",
        account: null,
        plan: opts.dshSignedOut ? null : "API Balance",
        balance: opts.dshSignedOut ? null : opts.dshBalance ?? {
          recharge: [{ currency: "CNY", balance: "42.1875000000000000" }, { currency: "USD", balance: "0E-16" }],
          bonus: [{ currency: "CNY", balance: "7.50" }],
        },
        fetched_at: nowIso,
        cached: false,
        groups: [],
      },
      refreshing: !!opts.dshRefreshing,
      last_error: null,
      cooldown_remaining_secs: null,
      detected_path: "/usr/local/bin/dsh",
    },
    opencode: {
      provider: "opencode",
      snapshot: {
        provider: "opencode",
        source: "official_opencode_cli_local",
        agy_binary: "~/.local/share/opencode/opencode.db",
        cli_version: null,
        account: null,
        plan: "Local Tokens",
        fetched_at: nowIso,
        cached: false,
        groups: [],
      },
      refreshing: false,
      last_error: null,
      cooldown_remaining_secs: null,
      detected_path: "~/.local/share/opencode/opencode.db",
    },
  };

  if (opts.opencodeQuota) {
    const oq = opts.opencodeQuota;
    if (oq.unavailable) {
      providers.opencode.snapshot = null;
      providers.opencode.last_error =
        oq.lastError || "OpenCode Go quota unavailable: response omitted required Go quota fields.";
    } else {
      const weeklyPct = Number(oq.weeklyPct ?? 73);
      const fiveHourPct = Number(oq.fiveHourPct ?? 42);
      providers.opencode.snapshot = {
        provider: "opencode",
        source: "official_opencode_cli",
        agy_binary: "/Users/demo/.opencode/bin/opencode",
        cli_version: null,
        account: null,
        plan: "OpenCode Go",
        fetched_at: nowIso,
        cached: false,
        groups: [
          {
            name: "OpenCode Go",
            models: [],
            weekly: {
              remaining_percent: weeklyPct,
              used_percent: 100 - weeklyPct,
              status_text: `Resets in ${oq.weeklyReset || "3d 4h"}`,
              resets_in: oq.weeklyReset || "3d 4h",
            },
            five_hour: {
              remaining_percent: fiveHourPct,
              used_percent: 100 - fiveHourPct,
              status_text: `Resets in ${oq.fiveHourReset || "2h 15m"}`,
              resets_in: oq.fiveHourReset || "2h 15m",
            },
          },
        ],
      };
      providers.opencode.last_error = null;
    }
  }

  if (opts.qoderQuota) {
    const qq = opts.qoderQuota;
    if (qq.desktopOnly) {
      providers.qoder.detected_path = null;
      providers.qoder.last_error = null;
      providers.qoder.snapshot = {
        provider: "qoder",
        source: "official_qoder_cli_local",
        agy_binary: "",
        cli_version: null,
        account: null,
        plan: qq.plan || "Local Tokens",
        fetched_at: nowIso,
        cached: false,
        groups: [],
      };
    } else {
      const planPct = Number(qq.planPct ?? 77.5);
      const addonPct = qq.addonPct == null ? null : Number(qq.addonPct);
      const groups = [
        {
          name: "QODER CREDITS",
          models: ["Plan Credits"],
          weekly: {
            remaining_percent: planPct,
            used_percent: 100 - planPct,
            status_text: qq.planStatus || "Monthly Plan Credits · 1550/2000 left",
            resets_in: qq.resetsIn || "14d 2h",
          },
          five_hour: null,
        },
      ];
      if (addonPct != null) {
        groups.push({
          name: "ADD-ON CREDITS",
          models: ["Add-on Credits"],
          weekly: {
            remaining_percent: addonPct,
            used_percent: 100 - addonPct,
            status_text: qq.addonStatus || "Add-on Credits · 400/500 left",
            resets_in: null,
          },
          five_hour: null,
        });
      }
      providers.qoder.snapshot = {
        provider: "qoder",
        source: "official_qoder_cli",
        agy_binary: "/usr/local/bin/qodercli",
        cli_version: "1.2.1",
        account: qq.account || "dev@example.com",
        plan: qq.plan || "Pro",
        fetched_at: nowIso,
        cached: false,
        groups,
      };
      providers.qoder.last_error = null;
    }
  }

  for (const [id, dir] of [
    ["workbuddy", "/Users/demo/.workbuddy"],
    ["doubaowork", "/Users/demo/Library/Application Support/DoubaoWork"],
  ]) {
    providers[id] = {
      provider: id,
      snapshot: {
        provider: id,
        source: `${id}_desktop_local`,
        agy_binary: dir,
        cli_version: null,
        account: null,
        plan: "Local Tokens",
        fetched_at: nowIso,
        cached: false,
        groups: [],
      },
      refreshing: false,
      last_error: null,
      cooldown_remaining_secs: null,
      detected_path: dir,
    };
  }

  const missingSet = new Set(Array.isArray(opts.missingProviders) ? opts.missingProviders : []);
  for (const pid of missingSet) {
    if (providers[pid]) {
      providers[pid].snapshot = null;
      providers[pid].detected_path = null;
    }
  }

  const refreshingSet = new Set(Array.isArray(opts.refreshingProviders) ? opts.refreshingProviders : []);
  for (const pid of refreshingSet) {
    if (providers[pid]) {
      providers[pid].refreshing = true;
    }
  }

  const staleOverrides = opts.staleProviders && typeof opts.staleProviders === "object"
    ? opts.staleProviders
    : {};
  for (const [pid, cfg] of Object.entries(staleOverrides)) {
    if (!providers[pid] || !cfg) continue;
    if ("detected_path" in cfg) {
      providers[pid].detected_path = cfg.detected_path;
    }
    if ("last_error" in cfg) {
      providers[pid].last_error = cfg.last_error;
    }
    if (providers[pid].snapshot && cfg.fetched_at) {
      providers[pid].snapshot.fetched_at = cfg.fetched_at;
      providers[pid].snapshot.cached = true;
    }
    if (providers[pid].snapshot && "plan" in cfg) {
      providers[pid].snapshot.plan = cfg.plan;
    }
    if (providers[pid].snapshot && "groups" in cfg) {
      providers[pid].snapshot.groups = cfg.groups;
    }
  }

  const makeUpdateStatus = (overrides = {}) => ({
    current_version: "0.1.2",
    status: "idle",
    available_version: null,
    notes: null,
    pub_date: null,
    can_auto_install: true,
    downloaded_bytes: 0,
    total_bytes: null,
    last_checked_at: null,
    last_error: null,
    detected_system_proxy: null,
    effective_proxy: null,
    skipped: false,
    pubkey_configured: false,
    ...overrides,
  });

  const settings = {
    language: opts.language || "zh",
    theme: "light",
    aurora_enabled: true,
    refresh_mode: "random",
    random_refresh_tier: "balanced",
    refresh_interval_minutes: 30,
    active_provider: opts.activeProvider || "antigravity",
    custom_agy_path: null,
    custom_codex_path: null,
    custom_claude_path: null,
    custom_grok_path: null,
    custom_kimi_path: null,
    custom_minimax_path: null,
    custom_codebuddy_path: null,
    custom_qoder_path: null,
    custom_trae_path: null,
    custom_commandcode_path: null,
    custom_dsh_path: null,
    custom_opencode_path: null,
    show_tray_title: true,
    show_tray_tokens: true,
    tray_provider: "active",
    tray_quota_providers: [],
    tray_quota_metric: "weekly",
    pinned: false,
    hide_dock_icon: !!opts.trayOnly,
    mask_account: false,
    low_quota_alert_enabled: true,
    alert_thresholds: [10, 5],
    hidden_providers: Array.isArray(opts.hiddenProviders) ? [...opts.hiddenProviders] : [],
    auto_check_updates: true,
    update_proxy_mode: "system",
    update_custom_proxy: null,
    skipped_update_version: null,
    accounts_auto_refresh_minutes: 30,
    tray_panel_height_mode: "auto",
    ...(opts.initialSettings || {}),
  };

  let launchAtLogin = false;

  const emptyOlderSet = new Set(
    Array.isArray(opts.emptyOlderThan30dProviders) ? opts.emptyOlderThan30dProviders : [],
  );
  const zeroTok = () => makeTotals(0, 0, 0, 0, 0, 0);

  const makeCalendarDaily = (days, scale) => {
    const baseNow = new Date(nowMs);
    return Array.from({ length: days }, (_, i) => {
      const daysAgo = days - 1 - i;
      const isOlderThan30d = daysAgo >= 30;
      const d = new Date(baseNow.getFullYear(), baseNow.getMonth(), baseNow.getDate());
      d.setDate(d.getDate() - daysAgo);
      const ds = `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
      const wave = (i % 7) + 1;
      const agyTok =
        isOlderThan30d && (emptyOlderSet.has("all") || emptyOlderSet.has("antigravity"))
          ? zeroTok()
          : makeTotals(
              9_000 * wave * scale,
              70_000 * wave * scale,
              3_500 * wave * scale,
              900 * wave * scale,
              4 * wave,
              1,
            );
      const codexTok =
        isOlderThan30d && (emptyOlderSet.has("all") || emptyOlderSet.has("codex"))
          ? zeroTok()
          : makeTotals(
              5_000 * wave * scale,
              40_000 * wave * scale,
              2_000 * wave * scale,
              500 * wave * scale,
              2 * wave,
              1,
            );
      const claudeTok =
        isOlderThan30d && (emptyOlderSet.has("all") || emptyOlderSet.has("claude"))
          ? zeroTok()
          : makeTotals(
              4_000 * wave * scale,
              30_000 * wave * scale,
              1_500 * wave * scale,
              400 * wave * scale,
              2 * wave,
              0,
            );
      const tot = makeTotals(
        agyTok.input_tokens + codexTok.input_tokens + claudeTok.input_tokens,
        agyTok.cached_input_tokens + codexTok.cached_input_tokens + claudeTok.cached_input_tokens,
        agyTok.output_tokens + codexTok.output_tokens + claudeTok.output_tokens,
        agyTok.reasoning_tokens + codexTok.reasoning_tokens + claudeTok.reasoning_tokens,
        agyTok.turns + codexTok.turns + claudeTok.turns,
        agyTok.sessions + codexTok.sessions + claudeTok.sessions,
      );
      return {
        date: ds,
        label: ds.slice(5),
        total_tokens: tot.total_tokens,
        antigravity_tokens: agyTok.total_tokens,
        gemini_tokens: 0,
        codex_tokens: codexTok.total_tokens,
        claude_tokens: claudeTok.total_tokens,
        grok_tokens: 0,
        kimi_tokens: 0,
        minimax_tokens: 0,
        codebuddy_tokens: 0,
        qoder_tokens: 0,
        trae_tokens: 0,
        commandcode_tokens: 0,
        workbuddy_tokens: 3200 * wave,
        doubaowork_tokens: 321 * wave,
        dsh_tokens: 1_500 * wave * scale,
        opencode_tokens: 0,
        dsh: makeTotals(800 * wave * scale, 500 * wave * scale, 200 * wave * scale, 0, wave, 0),
        opencode: makeTotals(0, 0, 0, 0, 0, 0),
        totals: tot,
        antigravity: agyTok,
        gemini: zeroTok(),
        codex: codexTok,
        claude: claudeTok,
        grok: makeTotals(0, 0, 0, 0, 0, 0),
        kimi: makeTotals(0, 0, 0, 0, 0, 0),
        minimax: makeTotals(0, 0, 0, 0, 0, 0),
        codebuddy: makeTotals(0, 0, 0, 0, 0, 0),
        qoder: makeTotals(1_000 * wave * scale, 4_000 * wave * scale, 400 * wave * scale, 100 * wave * scale, wave, 0),
        trae: makeTotals(900 * wave * scale, 3_500 * wave * scale, 350 * wave * scale, 120 * wave * scale, wave, 0),
        workbuddy: makeTotals(1000 * wave, 2000 * wave, 200 * wave, 0, wave, 0),
        doubaowork: makeTotals(321 * wave, 0, 0, 0, wave, 0),
        commandcode: makeTotals(700 * wave * scale, 2_500 * wave * scale, 250 * wave * scale, 50 * wave * scale, wave, 0),
      };
    });
  };

  const makeRangeSummary = (mult, days = 7, provider = "all") => {
    const daily = makeCalendarDaily(days, 1);
    const bySource = {};
    for (const [id, model] of [["workbuddy", "hy4dev"], ["doubaowork", "doubao-model-38"], ["dsh", "deepseek-flash"], ["opencode", "opencode-go/deepseek-v4.1-flash"]]) {
      const sum = (key) => daily.reduce((n, day) => n + day[id][key], 0);
      const totals = makeTotals(sum("input_tokens"), sum("cached_input_tokens"), sum("output_tokens"), 0, sum("turns"), 0);
      bySource[id] = totals;
      if (provider === id) {
        return {
          [id]: totals, totals,
          models: [{ source: id, model, totals }],
          daily: daily.map(day => ({ ...day, totals: day[id], total_tokens: day[id].total_tokens })),
        };
      }
    }
    return makeCombinedSummary(mult, bySource, daily);
  };

  const makeCombinedSummary = (mult, bySource, daily) => ({
    totals: makeTotals(120_000 * mult, 980_000 * mult, 45_000 * mult, 12_000 * mult, 48 * mult, 6 * mult),
    antigravity: makeTotals(60_000 * mult, 520_000 * mult, 22_000 * mult, 6_000 * mult, 20 * mult, 2 * mult),
    gemini: makeTotals(0, 0, 0, 0, 0, 0),
    codex: makeTotals(30_000 * mult, 240_000 * mult, 12_000 * mult, 3_000 * mult, 14 * mult, 2 * mult),
    claude: makeTotals(20_000 * mult, 160_000 * mult, 8_000 * mult, 2_000 * mult, 10 * mult, 1 * mult),
    grok: makeTotals(5_000 * mult, 30_000 * mult, 1_500 * mult, 500 * mult, 2 * mult, 1 * mult),
    kimi: makeTotals(3_000 * mult, 20_000 * mult, 1_000 * mult, 300 * mult, 1 * mult, 0),
    minimax: makeTotals(2_000 * mult, 10_000 * mult, 500 * mult, 200 * mult, 1 * mult, 0),
    codebuddy: makeTotals(0, 0, 0, 0, 0, 0),
    qoder: makeTotals(4_000 * mult, 18_000 * mult, 1_200 * mult, 300 * mult, 3 * mult, 0),
    trae: makeTotals(3_500 * mult, 14_000 * mult, 1_100 * mult, 400 * mult, 2 * mult, 0),
    ...bySource,
    commandcode: makeTotals(2_500 * mult, 9_000 * mult, 900 * mult, 150 * mult, 2 * mult, 0),
    models: [
      {
        model: "Gemini 4 Neon (High)",
        source: "antigravity",
        totals: makeTotals(60_000 * mult, 520_000 * mult, 22_000 * mult, 6_000 * mult, 20 * mult, 2 * mult),
      },
      {
        model: "gpt-5.4-codex",
        source: "codex",
        totals: makeTotals(30_000 * mult, 240_000 * mult, 12_000 * mult, 3_000 * mult, 14 * mult, 2 * mult),
      },
      {
        model: "claude-opus-4-6",
        source: "claude",
        totals: makeTotals(20_000 * mult, 160_000 * mult, 8_000 * mult, 2_000 * mult, 10 * mult, 1 * mult),
      },
      {
        model: "qwen3-coder-plus",
        source: "qoder",
        totals: makeTotals(4_000 * mult, 18_000 * mult, 1_200 * mult, 300 * mult, 3 * mult, 0),
      },
      {
        model: "doubao-seed-code",
        source: "trae",
        totals: makeTotals(3_500 * mult, 14_000 * mult, 1_100 * mult, 400 * mult, 2 * mult, 0),
      },
      {
        model: "claude-sonnet-4-5",
        source: "commandcode",
        totals: makeTotals(2_500 * mult, 9_000 * mult, 900 * mult, 150 * mult, 2 * mult, 0),
      },
      {
        model: "deepseek-flash",
        source: "dsh",
        totals: bySource.dsh,
      },
    ],
    daily,
  });

  const makeTokenReport = (providerFilter = "all") => ({
    provider_filter: providerFilter,
    scanned_at: nowIso,
    scan_duration_ms: 14,
    antigravity_sessions: 12,
    gemini_sessions: 0,
    codex_sessions: 8,
    claude_sessions: 6,
    grok_sessions: 2,
    kimi_sessions: 2,
    minimax_sessions: 1,
    codebuddy_sessions: 0,
    qoder_sessions: 4,
    trae_sessions: 3,
    commandcode_sessions: 2,
    dsh_sessions: 8,
    opencode_sessions: 0,
    workbuddy_sessions: 8,
    doubaowork_sessions: 6,
    today: makeRangeSummary(1, 1, providerFilter),
    last_7d: makeRangeSummary(5, 7, providerFilter),
    last_30d: makeRangeSummary(18, 30, providerFilter),
  });

  const makeHeatmapReport = () => {
    const baseNow = new Date(nowMs);
    return {
      schema_version: 10,
      today: todayStr,
      days_scanned: 189,
      scanned_at: nowIso,
      scan_duration_ms: 18,
      daily: Array.from({ length: 189 }, (_, i) => {
        const daysAgo = 188 - i;
        const isOlderThan30d = daysAgo >= 30;
        const d = new Date(baseNow.getFullYear(), baseNow.getMonth(), baseNow.getDate());
        d.setDate(d.getDate() - daysAgo);
        const ds = `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
        const base = (i % 7) + 1;
        const agyTok =
          isOlderThan30d && (emptyOlderSet.has("all") || emptyOlderSet.has("antigravity"))
            ? zeroTok()
            : makeTotals(8_000 * base, 70_000 * base, 3_200 * base, 800 * base, 4 * base, 1);
        const codexTok =
          isOlderThan30d && (emptyOlderSet.has("all") || emptyOlderSet.has("codex"))
            ? zeroTok()
            : makeTotals(4_000 * base, 30_000 * base, 1_800 * base, 400 * base, 2 * base, 1);
        const claudeTok =
          isOlderThan30d && (emptyOlderSet.has("all") || emptyOlderSet.has("claude"))
            ? zeroTok()
            : makeTotals(3_000 * base, 20_000 * base, 1_000 * base, 300 * base, 1 * base, 0);
        const qoderTok = makeTotals(1_000 * base, 4_000 * base, 400 * base, 100 * base, 1 * base, 0);
        const traeTok = makeTotals(900 * base, 3_500 * base, 350 * base, 120 * base, 1 * base, 0);
        const ccTok = makeTotals(700 * base, 2_500 * base, 250 * base, 50 * base, 1 * base, 0);
        const tot = makeTotals(
          agyTok.input_tokens + codexTok.input_tokens + claudeTok.input_tokens,
          agyTok.cached_input_tokens + codexTok.cached_input_tokens + claudeTok.cached_input_tokens,
          agyTok.output_tokens + codexTok.output_tokens + claudeTok.output_tokens,
          agyTok.reasoning_tokens + codexTok.reasoning_tokens + claudeTok.reasoning_tokens,
          agyTok.turns + codexTok.turns + claudeTok.turns,
          agyTok.sessions + codexTok.sessions + claudeTok.sessions,
        );
        return {
          date: ds,
          totals: tot,
          antigravity: agyTok,
          gemini: zeroTok(),
          codex: codexTok,
          claude: claudeTok,
          grok: zeroTok(),
          kimi: zeroTok(),
          minimax: zeroTok(),
          codebuddy: zeroTok(),
          qoder: qoderTok,
          trae: traeTok,
          commandcode: ccTok,
          workbuddy: makeTotals(1000, 2000, 200, 0, 1, 0),
          doubaowork: makeTotals(321, 0, 0, 0, 1, 0),
          dsh: makeTotals(800 * base, 500 * base, 200 * base, 0, base, 0),
          opencode: zeroTok(),
        };
      }),
      models_30d: makeRangeSummary(18, 30).models,
      models_90d: makeRangeSummary(40, 90).models,
      models_180d: makeRangeSummary(82, 180).models,
    };
  };

  // Generate 75 realistic request log rows across two recent hour buckets so
  // pagination (50 + 25), bucket drilldown, and anomaly presets are all exercised.
  const hourNowStart = Math.floor(nowMs / 3_600_000) * 3_600_000;
  const bucketKeyOf = (ts) => {
    const d = new Date(ts);
    return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:00`;
  };
  const allReqRows = Array.from({ length: 75 }, (_, idx) => {
    const inPrevHour = idx >= 45;
    const ts = inPrevHour
      ? hourNowStart - 1_200_000 - (idx - 45) * 15_000
      : hourNowStart + 1_800_000 - idx * 20_000;
    const isSlow = idx % 5 === 0;
    const isClaude = idx % 3 === 1;
    const isCodex = idx % 3 === 2;
    const provider = isClaude ? "claude" : isCodex ? "codex" : "antigravity";
    const model = isClaude
      ? "claude-opus-4-6"
      : isCodex
        ? "gpt-5.4-codex"
        : "Gemini 4 Neon (High)";
    const isBufferedTool = idx === 1;
    const ttft = isBufferedTool ? null : isSlow ? 4200 : 780;
    const decodeTps = isBufferedTool ? null : isSlow ? 52.0 : 148.0;
    const out = isBufferedTool ? 2901 : idx % 7 === 0 ? 4800 : 620;
    const reas = isBufferedTool ? 400 : 120;
    const gen = out + reas;
    const decodeMs = decodeTps ? Math.round((gen / decodeTps) * 1000) : null;
    const latencyMs = isBufferedTool ? 17341 : (ttft || 0) + (decodeMs || 6000);
    const e2eTps = Math.round(((gen * 1000) / latencyMs) * 10) / 10;
    const input = isSlow ? 850 : 120;
    const cached = isSlow ? 150 : 980;
    const timingPrecision = provider === "antigravity" || isBufferedTool ? "exact" : "estimated";
    return {
      request_id: `req-${String(1000 - idx).padStart(4, "0")}`,
      provider: isBufferedTool ? "antigravity" : provider,
      source: isBufferedTool ? "antigravity" : provider,
      model: isBufferedTool ? "Gemini 4 Neon (XHigh)" : model,
      ts_ms: ts,
      input_tokens: input,
      cached_input_tokens: cached,
      output_tokens: out,
      reasoning_tokens: reas,
      total_tokens: input + cached + gen,
      latency_ms: latencyMs,
      ttft_ms: ttft,
      decode_ms: timingPrecision === "exact" ? decodeMs : null,
      decode_tps: timingPrecision === "exact" ? decodeTps : null,
      e2e_tps: e2eTps,
      timing_precision: timingPrecision,
      model_calls: 1,
      cache_hit_rate: (cached / (input + cached)) * 100,
    };
  });

  const buildRequestMetricsReport = (query = {}, cached = false) => {
    const provider = query.provider || "all";
    const speedMode = query.speed_mode === "decode" ? "decode" : "e2e";
    const hidden = new Set(query.hidden_providers || []);
    const modelFilter = query.model || null;
    const bucketKey = query.bucket_key || null;
    const preset = query.preset || null;
    const pageSize = query.page_size != null ? query.page_size : 50;

    const projectRow = (r) => {
      const tps = speedMode === "decode" ? r.decode_tps : r.e2e_tps;
      const tps_precision =
        speedMode === "decode"
          ? r.decode_tps != null
            ? "exact"
            : "none"
          : r.e2e_tps != null
            ? r.timing_precision
            : "none";
      return { ...r, tps, tps_precision };
    };

    const baseFiltered = allReqRows
      .filter((r) => {
        if (hidden.has(r.provider)) return false;
        if (provider !== "all" && r.provider !== provider) return false;
        if (modelFilter && r.model !== modelFilter) return false;
        return true;
      })
      .map(projectRow);

    const curKey = bucketKeyOf(hourNowStart);
    const prevKey = bucketKeyOf(hourNowStart - 3_600_000);
    const curLabel = `${pad(new Date(hourNowStart).getHours())}:00`;
    const prevLabel = `${pad(new Date(hourNowStart - 3_600_000).getHours())}:00`;

    const summarizeItems = (items) => {
      const decodeItems = items.filter((r) => r.decode_tps != null);
      const e2eItems = items.filter((r) => r.e2e_tps != null);
      const decodeTps = decodeItems.length
        ? decodeItems.reduce((a, r) => a + r.decode_tps, 0) / decodeItems.length
        : null;
      const e2eTps = e2eItems.length
        ? e2eItems.reduce((a, r) => a + r.e2e_tps, 0) / e2eItems.length
        : null;
      const activeItems = speedMode === "decode" ? decodeItems : e2eItems;
      const exactN =
        speedMode === "decode"
          ? decodeItems.length
          : e2eItems.filter((r) => r.timing_precision === "exact").length;
      const estN =
        speedMode === "decode"
          ? 0
          : e2eItems.filter((r) => r.timing_precision === "estimated").length;
      const tpsPrecision =
        exactN > 0 && estN > 0
          ? "mixed"
          : exactN > 0
            ? "exact"
            : estN > 0
              ? "estimated"
              : "none";
      const ttftItems = items.filter((r) => r.ttft_ms != null);
      const ttftAvg = ttftItems.length
        ? Math.round(ttftItems.reduce((a, r) => a + r.ttft_ms, 0) / ttftItems.length)
        : null;
      const visOut = items.reduce((a, r) => a + r.output_tokens, 0);
      const reasOut = items.reduce((a, r) => a + r.reasoning_tokens, 0);
      const recent15 = activeItems.filter((r) => r.ts_ms >= nowMs - 15 * 60 * 1000);
      let recentTps = null;
      let recentSamples = 0;
      let recentWindow = "";
      if (recent15.length > 0 && recent15.length < activeItems.length) {
        recentTps = recent15.reduce((a, r) => a + r.tps, 0) / recent15.length;
        recentSamples = recent15.length;
        recentWindow = "15m";
      } else if (recent15.length === 0 && activeItems.length > 20) {
        const last20 = activeItems.slice(0, 20);
        recentTps = last20.reduce((a, r) => a + r.tps, 0) / last20.length;
        recentSamples = 20;
        recentWindow = "last20";
      }
      return {
        speed_mode: speedMode,
        total_requests: items.length,
        timed_requests: items.length,
        speed_samples: activeItems.length,
        exact_speed_samples: exactN,
        estimated_speed_samples: estN,
        tps: speedMode === "decode" ? decodeTps : e2eTps,
        tps_precision: tpsPrecision,
        exact_tps: decodeTps,
        estimated_tps: e2eTps,
        decode_tps: decodeTps,
        decode_speed_samples: decodeItems.length,
        e2e_tps: e2eTps,
        e2e_speed_samples: e2eItems.length,
        recent_tps: recentTps,
        recent_samples: recentSamples,
        recent_window: recentWindow,
        ttft_samples: ttftItems.length,
        exact_ttft_samples: ttftItems.filter((r) => r.timing_precision === "exact").length,
        estimated_ttft_samples: ttftItems.filter((r) => r.timing_precision === "estimated").length,
        ttft_p50_ms: ttftAvg,
        ttft_p95_ms: ttftAvg ? ttftAvg + 1200 : null,
        ttft_precision: ttftItems.length ? "mixed" : "none",
        latency_p50_ms: items.length ? Math.round(items.reduce((a, r) => a + r.latency_ms, 0) / items.length) : null,
        latency_precision: tpsPrecision,
        total_output_tokens: visOut + reasOut,
        visible_output_tokens: visOut,
        reasoning_tokens: reasOut,
        cache_hit_rate: 84.0,
      };
    };

    const summarizeBucket = (key, label) => {
      const items = baseFiltered.filter((r) => bucketKeyOf(r.ts_ms) === key);
      const s = summarizeItems(items);
      return {
        key,
        label,
        requests: s.total_requests,
        speed_samples: s.speed_samples,
        exact_speed_samples: s.exact_speed_samples,
        estimated_speed_samples: s.estimated_speed_samples,
        output_tokens: s.total_output_tokens,
        tps: s.tps,
        tps_precision: s.tps_precision,
        ttft_samples: s.ttft_samples,
        ttft_p50_ms: s.ttft_p50_ms,
        ttft_precision: s.ttft_precision,
      };
    };

    const buckets = [
      summarizeBucket(prevKey, prevLabel),
      summarizeBucket(curKey, curLabel),
    ];

    let filtered = baseFiltered;
    if (bucketKey) {
      filtered = filtered.filter((r) => bucketKeyOf(r.ts_ms) === bucketKey);
    }
    if (preset === "slow_ttft") {
      filtered = filtered.filter((r) => r.ttft_ms != null && r.ttft_ms >= 3000);
    } else if (preset === "slow_speed") {
      const thr = speedMode === "decode" ? 60 : 35;
      filtered = filtered.filter((r) => r.tps != null && r.tps < thr);
    } else if (preset === "large_output") {
      filtered = filtered.filter((r) => r.output_tokens + r.reasoning_tokens >= 4000);
    } else if (preset === "low_cache") {
      filtered = filtered.filter((r) => r.cache_hit_rate < 50);
    }

    const totalRows = filtered.length;
    let slice = filtered;
    if (query.cursor_ts_ms != null && query.cursor_request_id) {
      slice = filtered.filter(
        (r) =>
          r.ts_ms < query.cursor_ts_ms ||
          (r.ts_ms === query.cursor_ts_ms && r.request_id < query.cursor_request_id),
      );
    } else if (query.offset != null) {
      slice = filtered.slice(query.offset);
    } else if (query.page) {
      slice = filtered.slice(query.page * pageSize);
    }
    const rows = pageSize === 0 ? [] : slice.slice(0, pageSize);
    const hasMore = pageSize > 0 && slice.length > pageSize;
    const last = rows[rows.length - 1];

    const modelsMap = new Map();
    for (const raw of allReqRows) {
      if (hidden.has(raw.provider)) continue;
      if (provider !== "all" && raw.provider !== provider) continue;
      const r = projectRow(raw);
      const mk = `${r.source}|${r.model}`;
      if (!modelsMap.has(mk)) {
        modelsMap.set(mk, []);
      }
      modelsMap.get(mk).push(r);
    }
    const models = Array.from(modelsMap.values()).map((items) => {
      const first = items[0];
      const s = summarizeItems(items);
      return {
        provider: first.provider,
        source: first.source,
        model: first.model,
        requests: s.total_requests,
        output_tokens: s.total_output_tokens,
        visible_output_tokens: s.visible_output_tokens,
        reasoning_tokens: s.reasoning_tokens,
        speed_samples: s.speed_samples,
        exact_speed_samples: s.exact_speed_samples,
        estimated_speed_samples: s.estimated_speed_samples,
        tps: s.tps,
        estimated_tps: s.e2e_tps,
        decode_tps: s.decode_tps,
        decode_samples: s.decode_speed_samples,
        e2e_tps: s.e2e_tps,
        e2e_samples: s.e2e_speed_samples,
        tps_precision: s.tps_precision,
        ttft_samples: s.ttft_samples,
        ttft_p50_ms: s.ttft_p50_ms,
        ttft_p95_ms: s.ttft_p95_ms,
        ttft_precision: s.ttft_precision,
        latency_p50_ms: s.latency_p50_ms,
        latency_precision: s.latency_precision,
      };
    });

    const summary = !query.rows_only || query.include_summary ? summarizeItems(filtered) : {};

    return {
      scanned_at: nowIso,
      scan_duration_ms: cached ? 3 : 19,
      cached,
      provider,
      range: query.range || "24h",
      speed_mode: speedMode,
      model_filter: modelFilter,
      bucket_key: bucketKey,
      preset,
      summary,
      buckets: query.rows_only ? [] : buckets,
      models: query.rows_only ? [] : models,
      page: query.page || 0,
      page_size: pageSize,
      total_rows: totalRows,
      has_more: hasMore,
      next_cursor_ts_ms: hasMore && last ? last.ts_ms : null,
      next_cursor_request_id: hasMore && last ? last.request_id : null,
      rows,
    };
  };

  const listeners = new Map();
  const emit = (event, payload) => {
    const fns = listeners.get(event) || [];
    for (const fn of fns) fn({ event, payload });
  };

  const getResolvedTheme = () => (settings.theme === "dark" ? "dark" : "light");

  // Use each smart tier's lower bound so the mock deadline is deterministic.
  const nextRefreshAt = () => {
    if (settings.refresh_mode === "manual") return null;
    const minutes = settings.refresh_mode === "fixed"
      ? settings.refresh_interval_minutes
      : { rapid: 2, quick: 5, active: 12, balanced: 20, relaxed: 40 }[settings.random_refresh_tier];
    return new Date(nowMs + minutes * 60_000).toISOString();
  };

  const accountRuntime = new Map();
  if (opts.accountRuntime && typeof opts.accountRuntime === "object") {
    for (const [id, rt] of Object.entries(opts.accountRuntime)) {
      accountRuntime.set(id, rt || {});
    }
  }
  const buildAccountsMap = () => {
    const list = Array.isArray(settings.accounts) ? settings.accounts : [];
    const out = {};
    for (const acc of list) {
      const rt = accountRuntime.get(acc.id) || {};
      const providerSnap = providers[acc.provider]?.snapshot || null;
      const snap =
        rt.snapshot !== undefined
          ? rt.snapshot
          : providerSnap
            ? { ...providerSnap, provider: acc.provider, account: `${acc.label || acc.id}@demo.dev` }
            : null;
      out[acc.id] = {
        id: acc.id,
        provider: acc.provider,
        label: acc.label || "",
        config_dir: acc.config_dir || "",
        enabled: acc.enabled !== false,
        main: !!acc.main,
        snapshot: snap,
        refreshing: !!rt.refreshing,
        last_error: rt.last_error || null,
        last_attempt_at: rt.last_attempt_at || null,
      };
    }
    return out;
  };

  const getAppState = () => ({
    active_provider: settings.active_provider,
    providers,
    accounts: buildAccountsMap(),
    snapshot: providers[settings.active_provider]?.snapshot || null,
    settings: { ...settings, hidden_providers: [...settings.hidden_providers] },
    resolved_language: settings.language === "en" ? "en" : "zh",
    resolved_theme: getResolvedTheme(),
    reduce_transparency: !!opts.reduceTransparency,
    refreshing: false,
    last_error: null,
    cooldown_remaining_secs: null,
    agy_detected_path: providers.antigravity?.detected_path || null,
    next_refresh_at: nextRefreshAt(),
    accounts_next_refresh_at:
      settings.accounts_auto_refresh_minutes === 0
        ? null
        : opts.accountsNextRefreshAt || null,
    refresh_gradient_level: 0,
    launch_at_login: launchAtLogin,
    tray_available: opts.trayAvailable !== false,
  });

  const buildTrayPanelState = () => {
    if (opts.trayPanelState && typeof opts.trayPanelState === "object") {
      const rawMode = opts.trayPanelState.height_mode;
      const heightMode =
        rawMode === "auto" || rawMode === "fixed"
          ? rawMode
          : settings.tray_panel_height_mode === "fixed"
            ? "fixed"
            : "auto";
      return {
        ...opts.trayPanelState,
        language: settings.language === "en" ? "en" : "zh",
        theme: settings.theme,
        resolved_theme: getResolvedTheme(),
        frosted: settings.frosted_glass !== false,
        height_mode: heightMode,
        max_height:
          typeof opts.trayPanelState.max_height === "number"
            ? opts.trayPanelState.max_height
            : heightMode === "fixed"
              ? 620
              : Number(opts.trayPanelMaxHeight) || 900,
      };
    }
    const accountsMap = buildAccountsMap();
    const list = Object.values(accountsMap).map((a) => {
      const snap = a.snapshot;
      let weekly = null;
      let five = null;
      let balance = null;
      if (snap) {
        balance = snap.balance || null;
        const groups = Array.isArray(snap.groups) ? snap.groups : [];
        const primary = groups[0] || null;
        if (primary) {
          if (primary.weekly && primary.weekly.remaining_percent != null) {
            weekly = {
              remaining_percent: primary.weekly.remaining_percent,
              resets_in: primary.weekly.resets_in || null,
            };
          }
          if (primary.five_hour && primary.five_hour.remaining_percent != null) {
            five = {
              remaining_percent: primary.five_hour.remaining_percent,
              resets_in: primary.five_hour.resets_in || null,
            };
          }
        }
      }
      return {
        id: a.id,
        provider: a.provider,
        label: a.label,
        config_dir: a.config_dir,
        enabled: a.enabled,
        main: a.main,
        refreshing: a.refreshing,
        last_error: a.last_error,
        last_attempt_at: a.last_attempt_at,
        fetched_at: snap ? snap.fetched_at : null,
        weekly,
        five_hour: five,
        balance,
      };
    });
    const autoMins = settings.accounts_auto_refresh_minutes ?? 30;
    return {
      seq: 1,
      language: settings.language === "en" ? "en" : "zh",
      theme: settings.theme,
      resolved_theme: getResolvedTheme(),
      frosted: settings.frosted_glass !== false,
      updated_at: nowIso,
      next_refresh_at:
        autoMins > 0
          ? new Date(nowMs + Math.max(1, autoMins) * 60000).toISOString()
          : null,
      auto_refresh_minutes: autoMins,
      height_mode: settings.tray_panel_height_mode === "fixed" ? "fixed" : "auto",
      max_height:
        settings.tray_panel_height_mode === "fixed"
          ? 620
          : Number(opts.trayPanelMaxHeight) || 900,
      today_tokens: 1_157_000,
      today_tokens_formatted: "1.16M",
      today_turns: 48,
      today_cache_hit_percent: 89.1,
      today_cache_hit_formatted: "89.1%",
      accounts: list,
    };
  };

  window.__VIBEBAR_E2E_LOG__ = [];
  window.__VIBEBAR_E2E_EMIT_TRAY_PANEL__ = (payload) => {
    emit("tray-panel-update", payload);
  };
  window.__VIBEBAR_E2E_SET_TRAY__ = (available) => {
    opts.trayAvailable = available;
    emit("quota-state-updated", getAppState());
  };
  window.__VIBEBAR_E2E_INSTALL_PROVIDER__ = (pid) => {
    if (!providers[pid]) return;
    providers[pid].detected_path = `/usr/local/bin/${pid === "antigravity" ? "agy" : pid}`;
    providers[pid].snapshot = makeProviderSnapshot(
      pid,
      "AI Ultra",
      78,
      84,
      pid === "antigravity" ? "Gemini 4" : pid,
      pid === "antigravity" ? ["Gemini 4 Neon (High)"] : [`${pid}-default`],
    );
  };

  window.__VIBEBAR_E2E_EMIT_QUOTA_ALERT__ = (payload) => {
    emit("quota-alert", payload);
  };

  window.__VIBEBAR_E2E_EMIT_PROVIDER_PATCH__ = (pid, patch) => {
    if (providers[pid] && patch && typeof patch === "object") {
      Object.assign(providers[pid], patch);
    }
    const next = getAppState();
    emit("quota-state-updated", next);
    return next;
  };

  window.__TAURI__ = {
    core: {
      invoke: async (cmd, args = {}) => {
        window.__VIBEBAR_E2E_LOG__.push({ cmd, args });
        switch (cmd) {
          case "get_state":
            return getAppState();
          case "set_active_provider":
            if (args.provider && providers[args.provider]) {
              settings.active_provider = args.provider;
            }
            return getAppState();
          case "update_settings": {
            const patch = args.patch || args.settings || (() => {
              const { patch: _p, settings: _s, ...rest } = args || {};
              return rest;
            })();
            Object.assign(settings, patch);
            const next = getAppState();
            emit("state-updated", next);
            emit("quota-state-updated", next);
            emit("tray-panel-update", buildTrayPanelState());
            return next;
          }
          case "discover_accounts":
            return Array.isArray(opts.discoveredAccounts) ? opts.discoveredAccounts : [];
          case "get_accounts_root":
            return opts.accountsRoot || "/Users/demo/Library/Application Support/frostgauge/accounts";
          case "create_managed_account_dir": {
            const provider = String(args.provider || "claude").toLowerCase();
            const name = String(args.name || "").trim();
            if (!name) throw new Error("Account name is required");
            const slug =
              name
                .toLowerCase()
                .replace(/[^a-z0-9]+/g, "-")
                .replace(/^-+|-+$/g, "") || "account";
            const root = opts.accountsRoot || "/Users/demo/Library/Application Support/frostgauge/accounts";
            return { config_dir: `${root}/${provider}/${slug}`, label: name };
          }
          case "login_account":
            return getAppState();
          case "refresh_account": {
            const id = args.accountId;
            if (id) {
              accountRuntime.set(id, {
                snapshot: undefined,
                refreshing: false,
                last_error: null,
                last_attempt_at: nowIso,
              });
            }
            const next = getAppState();
            emit("quota-state-updated", next);
            return next;
          }
          case "get_launch_at_login":
            return launchAtLogin;
          case "set_launch_at_login":
            launchAtLogin = !!args.enabled;
            return launchAtLogin;
          case "get_cached_token_usage":
          case "get_local_token_usage":
            return makeTokenReport(args.provider || "all");
          case "get_token_usage_range": {
            const days = Number(args.days) || 180;
            return {
              provider_filter: args.provider || "all",
              days,
              scanned_at: nowIso,
              scan_duration_ms: 16,
              summary: makeRangeSummary(82, days, args.provider),
            };
          }
          case "get_cached_heatmap_usage":
          case "get_heatmap_token_usage":
            return makeHeatmapReport();
          case "inspect_cli_session_retention":
            return Array.isArray(opts.cliRetentionList)
              ? opts.cliRetentionList
              : [
                  {
                    id: "claude",
                    provider_id: "claude",
                    label: "Claude Code",
                    installed_or_present: !missingSet.has("claude"),
                    settings_path: "/Users/demo/.claude/settings.json",
                    display_path: "~/.claude/settings.json",
                    settings_exists: true,
                    status: "limited_default",
                    effective_days: 30,
                    needs_attention: !missingSet.has("claude"),
                    config_key: "cleanupPeriodDays",
                    snippet_json: '{\n  "cleanupPeriodDays": 180\n}',
                    cli_command: null,
                  },
                  {
                    id: "gemini",
                    provider_id: "antigravity",
                    label: "Gemini CLI",
                    installed_or_present: false,
                    settings_path: "/Users/demo/.gemini/settings.json",
                    display_path: "~/.gemini/settings.json",
                    settings_exists: false,
                    status: "limited_default",
                    effective_days: 30,
                    needs_attention: false,
                    config_key: "general.sessionRetention",
                    snippet_json:
                      '{\n  "general": {\n    "sessionRetention": {\n      "enabled": true,\n      "maxAge": "180d"\n    }\n  }\n}',
                    cli_command: null,
                  },
                  {
                    id: "codebuddy",
                    provider_id: "codebuddy",
                    label: "CodeBuddy CLI",
                    installed_or_present: !missingSet.has("codebuddy"),
                    settings_path: "/Users/demo/.codebuddy/settings.json",
                    display_path: "~/.codebuddy/settings.json",
                    settings_exists: false,
                    status: "limited_default",
                    effective_days: 30,
                    needs_attention: !missingSet.has("codebuddy"),
                    config_key: "cleanupPeriodDays",
                    snippet_json: '{\n  "cleanupPeriodDays": 180\n}',
                    cli_command: "codebuddy config set -g cleanupPeriodDays 180",
                  },
                  {
                    id: "qoder",
                    provider_id: "qoder",
                    label: "Qoder CLI",
                    installed_or_present: !missingSet.has("qoder"),
                    settings_path: "/Users/demo/.qoder-cn/settings.json",
                    display_path: "~/.qoder-cn/settings.json",
                    settings_exists: false,
                    status: "unlimited",
                    effective_days: null,
                    needs_attention: false,
                    config_key: "general.sessionRetention",
                    snippet_json:
                      '{\n  "general": {\n    "sessionRetention": {\n      "enabled": false\n    }\n  }\n}',
                    cli_command: null,
                  },
                ];
          case "open_cli_retention_settings":
            return `~/.${args.cliId || "claude"}/settings.json`;
          case "get_cached_request_metrics":
            return buildRequestMetricsReport(args.query || {}, true);
          case "get_request_metrics":
            return buildRequestMetricsReport(args.query || {}, false);
          case "get_update_status":
            if (opts.updateStatus) return opts.updateStatus;
            return makeUpdateStatus();
          case "check_for_updates":
            if (opts.updateCheckResult) return opts.updateCheckResult;
            return makeUpdateStatus({
              status: "available",
              available_version: "0.1.3",
              notes: "Test release notes",
              pub_date: nowIso,
              last_checked_at: nowIso,
            });
          case "download_and_install_update":
            if (opts.updateInstallResult) return opts.updateInstallResult;
            return makeUpdateStatus({
              status: "installing",
              available_version: "0.1.3",
              downloaded_bytes: 4975584,
              total_bytes: 4975584,
              last_checked_at: nowIso,
            });
          case "refresh_quota":
          case "refresh_all_quotas":
            return getAppState();
          case "get_pending_alert":
            return {
              seq: 1,
              language: "zh",
              theme: "dark",
              resolved_theme: "dark",
              is_test: true,
              items: [
                {
                  id: "antigravity:gemini:weekly",
                  provider: "antigravity",
                  group_name: "Gemini 4",
                  group_short_name: "Gemini 4",
                  window: "weekly",
                  remaining_percent: 8,
                  threshold_percent: 10,
                  severity: "warning",
                  resets_in: "2d 4h",
                },
              ],
            };
          case "show_main_window":
          case "minimize_window":
          case "hide_window":
          case "quit_app":
          case "open_github_repo":
          case "open_release_page":
          case "open_provider_install_page":
          case "copy_png_to_clipboard":
          case "save_share_png":
          case "test_quota_alert":
          case "get_tray_panel_state":
            return buildTrayPanelState();
          case "hide_tray_panel":
          case "open_main_from_tray_panel":
          case "refresh_tray_panel_accounts":
          case "resize_tray_panel":
            return null;
          case "show_alert_toast_window":
          case "dismiss_alert_toast":
          case "open_main_from_toast":
            return null;
          case "get_radar_state":
          case "refresh_radar": {
            const enabled = settings.radar_enabled !== false;
            const feed = opts.radarFeed || {
              schema_version: 1,
              generated_at: nowIso,
              sources: [
                { id: "codex-reset", name: "codex-reset.com", url: "https://codex-reset.com/", ok: true },
                { id: "claude-resets", name: "claude-resets.com", url: "https://claude-resets.com/", ok: true },
              ],
              forecasts: [
                {
                  provider: "codex",
                  prob_24h: 14,
                  prob_48h: 28,
                  confidence: "medium",
                  last_reset_at: new Date(nowMs - 2 * 3600000).toISOString(),
                  median_days: 1.1,
                  accelerating: true,
                  time_window: "10 PM - 1 AM UTC",
                  source_name: "codex-reset.com",
                  source_url: "https://codex-reset.com/",
                },
              ],
              provider_status: [
                { provider: "codex", indicator: "none", description: "All Systems Operational", updated_at: nowIso, source_url: "https://status.openai.com/" },
                { provider: "claude", indicator: "none", description: "All Systems Operational", updated_at: nowIso, source_url: "https://status.claude.com/" },
                { provider: "grok", indicator: "minor", description: "Degraded latency", updated_at: nowIso, source_url: "https://status.x.ai/" },
              ],
              items: [
                {
                  id: "r1",
                  source_id: "codex-reset",
                  category: "reset",
                  provider: "codex",
                  kind: "reset",
                  title: "Official Codex reset announcement",
                  summary: "Shipping a global reset by 4pm PST.",
                  published_at: new Date(nowMs - 2 * 3600000).toISOString(),
                  usable_until: null,
                  scope: "Plus / Pro",
                  url: "https://codex-reset.com/",
                  source_name: "codex-reset.com",
                  source_url: "https://codex-reset.com/",
                  trust: "community",
                },
                {
                  id: "r2",
                  source_id: "claude-resets",
                  category: "reset",
                  provider: "claude",
                  kind: "policy",
                  title: "Claude holiday 2x usage promotion",
                  summary: "Usage counts at half rate until Jan 3.",
                  published_at: new Date(nowMs - 20 * 3600000).toISOString(),
                  usable_until: new Date(nowMs + 5 * 86400000).toISOString(),
                  scope: "Pro, Max, Ultra",
                  url: "https://claude-resets.com/",
                  source_name: "claude-resets.com",
                  source_url: "https://claude-resets.com/",
                  trust: "community",
                },
                {
                  id: "m1",
                  source_id: "models-dev",
                  category: "release",
                  provider: "antigravity",
                  kind: "model",
                  title: "Gemini Demo Ultra",
                  summary: "1M ctx · $2/$10 per 1M",
                  published_at: new Date(nowMs - 30 * 3600000).toISOString(),
                  usable_until: null,
                  scope: "gemini",
                  url: "https://models.dev/",
                  source_name: "models.dev",
                  source_url: "https://models.dev/",
                  trust: "community",
                },
                {
                  id: "i1",
                  source_id: "status-xai",
                  category: "incident",
                  provider: "grok",
                  kind: "incident",
                  title: "Grok latency spike",
                  summary: "Investigating degraded responses.",
                  published_at: new Date(nowMs - 3600000).toISOString(),
                  usable_until: null,
                  scope: null,
                  url: "https://status.x.ai/",
                  source_name: "status.x.ai",
                  source_url: "https://status.x.ai/",
                  trust: "official",
                },
              ],
            };
            const unread = enabled && !opts.radarSeen ? feed.items.length : 0;
            return {
              enabled,
              status: enabled ? "ok" : "disabled",
              last_fetched_at: enabled ? nowIso : null,
              last_error: null,
              last_seen_at: opts.radarSeen ? nowIso : null,
              unread_count: unread,
              feed_url: "https://raw.githubusercontent.com/JQBuilds/FrostGauge/radar-data/radar.json",
              feed,
            };
          }
          case "mark_radar_seen": {
            opts.radarSeen = true;
            return {
              enabled: settings.radar_enabled !== false,
              status: "ok",
              last_fetched_at: nowIso,
              last_error: null,
              last_seen_at: nowIso,
              unread_count: 0,
              feed_url: "https://raw.githubusercontent.com/JQBuilds/FrostGauge/radar-data/radar.json",
              feed: opts.radarFeed || {
                schema_version: 1,
                generated_at: nowIso,
                sources: [],
                forecasts: [],
                provider_status: [],
                items: [],
              },
            };
          }
          case "open_radar_url":
            return null;
          default:
            throw new Error(`Unexpected invoke command in E2E mock: ${cmd}`);
        }
      },
    },
    event: {
      listen: async (event, handler) => {
        if (!listeners.has(event)) listeners.set(event, []);
        listeners.get(event).push(handler);
        return () => {
          const arr = listeners.get(event) || [];
          const idx = arr.indexOf(handler);
          if (idx >= 0) arr.splice(idx, 1);
        };
      },
    },
  };
}

describe("FrostGauge UI Headless Chromium E2E", () => {
  let server;
  let baseUrl;
  let browser;

  before(async () => {
    ({ server, baseUrl } = await startStaticServer(UI_DIR));
    browser = await chromium.launch({ headless: true });
  });

  after(async () => {
    if (browser) await browser.close();
    if (server) await new Promise((r) => server.close(r));
  });

  async function openPage(relPath, viewport = { width: 984, height: 584 }, mockOptions = {}) {
    const context = await browser.newContext({ viewport });
    const page = await context.newPage();
    const errors = [];

    page.on("pageerror", (err) => errors.push(`pageerror: ${err.message}`));
    page.on("console", (msg) => {
      if (msg.type() === "error") {
        errors.push(`console.error: ${msg.text()}`);
      }
    });
    page.on("response", (res) => {
      if (res.status() >= 400 && res.url().startsWith(baseUrl)) {
        errors.push(`HTTP ${res.status()} ${res.url()}`);
      }
    });

    await page.addInitScript(installMockTauriInitScript, mockOptions);
    await page.goto(`${baseUrl}/${relPath}`, { waitUntil: "networkidle" });
    return { context, page, errors };
  }

  async function clickAccountAction(page, accountId, action) {
    await page.click(`#accounts-list [data-account-menu-btn][data-account-id="${accountId}"]`);
    await page.waitForSelector("#account-action-menu:not(.hidden)");
    await page.click(`#account-action-menu [data-account-action="${action}"][data-account-id="${accountId}"]`);
    await page.waitForTimeout(60);
  }

  async function assertNoHorizontalOverflow(page, label) {
    const overflow = await page.evaluate(() => {
      const root = document.documentElement;
      return {
        scrollW: root.scrollWidth,
        clientW: root.clientWidth,
      };
    });
    assert.ok(
      overflow.scrollW <= overflow.clientW + 1,
      `${label}: horizontal overflow detected (${overflow.scrollW} > ${overflow.clientW})`,
    );
  }

  it("renders main workspace, nav order, models speed badges, requests drilldown, share, settings & dark mode cleanly", async () => {
    const { context, page, errors } = await openPage("index.html");
    try {
      // 1. Overview boot & top nav order: overview -> models -> requests -> share
      await page.waitForSelector("#view-overview:not(.hidden)");
      const navOrder = await page.$$eval("#pill-nav .nav-pill", (els) =>
        els.map((el) => el.dataset.view),
      );
      assert.deepEqual(navOrder, ["overview", "models", "requests", "share", "radar"]);
      await assertNoHorizontalOverflow(page, "overview (light)");

      // Switch sidebar provider to Claude Code and verify overview stays healthy
      await page.click("#prov-claude");
      await page.waitForSelector('#prov-claude[aria-selected="true"]');

      // Overview 180D range pill -> monthly capsule bucketing (6-7 clean bars, zero overlap)
      await page.click('#analytics-card .range-btn[data-range="last_180d"]');
      await page.waitForFunction(() => {
        const bars = document.querySelectorAll("#analytics-card .bar-hit");
        return bars.length >= 6 && bars.length <= 7;
      });
      await assertNoHorizontalOverflow(page, "overview 180d (light)");

      // 2. Models view + interactive range switcher (180D -> 7D) + speed micro-badges
      await page.click("#nav-models");
      await page.waitForSelector("#view-models:not(.hidden)");
      await page.waitForSelector("#leaderboard-card .leader-range-pills .range-btn.active[data-range='last_180d']");
      await page.waitForSelector(".model-speed-badge");
      const badge180Text = await page.locator(".model-speed-badge").first().textContent();
      assert.ok(
        badge180Text && badge180Text.includes("30D"),
        `Expected 180D Models speed badge to clarify 30D window, got: ${badge180Text}`,
      );
      await page.click('#leaderboard-card .leader-range-pills .range-btn[data-range="last_7d"]');
      await page.waitForSelector("#leaderboard-card .leader-range-pills .range-btn.active[data-range='last_7d']");
      const badgeCount = await page.locator(".model-speed-badge").count();
      assert.ok(badgeCount > 0, "Expected model speed badges in Models view");
      await assertNoHorizontalOverflow(page, "models (light)");

      // 3. Requests view: default E2E mode, live recent speed, strict Decode mode switch, bucket/preset KPI linkage
      await page.click("#nav-requests");
      await page.waitForSelector("#view-requests:not(.hidden)");
      await page.waitForSelector(".req-kpi-card");
      await page.waitForSelector(".req-table tbody tr");
      await assertNoHorizontalOverflow(page, "requests (light)");

      // Default speed mode is E2E; hero card renders live recent speed cleanly without truncation
      await page.waitForSelector('#req-mode-e2e.active[aria-checked="true"]');
      const initialRowCount = await page.locator(".req-table tbody tr").count();
      assert.equal(initialRowCount, 50, "Expected initial page of 50 request rows");
      const heroLiveText = await page.locator(".req-kpi-card.kpi-hero .req-kpi-live").textContent();
      assert.ok(heroLiveText && heroLiveText.includes("/s"), `Expected live recent speed in hero card, got: ${heroLiveText}`);

      // Verify buffered tool-call row (idx=1) in E2E mode: exact native duration without ≈, — for TTFT
      const bufferedE2eCheck = await page.evaluate(() => {
        const row = document.querySelectorAll(".req-table tbody tr")[1];
        if (!row) return null;
        const cells = row.querySelectorAll("td");
        const speedEl = cells[3]?.querySelector(".req-speed-val");
        return {
          speedText: speedEl?.textContent || "",
          ttftText: (cells[4]?.textContent || "").trim(),
          latText: (cells[5]?.textContent || "").trim(),
          latHasApprox: !!cells[5]?.querySelector(".req-approx"),
        };
      });
      assert.ok(bufferedE2eCheck, "Expected buffered tool-call row at index 1");
      assert.ok(bufferedE2eCheck.speedText.includes("190"), `Expected native E2E speed ~190 tok/s, got ${bufferedE2eCheck.speedText}`);
      assert.equal(bufferedE2eCheck.speedText.includes("≈"), false, "Native-timed E2E row must not carry ≈");
      assert.equal(bufferedE2eCheck.ttftText, "—", "Pure buffered tool-call row should show — for TTFT");
      assert.equal(bufferedE2eCheck.latHasApprox, false, "Exact native duration must NOT show ≈");
      assert.ok(bufferedE2eCheck.latText.includes("17.3s"), `Expected exact duration 17.3s, got ${bufferedE2eCheck.latText}`);

      // Switch to Stream Decode mode: buffered tool-call row (idx=1) MUST show "—" (zero E2E leakage!)
      await page.click("#req-mode-decode");
      await page.waitForSelector('#req-mode-decode.active[aria-checked="true"]');
      await page.waitForFunction(() => {
        const row = document.querySelectorAll(".req-table tbody tr")[1];
        return row && (row.querySelectorAll("td")[3]?.textContent || "").trim() === "—";
      });
      // Switch to Claude in Decode mode -> shows 1-click "Switch to End-to-End" hint bar and recovers smoothly
      await page.click('.share-seg-btn[data-req-scope="claude"]');
      await page.waitForSelector(".req-mode-hint-bar [data-req-switch-e2e]");
      await page.click(".req-mode-hint-bar [data-req-switch-e2e]");
      await page.waitForSelector('#req-mode-e2e.active[aria-checked="true"]');
      await page.click("#req-scope-all");
      await page.waitForFunction(() => document.querySelectorAll(".req-table tbody tr").length === 50);

      // Load more via keyset cursor
      await page.click(".req-page-btn");
      await page.waitForFunction(
        () => document.querySelectorAll(".req-table tbody tr").length === 75,
      );

      // Click a trend chart column to drill down by bucket_key -> verifies BOTH rows AND top-left KPI update!
      const totalReqsBeforeBucket = await page.locator(".req-kpi-card.kpi-wide .req-wide-val").first().textContent();
      await page.locator(".req-chart-hit").first().click();
      await page.waitForSelector(".req-bucket-chip");
      await page.waitForSelector(".req-kpi-card.kpi-hero .req-kpi-slice-tag");
      const totalReqsInBucket = await page.locator(".req-kpi-card.kpi-wide .req-wide-val").first().textContent();
      assert.notEqual(totalReqsInBucket, totalReqsBeforeBucket, "Expected bucket drilldown to update KPI request count");
      const bucketRows = await page.locator(".req-table tbody tr").count();
      assert.ok(bucketRows > 0 && bucketRows < 75, `Expected bucket filter to narrow rows (got ${bucketRows})`);
      await page.click(".req-bucket-chip");
      await page.waitForFunction(() => !document.querySelector(".req-bucket-chip"));
      await page.waitForFunction(() => !document.querySelector(".req-kpi-card.kpi-hero .req-kpi-slice-tag"));

      // Click anomaly preset (slow_ttft) and verify BOTH rows AND KPI narrow, then reset to all
      await page.click('.req-chip-btn[data-req-preset="slow_ttft"]');
      await page.waitForFunction(
        () => document.querySelectorAll(".req-table tbody tr").length === 15,
      );
      await page.waitForSelector(".req-kpi-card.kpi-hero .req-kpi-slice-tag");
      const slowReqsKpi = await page.locator(".req-kpi-card.kpi-wide .req-wide-val").first().textContent();
      assert.equal(slowReqsKpi?.trim(), "15", "Expected preset filter to update KPI count to 15");
      await page.click('.req-chip-btn[data-req-preset="all"]');
      await page.waitForFunction(
        () => document.querySelectorAll(".req-table tbody tr").length === 50,
      );

      // Switch to Models speed breakdown table & back to Logs
      await page.click('.req-mini-seg-btn[data-req-subtab="models"]');
      await page.waitForSelector(".req-table tbody tr");
      await page.click('.req-mini-seg-btn[data-req-subtab="logs"]');

      // Switch CLI scope pill (claude) & range (7d)
      await page.click('.share-seg-btn[data-req-scope="claude"]');
      await page.click('#req-range-7d');
      await page.waitForSelector(".req-table tbody tr");
      await page.click('#req-scope-all');
      await page.click('#req-range-24h');

      // 4. Share Studio renders canvas (30D, 90D, 180D) + crisp bottom-left GitHub logo & URL
      await page.click("#nav-share");
      await page.waitForSelector("#view-share:not(.hidden)");
      await page.waitForFunction(() => {
        const c = document.getElementById("share-canvas");
        return c && c.width > 0 && c.height > 0;
      });
      await page.click("#share-range-180d");
      await page.waitForSelector('#share-range-180d.active[aria-checked="true"]');
      const share180Audit = await page.evaluate(() => {
        const c = document.getElementById("share-canvas");
        const ctx = c.getContext("2d");
        // Verify 26-week 180D model + export PNG works in both light & dark themes
        const pngLight = window.VibeBarShareCard.exportPngDataUrl({
          report: {
            today: "2026-12-09",
            days_scanned: 189,
            daily: [],
            models_30d: [],
            models_90d: [],
            models_180d: [],
          },
          scope: "all",
          range: "180d",
          theme: "alabaster",
          lang: "zh",
        });
        const model180 = window.VibeBarShareCard.buildShareModel(
          { today: "2026-12-09", daily: [] },
          "all",
          "180d",
        );
        // Sample pixels inside bottom-left GitHub footer pill (logical x=74..280, y=545..561 -> 2x)
        const img = ctx.getImageData(148, 1090, 400, 32).data;
        let darkInkPixels = 0;
        for (let i = 0; i < img.length; i += 4) {
          const lum = 0.2126 * img[i] + 0.7152 * img[i + 1] + 0.0722 * img[i + 2];
          if (lum < 110) darkInkPixels++;
        }
        return {
          cols: model180.cols,
          pngOk: pngLight.startsWith("data:image/png;base64,") && pngLight.length > 5000,
          darkInkPixels,
        };
      });
      assert.equal(share180Audit.cols, 26, "Expected 180D share heatmap to span 26 ISO weeks");
      assert.equal(share180Audit.pngOk, true, "Expected 180D share card PNG export to succeed");
      assert.ok(
        share180Audit.darkInkPixels > 120,
        `Expected high-contrast GitHub logo + URL pixels in bottom-left footer (got ${share180Audit.darkInkPixels})`,
      );
      await assertNoHorizontalOverflow(page, "share 180d (light)");

      // Compact min-window (720x440) zero-clipping guard across Share, Overview & Models
      await page.setViewportSize({ width: 720, height: 440 });
      await page.waitForTimeout(80);
      const shareRailClipped = await page.evaluate(() => {
        const rail = document.querySelector(".share-rail");
        const railRect = rail.getBoundingClientRect();
        // `#share-scope-seg` intentionally scrolls horizontally across 14 sources when narrow,
        // while the scope container itself and every range / theme / copy / save control must stay unclipped.
        const items = [
          document.querySelector("#share-scope-seg"),
          ...document.querySelectorAll(
            "#share-range-seg button:not(.hidden), #share-theme-toggle button:not(.hidden), .share-actions-right button:not(.hidden)",
          ),
        ].filter(Boolean);
        return items
          .filter((el) => el.getBoundingClientRect().right > railRect.right + 1.5)
          .map((el) => el.id || el.textContent?.trim());
      });
      assert.deepEqual(
        shareRailClipped,
        [],
        `Share rail clipped buttons at 720x440: ${shareRailClipped.join(", ")}`,
      );
      await page.click("#nav-overview");
      await page.waitForSelector("#view-overview:not(.hidden)");
      const overviewRangeClipped = await page.evaluate(() => {
        const card = document.querySelector("#analytics-card");
        const cardRect = card.getBoundingClientRect();
        return Array.from(card.querySelectorAll(".range-btn"))
          .filter((el) => el.getBoundingClientRect().right > cardRect.right + 1.5)
          .map((el) => el.dataset.range);
      });
      assert.deepEqual(
        overviewRangeClipped,
        [],
        `Overview range pills clipped at 720x440: ${overviewRangeClipped.join(", ")}`,
      );
      await page.setViewportSize({ width: 984, height: 584 });
      await page.waitForTimeout(60);

      // 5. Settings 3-tab navigation + Dark theme + provider visibility toggle
      await page.click("#nav-settings");
      await page.waitForSelector("#view-settings:not(.hidden)");
      await page.click("#tab-settings-menubar");
      await page.waitForSelector("#settings-panel-menubar:not(.hidden)");
      await page.click("#tab-settings-clis");
      await page.waitForSelector("#settings-panel-clis:not(.hidden)");
      await page.click("#tab-settings-general");
      await page.waitForSelector("#settings-panel-general:not(.hidden)");

      // Switch to Dark Theme and verify Requests SVG bars adapt via CSS variables (not hardcoded black)
      await page.click("#btn-theme-dark");
      await page.waitForFunction(() => document.documentElement.dataset.theme === "dark");
      await page.click("#nav-requests");
      await page.waitForSelector("#view-requests:not(.hidden)");
      const barFills = await page.$$eval(".req-chart-bar", (els) =>
        els.map((el) => el.getAttribute("fill") || ""),
      );
      assert.ok(barFills.length > 0, "Expected trend chart bars in dark mode");
      assert.ok(
        barFills.every((f) => f !== "#141518" && f !== "#e5e7eb"),
        `Found hardcoded light-mode SVG bar fills in dark mode: ${barFills.join(", ")}`,
      );
      await assertNoHorizontalOverflow(page, "requests (dark)");

      // Toggle hiding a provider (codebuddy) from Settings -> CLIs & Updates and verify sidebar syncs
      await page.click("#nav-settings");
      await page.click("#tab-settings-clis");
      await page.click('#provider-vis-chips [data-vis-provider="codebuddy"]');
      await page.waitForSelector("#prov-codebuddy.hidden", { state: "hidden" });

      // Switch language to English and confirm UI stays error-free
      await page.click("#tab-settings-general");
      await page.click('#language-segmented [data-lang="en"]');
      await page.waitForFunction(() => document.getElementById("nav-requests-label")?.textContent === "Requests");

      assert.deepEqual(errors, [], `Runtime errors detected:\n${errors.join("\n")}`);
    } finally {
      await context.close();
    }
  });

  it("shows default global 3 CLIs with add-more affordance and closed-loop install onboarding", async () => {
    const { context, page, errors } = await openPage(
      "index.html",
      { width: 984, height: 584 },
      {
        hiddenProviders: ["grok", "kimi", "minimax", "codebuddy", "qoder", "trae", "commandcode", "workbuddy", "doubaowork", "dsh", "opencode"],
        missingProviders: ["antigravity", "grok", "kimi", "minimax", "codebuddy", "qoder", "trae", "commandcode", "workbuddy", "doubaowork", "dsh", "opencode"],
        activeProvider: "antigravity",
        language: "zh",
      },
    );
    try {
      await page.waitForSelector("#view-overview:not(.hidden)");

      // 1. Only Antigravity, Codex, Claude Code are visible in the sidebar
      const visibleProviders = await page.$$eval(
        "#provider-pills .provider-nav-item:not(.hidden)",
        (els) => els.map((el) => el.dataset.provider),
      );
      assert.deepEqual(visibleProviders, ["antigravity", "codex", "claude"]);
      assert.equal(await page.textContent("#btn-manage-providers"), "+11 更多");
      await page.waitForSelector("#btn-add-more-providers:not(.hidden)");
      assert.equal(
        await page.locator("#sidebar-add-more-icons .sidebar-add-more-icon").count(),
        4,
      );

      // 2. Overview missing-CLI card: copy command, open official install page, re-check feedback
      await page.waitForSelector("#btn-inline-install");
      await page.waitForSelector("#btn-inline-recheck");
      await page.waitForSelector("#btn-inline-settings");
      const cmdText = await page.locator("#gauge-card .install-cmd-btn").getAttribute("data-copy-cmd");
      assert.ok(
        cmdText && cmdText.includes("antigravity.google/cli/install"),
        `Expected official agy install command, got: ${cmdText}`,
      );
      await page.click("#gauge-card .install-cmd-btn");
      await page.waitForSelector("#gauge-card .install-cmd-btn.copied");

      await page.click("#btn-inline-install");
      const installCalls1 = await page.evaluate(() =>
        window.__VIBEBAR_E2E_LOG__.filter((e) => e.cmd === "open_provider_install_page"),
      );
      assert.deepEqual(installCalls1[installCalls1.length - 1]?.args, {
        provider: "antigravity",
        lang: "zh",
      });

      // Re-check while still uninstalled shows calm "暂未检测到" feedback
      await page.click("#btn-inline-recheck");
      await page.waitForFunction(
        () => document.getElementById("btn-inline-recheck")?.textContent?.trim() === "暂未检测到",
      );
      await assertNoHorizontalOverflow(page, "missing-cli overview (zh)");

      // 3. Models view missing-CLI card also offers Install Guide + Re-check + Settings link
      await page.click("#nav-models");
      await page.waitForSelector("#btn-models-install");
      await page.click("#btn-models-install");
      const installCalls2 = await page.evaluate(() =>
        window.__VIBEBAR_E2E_LOG__.filter((e) => e.cmd === "open_provider_install_page"),
      );
      assert.equal(installCalls2.length, 2);

      // Click tertiary "Already installed? Set CLI path" -> opens Settings -> CLIs -> CLI Paths expanded
      await page.click("#btn-models-settings");
      await page.waitForSelector("#settings-panel-clis:not(.hidden)");
      const pathsOpen = await page.$eval("#cli-paths-disclosure", (el) => el.open);
      assert.equal(pathsOpen, true, "Expected CLI Paths disclosure to expand");
      await page.waitForSelector("#cli-install-agy:not(.hidden)");
      await page.waitForSelector("#cli-install-codex.hidden", { state: "hidden" });
      await page.click("#cli-install-agy");
      const installCalls3 = await page.evaluate(() =>
        window.__VIBEBAR_E2E_LOG__.filter((e) => e.cmd === "open_provider_install_page"),
      );
      assert.equal(installCalls3.length, 3);

      // 4. Add-more flow from sidebar -> enables Kimi on demand
      await page.click("#prov-antigravity");
      await page.waitForSelector("#view-models:not(.hidden)");
      await page.click("#btn-add-more-providers");
      await page.waitForSelector("#settings-panel-clis:not(.hidden)");
      await page.click('#provider-vis-chips [data-vis-provider="kimi"]');
      await page.waitForSelector("#prov-kimi:not(.hidden)");
      assert.equal(await page.textContent("#btn-manage-providers"), "+10 更多");

      // 5. Simulate installing Antigravity CLI, return to Overview, click Re-check -> live quota gauge!
      await page.click("#prov-antigravity");
      await page.click("#nav-overview");
      await page.waitForSelector("#view-overview:not(.hidden)");
      await page.waitForSelector("#btn-inline-recheck");
      await page.evaluate(() => window.__VIBEBAR_E2E_INSTALL_PROVIDER__("antigravity"));
      await page.click("#btn-inline-recheck");
      await page.waitForFunction(
        () => (document.querySelector(".gauge-num")?.textContent || "").includes("78"),
      );

      // 6. Switch to Kimi (missing) in compact viewport & English to verify no overflow
      await page.click("#nav-settings");
      await page.click("#tab-settings-general");
      await page.click('#language-segmented [data-lang="en"]');
      await page.click("#prov-kimi");
      await page.setViewportSize({ width: 720, height: 440 });
      await page.waitForSelector("#btn-inline-install");
      assert.equal(
        (await page.textContent("#btn-inline-install")).trim(),
        "Install Guide",
      );
      await assertNoHorizontalOverflow(page, "missing-cli compact (en)");

      assert.deepEqual(errors, [], `Onboarding E2E errors:\n${errors.join("\n")}`);
    } finally {
      await context.close();
    }
  });

  it("renders the tray panel with today usage, pool resets, details button and live updates", async () => {
    const now = new Date().toISOString();
    const next = new Date(Date.now() + 25 * 60000).toISOString();
    const basePayload = {
      seq: 1,
      language: "zh",
      theme: "light",
      resolved_theme: "light",
      frosted: true,
      native_liquid_glass: true,
      updated_at: now,
      next_refresh_at: next,
      auto_refresh_minutes: 30,
      today_tokens: 153_000_000,
      today_tokens_formatted: "1.53亿",
      today_turns: 788,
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
          last_reset_at: now,
          median_days: 1.1,
          accelerating: true,
          source_name: "codex-reset.com",
        },
        highlight: {
          category: "reset",
          provider: "claude",
          kind: "policy",
          title: "Holiday 2x usage promotion",
          published_at: now,
          usable_until: new Date(Date.now() + 5 * 86400000).toISOString(),
          source_name: "claude-resets.com",
        },
      },
      accounts: [
        { id: "claude:work", provider: "claude", label: "Work", config_dir: "/x", enabled: true, main: true, refreshing: false, last_error: null, last_attempt_at: now, fetched_at: now, weekly: { remaining_percent: 82, resets_in: "3d 4h" }, five_hour: { remaining_percent: 12, resets_in: "1h 20m" }, balance: null },
        { id: "claude:backup", provider: "claude", label: "Backup", config_dir: "/y", enabled: true, main: false, refreshing: false, last_error: null, last_attempt_at: now, fetched_at: now, weekly: { remaining_percent: 0, resets_in: "1h 2m" }, five_hour: null, balance: null },
        { id: "codex:personal", provider: "codex", label: "Personal", config_dir: "/z", enabled: true, main: false, refreshing: false, last_error: null, last_attempt_at: now, fetched_at: now, weekly: { remaining_percent: 60, resets_in: "5h 10m" }, five_hour: null, balance: null },
        { id: "antigravity:login", provider: "antigravity", label: "Agy Work", config_dir: "/w", enabled: true, main: false, refreshing: false, last_error: "Not signed in. Run agy login.", last_attempt_at: now, fetched_at: null, weekly: null, five_hour: null, balance: null },
        { id: "codex:old", provider: "codex", label: "Old", config_dir: "/o", enabled: false, main: false, refreshing: false, last_error: null, last_attempt_at: now, fetched_at: now, weekly: { remaining_percent: 60, resets_in: "2d 1h" }, five_hour: null, balance: null },
        { id: "provider:dsh", provider: "dsh", label: "", is_default: true, enabled: true, main: false, refreshing: false, last_error: null, last_attempt_at: now, fetched_at: now, weekly: null, five_hour: null, balance: { recharge: [{ currency: "CNY", balance: "7.87" }], bonus: [] } },
      ],
    };
    const { context, page, errors } = await openPage("tray-panel.html", { width: 376, height: 560 }, {
      platform: "MacIntel",
      language: "zh",
      trayPanelState: basePayload,
    });
    try {
      await page.waitForSelector("#tp-shell.ready");
      assert.equal(await page.evaluate(() => document.documentElement.dataset.frosted), "on");
      assert.equal(await page.evaluate(() => document.documentElement.dataset.nativeGlass), "on");
      // Cursor-tracking background sheen was removed from the flyout.
      assert.equal(await page.locator(".tp-sheen").count(), 0);
      await page.mouse.move(180, 120);
      await page.mouse.move(220, 180);
      assert.equal(await page.$eval("#tp-shell", (el) => el.style.getPropertyValue("--tp-sheen-o")), "");
      assert.equal(await page.$eval("#tp-shell", (el) => el.style.getPropertyValue("--tp-lx")), "");
      // No logo/brand header or stat tiles — just the pool list plus the footer toolbar.
      assert.equal(await page.locator(".tp-header").count(), 0);
      assert.equal(await page.locator(".tp-brand-name").count(), 0);
      assert.equal(await page.locator("#tp-stats").count(), 0);
      assert.equal(await page.locator(".tp-footer-actions #tp-refresh-btn").count(), 1);
      assert.equal(await page.locator(".tp-footer-actions #tp-theme-btn").count(), 1);
      assert.equal(await page.textContent("#tp-details-text"), "详情");

      // Today Usage strip ported from legacy hover preview card.
      assert.equal(await page.textContent("#tp-today-tok-label"), "今日 Token");
      assert.equal(await page.textContent("#tp-today-tok-val"), "1.53亿");
      assert.equal(await page.textContent("#tp-today-turns"), "788 轮");
      assert.equal(await page.textContent("#tp-today-avg"), "均值 19.4万/轮");
      assert.equal(await page.textContent("#tp-cache-hit-label"), "缓存命中率");
      assert.equal(await page.textContent("#tp-cache-hit-val"), "96.9%");
      assert.equal(await page.$eval("#tp-cache-hit-val", (el) => el.classList.contains("hit-high")), true);
      assert.equal(await page.textContent("#tp-cache-hit-tier"), "高效");
      assert.equal(await page.$eval("#tp-cache-ring-arc", (el) => el.dataset.pct), "96.9");
      assert.equal(await page.$eval("#tp-cache-ring-arc", (el) => el.classList.contains("is-muted")), false);
      const kpiHeight = await page.$eval(".tp-kpi-tile", (el) => Math.round(el.getBoundingClientRect().height));
      assert.ok(kpiHeight <= 52, `expected compact Today KPI card (<=52px), got ${kpiHeight}px`);
      assert.equal(await page.$eval("#tp-updated", (el) => el.classList.contains("hidden")), false);
      assert.equal(await page.$eval("#tp-updated", (el) => el.classList.contains("is-warn")), true);
      assert.match(await page.getAttribute("#tp-updated", "title"), /下次自动同步/);

      // Section outline tones follow each section's live state: usage = info, cache = ok, radar promo deadline = warn.
      assert.equal(await page.$eval(".tp-kpi-tokens", (el) => el.dataset.tone), "info");
      assert.equal(await page.$eval(".tp-kpi-cache", (el) => el.dataset.tone), "ok");
      assert.equal(await page.$eval("#tp-radar-strip", (el) => el.dataset.tone), "warn");

      // Compact Radar summary strip shows reset probability bars, accelerating pill, health, deadline, and unread count.
      assert.equal(await page.$eval("#tp-radar-strip", (el) => el.classList.contains("hidden")), false);
      assert.equal(await page.textContent("#tp-radar-label"), "Codex 重置预测");
      assert.equal(await page.textContent("#tp-radar-accel"), "↑ 趋势加速");
      assert.match(await page.textContent("#tp-radar-probs"), /24h\s*11%/);
      assert.match(await page.textContent("#tp-radar-probs"), /48h\s*21%/);
      assert.equal(await page.locator("#tp-radar-probs .tp-prob-meter").count(), 2);
      assert.equal(await page.textContent("#tp-radar-health"), "服务正常");
      assert.equal(await page.textContent("#tp-radar-unread"), "4");
      assert.equal(await page.$eval("#tp-radar-msg-icon", (el) => el.classList.contains("hidden")), false);
      assert.match(await page.textContent("#tp-radar-msg"), /Holiday 2x usage promotion/);
      assert.match(await page.textContent("#tp-radar-msg-tail"), /截止/);
      assert.equal(await page.$eval("#tp-radar-msg-tail", (el) => el.classList.contains("is-deadline")), true);
      await page.click("#tp-radar-strip");
      await page.waitForFunction(() =>
        window.__VIBEBAR_E2E_LOG__.some(
          (e) => e.cmd === "open_main_from_tray_panel" && e.args && e.args.view === "radar",
        ),
      );

      // Provider groups in canonical order (multi-account groups include a pool summary chip).
      const groups = await page.$$eval("#tp-list .tp-group", (els) =>
        els.map((el) => ({
          provider: el.dataset.provider,
          count: el.querySelector(".tp-group-count")?.textContent,
          summary: el.querySelector(".tp-group-summary")?.textContent || null,
        })),
      );
      assert.deepEqual(groups, [
        { provider: "claude", count: "2", summary: "1/2 可用 · 12%" },
        { provider: "codex", count: "2", summary: null },
        { provider: "antigravity", count: "1", summary: null },
        { provider: "dsh", count: "1", summary: null },
      ]);

      // Provider capsules carry a functional outline tone: exhausted -> danger, healthy -> ok, auth issue -> warn.
      const groupTones = await page.$$eval("#tp-list .tp-group", (els) =>
        Object.fromEntries(els.map((el) => [el.dataset.provider, el.dataset.tone])),
      );
      assert.deepEqual(groupTones, { claude: "danger", codex: "ok", antigravity: "warn", dsh: "ok" });
      const toneBorders = await page.$$eval("#tp-list .tp-group", (els) =>
        Object.fromEntries(els.map((el) => [el.dataset.provider, getComputedStyle(el).borderTopColor])),
      );
      assert.equal(
        new Set(Object.values(toneBorders)).size,
        3,
        `expected three distinct tone border colors: ${JSON.stringify(toneBorders)}`,
      );
      assert.notEqual(toneBorders.claude, toneBorders.codex);
      assert.notEqual(toneBorders.codex, toneBorders.antigravity);

      // Default (system login) providers with balance/quota data appear too — e.g. DeepSeek.
      // Healthy ok rows omit the redundant "可用" chip and rely on the status dot + value.
      const dshRow = await page.$eval('#tp-list .tp-row[data-account-id="provider:dsh"]', (el) => ({
        status: el.dataset.accountStatus,
        isDefault: el.dataset.accountDefault === "1",
        name: el.querySelector(".tp-row-name")?.textContent,
        state: el.querySelector(".tp-row-state")?.textContent || null,
        mainBadge: !!el.querySelector(".tp-badge-main"),
        balance: el.querySelector(".tp-balance-val")?.textContent,
        balanceLbl: el.querySelector(".tp-balance-lbl")?.textContent,
        meters: el.querySelectorAll(".tp-meter").length,
        groupName: el.closest(".tp-group")?.querySelector(".tp-group-name")?.textContent,
      }));
      assert.equal(dshRow.status, "ok");
      assert.equal(dshRow.isDefault, true);
      assert.equal(dshRow.name, "默认");
      assert.equal(dshRow.state, null);
      assert.equal(dshRow.mainBadge, false);
      assert.equal(dshRow.balance, "¥7.87");
      assert.equal(dshRow.balanceLbl, "余额");
      assert.equal(dshRow.meters, 0);
      assert.equal(dshRow.groupName, "DeepSeek Harness");

      // Work row: both windows with paired inline reset countdowns, tight status (5h at 12%).
      const work = await page.$eval('#tp-list .tp-row[data-account-id="claude:work"]', (el) => ({
        status: el.dataset.accountStatus,
        name: el.querySelector(".tp-row-name")?.textContent,
        state: el.querySelector(".tp-row-state")?.textContent,
        main: !!el.querySelector(".tp-badge-main"),
        meta: el.querySelector(".tp-row-meta")?.textContent || null,
        meters: Array.from(el.querySelectorAll(".tp-meter")).map((m) => ({
          window: m.dataset.window,
          label: m.querySelector(".tp-meter-k")?.textContent,
          reset: m.querySelector(".tp-meter-reset")?.textContent,
          pct: m.querySelector(".tp-meter-v")?.textContent,
          width: m.querySelector(".tp-meter-fill")?.style.width,
          title: m.getAttribute("title"),
        })),
      }));
      assert.equal(work.status, "tight");
      assert.equal(work.name, "Work");
      assert.equal(work.state, "低余量");
      assert.equal(work.main, true);
      assert.equal(work.meta, null);
      assert.deepEqual(work.meters.map((m) => m.window), ["weekly", "5h"]);
      assert.deepEqual(work.meters.map((m) => m.reset), ["3d 4h", "1h 20m"]);
      assert.deepEqual(work.meters.map((m) => m.pct), ["82%", "12%"]);
      assert.deepEqual(work.meters.map((m) => m.width), ["82%", "12%"]);
      assert.ok(work.meters[1].title.includes("1h 20m"), `5h tooltip missing reset: ${work.meters[1].title}`);

      // Backup: weekly-only exhausted row.
      const backup = await page.$eval('#tp-list .tp-row[data-account-id="claude:backup"]', (el) => ({
        status: el.dataset.accountStatus,
        meters: Array.from(el.querySelectorAll(".tp-meter")).map((m) => ({
          window: m.dataset.window,
          reset: m.querySelector(".tp-meter-reset")?.textContent,
        })),
      }));
      assert.equal(backup.status, "exhausted");
      assert.deepEqual(backup.meters, [{ window: "weekly", reset: "1h 2m" }]);

      // Needs-login row shows the error text; disabled row is dimmed with its last quota.
      const loginRow = await page.$eval('#tp-list .tp-row[data-account-id="antigravity:login"]', (el) => ({
        status: el.dataset.accountStatus,
        state: el.querySelector(".tp-row-state")?.textContent,
        meta: el.querySelector(".tp-row-meta")?.textContent,
        isError: el.querySelector(".tp-row-meta")?.classList.contains("is-error"),
      }));
      assert.equal(loginRow.status, "needs_login");
      assert.equal(loginRow.state, "未登录");
      assert.equal(loginRow.isError, true);
      assert.ok(loginRow.meta.includes("Not signed in"));
      const oldRow = await page.$eval('#tp-list .tp-row[data-account-id="codex:old"]', (el) => ({
        status: el.dataset.accountStatus,
        disabledClass: el.classList.contains("is-disabled"),
        state: el.querySelector(".tp-row-state")?.textContent,
        meta: el.querySelector(".tp-row-meta")?.textContent || null,
      }));
      assert.equal(oldRow.status, "disabled");
      assert.equal(oldRow.disabledClass, true);
      assert.equal(oldRow.state, "已停用");
      assert.equal(oldRow.meta, null);

      // Window height is reported back so the native panel hugs its content.
      const resized = await page.evaluate(() =>
        window.__VIBEBAR_E2E_LOG__.filter((e) => e.cmd === "resize_tray_panel").map((e) => e.args.height),
      );
      assert.ok(resized.length >= 1 && resized[0] >= 180 && resized[0] <= 900, `unexpected resize heights: ${JSON.stringify(resized)}`);

      // Refresh button triggers the background refresh-all IPC and spins.
      await page.click("#tp-refresh-btn");
      await page.waitForFunction(() =>
        window.__VIBEBAR_E2E_LOG__.some((e) => e.cmd === "refresh_tray_panel_accounts"),
      );
      assert.equal(await page.$eval("#tp-refresh-btn", (el) => el.classList.contains("is-spinning")), true);

      // Theme button toggles light/dark directly from the panel (no settings detour).
      assert.equal(await page.getAttribute("#tp-theme-btn", "title"), "切换到深色");
      await page.click("#tp-theme-btn");
      await page.waitForFunction(() => document.documentElement.dataset.theme === "dark");
      await page.waitForFunction(() =>
        window.__VIBEBAR_E2E_LOG__.some(
          (e) =>
            e.cmd === "update_settings" &&
            (e.args?.theme === "dark" || e.args?.settings?.theme === "dark"),
        ),
      );
      assert.equal(await page.getAttribute("#tp-theme-btn", "title"), "切换到浅色");
      await page.click("#tp-theme-btn");
      await page.waitForFunction(() => document.documentElement.dataset.theme === "light");
      await page.waitForFunction(() =>
        window.__VIBEBAR_E2E_LOG__.some(
          (e) =>
            e.cmd === "update_settings" &&
            (e.args?.theme === "light" || e.args?.settings?.theme === "light"),
        ),
      );
      assert.equal(await page.getAttribute("#tp-theme-btn", "title"), "切换到深色");

      // Details button opens the full app window (no specific view).
      await page.click("#tp-details-btn");
      const opened = await page.evaluate(() =>
        window.__VIBEBAR_E2E_LOG__
          .filter((e) => e.cmd === "open_main_from_tray_panel")
          .map((e) => (e.args && e.args.view !== undefined ? e.args.view : null)),
      );
      assert.deepEqual(opened, ["radar", null]);

      // Escape dismisses the native panel.
      await page.keyboard.press("Escape");
      await page.waitForFunction(() => window.__VIBEBAR_E2E_LOG__.some((e) => e.cmd === "hide_tray_panel"));

      // Live tray-panel-update events re-render theme + content in place.
      await page.evaluate(() => {
        window.__VIBEBAR_E2E_EMIT_TRAY_PANEL__({
          seq: 2,
          language: "en",
          theme: "dark",
          resolved_theme: "dark",
          frosted: false,
          native_liquid_glass: false,
          updated_at: new Date().toISOString(),
          next_refresh_at: null,
          auto_refresh_minutes: 0,
          today_tokens: 1_157_000,
          today_tokens_formatted: "1.16M",
          today_turns: 48,
          today_cache_hit_percent: 42.0,
          today_cache_hit_formatted: "42.0%",
          accounts: [
            {
              id: "codex:personal",
              provider: "codex",
              label: "Personal",
              config_dir: "/z",
              enabled: true,
              main: true,
              refreshing: false,
              last_error: null,
              last_attempt_at: new Date().toISOString(),
              fetched_at: new Date().toISOString(),
              weekly: { remaining_percent: 60, resets_in: "5h 10m" },
              five_hour: { remaining_percent: 80, resets_in: "2h" },
              balance: null,
            },
          ],
        });
      });
      await page.waitForFunction(() => document.documentElement.dataset.theme === "dark");
      assert.equal(await page.evaluate(() => document.documentElement.dataset.frosted), "off");
      assert.equal(await page.evaluate(() => document.documentElement.dataset.nativeGlass), "off");
      assert.equal(await page.textContent("#tp-details-text"), "Details");
      assert.equal(await page.textContent("#tp-today-tok-label"), "Today Tokens");
      assert.equal(await page.textContent("#tp-today-tok-val"), "1.16M");
      assert.equal(await page.textContent("#tp-today-turns"), "48 turns");
      assert.equal(await page.textContent("#tp-today-avg"), "Avg 24K/turn");
      assert.equal(await page.textContent("#tp-cache-hit-label"), "Cache Hit");
      assert.equal(await page.textContent("#tp-cache-hit-val"), "42.0%");
      assert.equal(await page.textContent("#tp-cache-hit-tier"), "Nominal");
      assert.equal(await page.$eval("#tp-cache-hit-val", (el) => el.classList.contains("hit-mid")), true);
      assert.equal(await page.$eval("#tp-cache-ring-arc", (el) => el.classList.contains("hit-mid")), true);
      assert.equal(await page.$eval("#tp-cache-ring-arc", (el) => el.dataset.pct), "42.0");
      assert.equal(await page.$eval("#tp-updated", (el) => el.classList.contains("is-warn")), false);
      assert.equal(await page.$eval("#tp-radar-strip", (el) => el.classList.contains("hidden")), true);
      assert.equal(await page.textContent(".tp-row-name"), "Personal");
      const darkMeters = await page.$$eval("#tp-list .tp-meter", (els) => els.map((el) => el.dataset.window));
      assert.deepEqual(darkMeters, ["weekly", "5h"]);
      assert.equal(await page.locator("#tp-stats").count(), 0);
      assert.equal(await page.$$eval("#tp-list .tp-group", (els) => els.length), 1);
      assert.equal(await page.$eval(".tp-kpi-cache", (el) => el.dataset.tone), "warn");
      assert.equal(await page.$eval("#tp-list .tp-group", (el) => el.dataset.tone), "ok");

      // A later live update recolors every section outline in place (cache low, radar incident, tight pool).
      await page.evaluate(() => {
        window.__VIBEBAR_E2E_EMIT_TRAY_PANEL__({
          seq: 3,
          language: "en",
          theme: "dark",
          resolved_theme: "dark",
          frosted: false,
          updated_at: new Date().toISOString(),
          next_refresh_at: null,
          auto_refresh_minutes: 0,
          today_tokens: 2_000_000,
          today_tokens_formatted: "2.0M",
          today_turns: 10,
          today_cache_hit_percent: 8.0,
          today_cache_hit_formatted: "8.0%",
          radar: {
            unread_count: 1,
            healthy_count: 2,
            issue_count: 1,
            highlight: {
              category: "incident",
              provider: "grok",
              kind: "incident",
              title: "Latency spike",
              published_at: new Date().toISOString(),
              usable_until: null,
              source_name: "status.x.ai",
            },
          },
          accounts: [
            {
              id: "codex:personal",
              provider: "codex",
              label: "Personal",
              config_dir: "/z",
              enabled: true,
              main: true,
              refreshing: false,
              last_error: null,
              last_attempt_at: new Date().toISOString(),
              fetched_at: new Date().toISOString(),
              weekly: { remaining_percent: 5, resets_in: "2h" },
              five_hour: { remaining_percent: 80, resets_in: "2h" },
              balance: null,
            },
          ],
        });
      });
      await page.waitForFunction(() => document.querySelector(".tp-kpi-cache")?.dataset.tone === "danger");
      assert.equal(await page.$eval(".tp-kpi-cache", (el) => el.dataset.tone), "danger");
      assert.equal(await page.$eval("#tp-radar-strip", (el) => el.dataset.tone), "danger");
      assert.equal(await page.$eval("#tp-radar-strip", (el) => el.classList.contains("is-incident")), true);
      assert.equal(await page.$eval("#tp-list .tp-group", (el) => el.dataset.tone), "warn");
      assert.deepEqual(errors, [], `Tray panel errors:\n${errors.join("\n")}`);
    } finally {
      await context.close();
    }
  });

  it("renders the tray panel empty state and opens settings from its CTA", async () => {
    const { context, page, errors } = await openPage("tray-panel.html", { width: 376, height: 300 }, {
      platform: "MacIntel",
      language: "en",
      trayPanelState: {
        seq: 1,
        language: "en",
        theme: "light",
        resolved_theme: "light",
        frosted: true,
        updated_at: null,
        next_refresh_at: null,
        auto_refresh_minutes: 30,
        today_tokens: null,
        today_tokens_formatted: null,
        today_turns: null,
        today_cache_hit_percent: null,
        today_cache_hit_formatted: null,
        accounts: [],
      },
    });
    try {
      await page.waitForSelector("#tp-shell.ready");
      assert.equal(await page.textContent(".tp-empty-title"), "No pool accounts yet");
      assert.equal(await page.textContent("#tp-empty-cta"), "Open Settings");
      assert.equal(await page.textContent("#tp-today-tok-val"), "--");
      assert.equal(await page.textContent("#tp-cache-hit-val"), "--");
      assert.equal(await page.$eval("#tp-cache-ring-arc", (el) => el.dataset.pct), "0");
      assert.equal(await page.$eval("#tp-cache-ring-arc", (el) => el.classList.contains("is-muted")), true);
      assert.equal(await page.$eval("#tp-updated", (el) => el.classList.contains("hidden")), true);
      assert.equal(await page.locator("#tp-stats").count(), 0);
      assert.equal(await page.$eval(".tp-kpi-tokens", (el) => el.dataset.tone), "muted");
      assert.equal(await page.$eval(".tp-kpi-cache", (el) => el.dataset.tone), "muted");
      assert.equal(await page.textContent("#tp-details-text"), "Details");
      assert.equal(await page.$eval("#tp-refresh-btn", (el) => el.disabled), true);
      await page.click("#tp-empty-cta");
      await page.waitForFunction(() =>
        window.__VIBEBAR_E2E_LOG__.some(
          (e) => e.cmd === "open_main_from_tray_panel" && e.args && e.args.view === "settings",
        ),
      );
      assert.deepEqual(errors, [], `Tray panel empty-state errors:\n${errors.join("\n")}`);
    } finally {
      await context.close();
    }
  });

  it("keeps long tray panel names untruncated, sums balances and stabilizes column widths", async () => {
    const now = new Date().toISOString();
    const longName = "Personal (Plus) Enterprise Workspace Account";
    const mkAcc = (provider, label, opts = {}) => ({
      id: `${provider}:${label}`,
      provider,
      label,
      config_dir: "/tmp/account",
      enabled: true,
      main: false,
      is_default: false,
      refreshing: false,
      last_error: null,
      last_attempt_at: now,
      fetched_at: now,
      weekly: null,
      five_hour: null,
      balance: null,
      ...opts,
    });
    const payload = {
      seq: 1,
      language: "zh",
      theme: "light",
      resolved_theme: "light",
      frosted: true,
      native_liquid_glass: true,
      updated_at: now,
      next_refresh_at: null,
      auto_refresh_minutes: 30,
      accounts: [
        mkAcc("claude", longName, {
          id: "claude:long",
          main: true,
          weekly: { remaining_percent: 100, resets_in: "6d 23h" },
          five_hour: { remaining_percent: 8, resets_in: "45m" },
        }),
        mkAcc("claude", "Tiny", {
          id: "claude:tiny",
          weekly: { remaining_percent: 8, resets_in: "3h" },
        }),
        mkAcc("claude", "Mid", {
          id: "claude:mid",
          weekly: { remaining_percent: 82, resets_in: "2d" },
          five_hour: { remaining_percent: 46, resets_in: "1h" },
        }),
        mkAcc("dsh", "", {
          id: "provider:dsh",
          is_default: true,
          balance: {
            recharge: [{ currency: "CNY", balance: "7.87" }],
            bonus: [{ currency: "CNY", balance: "2.00" }],
          },
        }),
      ],
    };
    const { context, page, errors } = await openPage("tray-panel.html", { width: 376, height: 620 }, {
      platform: "MacIntel",
      language: "zh",
      trayPanelState: payload,
    });
    try {
      await page.waitForSelector("#tp-shell.ready");

      // Long account names wrap onto multiple lines instead of being ellipsized.
      const longRow = await page.$eval('#tp-list .tp-row[data-account-id="claude:long"]', (row) => {
        const el = row.querySelector(".tp-row-name");
        const dot = row.querySelector(".tp-status-dot");
        const cs = getComputedStyle(el);
        const er = el.getBoundingClientRect();
        const dr = dot.getBoundingClientRect();
        return {
          text: el.textContent,
          whiteSpace: cs.whiteSpace,
          textOverflow: cs.textOverflow,
          overflow: cs.overflow,
          height: er.height,
          overflows: el.scrollWidth > el.clientWidth + 1,
          dotSideBySide: dr.right <= er.left + 2 && Math.abs(dr.top - er.top) < 12,
        };
      });
      assert.equal(longRow.text, longName);
      assert.equal(longRow.whiteSpace, "normal");
      assert.notEqual(longRow.textOverflow, "ellipsis");
      assert.equal(longRow.overflows, false);
      assert.equal(longRow.dotSideBySide, true, "status dot should sit beside line 1, not alone above wrapped name");
      assert.ok(longRow.height >= 32, `long name should wrap to >=2 lines, got height ${longRow.height}`);

      // Column widths stay identical whether the percentage has 1, 2 or 3 digits.
      const metrics = await page.$$eval("#tp-list .tp-row", (rows) =>
        rows
          .filter((row) => row.querySelector(".tp-meter"))
          .map((row) => ({
            pcts: Array.from(row.querySelectorAll(".tp-meter-v")).map((el) => ({
              text: el.textContent,
              width: Math.round(el.getBoundingClientRect().width),
            })),
            meterWidth: Math.round(row.querySelector(".tp-row-meters").getBoundingClientRect().width),
            barWidth: Math.round(row.querySelector(".tp-meter-bar").getBoundingClientRect().width),
          })),
      );
      const allPctWidths = new Set(metrics.flatMap((m) => m.pcts.map((p) => p.width)));
      const allMeterWidths = new Set(metrics.map((m) => m.meterWidth));
      const allBarWidths = new Set(metrics.map((m) => m.barWidth));
      assert.equal(allPctWidths.size, 1, `percentage column widths drifted: ${JSON.stringify(metrics)}`);
      assert.equal(allMeterWidths.size, 1, `meter column widths drifted: ${JSON.stringify(metrics)}`);
      assert.equal(allBarWidths.size, 1, `progress bar widths drifted: ${JSON.stringify(metrics)}`);
      const pctTexts = metrics.flatMap((m) => m.pcts.map((p) => p.text));
      assert.ok(pctTexts.includes("8%") && pctTexts.includes("82%") && pctTexts.includes("100%"), `missing digit variants: ${pctTexts}`);

      // DeepSeek balance sums recharge + bonus (7.87 + 2.00) like the menu bar.
      const dsh = await page.$eval('#tp-list .tp-row[data-account-id="provider:dsh"]', (el) => ({
        balance: el.querySelector(".tp-balance-val")?.textContent,
        title: el.querySelector(".tp-balance-val")?.getAttribute("title"),
        label: el.querySelector(".tp-balance-lbl")?.textContent,
      }));
      assert.equal(dsh.balance, "¥9.87");
      assert.equal(dsh.title, "¥9.87");
      assert.equal(dsh.label, "余额");

      // Provider group headers render icon wells with real provider artwork.
      const groups = await page.$$eval("#tp-list .tp-group", (els) =>
        els.map((el) => ({
          provider: el.dataset.provider,
          iconSrc: el.querySelector(".tp-group-icon-well img")?.getAttribute("src"),
        })),
      );
      assert.deepEqual(groups, [
        { provider: "claude", iconSrc: "./icons/claude-color.svg" },
        { provider: "dsh", iconSrc: "./icons/dsh-color.svg" },
      ]);
      const longNameTones = await page.$$eval("#tp-list .tp-group", (els) =>
        Object.fromEntries(els.map((el) => [el.dataset.provider, el.dataset.tone])),
      );
      assert.deepEqual(longNameTones, { claude: "warn", dsh: "ok" });
      assert.deepEqual(errors, [], `Tray panel refinement errors:\n${errors.join("\n")}`);
    } finally {
      await context.close();
    }
  });

  it("renders all 14 providers in the tray panel with stable scrolling and edge fades", async () => {
    const now = new Date().toISOString();
    const providers = [
      "claude", "codex", "antigravity", "grok", "kimi", "minimax", "codebuddy",
      "qoder", "trae", "commandcode", "workbuddy", "doubaowork", "dsh", "opencode",
    ];
    const accounts = [];
    for (const pid of providers) {
      if (pid === "dsh") {
        accounts.push({
          id: "provider:dsh", provider: "dsh", label: "", is_default: true, enabled: true, main: false,
          refreshing: false, last_error: null, last_attempt_at: now, fetched_at: now,
          weekly: null, five_hour: null,
          balance: { recharge: [{ currency: "CNY", balance: "7.87" }], bonus: [] },
        });
      } else {
        accounts.push({
          id: `provider:${pid}`, provider: pid, label: "", is_default: true, enabled: true, main: false,
          refreshing: false, last_error: null, last_attempt_at: now, fetched_at: now,
          weekly: { remaining_percent: pid === "doubaowork" ? 0 : 72, resets_in: "3d 4h" },
          five_hour: { remaining_percent: 45, resets_in: "1h 20m" },
          balance: null,
        });
      }
    }
    // Extra pool rows so the list overflows its 472px scroll region.
    for (let i = 1; i <= 3; i += 1) {
      accounts.push({
        id: `antigravity:extra${i}`, provider: "antigravity", label: `Extra Account ${i}`, is_default: false,
        enabled: true, main: i === 1, refreshing: false, last_error: null, last_attempt_at: now, fetched_at: now,
        weekly: { remaining_percent: 15 + i, resets_in: "5h" }, five_hour: { remaining_percent: 100, resets_in: "2h" },
        balance: null,
      });
    }
    const payload = {
      seq: 1, language: "zh", theme: "dark", resolved_theme: "dark", frosted: true,
      updated_at: now, next_refresh_at: null, auto_refresh_minutes: 30,
      today_tokens: 8_420_000, today_tokens_formatted: "842万", today_turns: 91,
      today_cache_hit_percent: 12.4, today_cache_hit_formatted: "12.4%",
      radar: {
        unread_count: 2,
        healthy_count: 2,
        issue_count: 1,
        forecast: {
          provider: "codex", prob_24h: 11, prob_48h: 21,
          confidence: "medium", last_reset_at: now, median_days: 1.1, accelerating: true,
          source_name: "codex-reset.com",
        },
        highlight: {
          category: "incident", provider: "grok", kind: "incident",
          title: "Latency spike", published_at: now, usable_until: null, source_name: "status.x.ai",
        },
      },
      accounts,
    };
    const { context, page, errors } = await openPage("tray-panel.html", { width: 376, height: 900 }, {
      platform: "MacIntel",
      language: "zh",
      trayPanelState: payload,
    });
    try {
      await page.waitForSelector("#tp-shell.ready");
      assert.equal(await page.$eval("#tp-radar-strip", (el) => el.classList.contains("is-incident")), true);
      assert.equal(await page.$eval("#tp-radar-strip", (el) => el.dataset.tone), "danger");
      assert.equal(await page.textContent("#tp-radar-health"), "1 项异常");
      assert.equal(await page.$eval("#tp-cache-hit-val", (el) => el.classList.contains("hit-low")), true);
      assert.equal(await page.$eval("#tp-cache-ring-arc", (el) => el.classList.contains("hit-low")), true);
      assert.equal(await page.$eval(".tp-kpi-cache", (el) => el.dataset.tone), "danger");
      assert.equal(await page.$eval(".tp-kpi-tokens", (el) => el.dataset.tone), "info");
      assert.equal(await page.textContent("#tp-cache-hit-tier"), "低效");
      const groupProviders = await page.$$eval("#tp-list .tp-group", (els) =>
        els.map((el) => el.dataset.provider),
      );
      assert.deepEqual(groupProviders, providers);
      const toneByProvider = await page.$$eval("#tp-list .tp-group", (els) =>
        Object.fromEntries(els.map((el) => [el.dataset.provider, el.dataset.tone])),
      );
      assert.equal(toneByProvider.doubaowork, "danger");
      assert.equal(toneByProvider.antigravity, "ok");
      assert.equal(toneByProvider.codex, "ok");
      assert.equal(toneByProvider.dsh, "ok");
      assert.equal(toneByProvider.claude, "ok");
      const groupNames = await page.$$eval("#tp-list .tp-group-name", (els) => els.map((el) => el.textContent));
      assert.equal(groupNames.length, 14);
      assert.ok(groupNames.includes("DeepSeek Harness"));
      const iconsOk = await page.$$eval("#tp-list .tp-group-icon", (els) =>
        els.every((img) => (img.getAttribute("src") || "").startsWith("./icons/")),
      );
      assert.equal(iconsOk, true);
      // Antigravity has 1 default + 3 extra rows; count pill must not wrap.
      const antigravityCount = await page.$eval(
        '.tp-group[data-provider="antigravity"] .tp-group-count',
        (el) => ({ text: el.textContent, height: el.getBoundingClientRect().height }),
      );
      assert.equal(antigravityCount.text, "4");
      assert.ok(antigravityCount.height <= 20, `count pill should stay single-line, got ${antigravityCount.height}`);

      const scrollInfo = await page.$eval("#tp-list", (el) => ({
        scrollHeight: el.scrollHeight,
        clientHeight: el.clientHeight,
        scrollable: el.classList.contains("is-scrollable"),
        atTop: el.classList.contains("at-top"),
        atBottom: el.classList.contains("at-bottom"),
      }));
      assert.ok(scrollInfo.scrollHeight > scrollInfo.clientHeight, `expected scrollable list: ${JSON.stringify(scrollInfo)}`);
      assert.equal(scrollInfo.scrollable, true);
      assert.equal(scrollInfo.atTop, true);
      assert.equal(scrollInfo.atBottom, false);

      // Footer stays pinned and the auto-fit panel is capped at the monitor work area (900px in tests).
      const shellHeight = await page.$eval("#tp-shell", (el) => Math.round(el.getBoundingClientRect().height));
      assert.ok(shellHeight <= 900, `panel height should be capped at the available work area, got ${shellHeight}`);
      const footerVisible = await page.$eval(".tp-footer", (el) => {
        const r = el.getBoundingClientRect();
        return r.bottom <= window.innerHeight + 1 && r.height > 30;
      });
      assert.equal(footerVisible, true);

      // Scrolling to the bottom flips the edge-fade state classes.
      await page.$eval("#tp-list", (el) => {
        el.scrollTop = el.scrollHeight;
        el.dispatchEvent(new Event("scroll"));
      });
      await page.waitForFunction(() =>
        document.querySelector("#tp-list").classList.contains("at-bottom"),
      );
      assert.equal(
        await page.$eval("#tp-list", (el) => el.classList.contains("at-top")),
        false,
      );

      // No horizontal overflow in either language.
      assert.equal(
        await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth + 1),
        true,
      );
      assert.deepEqual(errors, [], `Tray panel full-list errors:\n${errors.join("\n")}`);
    } finally {
      await context.close();
    }
  });

  it("auto-fits the tray panel height to its content without scrolling", async () => {
    const now = new Date().toISOString();
    const providers = ["claude", "codex", "antigravity", "grok", "kimi", "minimax"];
    const accounts = providers.map((pid) => ({
      id: `provider:${pid}`,
      provider: pid,
      label: "",
      is_default: true,
      enabled: true,
      main: false,
      refreshing: false,
      last_error: null,
      last_attempt_at: now,
      fetched_at: now,
      weekly: { remaining_percent: 72, resets_in: "3d 4h" },
      five_hour: { remaining_percent: 45, resets_in: "1h 20m" },
      balance: null,
    }));
    const payload = {
      seq: 1,
      language: "zh",
      theme: "light",
      resolved_theme: "light",
      frosted: true,
      updated_at: now,
      next_refresh_at: null,
      auto_refresh_minutes: 30,
      height_mode: "auto",
      max_height: 900,
      today_tokens: 8_420_000,
      today_tokens_formatted: "842万",
      today_turns: 91,
      today_cache_hit_percent: 60.2,
      today_cache_hit_formatted: "60.2%",
      accounts,
    };
    const { context, page, errors } = await openPage("tray-panel.html", { width: 376, height: 900 }, {
      platform: "MacIntel",
      language: "zh",
      trayPanelState: payload,
    });
    try {
      await page.waitForSelector("#tp-shell.ready");
      await page.waitForTimeout(300);
      const info = await page.evaluate(() => {
        const shell = document.getElementById("tp-shell");
        const list = document.getElementById("tp-list");
        return {
          mode: document.documentElement.dataset.panelHeight,
          maxVar: document.documentElement.style.getPropertyValue("--tp-max-height").trim(),
          shellHeight: Math.round(shell.getBoundingClientRect().height),
          listScrollHeight: list.scrollHeight,
          listClientHeight: list.clientHeight,
          scrollable: list.classList.contains("is-scrollable"),
          footerBottom: Math.round(document.querySelector(".tp-footer").getBoundingClientRect().bottom),
          innerHeight: window.innerHeight,
          resizes: window.__VIBEBAR_E2E_LOG__
            .filter((e) => e.cmd === "resize_tray_panel")
            .map((e) => e.args.height),
        };
      });
      assert.equal(info.mode, "auto");
      assert.equal(info.maxVar, "900px");
      assert.ok(info.shellHeight > 620, `auto-fit panel should grow past the old 620px cap, got ${info.shellHeight}`);
      assert.ok(info.shellHeight <= 900, `auto-fit panel should stay within the work area, got ${info.shellHeight}`);
      assert.equal(info.scrollable, false, `auto-fit panel should not need scrolling: ${JSON.stringify(info)}`);
      assert.ok(info.listScrollHeight <= info.listClientHeight + 1);
      assert.ok(info.footerBottom <= info.innerHeight + 1);
      assert.ok(
        info.resizes.length >= 1 && info.resizes.at(-1) > 620,
        `resize should report the grown height: ${JSON.stringify(info.resizes)}`,
      );
      assert.deepEqual(errors, [], `Tray panel auto-height errors:\n${errors.join("\n")}`);
    } finally {
      await context.close();
    }
  });

  it("caps auto-fit at the work area and switches to fixed-height scrolling live", async () => {
    const now = new Date().toISOString();
    const providers = [
      "claude", "codex", "antigravity", "grok", "kimi", "minimax",
      "codebuddy", "qoder", "trae", "commandcode", "workbuddy", "dsh",
    ];
    const accounts = providers.map((pid) => ({
      id: `provider:${pid}`,
      provider: pid,
      label: "",
      is_default: true,
      enabled: true,
      main: false,
      refreshing: false,
      last_error: null,
      last_attempt_at: now,
      fetched_at: now,
      weekly: pid === "dsh" ? null : { remaining_percent: 70, resets_in: "3d 4h" },
      five_hour: null,
      balance:
        pid === "dsh"
          ? { recharge: [{ currency: "CNY", balance: "7.87" }], bonus: [] }
          : null,
    }));
    const basePayload = {
      seq: 1,
      language: "zh",
      theme: "light",
      resolved_theme: "light",
      frosted: true,
      updated_at: now,
      next_refresh_at: null,
      auto_refresh_minutes: 30,
      today_tokens: 8_420_000,
      today_tokens_formatted: "842万",
      today_turns: 91,
      today_cache_hit_percent: 60.2,
      today_cache_hit_formatted: "60.2%",
      accounts,
    };
    const { context, page, errors } = await openPage("tray-panel.html", { width: 376, height: 620 }, {
      platform: "MacIntel",
      language: "zh",
      trayPanelState: { ...basePayload, height_mode: "auto", max_height: 420 },
    });
    try {
      await page.waitForSelector("#tp-shell.ready");
      await page.waitForTimeout(250);
      const capped = await page.evaluate(() => {
        const shell = document.getElementById("tp-shell");
        const list = document.getElementById("tp-list");
        const footer = document.querySelector(".tp-footer").getBoundingClientRect();
        return {
          shellHeight: Math.round(shell.getBoundingClientRect().height),
          scrollable: list.classList.contains("is-scrollable"),
          footerBottom: Math.round(footer.bottom),
          resizes: window.__VIBEBAR_E2E_LOG__
            .filter((e) => e.cmd === "resize_tray_panel")
            .map((e) => e.args.height),
        };
      });
      assert.ok(capped.shellHeight <= 420 && capped.shellHeight >= 400, `expected panel capped near 420px, got ${capped.shellHeight}`);
      assert.equal(capped.scrollable, true);
      assert.ok(capped.footerBottom <= capped.shellHeight + 1);
      assert.ok(capped.resizes.includes(420), `expected resize to 420, got ${JSON.stringify(capped.resizes)}`);

      // Live switch to fixed height: list returns to its 458px scroll window and the shell stays <= 620px.
      await page.evaluate((payload) => {
        window.__VIBEBAR_E2E_EMIT_TRAY_PANEL__({ ...payload, seq: 2, height_mode: "fixed", max_height: 620 });
      }, basePayload);
      await page.waitForFunction(() => document.documentElement.dataset.panelHeight === "fixed");
      await page.waitForTimeout(300);
      const fixed = await page.evaluate(() => {
        const shell = document.getElementById("tp-shell");
        const list = document.getElementById("tp-list");
        return {
          maxVar: document.documentElement.style.getPropertyValue("--tp-max-height").trim(),
          shellHeight: Math.round(shell.getBoundingClientRect().height),
          listMaxHeight: getComputedStyle(list).maxHeight,
          scrollable: list.classList.contains("is-scrollable"),
          resizes: window.__VIBEBAR_E2E_LOG__
            .filter((e) => e.cmd === "resize_tray_panel")
            .map((e) => e.args.height),
        };
      });
      assert.equal(fixed.maxVar, "620px");
      assert.ok(fixed.shellHeight <= 620, `fixed mode should cap at 620px, got ${fixed.shellHeight}`);
      assert.equal(fixed.listMaxHeight, "458px");
      assert.equal(fixed.scrollable, true);
      assert.ok(fixed.resizes.at(-1) <= 620, `fixed mode resize should be <= 620: ${JSON.stringify(fixed.resizes)}`);
      assert.deepEqual(errors, [], `Tray panel height cap errors:\n${errors.join("\n")}`);
    } finally {
      await context.close();
    }
  });

  it("persists the tray panel height mode from the menu bar settings", async () => {
    const { context, page, errors } = await openPage("index.html", { width: 1040, height: 640 }, {
      language: "zh",
      initialSettings: { frosted_glass: false },
    });
    try {
      await page.waitForSelector("#view-overview:not(.hidden)");
      await page.click("#nav-settings");
      await page.waitForSelector("#view-settings:not(.hidden)");
      await page.click("#tab-settings-menubar");
      await page.waitForSelector("#settings-panel-menubar:not(.hidden)");
      assert.equal(await page.textContent("#lbl-tray-height"), "高度");
      assert.match(await page.textContent("#sub-tray-height"), /随内容调整/);
      const selectInfo = await page.$eval("#opt-tray-panel-height", (el) => ({
        value: el.value,
        options: Array.from(el.options).map((o) => ({ value: o.value, text: o.textContent })),
      }));
      assert.equal(selectInfo.value, "auto");
      assert.deepEqual(selectInfo.options, [
        { value: "auto", text: "随内容调整" },
        { value: "fixed", text: "固定高度" },
      ]);
      await page.selectOption("#opt-tray-panel-height", "fixed");
      await page.waitForFunction(() =>
        window.__VIBEBAR_E2E_LOG__.some(
          (e) =>
            e.cmd === "update_settings" &&
            e.args?.settings?.tray_panel_height_mode === "fixed",
        ),
      );
      await page.waitForFunction(
        () => document.querySelector("#opt-tray-panel-height")?.value === "fixed",
      );
      await page.selectOption("#opt-tray-panel-height", "auto");
      await page.waitForFunction(() =>
        window.__VIBEBAR_E2E_LOG__.some(
          (e) =>
            e.cmd === "update_settings" &&
            e.args?.settings?.tray_panel_height_mode === "auto",
        ),
      );
      assert.deepEqual(errors, [], `Tray height setting errors:\n${errors.join("\n")}`);
    } finally {
      await context.close();
    }
  });

  it("applies semantic glass tones to dashboard cards, KPI tiles and sidebar providers", async () => {
    const { context, page, errors } = await openPage("index.html", { width: 1040, height: 640 }, {
      language: "zh",
      initialSettings: { frosted_glass: false, radar_enabled: true },
    });
    try {
      await page.waitForSelector("#view-overview:not(.hidden)");
      await page.waitForSelector("#gauge-card .gauge-num");
      await page.waitForFunction(() => document.getElementById("gauge-card")?.dataset.tone === "ok");
      const tones = await page.evaluate(() => {
        const card = (id) => document.getElementById(id);
        const tick = document.querySelector("#gauge-card .gauge-tick-live.is-active");
        return {
          cards: Object.fromEntries(
            Array.from(document.querySelectorAll("#view-overview .bento-card")).map((el) => [el.id, el.dataset.tone]),
          ),
          kpis: Array.from(document.querySelectorAll("#inline-kpis .kpi-item")).map((el) => el.dataset.tone),
          sidebar: Object.fromEntries(
            Array.from(document.querySelectorAll("#provider-pills .provider-nav-item:not(.hidden)")).map((el) => [
              el.dataset.provider,
              el.dataset.tone,
            ]),
          ),
          banner: card("radar-overview-banner")?.dataset.tone || null,
          gaugeBorder: getComputedStyle(card("gauge-card")).borderTopColor,
          analyticsBorder: getComputedStyle(card("analytics-card")).borderTopColor,
          gaugeTick: tick ? getComputedStyle(tick).stroke : null,
          kpiBorder: getComputedStyle(document.querySelector("#inline-kpis .kpi-item")).borderTopColor,
        };
      });
      assert.deepEqual(tones.cards, {
        "gauge-card": "ok",
        "obsidian-card": "ok",
        "analytics-card": "info",
      });
      assert.deepEqual(tones.kpis, ["ok", "ok", "info"]);
      assert.equal(tones.sidebar.antigravity, "ok");
      assert.equal(tones.sidebar.codex, "ok");
      assert.equal(tones.sidebar.codebuddy, "info");
      assert.equal(tones.banner, "info");
      // Tone outlines are actually painted (green quota card vs blue analytics card) and drive the gauge arc.
      assert.equal(tones.gaugeBorder, "rgba(22, 163, 74, 0.46)");
      assert.equal(tones.kpiBorder, "rgba(22, 163, 74, 0.46)");
      assert.equal(tones.analyticsBorder, "rgba(37, 99, 235, 0.42)");
      assert.equal(tones.gaugeTick, "rgb(22, 163, 74)");
      assert.deepEqual(errors, [], `Glass tone errors:\n${errors.join("\n")}`);
    } finally {
      await context.close();
    }
  });

  it("does not attach cursor-following spotlight or sheen to dashboard cards", async () => {
    const { context, page, errors } = await openPage("index.html", { width: 1040, height: 640 });
    try {
      await page.waitForSelector("#view-overview:not(.hidden)");
      assert.equal(await page.locator("[data-spotlight]").count(), 0);
      const box = await page.locator("#gauge-card").boundingBox();
      await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
      await page.mouse.move(box.x + box.width / 2 + 24, box.y + box.height / 2 + 12);
      const cardState = await page.$eval("#gauge-card", (el) => ({
        spotActive: el.classList.contains("spot-active"),
        mx: el.style.getPropertyValue("--mx"),
        my: el.style.getPropertyValue("--my"),
      }));
      assert.deepEqual(cardState, { spotActive: false, mx: "", my: "" });
      await page.click("#nav-models");
      await page.waitForSelector("#view-models:not(.hidden)");
      await page.waitForSelector(".model-leader-row");
      assert.equal(await page.locator(".model-leader-row[data-spotlight]").count(), 0);
      assert.deepEqual(errors, [], `Dashboard pointer-sheen removal errors:\n${errors.join("\n")}`);
    } finally {
      await context.close();
    }
  });

  it("renders desktop alert toast cleanly without errors", async () => {
    const { context, page, errors } = await openPage("toast.html", { width: 380, height: 112 });
    try {
      await page.waitForFunction(
        () => (document.getElementById("dt-pct")?.textContent || "").includes("8.0%"),
      );
      assert.deepEqual(errors, [], `Alert toast errors:\n${errors.join("\n")}`);
    } finally {
      await context.close();
    }
  });

  it("renders Radar view with forecast, service health, filtering, unread badge, attribution and settings toggle", async () => {
    const { context, page, errors } = await openPage("index.html", { width: 1040, height: 640 }, {
      language: "zh",
      initialSettings: { hidden_providers: ["grok"], radar_enabled: true },
    });
    try {
      await page.waitForSelector("#view-overview:not(.hidden)");
      // Unread dot + overview highlight strip appear automatically.
      await page.waitForSelector("#nav-radar-dot:not(.hidden)");
      await page.waitForSelector("#radar-overview-banner:not(.hidden)");
      assert.match(await page.textContent("#radar-banner-text"), /Codex/);

      // Jump from overview banner into Radar view.
      await page.click("#btn-radar-banner-open");
      await page.waitForSelector("#view-radar:not(.hidden)");
      assert.equal(await page.textContent("#radar-title"), "动态雷达");
      assert.match(await page.textContent("#radar-summary-grid"), /Codex 重置预测/);
      assert.match(await page.textContent("#radar-summary-grid"), /14%/);
      assert.match(await page.textContent("#radar-summary-grid"), /28%/);
      assert.match(await page.textContent("#radar-summary-grid"), /服务健康状态/);
      assert.match(await page.textContent("#radar-attribution"), /codex-reset\.com/);
      assert.match(await page.textContent("#radar-attribution"), /claude-resets\.com/);
      assert.match(await page.textContent("#radar-attribution"), /models\.dev/);
      assert.equal(await page.locator("#radar-feed-list .radar-item-card").count(), 4);

      // Category filtering.
      await page.click("#radar-cat-reset");
      assert.equal(await page.locator("#radar-feed-list .radar-item-card").count(), 2);
      await page.click("#radar-cat-release");
      assert.equal(await page.locator("#radar-feed-list .radar-item-card").count(), 1);
      await page.click("#radar-cat-incident");
      assert.equal(await page.locator("#radar-feed-list .radar-item-card").count(), 1);

      // "My CLIs only" hides the disabled Grok incident.
      await page.click("#btn-radar-only-visible");
      assert.equal(await page.locator("#radar-feed-list .radar-item-card").count(), 0);
      await page.click("#radar-cat-all");
      assert.equal(await page.locator("#radar-feed-list .radar-item-card").count(), 3);

      // Open source URL invokes validated IPC.
      await page.locator("#radar-attribution .radar-attr-link").first().click();
      await page.waitForFunction(() =>
        window.__VIBEBAR_E2E_LOG__.some(
          (e) => e.cmd === "open_radar_url" && e.args?.url === "https://codex-reset.com/",
        ),
      );

      // Mark read clears the unread dot.
      await page.click("#btn-radar-mark-read");
      await page.waitForFunction(() =>
        document.getElementById("nav-radar-dot")?.classList.contains("hidden"),
      );

      // Narrow window check (720x560) — no horizontal overflow.
      await page.setViewportSize({ width: 720, height: 560 });
      await page.waitForTimeout(120);
      await assertNoHorizontalOverflow(page, "radar view (720x560)");

      // Disable Radar via Settings -> CLI & Updates.
      await page.click("#nav-settings");
      await page.click("#tab-settings-clis");
      await page.waitForSelector("#opt-radar-enabled");
      await page.click('label[for="opt-radar-enabled"]');
      await page.waitForFunction(() =>
        window.__VIBEBAR_E2E_LOG__.some(
          (e) => e.cmd === "update_settings" && e.args?.settings?.radar_enabled === false,
        ),
      );
      await page.click("#nav-radar");
      await page.waitForSelector("#btn-radar-enable-inline");
      assert.match(await page.textContent("#radar-feed-list"), /动态雷达已关闭/);

      assert.deepEqual(errors, [], `Radar view E2E errors:\n${errors.join("\n")}`);
    } finally {
      await context.close();
    }
  });

  it("saves shorter auto-refresh presets and shows the selected cadence in settings and status", async () => {
    const { context, page, errors } = await openPage("index.html");
    try {
      await page.click("#nav-settings");
      const policy = page.locator("#opt-refresh-policy");
      assert.equal(await policy.inputValue(), "random:balanced");

      for (const [value, label, help, status] of [
        ["random:rapid", "高频 · 2–5m", "2–5m 随机刷新，空闲放缓至 12m", "随机刷新（高频）· 约 2 分钟后"],
        ["random:quick", "快速 · 5–10m", "5–10m 随机刷新，空闲放缓至 24m", "随机刷新（快速）· 约 5 分钟后"],
        ...[2, 5, 10].map((m) => [
          `fixed:${m}`,
          `每 ${m} 分钟`,
          `每 ${m} 分钟固定刷新`,
          `固定刷新（每 ${m} 分钟）· 约 ${m} 分钟后`,
        ]),
      ]) {
        await policy.selectOption({ label });
        await page.waitForFunction(
          (expected) => document.querySelector("#status-text").textContent === expected,
          status,
        );
        assert.equal(await policy.inputValue(), value);
        assert.equal(await page.textContent("#help-refresh"), help);
        const saved = await page.evaluate(() =>
          window.__VIBEBAR_E2E_LOG__.filter((e) => e.cmd === "update_settings").at(-1).args.settings,
        );
        const [mode, preset] = value.split(":");
        assert.equal(saved.refresh_mode, mode);
        if (mode === "fixed") assert.equal(saved.refresh_interval_minutes, Number(preset));
        else assert.equal(saved.random_refresh_tier, preset);
      }

      await page.click('#language-segmented [data-lang="en"]');
      await policy.selectOption({ label: "Rapid · 2–5m" });
      assert.equal(await page.textContent("#help-refresh"), "2–5m smart jitter · slows to 12m when idle");
      assert.deepEqual(errors, []);
    } finally {
      await context.close();
    }
  });

  it("checks GitHub Releases in-app and installs updates without leaving Settings", async () => {
    const { context, page, errors } = await openPage("index.html", undefined, {
      platform: "MacIntel",
    });
    try {
      await page.click("#nav-settings");
      await page.click("#tab-settings-clis");
      await page.waitForSelector("#btn-check-update");
      assert.equal(await page.isVisible("#btn-check-update"), true);
      assert.equal(await page.isVisible("#btn-install-update"), false);
      assert.match(await page.textContent("#update-status-text"), /JQBuilds\/FrostGauge Releases/);

      await page.click("#btn-check-update");
      await page.waitForFunction(() =>
        document.getElementById("update-status-text")?.textContent?.includes("v0.1.3")
      );
      assert.equal(await page.isVisible("#btn-install-update"), true);
      assert.match(await page.textContent("#btn-install-update"), /0\.1\.3/);
      assert.equal(await page.isVisible("#settings-tab-update-dot"), true);

      await page.click("#btn-install-update");
      await page.waitForFunction(() =>
        document.getElementById("update-status-text")?.textContent?.includes("正在安装")
      );
      const progressVisible = await page.isVisible("#update-progress-wrap");
      assert.equal(progressVisible, true);
      const calls = await page.evaluate(() => window.__VIBEBAR_E2E_LOG__.map((event) => event.cmd));
      assert.ok(calls.includes("check_for_updates"));
      assert.ok(calls.includes("download_and_install_update"));
      assert.deepEqual(errors, []);
    } finally {
      await context.close();
    }
  });

  it("falls back to the Releases page when in-app install is unavailable", async () => {
    const { context, page, errors } = await openPage("index.html", undefined, {
      platform: "Linux x86_64",
      updateStatus: {
        current_version: "0.1.2",
        status: "available",
        available_version: "0.1.3",
        can_auto_install: false,
      },
    });
    try {
      await page.click("#nav-settings");
      await page.click("#tab-settings-clis");
      await page.waitForSelector("#btn-open-release");
      assert.equal(await page.isVisible("#btn-install-update"), false);
      assert.match(await page.textContent("#update-status-text"), /v0\.1\.3/);
      await page.click("#btn-open-release");
      const calls = await page.evaluate(() => window.__VIBEBAR_E2E_LOG__.map((event) => event.cmd));
      assert.ok(calls.includes("open_release_page"));
      assert.ok(!calls.includes("download_and_install_update"));
      assert.deepEqual(errors, []);
    } finally {
      await context.close();
    }
  });

  it("keeps Linux accessible when the panel disappears and restores the tray preference", async () => {
    const { context, page, errors } = await openPage("index.html", undefined, {
      platform: "Linux x86_64", trayAvailable: false, trayOnly: true,
    });
    try {
      await page.click("#nav-settings");
      const toggle = page.locator("#opt-hide-dock-icon");
      assert.equal(await toggle.isDisabled(), true);
      assert.equal(await toggle.isChecked(), false);
      assert.match(await page.textContent("#sub-hide-dock-icon"), /未检测到系统托盘/);
      assert.equal(await page.getAttribute("#btn-hide", "title"), "最小化窗口");
      assert.equal(await page.isVisible("#btn-minimize"), true);
      await page.click("#tab-settings-menubar");
      assert.equal(await page.textContent("#lbl-tab-menubar"), "系统托盘");
      assert.equal(await page.textContent("#lbl-tray-preview"), "托盘摘要");
      assert.match(await page.textContent("#help-tray-display"), /最小化到任务栏/);
      await page.evaluate(() => window.__VIBEBAR_E2E_SET_TRAY__(true));
      await page.waitForSelector("#btn-minimize.hidden", { state: "hidden" });
      assert.equal(await toggle.isEnabled(), true);
      assert.equal(await toggle.isChecked(), true);
      assert.equal(await page.getAttribute("#btn-hide", "title"), "收起到托盘");
      await page.click("#tab-settings-general");
      await page.click('#language-segmented [data-lang="en"]');
      await page.waitForFunction(() => document.querySelector("#lbl-tab-menubar").textContent === "System Tray");
      const screenshots = process.env.VIBEBAR_SCREENSHOT_DIR;
      await page.click("#tab-settings-menubar");
      if (screenshots) {
        await page.screenshot({ path: path.join(screenshots, "linux-tray.png"), animations: "disabled" });
      }
      await page.click("#tab-settings-general");
      await page.evaluate(() => window.__VIBEBAR_E2E_SET_TRAY__(false));
      await page.waitForSelector("#btn-minimize:not(.hidden)");
      assert.equal(await toggle.isDisabled(), true);
      assert.match(await page.textContent("#sub-hide-dock-icon"), /No system tray/);
      assert.equal(await page.getAttribute("#btn-hide", "title"), "Minimize window");
      if (screenshots) {
        await page.screenshot({ path: path.join(screenshots, "linux-no-tray.png"), animations: "disabled" });
      }
      assert.deepEqual(errors, []);
    } finally {
      await context.close();
    }
  });

  it("supports custom topbar minimize/hide controls and Hide Dock/Taskbar toggle", async () => {
    const { context, page, errors } = await openPage("index.html");
    try {
      await page.waitForSelector("#btn-minimize:not(.hidden)");
      await page.waitForSelector("#btn-hide:not(.hidden)");

      // Startup reveal passes initial: true so autostart can stay quiet in tray
      const initialReveal = await page.evaluate(() =>
        window.__VIBEBAR_E2E_LOG__.find((e) => e.cmd === "show_main_window"),
      );
      assert.equal(initialReveal?.args?.initial, true);

      // Clicking custom topbar Minimize and Close-to-tray invokes their IPC commands
      await page.click("#btn-minimize");
      await page.click("#btn-hide");
      const winCalls = await page.evaluate(() =>
        window.__VIBEBAR_E2E_LOG__
          .filter((e) => e.cmd === "minimize_window" || e.cmd === "hide_window")
          .map((e) => e.cmd),
      );
      assert.deepEqual(winCalls, ["minimize_window", "hide_window"]);

      // Opening General Settings exposes the optional Hide Dock/Taskbar switch (default off)
      await page.click("#nav-settings");
      await page.waitForSelector("#opt-hide-dock-icon");
      assert.equal(await page.isChecked("#opt-hide-dock-icon"), false);

      // Enabling Hide Dock/Taskbar persists hide_dock_icon=true and hides #btn-minimize
      await page.click('label[for="opt-hide-dock-icon"]');
      await page.waitForFunction(() => document.getElementById("opt-hide-dock-icon")?.checked === true);
      await page.waitForSelector("#btn-minimize.hidden", { state: "hidden" });
      const lastUpdate = await page.evaluate(() => {
        const updates = window.__VIBEBAR_E2E_LOG__.filter((e) => e.cmd === "update_settings");
        return updates[updates.length - 1]?.args?.settings?.hide_dock_icon;
      });
      assert.equal(lastUpdate, true);

      // Disabling it restores #btn-minimize
      await page.click('label[for="opt-hide-dock-icon"]');
      await page.waitForFunction(() => document.getElementById("opt-hide-dock-icon")?.checked === false);
      await page.waitForSelector("#btn-minimize:not(.hidden)");

      assert.deepEqual(errors, [], `Window controls E2E errors:\n${errors.join("\n")}`);
    } finally {
      await context.close();
    }
  });

  it("clearly marks stale cached Codex quota with last successful sync time in the dashboard", async () => {
    const twoHoursAgoIso = new Date(Date.now() - 2 * 3_600_000).toISOString();
    const { context, page, errors } = await openPage(
      "index.html",
      { width: 984, height: 584 },
      {
        activeProvider: "codex",
        language: "zh",
        staleProviders: {
          codex: {
            detected_path: null,
            last_error:
              "Official `codex` CLI not found. Install Codex CLI or set the binary path in Settings.",
            fetched_at: twoHoursAgoIso,
          },
        },
      },
    );
    try {
      await page.waitForSelector("#gauge-stale-badge");
      assert.equal((await page.textContent("#gauge-stale-badge")).trim(), "旧数据");

      // Hero KPI badge shows 旧数据 instead of misleading 充足/OK
      const heroStaleBadge = await page.textContent("#inline-kpis .kpi-badge.stale");
      assert.equal(heroStaleBadge.trim(), "旧数据");

      // Gauge footer shows stale marker and last successful sync time
      const gaugeFootText = (await page.textContent("#gauge-stale-foot")).trim();
      assert.ok(gaugeFootText.includes("旧数据"), `expected 旧数据 in gauge foot: ${gaugeFootText}`);
      assert.ok(gaugeFootText.includes("上次成功"), `expected 上次成功 in gauge foot: ${gaugeFootText}`);

      // Sidebar shows warn dot, stale subtitle, and retains old percentage
      assert.equal(
        await page.$eval("#prov-dot-codex", (el) => el.classList.contains("warn")),
        true,
      );
      assert.equal((await page.textContent("#prov-sub-codex")).trim(), "旧数据");
      assert.equal((await page.textContent("#prov-pct-codex")).trim(), "80%");

      // Status bar shows 旧数据, 上次成功, and 同步失败
      const statusRight = (await page.textContent("#updated-time")).trim();
      assert.ok(statusRight.includes("旧数据"), `expected 旧数据 in statusbar: ${statusRight}`);
      assert.ok(statusRight.includes("上次成功"), `expected 上次成功 in statusbar: ${statusRight}`);
      assert.ok(statusRight.includes("同步失败"), `expected 同步失败 in statusbar: ${statusRight}`);
      assert.equal(
        await page.$eval("#updated-time", (el) => el.classList.contains("is-stale")),
        true,
      );

      // Error banner is visible with retry button
      await page.waitForSelector("#error-banner:not(.hidden)");
      assert.ok((await page.textContent("#error-text")).includes("Official `codex` CLI not found"));

      // Models view also surfaces stale badge and stale notice bar
      await page.click('.nav-pill[data-view="models"]');
      await page.waitForSelector("#pools-card .pools-stale-bar");
      const poolsStaleText = (await page.textContent("#pools-card .pools-stale-bar")).trim();
      assert.ok(poolsStaleText.includes("旧数据") && poolsStaleText.includes("上次成功"));

      await assertNoHorizontalOverflow(page, "stale-codex (zh)");
      assert.deepEqual(errors, [], `Stale Codex E2E errors:\n${errors.join("\n")}`);
    } finally {
      await context.close();
    }

    // Restarted state (cached quota on disk, CLI missing, before manual refresh sets last_error)
    const missingCachedRun = await openPage(
      "index.html",
      { width: 984, height: 584 },
      {
        activeProvider: "codex",
        language: "en",
        staleProviders: {
          codex: {
            detected_path: null,
            last_error: null,
            fetched_at: twoHoursAgoIso,
          },
        },
      },
    );
    try {
      await missingCachedRun.page.waitForSelector("#gauge-stale-badge");
      assert.equal(
        (await missingCachedRun.page.textContent("#gauge-stale-badge")).trim(),
        "Stale",
      );
      const enFoot = (await missingCachedRun.page.textContent("#gauge-stale-foot")).trim();
      assert.ok(enFoot.includes("Stale") && enFoot.includes("Last synced"), `unexpected EN foot: ${enFoot}`);
      const enStatus = (await missingCachedRun.page.textContent("#updated-time")).trim();
      assert.ok(
        enStatus.includes("Stale") &&
          enStatus.includes("Last synced") &&
          enStatus.includes("CLI not found"),
        `unexpected EN statusbar: ${enStatus}`,
      );
      await assertNoHorizontalOverflow(missingCachedRun.page, "stale-codex-missing (en)");
      assert.deepEqual(
        missingCachedRun.errors,
        [],
        `Stale Codex missing-CLI E2E errors:\n${missingCachedRun.errors.join("\n")}`,
      );
    } finally {
      await missingCachedRun.context.close();
    }

    // Bug 1 + Bug 5 regression: stale relative timestamps update live as time advances (not frozen at 刚刚),
    // and user-dismissed error banners stay hidden across background AutoSweep refreshing transitions.
    const fiveSecsAgoIso = new Date(Date.now() - 5_000).toISOString();
    const codexMissingErr =
      "Official `codex` CLI not found. Install Codex CLI or set the binary path in Settings.";
    const liveTimeRun = await openPage(
      "index.html",
      { width: 984, height: 584 },
      {
        activeProvider: "codex",
        language: "zh",
        staleProviders: {
          codex: {
            detected_path: null,
            last_error: codexMissingErr,
            fetched_at: fiveSecsAgoIso,
          },
        },
      },
    );
    try {
      await liveTimeRun.page.waitForSelector("#gauge-stale-foot");
      assert.ok((await liveTimeRun.page.textContent("#gauge-stale-foot")).includes("刚刚"));

      // Dismiss the error banner, then simulate a background AutoSweep cycle
      // (`refreshing: true, last_error: null` -> `refreshing: false, last_error: same error`).
      await liveTimeRun.page.waitForSelector("#error-banner:not(.hidden)");
      await liveTimeRun.page.click("#btn-error-dismiss");
      await liveTimeRun.page.waitForSelector("#error-banner.hidden", { state: "hidden" });

      await liveTimeRun.page.evaluate((errMsg) => {
        // Advance clock by +2h so relative timestamps must transition from 刚刚 -> 2h 前
        const realNow = Date.now.bind(Date);
        Date.now = () => realNow() + 2 * 3_600_000;
        window.__VIBEBAR_E2E_EMIT_PROVIDER_PATCH__("codex", {
          refreshing: true,
          last_error: null,
        });
        window.__VIBEBAR_E2E_EMIT_PROVIDER_PATCH__("codex", {
          refreshing: false,
          last_error: errMsg,
        });
      }, codexMissingErr);

      const updatedStatus = (await liveTimeRun.page.textContent("#updated-time")).trim();
      const updatedGaugeFoot = (await liveTimeRun.page.textContent("#gauge-stale-foot")).trim();
      assert.ok(updatedStatus.includes("2h 前"), `expected statusbar to update to 2h 前: ${updatedStatus}`);
      assert.ok(
        updatedGaugeFoot.includes("2h 前") && !updatedGaugeFoot.includes("刚刚"),
        `expected gauge stale foot to update live (not frozen at 刚刚): ${updatedGaugeFoot}`,
      );
      assert.equal(
        await liveTimeRun.page.$eval("#error-banner", (el) => el.classList.contains("hidden")),
        true,
        "dismissed error banner must stay hidden across background sweep refresh transitions",
      );

      // Switching to Models view also shows live updated relative time
      await liveTimeRun.page.click('.nav-pill[data-view="models"]');
      await liveTimeRun.page.waitForSelector("#pools-card .pools-stale-bar");
      const updatedPoolsBar = (await liveTimeRun.page.textContent("#pools-card .pools-stale-bar")).trim();
      assert.ok(updatedPoolsBar.includes("2h 前"), `expected pools stale bar to show 2h 前: ${updatedPoolsBar}`);
      assert.deepEqual(liveTimeRun.errors, [], `Live stale time & dismiss E2E errors:\n${liveTimeRun.errors.join("\n")}`);
    } finally {
      await liveTimeRun.context.close();
    }

    // Bug 4 regression: non-window cached mode (e.g. MiniMax API Balance) also shows stale markings on Gauge & Models cards.
    const balanceStaleRun = await openPage(
      "index.html",
      { width: 984, height: 584 },
      {
        activeProvider: "minimax",
        language: "zh",
        staleProviders: {
          minimax: {
            detected_path: null,
            last_error: "Official `mmx` CLI not found.",
            fetched_at: twoHoursAgoIso,
            plan: "API Balance · ¥42.80",
            groups: [],
          },
        },
      },
    );
    try {
      await balanceStaleRun.page.waitForSelector("#gauge-stale-badge");
      assert.equal(
        await balanceStaleRun.page.$eval("#gauge-card", (el) => el.classList.contains("is-stale")),
        true,
      );
      assert.equal((await balanceStaleRun.page.textContent("#gauge-stale-badge")).trim(), "旧数据");
      assert.ok((await balanceStaleRun.page.textContent("#gauge-stale-foot")).includes("上次成功"));
      await balanceStaleRun.page.click('.nav-pill[data-view="models"]');
      await balanceStaleRun.page.waitForSelector("#pools-card .pools-stale-bar");
      assert.ok((await balanceStaleRun.page.textContent("#pools-card .pools-stale-bar")).includes("旧数据"));
      await assertNoHorizontalOverflow(balanceStaleRun.page, "stale-api-balance (zh)");
      assert.deepEqual(balanceStaleRun.errors, [], `Stale balance mode E2E errors:\n${balanceStaleRun.errors.join("\n")}`);
    } finally {
      await balanceStaleRun.context.close();
    }
  });

  it("shows separate DeepSeek Harness wallets and keeps offline usage when signed out", async () => {
    for (const dshSignedOut of [false, true]) {
      const { context, page, errors } = await openPage(
        "index.html", { width: 984, height: 584 },
        { activeProvider: "dsh", language: "zh", dshSignedOut },
      );
      try {
        await page.waitForSelector("#view-overview:not(.hidden)");
        const gauge = await page.innerText("#gauge-card");
        const kpis = await page.innerText("#inline-kpis");
        if (dshSignedOut) {
          assert.match(gauge, /登录平台账号/);
          assert.doesNotMatch(gauge, /¥|赠金余额/);
          assert.match(kpis, /本地会话/);
        } else {
          assert.match(gauge, /¥42\.18 · \$0\.00/);
          assert.match(gauge, /赠金余额 · ¥7\.50/);
          assert.match(kpis, /充值余额/);
          assert.match(kpis, /¥7\.50/);
          assert.doesNotMatch(kpis, /5小时|周额度|无限制/);
          assert.equal(await page.locator("#prov-bar-dsh").evaluate((el) => el.style.width), "0%");
          await assertNoHorizontalOverflow(page, "DSH wallets");
          await page.click('.nav-pill[data-view="models"]');
          await page.waitForSelector("#pools-card .gauge-balance-amount");
          assert.match(await page.innerText("#pools-card"), /赠金余额 · ¥7\.50/);
          await page.click("#nav-overview");
        }
        await page.click('.scope-link-btn[data-scope="all"]');
        await page.click('.source-pill[data-src="dsh"]');
        await page.waitForSelector('.source-pill[data-src="dsh"].active');
        assert.deepEqual(errors, []);
      } finally {
        await context.close();
      }
    }
  });

  it("distinguishes an empty Harness account from a failed lookup or signed-out state", async () => {
    const options = { activeProvider: "dsh", language: "zh", dshBalance: { recharge: [], bonus: [] } };
    const { context, page, errors } = await openPage("index.html", { width: 1220, height: 740 }, options);
    try {
      await page.waitForSelector("#view-overview:not(.hidden)");
      assert.match(await page.innerText("#gauge-card"), /暂无钱包/);
      assert.match(await page.innerText("#inline-kpis"), /暂无钱包/);
      assert.equal(await page.locator("#gauge-stale-badge, #inline-kpis .critical").count(), 0);
      assert.doesNotMatch(await page.innerText("#gauge-card"), /登录平台账号|¥|\$/);
      assert.equal(await page.textContent('[data-share-scope="dsh"] .share-seg-label'), "DSH");
      assert.equal(await page.textContent('[data-req-scope="dsh"] .share-seg-label'), "DSH");
      assert.deepEqual(errors, []);
    } finally {
      await context.close();
    }
  });

  it("matches Harness decimal, sub-cent, exponent and debt display rules", async () => {
    const { context, page, errors } = await openPage("index.html", { width: 984, height: 584 }, {
      activeProvider: "dsh", language: "en",
      dshBalance: {
        recharge: [{ currency: "CNY", balance: "1.9999999999999999" }],
        bonus: [{ currency: "USD", balance: "0.00999999" }],
      },
    });
    try {
      await page.waitForSelector("#gauge-card .gauge-balance-amount");
      assert.match(await page.innerText("#gauge-card"), /¥1\.99/);
      assert.match(await page.innerText("#gauge-card"), /Bonus · <\$0\.01/);
      const result = await page.evaluate(() =>
        ["0E-16", "1e-16", ".02", "1.999e1", "23.4567890000000000", "-.00001", "-1.005"]
          .map((balance) => window.formatWallets([{ balance, currency: "CNY" }]))
      );
      assert.deepEqual(result, ["¥0.00", "<¥0.01", "¥0.02", "¥19.99", "¥23.45", "-¥0.01", "-¥1.01"]);
      assert.deepEqual(errors, []);
    } finally {
      await context.close();
    }
  });

  it("keeps WorkBuddy independent of CodeBuddy and guides users without desktop logs", async () => {
    const { context, page, errors } = await openPage("index.html", { width: 984, height: 584 }, {
      language: "zh", activeProvider: "doubaowork", missingProviders: ["doubaowork"],
    });
    try {
      await page.waitForSelector("#btn-inline-install");
      assert.match(await page.innerText("#gauge-card"), /未检测到豆包工作本地数据/);
      assert.ok(await page.evaluate(() => {
        const item = document.querySelector("#prov-doubaowork").getBoundingClientRect();
        const list = document.querySelector("#provider-pills").getBoundingClientRect();
        return item.top >= list.top - 1 && item.bottom <= list.bottom + 1;
      }), "the selected desktop source should be visible on first render");
      assert.equal(await page.locator("#gauge-card [data-copy-cmd]").count(), 0);
      assert.equal(await page.isVisible("#btn-inline-settings"), false);
      await page.click("#btn-inline-install");
      const install = await page.evaluate(() => window.__VIBEBAR_E2E_LOG__.find(e => e.cmd === "open_provider_install_page"));
      assert.equal(install.args.provider, "doubaowork");
      await page.click("#prov-workbuddy");
      await page.waitForFunction(() => document.querySelector("#gauge-card").innerText.includes("workbuddy.db"));
      await page.click("#nav-settings");
      await page.click("#tab-settings-clis");
      await page.click('[data-vis-provider="codebuddy"]');
      await page.waitForSelector("#prov-codebuddy.hidden", { state: "hidden" });
      assert.equal(await page.isVisible("#prov-workbuddy"), true);
      assert.deepEqual(errors, []);
    } finally {
      await context.close();
    }
  });

  it("marks a stale Harness balance in the dashboard", async () => {
    const cached = await openPage("index.html", { width: 984, height: 584 }, {
      activeProvider: "dsh", language: "en",
      staleProviders: { dsh: { last_error: "Balance unavailable", fetched_at: "2026-01-01T00:00:00Z" } },
    });
    try {
      await cached.page.waitForSelector("#gauge-stale-badge");
      assert.match(await cached.page.innerText("#gauge-card"), /Bonus · ¥7\.50/);
      assert.deepEqual(cached.errors, []);
    } finally {
      await cached.context.close();
    }
  });

  it("renders offline CLI and desktop token analytics across all views", async () => {
    const { context, page, errors } = await openPage("index.html", { width: 984, height: 640 }, { language: "en" });
    try {
      await page.waitForSelector("#view-overview:not(.hidden)");

      // 1. Verify each new local-only CLI renders provider-specific Local Token Analytics & session count
      const cases = [
        { pid: "qoder", descMatch: "qoder-cn", sessions: "4" },
        { pid: "trae", descMatch: "trae/cli", sessions: "3" },
        { pid: "workbuddy", descMatch: "workbuddy.db", sessions: "8", tokens: "89.6K" },
        { pid: "doubaowork", descMatch: "Input tokens only", sessions: "6", tokens: "9.0K" },
        { pid: "commandcode", descMatch: "commandcode", sessions: "2" },
        { pid: "opencode", descMatch: "opencode.db", sessions: "0" },
      ];
      for (const c of cases) {
        await page.click(`#prov-${c.pid}`);
        await page.waitForFunction(
          (match) => (document.getElementById("gauge-card")?.textContent || "").includes(match),
          c.descMatch,
        );
        if (c.tokens) {
          await page.waitForFunction(
            total => document.querySelector(".chart-hero-total")?.textContent === total, c.tokens,
          );
          assert.doesNotMatch(await page.getAttribute("#btn-refresh", "title"), /quota/i);
          assert.equal(await page.locator("#inline-kpis .kpi-val").nth(1).textContent(), "28");
        }
        const kpiText = await page.textContent("#inline-kpis");
        assert.ok(
          kpiText && kpiText.includes(c.sessions),
          `Expected ${c.pid} KPI sessions (${c.sessions}) in hero KPIs, got: ${kpiText}`,
        );
        await assertNoHorizontalOverflow(page, `overview (${c.pid})`);
      }

      // 2. Check per-source totals in the All view
      await page.click('.scope-link-btn[data-scope="all"]');
      await page.waitForSelector('.source-pill[data-src="qoder"]');
      await page.waitForSelector('.source-pill[data-src="trae"]');
      await page.waitForSelector('.source-pill[data-src="commandcode"]');
      for (const pid of ["workbuddy", "doubaowork"]) {
        await page.click(`.source-pill[data-src="${pid}"]`);
        await page.waitForSelector(`.source-pill[data-src="${pid}"].active`);
        assert.doesNotMatch(await page.getAttribute(`.source-pill[data-src="${pid}"]`, "title"), /: 0 /);
      }
      await page.click('.source-pill[data-src="qoder"]');
      await page.waitForSelector('.source-pill[data-src="qoder"].active');

      // 3. Share Studio scope pills work for the local providers without overflow or runtime errors
      await page.click("#nav-share");
      await page.waitForSelector("#view-share:not(.hidden)");
      for (const pid of ["qoder", "trae", "commandcode", "workbuddy", "doubaowork", "dsh", "opencode"]) {
        await page.click(`#share-scope-seg [data-share-scope="${pid}"]`);
        await page.waitForSelector(`#share-scope-seg [data-share-scope="${pid}"].active`);
      }
      await assertNoHorizontalOverflow(page, "share (14 providers)");

      // 4. Requests view scope pills work for the local providers without overflow
      await page.click("#nav-requests");
      await page.waitForSelector("#view-requests:not(.hidden)");
      for (const pid of ["qoder", "trae", "commandcode", "workbuddy", "doubaowork", "dsh", "opencode"]) {
        await page.click(`#req-scope-seg [data-req-scope="${pid}"]`);
        await page.waitForSelector(`#req-scope-seg [data-req-scope="${pid}"].active`);
      }
      const reqScopesSent = await page.evaluate(() =>
        window.__VIBEBAR_E2E_LOG__
          .filter((e) => e.cmd === "get_request_metrics")
          .map((e) => e.args?.query?.provider),
      );
      assert.ok(reqScopesSent.includes("opencode"), "Expected OpenCode request-metrics scope query");
      await page.click("#req-scope-all");
      await page.waitForSelector('#req-scope-seg [data-req-scope="all"].active');
      await assertNoHorizontalOverflow(page, "requests (14 providers)");

      // 5. Settings -> CLIs & Updates lists 14/14 visible providers and persists custom CLI paths
      await page.click("#nav-settings");
      await page.click("#tab-settings-clis");
      await page.waitForSelector("#settings-panel-clis:not(.hidden)");
      assert.equal(await page.textContent("#badge-visible-count"), "14/14");
      await page.evaluate(() => {
        const d = document.getElementById("cli-paths-disclosure");
        if (d) d.open = true;
      });
      await page.fill("#opt-qoder-path", "/opt/bin/qodercli");
      await page.fill("#opt-trae-path", "/opt/bin/traecli");
      await page.fill("#opt-dsh-path", "/opt/bin/dsh");
      await page.fill("#opt-commandcode-path", "/opt/bin/command-code");
      await page.fill("#opt-opencode-path", "/opt/bin/opencode");
      await page.click("#btn-save-paths");
      const lastSaved = await page.evaluate(() => {
        const updates = window.__VIBEBAR_E2E_LOG__.filter((e) => e.cmd === "update_settings");
        return updates[updates.length - 1]?.args?.settings || {};
      });
      assert.equal(lastSaved.custom_qoder_path, "/opt/bin/qodercli");
      assert.equal(lastSaved.custom_trae_path, "/opt/bin/traecli");
      assert.equal(lastSaved.custom_dsh_path, "/opt/bin/dsh");
      assert.equal(lastSaved.custom_commandcode_path, "/opt/bin/command-code");
      assert.equal(lastSaved.custom_opencode_path, "/opt/bin/opencode");

      assert.deepEqual(errors, [], `New local-token providers E2E errors:\n${errors.join("\n")}`);
    } finally {
      await context.close();
    }
  });

  it("renders OpenCode Go weekly and 5-hour quota in overview and sidebar with local analytics", async () => {
    const { context, page, errors } = await openPage(
      "index.html",
      { width: 984, height: 640 },
      {
        language: "zh",
        activeProvider: "opencode",
        opencodeQuota: {
          weeklyPct: 73,
          fiveHourPct: 42,
          weeklyReset: "3d 4h",
          fiveHourReset: "2h 15m",
        },
      },
    );
    try {
      await page.waitForSelector("#view-overview:not(.hidden)");
      await page.waitForFunction(
        () => document.getElementById("prov-pct-opencode")?.textContent?.trim() === "73%",
      );
      assert.equal((await page.textContent("#prov-pct-opencode")).trim(), "73%");
      assert.equal((await page.textContent("#prov-sub-opencode")).trim(), "OpenCode Go");
      assert.equal(await page.$eval("#prov-bar-opencode", (el) => el.style.width), "73%");
      const sidebarTitle = await page.getAttribute("#prov-opencode", "title");
      assert.ok(sidebarTitle && sidebarTitle.startsWith("OpenCode"), sidebarTitle);

      // Core quota card starts on weekly, then toggles to 5H; each has its own reset time.
      const weeklyGauge = await page.innerText("#gauge-card");
      assert.match(weeklyGauge, /73(?:\.0)?%/);
      assert.match(weeklyGauge, /3d 4h 后重置/);
      await page.click('#gauge-card .gauge-toggle-btn[data-gw="5h"]');
      await page.waitForFunction(
        () => (document.querySelector("#gauge-card .gauge-num")?.textContent || "") === "42.0%",
      );
      const fiveHourGauge = await page.innerText("#gauge-card");
      assert.match(fiveHourGauge, /42(?:\.0)?%/);
      assert.match(fiveHourGauge, /2h 15m 后重置/);

      // Hero KPIs & pools card expose both remaining windows; monthly quota is absent.
      const kpiText = await page.innerText("#inline-kpis");
      assert.match(kpiText, /73(?:\.0)?%/);
      assert.match(kpiText, /42(?:\.0)?%/);
      assert.match(kpiText, /每周总额度/);
      assert.match(kpiText, /5小时限额/);
      const poolsText = await page.innerText("#pools-card");
      assert.match(poolsText, /OpenCode Go/);
      assert.match(poolsText, /73\.00%/);
      assert.match(poolsText, /42\.00%/);
      assert.match(poolsText, /3d 4h 后重置/);
      assert.match(poolsText, /2h 15m 后重置/);
      assert.doesNotMatch(poolsText, /Monthly|月度|月额度/);

      // Local token analytics remains rendered alongside official quota.
      await page.waitForSelector("#analytics-card");
      const analyticsText = await page.innerText("#analytics-card");
      assert.ok(analyticsText.length > 0);
      await assertNoHorizontalOverflow(page, "opencode-go overview");
      assert.deepEqual(errors, [], `OpenCode Go E2E errors:\n${errors.join("\n")}`);
    } finally {
      await context.close();
    }
  });

  it("renders real exhausted 0% OpenCode Go quota without hiding sidebar percentage", async () => {
    const { context, page, errors } = await openPage(
      "index.html",
      { width: 984, height: 640 },
      {
        language: "en",
        activeProvider: "opencode",
        opencodeQuota: { weeklyPct: 0, fiveHourPct: 0 },
      },
    );
    try {
      await page.waitForSelector("#view-overview:not(.hidden)");
      await page.waitForFunction(
        () => document.getElementById("prov-pct-opencode")?.textContent?.trim() === "0%",
      );
      assert.equal((await page.textContent("#prov-pct-opencode")).trim(), "0%");
      assert.ok(
        !(await page.$eval("#prov-pct-opencode", (el) => el.classList.contains("hidden"))),
      );
      const gaugeText = await page.innerText("#gauge-card");
      assert.match(gaugeText, /0%/);
      assert.match(gaugeText, /Resets in 3d 4h/);
      const poolsText = await page.innerText("#pools-card");
      assert.match(poolsText, /0\.00%/);
      assert.match(poolsText, /Used 100(?:\.00)?%/);
      assert.deepEqual(errors, [], `OpenCode Go 0% E2E errors:\n${errors.join("\n")}`);
    } finally {
      await context.close();
    }
  });

  it("marks cached OpenCode Go quota stale on refresh failure and shows unavailable without fake 0%", async () => {
    const stalePage = await openPage(
      "index.html",
      { width: 984, height: 640 },
      {
        language: "zh",
        activeProvider: "opencode",
        opencodeQuota: { weeklyPct: 61, fiveHourPct: 27 },
        staleProviders: {
          opencode: {
            last_error: "OpenCode Go quota unavailable: response omitted required Go quota fields.",
            fetched_at: "2026-01-01T00:00:00Z",
          },
        },
      },
    );
    try {
      await stalePage.page.waitForSelector("#gauge-stale-badge");
      assert.equal((await stalePage.page.textContent("#prov-pct-opencode")).trim(), "61%");
      assert.equal((await stalePage.page.textContent("#prov-sub-opencode")).trim(), "旧数据");
      assert.ok(
        await stalePage.page.$eval("#prov-pct-opencode", (el) => el.classList.contains("stale")),
      );
      assert.match(await stalePage.page.innerText("#gauge-card"), /旧数据/);
      assert.match(await stalePage.page.innerText("#gauge-card"), /61(?:\.0)?%/);
      assert.deepEqual(
        stalePage.errors,
        [],
        `OpenCode Go stale E2E errors:\n${stalePage.errors.join("\n")}`,
      );
    } finally {
      await stalePage.context.close();
    }

    const unavailable = await openPage(
      "index.html",
      { width: 984, height: 640 },
      { language: "zh", activeProvider: "opencode", opencodeQuota: { unavailable: true } },
    );
    try {
      await unavailable.page.waitForSelector("#view-overview:not(.hidden)");
      const pctState = await unavailable.page.$eval("#prov-pct-opencode", (el) => ({
        hidden: el.classList.contains("hidden"),
        text: el.textContent.trim(),
      }));
      assert.equal(pctState.hidden, true, "Unavailable quota must hide sidebar percentage");
      assert.equal(pctState.text, "");
      const gaugeText = await unavailable.page.innerText("#gauge-card");
      assert.doesNotMatch(gaugeText, /0%|0\.0%/);
      const kpiText = await unavailable.page.innerText("#inline-kpis");
      assert.match(kpiText, /--/);
      assert.doesNotMatch(kpiText, /\b0%/);
      assert.deepEqual(
        unavailable.errors,
        [],
        `OpenCode Go unavailable E2E errors:\n${unavailable.errors.join("\n")}`,
      );
    } finally {
      await unavailable.context.close();
    }
  });

  it("renders uninstalled TRAE without duplicate CLI text and keeps hero KPIs consistent", async () => {
    const { context, page, errors } = await openPage(
      "index.html",
      { width: 984, height: 640 },
      {
        activeProvider: "trae",
        missingProviders: ["trae"],
        hiddenProviders: [],
        language: "zh",
      },
    );
    try {
      await page.waitForSelector("#view-overview:not(.hidden)");
      const zhTitle = (await page.textContent("#gauge-card .gauge-state-title"))?.trim();
      assert.equal(zhTitle, "未检测到 TRAE CLI");
      const kpiText = (await page.textContent("#inline-kpis")) || "";
      assert.ok(
        !kpiText.includes("本地会话"),
        `Uninstalled TRAE with no snapshot must not show Local Sessions KPI, got: ${kpiText}`,
      );

      // Switch to English and confirm "TRAE CLI not found" (never "TRAE CLI CLI not found")
      await page.click("#nav-settings");
      await page.click("#tab-settings-general");
      await page.click('#language-segmented [data-lang="en"]');
      await page.click("#prov-trae");
      await page.click("#nav-overview");
      await page.waitForSelector("#view-overview:not(.hidden)");
      const enTitle = (await page.textContent("#gauge-card .gauge-state-title"))?.trim();
      assert.equal(enTitle, "TRAE CLI not found");

      assert.deepEqual(errors, [], `Uninstalled TRAE E2E errors:\n${errors.join("\n")}`);
    } finally {
      await context.close();
    }
  });

  it("guides users on >30D CLI session retention only when older data is absent and CLI is capped", async () => {
    const { context, page, errors } = await openPage(
      "index.html",
      { width: 984, height: 650 },
      {
        activeProvider: "claude",
        emptyOlderThan30dProviders: ["claude", "codex"],
        hiddenProviders: [],
        language: "zh",
      },
    );
    try {
      await page.waitForSelector("#view-overview:not(.hidden)");
      // Switch Overview to 180D on Claude (0 tokens >30D + default 30d cap -> shows inline hint!)
      await page.click('#analytics-card .range-btn[data-range="last_180d"]');
      await page.waitForSelector("#analytics-card .analytics-retention-bar");
      const claudeHint = (await page.textContent("#analytics-card .analytics-retention-bar")) || "";
      assert.ok(
        claudeHint.includes("Claude Code") && claudeHint.includes("30"),
        `Expected Claude 30d retention hint in Overview 180D, got: ${claudeHint}`,
      );
      await assertNoHorizontalOverflow(page, "overview 180d retention hint");

      // Switch to Codex 180D (also 0 tokens >30D, but Codex has NO 30d auto-delete -> zero false banner!)
      await page.click("#prov-codex");
      await page.waitForTimeout(80);
      assert.equal(
        await page.locator("#analytics-card .analytics-retention-bar").count(),
        0,
        "Codex must never show a false 30d session cleanup warning",
      );

      // Switch back to Claude, check Models Detail 180D shows leader retention bar
      await page.click("#prov-claude");
      await page.click("#nav-models");
      await page.waitForSelector("#leaderboard-card .leader-retention-bar");

      // Check Share Studio 180D on Claude shows share retention bar OUTSIDE <canvas>
      await page.click("#nav-share");
      await page.waitForSelector("#view-share:not(.hidden)");
      await page.click('.share-seg-btn[data-share-scope="claude"]');
      await page.click("#share-range-180d");
      await page.waitForSelector("#share-retention-bar:not(.hidden)");

      // Open pure read-only guide modal from the Share banner
      await page.click("#share-retention-bar [data-open-retention-guide]");
      await page.waitForSelector("#retention-guide-modal:not(.hidden)");
      const modalText = (await page.textContent("#retention-guide-modal")) || "";
      assert.ok(modalText.includes("cleanupPeriodDays"), "Modal must show cleanupPeriodDays snippet");
      assert.ok(modalText.includes("~/.claude/settings.json"), "Modal must show Claude settings path");
      assert.ok(
        modalText.includes("codebuddy config set -g cleanupPeriodDays 180"),
        "Modal must show CodeBuddy CLI command",
      );

      // Click Reveal File -> invokes allowlisted pure read-only IPC `open_cli_retention_settings`
      await page.click('#retention-guide-modal [data-retention-open="claude"]');
      await page.waitForFunction(() =>
        window.__VIBEBAR_E2E_LOG__.some(
          (e) => e.cmd === "open_cli_retention_settings" && e.args?.cliId === "claude",
        ),
      );

      // Verify compact 720x440 modal layout has zero horizontal overflow
      await page.setViewportSize({ width: 720, height: 440 });
      await page.waitForTimeout(60);
      await assertNoHorizontalOverflow(page, "retention modal 720x440");

      // ESC closes modal cleanly (does not leave current view!)
      await page.keyboard.press("Escape");
      await page.waitForSelector("#retention-guide-modal", { state: "hidden" });
      await page.waitForSelector("#view-share:not(.hidden)");

      // Dismiss Claude banner -> hides across views, while Settings permanent entry still opens guide!
      await page.click("#share-retention-bar [data-dismiss-retention]");
      await page.waitForSelector("#share-retention-bar", { state: "hidden" });

      await page.click("#nav-settings");
      await page.click("#tab-settings-clis");
      await page.waitForSelector("#settings-retention-group");
      const badgeText = (await page.textContent("#badge-cli-retention"))?.trim() || "";
      assert.ok(badgeText.includes("30"), `Expected Settings retention badge, got: ${badgeText}`);
      await page.click("#btn-open-retention-guide");
      await page.waitForSelector("#retention-guide-modal:not(.hidden)");
      await page.click("#btn-retention-close");
      await page.waitForSelector("#retention-guide-modal", { state: "hidden" });

      assert.deepEqual(errors, [], `Retention guidance E2E errors:\n${errors.join("\n")}`);
    } finally {
      await context.close();
    }
  });

  it("renders Qoder live Credits quota alongside local analytics and distinguishes Desktop-only offline mode", async () => {
    const live = await openPage(
      "index.html",
      { width: 984, height: 640 },
      {
        language: "en",
        activeProvider: "qoder",
        qoderQuota: {
          plan: "Pro",
          account: "dev@example.com",
          planPct: 77.5,
          addonPct: 80,
          planStatus: "Monthly Plan Credits · 1550/2000 left",
          addonStatus: "Add-on Credits · 400/500 left",
          resetsIn: "14d 2h",
        },
      },
    );
    try {
      await live.page.waitForSelector("#view-overview:not(.hidden)");
      await live.page.waitForFunction(
        () => document.getElementById("prov-pct-qoder")?.textContent?.trim() === "78%",
      );
      assert.equal((await live.page.textContent("#prov-sub-qoder")).trim(), "Pro");
      const kpiText = await live.page.innerText("#inline-kpis");
      assert.match(kpiText, /Plan Credits/);
      assert.match(kpiText, /Add-on Credits/);
      assert.match(kpiText, /77\.5%|78%/);
      assert.match(kpiText, /80(?:\.0)?%/);
      const poolsText = await live.page.innerText("#pools-card");
      assert.match(poolsText, /QODER CREDITS/);
      assert.match(poolsText, /Monthly Plan Credits · 1550\/2000 left/);
      assert.match(poolsText, /14d 2h/);
      assert.match(poolsText, /ADD-ON CREDITS/);
      await assertNoHorizontalOverflow(live.page, "qoder live credits overview");
      assert.deepEqual(live.errors, [], `Qoder live credits E2E errors:\n${live.errors.join("\n")}`);
    } finally {
      await live.context.close();
    }

    const desktopOnly = await openPage(
      "index.html",
      { width: 984, height: 640 },
      {
        language: "zh",
        activeProvider: "qoder",
        qoderQuota: { desktopOnly: true },
      },
    );
    try {
      await desktopOnly.page.waitForSelector("#view-overview:not(.hidden)");
      const gaugeText = await desktopOnly.page.innerText("#gauge-card");
      assert.match(gaugeText, /qoder-cn/);
      assert.match(gaugeText, /qodercli login|qoderclicn login/);
      assert.doesNotMatch(gaugeText, /旧数据|同步失败/);
      assert.equal(await desktopOnly.page.$("#gauge-stale-badge"), null);

      await desktopOnly.page.click("#nav-settings");
      await desktopOnly.page.click("#tab-settings-clis");
      await desktopOnly.page.waitForSelector("#settings-panel-clis:not(.hidden)");
      await desktopOnly.page.evaluate(() => {
        const d = document.getElementById("cli-paths-disclosure");
        if (d) d.open = true;
      });
      const qoderStatus = (await desktopOnly.page.textContent("#cli-status-qoder"))?.trim() || "";
      assert.match(qoderStatus, /已检测到本地日志（离线统计）/);
      const dotHasDetected = await desktopOnly.page.$eval("#cli-dot-qoder", (el) =>
        el.classList.contains("detected"),
      );
      assert.equal(dotHasDetected, true);
      assert.deepEqual(desktopOnly.errors, [], `Qoder desktop-only E2E errors:\n${desktopOnly.errors.join("\n")}`);
    } finally {
      await desktopOnly.context.close();
    }
  });

  it("applies FrostGauge branding, frosted/solid surface toggle, comfortable typography, and narrow-window scrolling", async () => {
    const { context, page, errors } = await openPage("index.html", undefined, {
      platform: "MacIntel",
    });
    try {
      await page.waitForSelector("#view-overview:not(.hidden)");
      assert.equal(await page.title(), "FrostGauge");
      assert.equal((await page.textContent(".brand-name"))?.trim(), "FrostGauge");

      // Verify top-left brand mark has NO outer box, border, background, or shadow
      const checkBorderlessMark = async (tag) => {
        const m = await page.$eval(".brand-mark", (el) => {
          const cs = getComputedStyle(el);
          const svg = el.querySelector("svg");
          const sr = svg.getBoundingClientRect();
          const er = el.getBoundingClientRect();
          return {
            bg: cs.backgroundColor,
            borderW: parseFloat(cs.borderTopWidth),
            shadow: cs.boxShadow,
            color: cs.color,
            w: er.width,
            h: er.height,
            svgW: sr.width,
            svgH: sr.height,
            viewBox: svg.getAttribute("viewBox"),
            hasRect: Boolean(svg.querySelector("rect")),
          };
        });
        assert.equal(m.bg, "rgba(0, 0, 0, 0)", `${tag}: brand mark must be transparent`);
        assert.equal(m.borderW, 0, `${tag}: brand mark must have no border`);
        assert.equal(m.shadow, "none", `${tag}: brand mark must have no box-shadow`);
        assert.equal(m.hasRect, false, `${tag}: brand mark must not draw an outer rect`);
        assert.equal(m.viewBox, "0 0 100 100", `${tag}: brand mark must use unified 100x100 master`);
        assert.ok(m.svgW >= 20 && m.svgH >= 20 && m.svgW <= m.w + 1 && m.svgH <= m.h + 1, `${tag}: clipped or tiny mark ${JSON.stringify(m)}`);
        return m;
      };
      const lightMark = await checkBorderlessMark("light");
      assert.equal(lightMark.color, "rgb(11, 12, 14)", "light brand mark must be stark black monochrome");

      // Open Settings -> General and verify typography scale & surface toggle
      await page.click("#nav-settings");
      await page.waitForSelector("#settings-panel-general:not(.hidden)");

      const rowTitleSize = await page.$eval(".settings-row-title", (el) =>
        parseFloat(getComputedStyle(el).fontSize),
      );
      const rowSubSize = await page.$eval("#sub-surface", (el) =>
        parseFloat(getComputedStyle(el).fontSize),
      );
      assert.ok(rowTitleSize >= 14 && rowTitleSize <= 16, `expected 14-16px title, got ${rowTitleSize}`);
      assert.ok(rowSubSize >= 12 && rowSubSize <= 13.5, `expected 12-13.5px sub, got ${rowSubSize}`);

      // Toggle Solid vs Frosted surface
      await page.click("#btn-frosted-off");
      assert.equal(
        await page.evaluate(() => document.documentElement.dataset.frosted),
        "off",
      );
      await page.click("#btn-frosted-on");
      assert.equal(
        await page.evaluate(() => document.documentElement.dataset.frosted),
        "on",
      );

      // Verify Menu Bar segmented controls at narrow viewport (700x500) do not clip horizontally
      await page.setViewportSize({ width: 700, height: 500 });
      await page.click("#tab-settings-menubar");
      await page.waitForSelector("#settings-panel-menubar:not(.hidden)");
      const menubarOverflow = await page.evaluate(() => {
        const panel = document.getElementById("settings-panel-menubar");
        return panel.scrollWidth - panel.clientWidth;
      });
      assert.ok(menubarOverflow <= 2, `menubar panel overflowed by ${menubarOverflow}px at 700px width`);

      // Verify Overview & Requests remain vertically scrollable at narrow viewport
      await page.click("#nav-overview");
      await page.waitForSelector("#view-overview:not(.hidden)");
      const overviewOverflowY = await page.$eval("#view-overview", (el) => getComputedStyle(el).overflowY);
      assert.equal(overviewOverflowY, "auto");

      await page.click("#nav-requests");
      await page.waitForSelector("#view-requests:not(.hidden)");
      const reqOverflowY = await page.$eval("#view-requests", (el) => getComputedStyle(el).overflowY);
      assert.equal(reqOverflowY, "auto");

      assert.deepEqual(errors, []);
    } finally {
      await context.close();
    }
  });

  it("renders the unified monochrome FrostGauge hex-gauge mark in icon-only and tokens-only menu bar previews", async () => {
    const { context, page, errors } = await openPage("index.html", undefined, {
      platform: "MacIntel",
    });
    const inspectTrayIcon = () =>
      page.$eval("#tray-preview-strip", (strip) => {
        const svg = strip.querySelector(".tray-preview-icon svg");
        const r = svg?.getBoundingClientRect();
        return {
          providerCount: strip.querySelectorAll("[data-preview-provider]").length,
          hasTokens: Boolean(strip.textContent?.includes("Tokens")),
          viewBox: svg?.getAttribute("viewBox"),
          hasRect: Boolean(svg?.querySelector("rect")),
          hasCircle: Boolean(svg?.querySelector("circle")),
          polygonCount: svg ? svg.querySelectorAll("polygon").length : 0,
          pathCount: svg ? svg.querySelectorAll("path").length : 0,
          w: r ? Math.round(r.width) : 0,
          h: r ? Math.round(r.height) : 0,
        };
      });
    try {
      await page.waitForSelector("#view-overview:not(.hidden)");
      const uiScale = await page.evaluate(
        () => parseFloat(getComputedStyle(document.documentElement).getPropertyValue("--ui-scale")) || 1
      );
      const expectedIconPx = Math.round(15 * uiScale);
      await page.click("#nav-settings");
      await page.click("#tab-settings-menubar");
      await page.waitForSelector("#settings-panel-menubar:not(.hidden)");

      // Default quota mode keeps real vendor icons
      const defaultState = await inspectTrayIcon();
      assert.ok(defaultState.providerCount >= 1, `expected vendor icon in default quota mode: ${JSON.stringify(defaultState)}`);

      // Turn quota display Off with Tokens On -> tokens-only preview uses FrostGauge hex-gauge master
      await page.click("#btn-tray-mode-off");
      const tokChecked = await page.$eval("#opt-tray-tokens", (el) => el.checked);
      if (!tokChecked) await page.click("label[for='opt-tray-tokens']");
      await page.waitForTimeout(80);
      const tokensOnly = await inspectTrayIcon();
      assert.equal(tokensOnly.providerCount, 0);
      assert.equal(tokensOnly.hasTokens, true);
      assert.equal(tokensOnly.viewBox, "0 0 100 100", `tokens-only must use unified master: ${JSON.stringify(tokensOnly)}`);
      assert.equal(tokensOnly.hasRect, false, "tokens-only must not use old rounded-rect icon");
      assert.equal(tokensOnly.hasCircle, false, "tokens-only must not use old gauge circle");
      assert.equal(tokensOnly.pathCount, 3);
      assert.equal(tokensOnly.polygonCount, 1);
      assert.equal(tokensOnly.w, expectedIconPx);
      assert.equal(tokensOnly.h, expectedIconPx);

      // Turn Tokens Off -> icon-only preview uses FrostGauge hex-gauge master with zero extra width
      await page.click("label[for='opt-tray-tokens']");
      await page.waitForTimeout(80);
      const iconOnly = await inspectTrayIcon();
      assert.equal(iconOnly.providerCount, 0);
      assert.equal(iconOnly.hasTokens, false);
      assert.equal(iconOnly.viewBox, "0 0 100 100", `icon-only must use unified master: ${JSON.stringify(iconOnly)}`);
      assert.equal(iconOnly.hasRect, false, "icon-only must not use old rounded-rect icon");
      assert.equal(iconOnly.hasCircle, false, "icon-only must not use old gauge circle");
      assert.equal(iconOnly.pathCount, 3);
      assert.equal(iconOnly.polygonCount, 1);
      assert.equal(iconOnly.w, expectedIconPx);
      assert.equal(iconOnly.h, expectedIconPx);

      assert.deepEqual(errors, []);
    } finally {
      await context.close();
    }
  });

  it("keeps the Requests CLI scope 'All' pill label visible and high-contrast at 720x560 across all theme × surface combos", async () => {
    const { context, page, errors } = await openPage("index.html", undefined, {
      platform: "MacIntel",
    });
    try {
      await page.setViewportSize({ width: 720, height: 560 });
      await page.waitForSelector("#view-overview:not(.hidden)");
      await page.click("#nav-requests");
      await page.waitForSelector("#view-requests:not(.hidden)");

      for (const [theme, frosted] of [
        ["light", "on"],
        ["light", "off"],
        ["dark", "on"],
        ["dark", "off"],
      ]) {
        await page.evaluate(
          ({ theme, frosted }) => {
            document.documentElement.dataset.theme = theme;
            document.documentElement.dataset.frosted = frosted;
          },
          { theme, frosted },
        );
        await page.waitForTimeout(40);
        const state = await page.evaluate(() => {
          const seg = document.getElementById("req-scope-seg");
          const btn = document.getElementById("req-scope-all");
          const lbl = document.getElementById("req-scope-all-label");
          const thumb = document.getElementById("req-scope-thumb");
          const segR = seg.getBoundingClientRect();
          const btnR = btn.getBoundingClientRect();
          const lblR = lbl.getBoundingClientRect();
          const btnCs = getComputedStyle(btn);
          const lblCs = getComputedStyle(lbl);
          const thumbCs = getComputedStyle(thumb);
          const midX = lblR.left + lblR.width / 2;
          const midY = lblR.top + lblR.height / 2;
          const hit = document.elementFromPoint(midX, midY);
          return {
            text: (lbl.textContent || "").trim(),
            btnBg: btnCs.backgroundColor,
            btnColor: btnCs.color,
            lblColor: lblCs.color,
            lblOpacity: parseFloat(lblCs.opacity),
            lblVis: lblCs.visibility,
            thumbDisplay: thumbCs.display,
            segScrollOvY: seg.scrollHeight - seg.clientHeight,
            insideSeg:
              lblR.left >= segR.left - 1 &&
              lblR.right <= segR.right + 1 &&
              lblR.top >= segR.top - 1 &&
              lblR.bottom <= segR.bottom + 1,
            lblW: lblR.width,
            lblH: lblR.height,
            btnW: btnR.width,
            hitIsLabelOrBtn: hit === lbl || hit === btn,
          };
        });
        const tag = `${theme}/${frosted}`;
        assert.ok(state.text.length > 0, `${tag}: All label empty`);
        assert.equal(state.thumbDisplay, "none", `${tag}: #req-scope-thumb must be hidden so it cannot cover label`);
        assert.notEqual(state.btnBg, "rgba(0, 0, 0, 0)", `${tag}: active All pill must carry its own background`);
        assert.notEqual(state.lblColor, state.btnBg, `${tag}: label color must contrast with pill background`);
        assert.equal(state.lblOpacity, 1, `${tag}: label opacity must be 1`);
        assert.equal(state.lblVis, "visible", `${tag}: label must be visible`);
        assert.ok(state.lblW > 8 && state.lblH > 8, `${tag}: label collapsed ${JSON.stringify(state)}`);
        assert.equal(state.insideSeg, true, `${tag}: label clipped by scope container ${JSON.stringify(state)}`);
        assert.ok(state.segScrollOvY <= 2, `${tag}: scope container overflows vertically by ${state.segScrollOvY}px`);
        assert.equal(state.hitIsLabelOrBtn, true, `${tag}: label occluded at center`);
      }

      assert.deepEqual(errors, []);
    } finally {
      await context.close();
    }
  });

  it("supports DeepSeek balance in menu bar custom/follow modes with exact decimal totals and safe states", async () => {
    const inspectTray = async (page) =>
      page.evaluate(() => {
        const strip = document.getElementById("tray-preview-strip");
        const items = [...strip.querySelectorAll("[data-preview-provider]")].map((el) => ({
          provider: el.dataset.previewProvider,
          singleLine: el.classList.contains("tray-preview-item-single"),
          hasLabel: Boolean(el.querySelector(".tray-preview-k")),
          value: (el.querySelector(".tray-preview-value-only, .tray-preview-v")?.textContent || "").trim(),
          placeholder: Boolean(el.querySelector(".is-placeholder")),
          iconFill: el.querySelector(".tray-preview-icon svg path")?.getAttribute("fill") || "",
        }));
        return {
          items,
          hasTokens: Boolean(strip.querySelector("[data-preview-tokens]")),
          hasFrostGaugeFallback: Boolean(strip.querySelector('.tray-preview-icon svg[viewBox="0 0 100 100"]')),
          metricHidden: Boolean(document.getElementById("tray-metric-row")?.classList.contains("hidden")),
          chipVisible: !document.querySelector('[data-tray-provider="dsh"]')?.classList.contains("hidden"),
          chipPressed: document.querySelector('[data-tray-provider="dsh"]')?.getAttribute("aria-pressed"),
        };
      });

    // 1. Standard recharge + bonus = ¥12.34: custom mixed, dsh-only, tokens, and off
    const c1 = await openPage("index.html", undefined, {
      platform: "MacIntel",
      dshBalance: {
        recharge: [{ currency: "CNY", balance: "10.00" }],
        bonus: [{ currency: "CNY", balance: "2.34" }],
      },
      initialSettings: {
        active_provider: "dsh",
        hidden_providers: [],
        show_tray_title: true,
        show_tray_tokens: true,
        tray_quota_providers: ["antigravity", "claude", "dsh"],
      },
    });
    try {
      await c1.page.waitForSelector("#view-overview:not(.hidden)");

      // Exact decimal math parity checks (recharge + bonus per currency)
      const calc = await c1.page.evaluate(() => ({
        sum: window.formatWalletTotal({ recharge: [{ currency: "CNY", balance: "10.00" }], bonus: [{ currency: "CNY", balance: "2.34" }] }),
        trunc: window.formatWalletTotal({ recharge: [{ currency: "CNY", balance: "12.349" }], bonus: [] }),
        zero: window.formatWalletTotal({ recharge: [{ currency: "CNY", balance: "0E-16" }], bonus: [{ currency: "CNY", balance: "0.00" }] }),
        subCent: window.formatWalletTotal({ recharge: [{ currency: "CNY", balance: "0.004" }], bonus: [{ currency: "CNY", balance: "0.004" }] }),
        debt: window.formatWalletTotal({ recharge: [{ currency: "CNY", balance: "-0.004" }], bonus: [] }),
        usd: window.formatWalletTotal({ recharge: [{ currency: "USD", balance: "10.00" }], bonus: [{ currency: "USD", balance: "2.34" }] }),
        dual: window.formatWalletTotal({ recharge: [{ currency: "USD", balance: "1.20" }, { currency: "CNY", balance: "10.00" }], bonus: [{ currency: "CNY", balance: "2.34" }] }),
        empty: window.formatWalletTotal({ recharge: [], bonus: [] }),
      }));
      assert.deepEqual(calc, {
        sum: "¥12.34",
        trunc: "¥12.34",
        zero: "¥0.00",
        subCent: "<¥0.01",
        debt: "-¥0.01",
        usd: "$12.34",
        dual: "¥12.34 · $1.20",
        empty: null,
      });

      await c1.page.click("#nav-settings");
      await c1.page.click("#tab-settings-menubar");
      await c1.page.waitForSelector("#settings-panel-menubar:not(.hidden)");

      const mixed = await inspectTray(c1.page);
      assert.equal(mixed.chipVisible, true);
      assert.equal(mixed.chipPressed, "true");
      assert.equal(mixed.hasTokens, true);
      assert.equal(mixed.metricHidden, false, "mixed mode must keep metric selector visible for % providers");
      const dshMixed = mixed.items.find((i) => i.provider === "dsh");
      assert.deepEqual(dshMixed, {
        provider: "dsh",
        singleLine: true,
        hasLabel: false,
        value: "¥12.34",
        placeholder: false,
        iconFill: "currentColor",
      });
      assert.ok(mixed.items.find((i) => i.provider === "antigravity")?.value.endsWith("%"));
      assert.ok(mixed.items.find((i) => i.provider === "claude")?.value.endsWith("%"));

      // Unpin Agy and Claude -> DSH-only hides metric selector and shows single-line whale + ¥12.34
      await c1.page.click('[data-tray-provider="antigravity"]');
      await c1.page.click('[data-tray-provider="claude"]');
      await c1.page.waitForTimeout(80);
      const dshOnly = await inspectTray(c1.page);
      assert.equal(dshOnly.items.length, 1);
      assert.equal(dshOnly.items[0].provider, "dsh");
      assert.equal(dshOnly.items[0].singleLine, true);
      assert.equal(dshOnly.items[0].hasLabel, false);
      assert.equal(dshOnly.items[0].value, "¥12.34");
      assert.equal(dshOnly.metricHidden, true, "DSH-only mode must hide percentage metric selector");

      // Follow-active DSH keeps ¥12.34
      await c1.page.click("#btn-tray-mode-follow");
      await c1.page.waitForTimeout(80);
      const follow = await inspectTray(c1.page);
      assert.equal(follow.items.length, 1);
      assert.equal(follow.items[0].value, "¥12.34");
      assert.equal(follow.metricHidden, true);

      // Quota off hides DSH balance cleanly
      await c1.page.click("#btn-tray-mode-off");
      await c1.page.waitForTimeout(80);
      const off = await inspectTray(c1.page);
      assert.equal(off.items.length, 0);
      assert.equal(off.hasFrostGaugeFallback, true);

      assert.deepEqual(c1.errors, []);
    } finally {
      await c1.context.close();
    }

    // 2. Signed-out / unknown DSH must NEVER show fake ¥0.00
    const c2 = await openPage("index.html", undefined, {
      platform: "MacIntel",
      dshSignedOut: true,
      initialSettings: {
        active_provider: "dsh",
        hidden_providers: [],
        show_tray_title: true,
        show_tray_tokens: false,
        tray_quota_providers: ["dsh"],
      },
    });
    try {
      await c2.page.click("#nav-settings");
      await c2.page.click("#tab-settings-menubar");
      await c2.page.waitForSelector("#settings-panel-menubar:not(.hidden)");
      const pinnedEmpty = await inspectTray(c2.page);
      assert.equal(pinnedEmpty.items.length, 1);
      assert.equal(pinnedEmpty.items[0].value, "—");
      assert.equal(pinnedEmpty.items[0].placeholder, true);

      await c2.page.click("#btn-tray-mode-follow");
      await c2.page.waitForTimeout(80);
      const followEmpty = await inspectTray(c2.page);
      assert.equal(followEmpty.items.length, 0);
      assert.equal(followEmpty.hasFrostGaugeFallback, true);
      assert.deepEqual(c2.errors, []);
    } finally {
      await c2.context.close();
    }

    // 3. Real zero balance displays ¥0.00 explicitly (not placeholder)
    const c3 = await openPage("index.html", undefined, {
      platform: "MacIntel",
      dshBalance: {
        recharge: [{ currency: "CNY", balance: "0E-16" }],
        bonus: [{ currency: "CNY", balance: "0.00" }],
      },
      initialSettings: {
        active_provider: "dsh",
        hidden_providers: [],
        show_tray_title: true,
        show_tray_tokens: false,
        tray_quota_providers: ["dsh"],
      },
    });
    try {
      await c3.page.click("#nav-settings");
      await c3.page.click("#tab-settings-menubar");
      await c3.page.waitForSelector("#settings-panel-menubar:not(.hidden)");
      const zeroState = await inspectTray(c3.page);
      assert.equal(zeroState.items[0].value, "¥0.00");
      assert.equal(zeroState.items[0].placeholder, false);
      assert.deepEqual(c3.errors, []);
    } finally {
      await c3.context.close();
    }

    // 4. Refreshing DSH shows "…" placeholder (never fake ¥0.00)
    const c4 = await openPage("index.html", undefined, {
      platform: "MacIntel",
      dshSignedOut: true,
      dshRefreshing: true,
      initialSettings: {
        active_provider: "dsh",
        hidden_providers: [],
        show_tray_title: true,
        show_tray_tokens: false,
        tray_quota_providers: ["dsh"],
      },
    });
    try {
      await c4.page.click("#nav-settings");
      await c4.page.click("#tab-settings-menubar");
      await c4.page.waitForSelector("#settings-panel-menubar:not(.hidden)");
      const refreshingState = await inspectTray(c4.page);
      assert.equal(refreshingState.items[0].value, "…");
      assert.equal(refreshingState.items[0].placeholder, true);
      assert.deepEqual(c4.errors, []);
    } finally {
      await c4.context.close();
    }
  });

  it("keeps the last known tray preview value while providers refresh instead of flickering to an ellipsis", async () => {
    const { context, page, errors } = await openPage("index.html", { width: 984, height: 584 }, {
      platform: "MacIntel",
      refreshingProviders: ["antigravity", "dsh"],
      dshBalance: {
        recharge: [{ currency: "CNY", balance: "42.1875" }],
        bonus: [{ currency: "CNY", balance: "7.50" }],
      },
      initialSettings: {
        active_provider: "antigravity",
        hidden_providers: [],
        show_tray_title: true,
        show_tray_tokens: false,
        tray_quota_providers: ["antigravity", "dsh"],
        tray_quota_metric: "weekly",
      },
    });
    try {
      await page.waitForSelector("#view-overview:not(.hidden)");
      await page.click("#nav-settings");
      await page.click("#tab-settings-menubar");
      await page.waitForSelector("#settings-panel-menubar:not(.hidden)");
      const state = await page.evaluate(() => {
        const strip = document.getElementById("tray-preview-strip");
        return [...strip.querySelectorAll("[data-preview-provider]")].map((el) => ({
          provider: el.dataset.previewProvider,
          value: (el.querySelector(".tray-preview-value-only, .tray-preview-v")?.textContent || "").trim(),
          placeholder: Boolean(el.querySelector(".is-placeholder")),
        }));
      });
      assert.deepEqual(state.find((i) => i.provider === "antigravity"), {
        provider: "antigravity",
        value: "78%",
        placeholder: false,
      });
      assert.deepEqual(state.find((i) => i.provider === "dsh"), {
        provider: "dsh",
        value: "¥49.68",
        placeholder: false,
      });
      assert.deepEqual(errors, []);
    } finally {
      await context.close();
    }
  });

  it("keeps long provider names inside their visibility chips without overflow", async () => {
    for (const viewport of [{ width: 984, height: 584 }, { width: 720, height: 560 }]) {
      const { context, page, errors } = await openPage("index.html", viewport);
      try {
        await page.waitForSelector("#view-overview:not(.hidden)");
        await page.click("#nav-settings");
        await page.click("#tab-settings-clis");
        await page.waitForSelector("#settings-panel-clis:not(.hidden)");
        const metrics = await page.evaluate(() => {
          const chips = [...document.querySelectorAll("#provider-vis-chips .prov-vis-chip")];
          return chips.map((btn) => {
            const label = btn.querySelector("span");
            const check = btn.querySelector(".chip-check");
            const btnR = btn.getBoundingClientRect();
            const labelR = label.getBoundingClientRect();
            const checkR = check.getBoundingClientRect();
            return {
              provider: btn.dataset.visProvider,
              overflow: btn.scrollWidth - btn.clientWidth,
              labelInside: labelR.left >= btnR.left - 1 && labelR.right <= btnR.right + 1,
              checkInside: checkR.width === 0 || checkR.right <= btnR.right + 1,
            };
          });
        });
        assert.ok(metrics.some((m) => m.provider === "dsh"), "dsh chip should exist");
        for (const m of metrics) {
          assert.ok(m.overflow <= 1, `${viewport.width}px ${m.provider}: chip content overflows by ${m.overflow}px`);
          assert.equal(m.labelInside, true, `${viewport.width}px ${m.provider}: label escapes chip bounds`);
          assert.equal(m.checkInside, true, `${viewport.width}px ${m.provider}: check mark escapes chip bounds`);
        }
        assert.deepEqual(errors, []);
      } finally {
        await context.close();
      }
    }
  });

  it("manages multi-account folders in Settings and refreshes them via official CLI isolation", async () => {
    const { context, page, errors } = await openPage("index.html", undefined, {
      platform: "MacIntel",
      discoveredAccounts: [
        { provider: "claude", config_dir: "/Users/demo/.claude-work", label: "Work", suggested_id: "claude:work" },
        { provider: "codex", config_dir: "/Users/demo/.codex-personal", label: "Personal", suggested_id: "codex:personal" },
        { provider: "antigravity", config_dir: "/Users/demo/.gemini-agy", label: "Agy", suggested_id: "antigravity:agy" },
      ],
    });
    try {
      await page.waitForSelector("#view-overview:not(.hidden)");
      await page.click("#nav-settings");
      await page.click("#tab-settings-clis");
      await page.waitForSelector("#settings-panel-clis:not(.hidden)");
      await page.waitForSelector("#accounts-list");

      await page.click("#btn-accounts-discover");
      await page.waitForSelector("#accounts-list .account-row");
      const rows = await page.$$eval("#accounts-list .account-row", (els) =>
        els.map((el) => ({
          id: el.dataset.accountId,
          label: el.querySelector(".account-label-input")?.value,
          provider: el.querySelector(".account-provider-tag")?.textContent,
        })),
      );
      assert.equal(rows.length, 3);
      assert.deepEqual(rows.map((r) => r.label).sort(), ["Agy", "Personal", "Work"]);
      assert.ok(rows.some((r) => r.provider === "Antigravity"), "antigravity account should show provider tag");
      const calls = await page.evaluate(() => window.__VIBEBAR_E2E_LOG__.map((event) => event.cmd));
      assert.ok(calls.includes("discover_accounts"));
      assert.ok(calls.includes("refresh_account"));

      // Sign-in button runs the official CLI login flow for that account and refreshes it
      await clickAccountAction(page, "claude:work", "login");
      await page.waitForFunction(() => window.__VIBEBAR_E2E_LOG__.some((event) => event.cmd === "login_account"));
      const loginCalls = await page.evaluate(() => window.__VIBEBAR_E2E_LOG__.map((event) => event.cmd));
      assert.ok(loginCalls.includes("login_account"));

      await clickAccountAction(page, "claude:work", "main");
      await page.waitForSelector("#accounts-list .account-main-badge");

      const labelInput = page.locator('#accounts-list [data-account-label="claude:work"]');
      await labelInput.fill("Claude Work");
      await labelInput.dispatchEvent("change");
      await page.waitForTimeout(80);

      await clickAccountAction(page, "codex:personal", "remove");
      await page.waitForFunction(() => document.querySelectorAll("#accounts-list .account-row").length === 2);
      assert.deepEqual(errors, []);
    } finally {
      await context.close();
    }
  });

  it("shows per-account chips on the overview gauge card and switches the viewed account", async () => {
    const { context, page, errors } = await openPage("index.html", undefined, {
      platform: "MacIntel",
      initialSettings: {
        active_provider: "claude",
        accounts: [
          { id: "claude:work", provider: "claude", label: "Work", config_dir: "/Users/demo/.claude-work", enabled: true, main: true },
          { id: "claude:personal", provider: "claude", label: "Personal", config_dir: "/Users/demo/.claude-personal", enabled: true, main: false },
        ],
      },
    });
    try {
      await page.waitForSelector("#view-overview:not(.hidden)");
      await page.waitForSelector("#gauge-card .gauge-accounts");
      const chips = await page.$$eval("#gauge-card .gauge-account-chip", (els) =>
        els.map((el) => ({
          id: el.dataset.accountId,
          text: el.textContent.replace(/\s+/g, " ").trim(),
          active: el.classList.contains("active"),
        })),
      );
      assert.ok(chips.length >= 3, `expected default + 2 accounts, got ${JSON.stringify(chips)}`);
      assert.equal(chips.find((c) => c.id === "claude:work").active, true, "main account should be active by default");

      await page.click('#gauge-card .gauge-account-chip[data-account-id="claude:personal"]');
      await page.waitForFunction(() =>
        document.querySelector('#gauge-card .gauge-account-chip[data-account-id="claude:personal"]')?.classList.contains("active")
      );
      assert.deepEqual(errors, []);
    } finally {
      await context.close();
    }
  });

  it("adds an account and starts in-app sign-in from the add row", async () => {
    const { context, page, errors } = await openPage("index.html", undefined, { platform: "MacIntel" });
    try {
      await page.waitForSelector("#view-overview:not(.hidden)");
      await page.click("#nav-settings");
      await page.click("#tab-settings-clis");
      await page.waitForSelector("#settings-panel-clis:not(.hidden)");
      await page.waitForSelector("#btn-account-add-login");
      assert.equal(await page.isVisible("#btn-account-add-login"), true);
      await page.selectOption("#opt-account-provider", "codex");
      await page.fill("#opt-account-dir", "~/.codex-work");
      await page.click("#btn-account-add-login");
      await page.waitForSelector("#accounts-list .account-row");
      await page.waitForFunction(() => window.__VIBEBAR_E2E_LOG__.some((event) => event.cmd === "login_account"));
      const label = await page.$eval("#accounts-list .account-label-input", (el) => el.value);
      assert.equal(label, ".codex-work");
      const calls = await page.evaluate(() => window.__VIBEBAR_E2E_LOG__.map((event) => event.cmd));
      assert.ok(calls.includes("login_account"));
      assert.ok(calls.includes("refresh_account"));
      assert.deepEqual(errors, []);
    } finally {
      await context.close();
    }
  });

  it("creates a dedicated managed account folder when adding by name", async () => {
    const { context, page, errors } = await openPage("index.html", undefined, { platform: "MacIntel" });
    try {
      await page.waitForSelector("#view-overview:not(.hidden)");
      await page.click("#nav-settings");
      await page.click("#tab-settings-clis");
      await page.waitForSelector("#settings-panel-clis:not(.hidden)");
      await page.waitForSelector("#accounts-root-hint:not(.hidden)");
      const hint = await page.$eval("#accounts-root-hint", (el) => el.textContent);
      assert.ok(hint.includes("frostgauge/accounts"), `hint should show managed folder, got ${hint}`);

      await page.selectOption("#opt-account-provider", "claude");
      await page.fill("#opt-account-dir", "Work Team");
      await page.click("#btn-account-add-login");
      await page.waitForSelector("#accounts-list .account-row");
      await page.waitForFunction(() => window.__VIBEBAR_E2E_LOG__.some((event) => event.cmd === "login_account"));
      const row = await page.$eval("#accounts-list .account-row", (el) => ({
        label: el.querySelector(".account-label-input")?.value,
        dir: el.querySelector(".account-dir")?.textContent,
        managed: !!el.querySelector(".account-managed-badge"),
      }));
      assert.equal(row.label, "Work Team");
      assert.ok(row.dir.endsWith("/claude/work-team"), `expected managed folder, got ${row.dir}`);
      assert.equal(row.managed, true);
      const calls = await page.evaluate(() => window.__VIBEBAR_E2E_LOG__.map((event) => event.cmd));
      assert.ok(calls.includes("create_managed_account_dir"));
      assert.ok(calls.includes("login_account"));
      assert.deepEqual(errors, []);
    } finally {
      await context.close();
    }
  });

  it("shows the account pool panel with statuses, sorting, copy-launch, disable and bulk refresh", async () => {
    const now = new Date().toISOString();
    const mkSnap = (provider, pct, resetsIn) => ({
      provider,
      source: "official_cli",
      agy_binary: "",
      cli_version: null,
      account: "demo@example.com",
      plan: "Pro",
      fetched_at: now,
      cached: false,
      groups: [
        {
          name: provider === "codex" ? "Codex" : provider === "antigravity" ? "Gemini" : "Claude",
          models: [],
          weekly: { remaining_percent: pct, used_percent: 100 - pct, status_text: "", resets_in: resetsIn },
          five_hour: null,
        },
      ],
    });
    const accounts = [
      { id: "claude:work", provider: "claude", label: "Work", config_dir: "/Users/demo/.claude-work", enabled: true, main: true },
      { id: "codex:personal", provider: "codex", label: "Personal", config_dir: "/Users/demo/.codex-personal", enabled: true, main: false },
      { id: "claude:zero", provider: "claude", label: "Zero", config_dir: "/Users/demo/.claude-zero", enabled: true, main: false },
      { id: "antigravity:login", provider: "antigravity", label: "Login", config_dir: "/Users/demo/.gemini-login", enabled: true, main: false },
      { id: "codex:old", provider: "codex", label: "Old", config_dir: "/Users/demo/.codex-old", enabled: false, main: false },
    ];
    const { context, page, errors } = await openPage("index.html", undefined, {
      platform: "MacIntel",
      language: "en",
      initialSettings: { active_provider: "claude", accounts },
      accountRuntime: {
        "claude:work": { snapshot: mkSnap("claude", 82, "3d 4h"), refreshing: false, last_error: null, last_attempt_at: now },
        "codex:personal": { snapshot: mkSnap("codex", 8, "5h 10m"), refreshing: false, last_error: null, last_attempt_at: now },
        "claude:zero": { snapshot: mkSnap("claude", 0, "1h 2m"), refreshing: false, last_error: null, last_attempt_at: now },
        "antigravity:login": { snapshot: null, refreshing: false, last_error: "Not logged in. Run agy login.", last_attempt_at: now },
        "codex:old": { snapshot: mkSnap("codex", 60, "2d 1h"), refreshing: false, last_error: null, last_attempt_at: now },
      },
    });
    try {
      await page.waitForSelector("#view-overview:not(.hidden)");
      await page.click("#nav-settings");
      await page.click("#tab-settings-clis");
      await page.waitForSelector("#settings-panel-clis:not(.hidden)");
      await page.waitForSelector("#accounts-pool:not(.hidden)");
      await page.waitForSelector("#accounts-list .account-row");

      const summary = await page.$eval("#accounts-pool-summary", (el) => el.textContent.replace(/\s+/g, " ").trim());
      assert.ok(summary.includes("Available 1/4"), `summary missing available count: ${summary}`);
      assert.ok(summary.includes("Tight 1"), `summary missing tight count: ${summary}`);
      assert.ok(summary.includes("Exhausted 1"), `summary missing exhausted count: ${summary}`);
      assert.ok(summary.includes("Needs attention 1"), `summary missing attention count: ${summary}`);
      assert.ok(summary.includes("Disabled 1"), `summary missing disabled count: ${summary}`);
      assert.ok(summary.includes("Suggested: Work (82%)"), `summary missing suggestion: ${summary}`);

      const readRows = () =>
        page.$$eval("#accounts-list .account-row", (els) =>
          els.map((el) => ({
            id: el.dataset.accountId,
            status: el.dataset.accountStatus,
            pill: el.querySelector(".account-status-pill")?.textContent,
            hasBar: !!el.querySelector(".account-bar"),
            hasMeta: !!el.querySelector(".account-row-meta"),
          })),
        );
      const groupOrder = await page.$$eval("#accounts-list [data-account-group]", (els) =>
        els.map((el) => el.dataset.accountGroup),
      );
      assert.deepEqual(groupOrder, ["claude", "codex", "antigravity"]);
      const groupCounts = await page.$$eval("#accounts-list .account-group-count", (els) =>
        els.map((el) => el.textContent.trim()),
      );
      assert.deepEqual(groupCounts, ["2", "2", "1"]);

      let rows = await readRows();
      assert.equal(rows[0].id, "claude:work", "main account should sort first by default");
      assert.equal(rows[rows.length - 1].id, "antigravity:login", "last provider group's account should be last");
      assert.deepEqual(
        rows.map((r) => r.id),
        ["claude:work", "claude:zero", "codex:personal", "codex:old", "antigravity:login"],
      );
      const byId = Object.fromEntries(rows.map((r) => [r.id, r]));
      assert.equal(byId["claude:work"].status, "ok");
      assert.equal(byId["codex:personal"].status, "tight");
      assert.equal(byId["claude:zero"].status, "exhausted");
      assert.equal(byId["antigravity:login"].status, "needs_login");
      assert.equal(byId["codex:old"].status, "disabled");
      assert.equal(byId["claude:work"].hasBar, true);
      assert.equal(byId["antigravity:login"].hasBar, false);
      assert.equal(byId["claude:work"].hasMeta, true);

      // Sorting by tightest quota sorts inside each provider group (exhausted first, disabled last)
      await page.selectOption("#opt-accounts-sort", "tightest");
      await page.waitForFunction(() => document.querySelector("#accounts-list .account-row")?.dataset.accountId === "claude:zero");
      rows = await readRows();
      assert.deepEqual(
        rows.map((r) => r.id),
        ["claude:zero", "claude:work", "codex:personal", "codex:old", "antigravity:login"],
      );

      // Copy launch command builds the provider-specific env override
      await page.evaluate(() => {
        window.__copied = null;
        Object.defineProperty(navigator, "clipboard", {
          configurable: true,
          value: { writeText: async (text) => { window.__copied = text; } },
        });
      });
      await clickAccountAction(page, "claude:work", "copy-launch");
      await page.waitForFunction(() => typeof window.__copied === "string");
      const copied = await page.evaluate(() => window.__copied);
      assert.equal(copied, 'CLAUDE_CONFIG_DIR="/Users/demo/.claude-work" claude');
      const copyNotice = await page.$eval("#accounts-notice", (el) => el.textContent);
      assert.ok(copyNotice.includes("Launch command copied"), `unexpected notice: ${copyNotice}`);

      // Disabling an account hides it from the pool counts and dims the row
      await clickAccountAction(page, "claude:zero", "toggle");
      await page.waitForFunction(() => {
        const row = document.querySelector('#accounts-list .account-row[data-account-id="claude:zero"]');
        return row && row.dataset.accountStatus === "disabled";
      });
      const summaryAfterDisable = await page.$eval("#accounts-pool-summary", (el) => el.textContent);
      assert.ok(summaryAfterDisable.includes("Disabled 2"), `expected 2 disabled: ${summaryAfterDisable}`);
      assert.ok(summaryAfterDisable.includes("Available 1/3"), `expected available 1/3: ${summaryAfterDisable}`);

      // Refresh all refreshes every enabled account sequentially
      await page.click("#btn-accounts-refresh-all");
      await page.waitForFunction(
        () => window.__VIBEBAR_E2E_LOG__.filter((event) => event.cmd === "refresh_account").length >= 3,
      );
      const refreshedIds = await page.evaluate(() =>
        window.__VIBEBAR_E2E_LOG__
          .filter((event) => event.cmd === "refresh_account")
          .map((event) => event.args.accountId),
      );
      assert.deepEqual(refreshedIds.sort(), ["antigravity:login", "claude:work", "codex:personal"]);
      await page.waitForFunction(() => {
        const el = document.querySelector("#accounts-notice");
        return el && el.textContent.includes("Refreshed 3 account(s)");
      });
      assert.deepEqual(errors, []);
    } finally {
      await context.close();
    }
  });

  it("filters and collapses provider groups in the account panel", async () => {
    const now = new Date().toISOString();
    const accounts = [
      { id: "claude:work", provider: "claude", label: "Work", config_dir: "/Users/demo/.claude-work", enabled: true, main: true },
      { id: "claude:backup", provider: "claude", label: "Backup", config_dir: "/Users/demo/.claude-backup", enabled: true, main: false },
      { id: "codex:personal", provider: "codex", label: "Personal", config_dir: "/Users/demo/.codex-personal", enabled: true, main: false },
    ];
    const { context, page, errors } = await openPage("index.html", { width: 1040, height: 720 }, {
      platform: "MacIntel",
      language: "en",
      initialSettings: { active_provider: "claude", accounts },
      accountRuntime: {
        "claude:work": { snapshot: null, refreshing: false, last_error: null, last_attempt_at: now },
        "claude:backup": { snapshot: null, refreshing: false, last_error: null, last_attempt_at: now },
        "codex:personal": { snapshot: null, refreshing: false, last_error: null, last_attempt_at: now },
      },
    });
    try {
      await page.waitForSelector("#view-overview:not(.hidden)");
      await page.click("#nav-settings");
      await page.click("#tab-settings-clis");
      await page.waitForSelector("#accounts-list .account-row");

      // Three provider sections are always shown, with counts.
      assert.equal(await page.$$eval("#accounts-list .account-group", (els) => els.length), 3);

      // Collapsing a provider hides its rows; expanding restores them.
      await page.click('[data-account-group-toggle="claude"]');
      await page.waitForFunction(() => {
        const body = document.querySelector('.account-group[data-account-group="claude"] .account-group-body');
        return body && body.classList.contains("hidden");
      });
      assert.equal(await page.locator("#accounts-list .account-row").count(), 1);
      await page.click('[data-account-group-toggle="claude"]');
      await page.waitForFunction(() => document.querySelectorAll("#accounts-list .account-row").length === 3);

      // Search filters across labels/folders and shows an empty state when nothing matches.
      await page.fill("#accounts-search", "backup");
      await page.waitForFunction(() => document.querySelectorAll("#accounts-list .account-row").length === 1);
      assert.equal(
        await page.$eval("#accounts-list .account-row", (el) => el.dataset.accountId),
        "claude:backup",
      );
      await page.fill("#accounts-search", "zzzz-no-match");
      await page.waitForSelector("#accounts-list .accounts-empty");
      assert.match(await page.textContent("#accounts-list .accounts-empty"), /No accounts match/);
      await page.fill("#accounts-search", "");
      await page.waitForFunction(() => document.querySelectorAll("#accounts-list .account-row").length === 3);

      // Provider "+" focuses the add row with that provider preselected.
      await page.click('[data-account-group-add="codex"]');
      assert.equal(await page.inputValue("#opt-account-provider"), "codex");
      assert.equal(await page.evaluate(() => document.activeElement?.id), "opt-account-dir");

      // Row action menu opens as a portal, lists the expected actions and closes on Escape.
      await page.click('#accounts-list [data-account-menu-btn][data-account-id="claude:backup"]');
      await page.waitForSelector("#account-action-menu:not(.hidden)");
      const menuActions = await page.$$eval("#account-action-menu [data-account-action]", (els) =>
        els.map((el) => el.dataset.accountAction),
      );
      assert.deepEqual(menuActions, ["login", "refresh", "main", "copy-launch", "toggle", "remove"]);
      await page.keyboard.press("Escape");
      await page.waitForSelector("#account-action-menu", { state: "hidden" });
      assert.deepEqual(errors, []);
    } finally {
      await context.close();
    }
  });

  it("shows weekly and 5h quota meters per account and persists the auto-refresh interval", async () => {
    const now = new Date().toISOString();
    const mkSnap = (provider, weeklyPct, fivePct) => ({
      provider,
      source: "official_cli",
      agy_binary: "",
      cli_version: null,
      account: "demo@example.com",
      plan: "Pro",
      fetched_at: now,
      cached: false,
      groups: [
        {
          name: provider === "codex" ? "Codex" : provider === "antigravity" ? "Gemini" : "Claude",
          models: [],
          weekly: { remaining_percent: weeklyPct, used_percent: 100 - weeklyPct, status_text: "", resets_in: "3d 4h" },
          five_hour:
            fivePct == null
              ? null
              : { remaining_percent: fivePct, used_percent: 100 - fivePct, status_text: "", resets_in: "1h 20m" },
        },
      ],
    });
    const accounts = [
      { id: "claude:work", provider: "claude", label: "Work", config_dir: "/Users/demo/.claude-work", enabled: true, main: true },
      { id: "codex:personal", provider: "codex", label: "Personal", config_dir: "/Users/demo/.codex-personal", enabled: true, main: false },
    ];
    const { context, page, errors } = await openPage("index.html", { width: 1040, height: 720 }, {
      platform: "MacIntel",
      language: "en",
      initialSettings: { active_provider: "claude", accounts },
      accountsNextRefreshAt: new Date(Date.now() + 25 * 60000).toISOString(),
      accountRuntime: {
        "claude:work": { snapshot: mkSnap("claude", 82, 12), refreshing: false, last_error: null, last_attempt_at: now },
        "codex:personal": { snapshot: mkSnap("codex", 60, null), refreshing: false, last_error: null, last_attempt_at: now },
      },
    });
    try {
      await page.waitForSelector("#view-overview:not(.hidden)");
      await page.click("#nav-settings");
      await page.click("#tab-settings-clis");
      await page.waitForSelector("#accounts-list .account-row");

      const readMeters = (id) =>
        page.$$eval(`#accounts-list .account-row[data-account-id="${id}"] .account-meter`, (els) =>
          els.map((el) => ({
            window: el.dataset.accountWindow,
            label: el.querySelector(".account-meter-label")?.textContent,
            pct: el.querySelector(".account-pct")?.textContent,
            width: el.querySelector(".account-bar > span")?.style.width,
            title: el.getAttribute("title"),
          })),
        );

      // Account with both windows renders weekly + 5h meters side by side.
      const workMeters = await readMeters("claude:work");
      assert.deepEqual(workMeters.map((m) => m.window), ["weekly", "5h"]);
      assert.deepEqual(workMeters.map((m) => m.label), ["Wk", "5H"]);
      assert.deepEqual(workMeters.map((m) => m.pct), ["82%", "12%"]);
      assert.deepEqual(workMeters.map((m) => m.width), ["82%", "12%"]);
      assert.ok(workMeters[1].title.includes("5H"), `5h meter tooltip missing: ${workMeters[1].title}`);
      assert.ok(workMeters[1].title.includes("1h 20m"), `5h meter tooltip missing reset: ${workMeters[1].title}`);

      // Accounts without a 5h window show only the weekly meter.
      const personalMeters = await readMeters("codex:personal");
      assert.deepEqual(personalMeters.map((m) => m.window), ["weekly"]);
      assert.equal(personalMeters[0].pct, "60%");

      // Pool status follows the tightest window: weekly 82% + 5h 12% => tight.
      assert.equal(
        await page.$eval('#accounts-list .account-row[data-account-id="claude:work"]', (el) => el.dataset.accountStatus),
        "tight",
      );

      // Auto-refresh selector reflects the setting, lists intervals, and shows the next update time.
      assert.equal(await page.inputValue("#opt-accounts-auto-refresh"), "30");
      const optionLabels = await page.$$eval("#opt-accounts-auto-refresh option", (els) =>
        els.map((o) => o.textContent),
      );
      assert.deepEqual(optionLabels, [
        "Off",
        "Every 5m",
        "Every 10m",
        "Every 15m",
        "Every 30m",
        "Every 1h",
        "Every 2h",
        "Every 4h",
      ]);
      const autoNext = await page.$eval("#accounts-auto-next", (el) => el.textContent);
      assert.ok(autoNext.includes("Next auto refresh"), `missing next auto refresh hint: ${autoNext}`);

      // Changing the interval persists through update_settings.
      await page.selectOption("#opt-accounts-auto-refresh", "60");
      await page.waitForFunction(() =>
        window.__VIBEBAR_E2E_LOG__.some(
          (e) => e.cmd === "update_settings" && e.args?.settings?.accounts_auto_refresh_minutes === 60,
        ),
      );
      await page.waitForFunction(
        () => document.querySelector("#opt-accounts-auto-refresh")?.value === "60",
      );

      // Turning it off hides the next-update hint.
      await page.selectOption("#opt-accounts-auto-refresh", "0");
      await page.waitForFunction(() =>
        window.__VIBEBAR_E2E_LOG__.some(
          (e) => e.cmd === "update_settings" && e.args?.settings?.accounts_auto_refresh_minutes === 0,
        ),
      );
      await page.waitForFunction(() => !document.querySelector("#accounts-auto-next"));
      assert.deepEqual(errors, []);
    } finally {
      await context.close();
    }
  });

  it("toggles Aurora Flow with pause and reduced-motion/transparency fallbacks", async () => {
    const { context, page, errors } = await openPage("index.html", { width: 1040, height: 640 }, {
      platform: "MacIntel",
      language: "en",
      initialSettings: { frosted_glass: false },
    });
    try {
      await page.waitForSelector("#view-overview:not(.hidden)");
      assert.equal(await page.evaluate(() => document.documentElement.dataset.aurora), "on");
      // Calm light field: 1 main + 2 supporting blobs only (D/E removed).
      assert.equal(await page.$eval("#aurora-stage", (el) => el.querySelectorAll(".aurora-blob").length), 3);
      assert.equal(await page.$eval("#aurora-stage", (el) => el.querySelectorAll(".aurora-blob-d, .aurora-blob-e").length), 0);
      const blobAnim = await page.$eval(".aurora-blob-a", (el) => {
        const cs = getComputedStyle(el);
        return {
          name: cs.animationName,
          duration: cs.animationDuration,
          timing: cs.animationTimingFunction,
          opacity: parseFloat(cs.opacity),
        };
      });
      // Constant-speed circular orbit (linear) + independent opacity breath across A/B/C.
      assert.equal(blobAnim.name, "auroraOrbit, auroraBreathe");
      assert.equal(blobAnim.duration, "24s, 11s");
      assert.equal(blobAnim.timing, "linear, ease-in-out");
      assert.ok(
        blobAnim.opacity >= 0.77 && blobAnim.opacity <= 1,
        `expected luminous aurora blob breathing, got ${blobAnim.opacity}`,
      );
      const blobB = await page.$eval(".aurora-blob-b", (el) => {
        const cs = getComputedStyle(el);
        return { name: cs.animationName, duration: cs.animationDuration, direction: cs.animationDirection };
      });
      assert.equal(blobB.name, "auroraOrbit, auroraBreathe");
      assert.equal(blobB.duration, "31s, 14s");
      assert.equal(blobB.direction, "reverse, alternate");
      const blobC = await page.$eval(".aurora-blob-c", (el) => {
        const cs = getComputedStyle(el);
        return { name: cs.animationName, duration: cs.animationDuration, direction: cs.animationDirection };
      });
      assert.equal(blobC.name, "auroraOrbit, auroraBreathe");
      assert.equal(blobC.duration, "39s, 17s");
      assert.equal(blobC.direction, "normal, alternate");
      const sheenAnim = await page.$eval(".aurora-sheen", (el) => {
        const cs = getComputedStyle(el);
        return { name: cs.animationName, duration: cs.animationDuration, opacity: parseFloat(cs.opacity) };
      });
      assert.equal(sheenAnim.name, "auroraSheenFlow");
      assert.equal(sheenAnim.duration, "14s");
      assert.ok(
        sheenAnim.opacity >= 0.13 && sheenAnim.opacity <= 0.46,
        `expected active flowing sheen opacity, got ${sheenAnim.opacity}`,
      );
      // Light-mode token defaults drive the blob gradients and near-neutral solid base.
      assert.equal(
        await page.evaluate(() => getComputedStyle(document.documentElement).getPropertyValue("--aurora-a-peak").trim()),
        "0.78",
      );
      const lightSolidBg = await page.evaluate(() => getComputedStyle(document.body).backgroundImage);
      assert.ok(
        lightSolidBg.includes("linear-gradient") && !lightSolidBg.includes("radial-gradient"),
        `expected calm near-neutral solid backdrop with Aurora on, got ${lightSolidBg}`,
      );
      assert.ok(
        lightSolidBg.includes("rgb(230, 235, 248)"),
        `expected light near-neutral gradient stop #e6ebf8, got ${lightSolidBg}`,
      );
      // Glass card gradient leans toward the top-left main light.
      assert.ok(
        (await page.$eval(".bento-card", (el) => getComputedStyle(el).backgroundImage)).includes("160deg"),
        "expected card gradient to follow the top-left light direction",
      );

      // Grainy particle field: one pre-rendered halftone dot layer, static texture.
      const particles = await page.evaluate(() => window.__AURORA_PARTICLES__?.state || null);
      assert.ok(particles && particles.mode === "prerendered", `expected prerendered particles: ${JSON.stringify(particles)}`);
      assert.equal(particles.layers, 1);
      assert.ok(particles.dots > 5000, `expected dense dot field, got ${particles.dots}`);
      const layerStyle = await page.$eval(".aurora-particle-layer.layer-a", (el) => {
        const cs = getComputedStyle(el);
        return { animation: cs.animationName, opacity: parseFloat(cs.opacity) };
      });
      assert.equal(layerStyle.animation, "none");
      assert.ok(
        Math.abs(layerStyle.opacity - 0.34) < 0.02,
        `expected static particle opacity 0.34, got ${layerStyle.opacity}`,
      );
      assert.equal(await page.$$eval(".aurora-particle-layer", (els) => els.length), 1);

      // Blur pauses both blob and sheen animations; focus resumes.
      await page.evaluate(() => window.dispatchEvent(new Event("blur")));
      assert.equal(await page.evaluate(() => document.documentElement.dataset.windowInactive), "true");
      assert.equal(
        await page.$eval(".aurora-blob-a", (el) => getComputedStyle(el).animationPlayState),
        "paused",
      );
      assert.equal(
        await page.$eval(".aurora-sheen", (el) => getComputedStyle(el).animationPlayState),
        "paused",
      );
      assert.equal(
        await page.$eval(".aurora-particle-layer.layer-a", (el) => getComputedStyle(el).animationName),
        "none",
      );
      await page.evaluate(() => window.dispatchEvent(new Event("focus")));
      assert.equal(await page.evaluate(() => document.documentElement.dataset.windowInactive), "false");

      // Reduced motion keeps the light field but stops motion.
      await page.emulateMedia({ reducedMotion: "reduce" });
      assert.equal(
        await page.$eval(".aurora-blob-a", (el) => getComputedStyle(el).animationName),
        "none",
      );
      assert.equal(
        await page.$eval(".aurora-sheen", (el) => getComputedStyle(el).animationName),
        "none",
      );
      assert.equal(
        await page.$eval(".aurora-particle-layer.layer-a", (el) => getComputedStyle(el).animationName),
        "none",
      );
      const reducedMotionSheen = await page.$eval(".aurora-sheen", (el) => parseFloat(getComputedStyle(el).opacity));
      assert.ok(
        Math.abs(reducedMotionSheen - 0.18) < 0.01,
        `expected static reduced-motion sheen at 0.18, got ${reducedMotionSheen}`,
      );
      await page.emulateMedia({ reducedMotion: "no-preference" });

      // Appearance toggle persists, hides the stage, and restores the static glacier backdrop.
      await page.click("#nav-settings");
      await page.waitForSelector("#settings-panel-general:not(.hidden)");
      assert.equal(await page.isChecked("#opt-aurora-enabled"), true);
      await page.click("label[for='opt-aurora-enabled']");
      await page.waitForFunction(() => document.documentElement.dataset.aurora === "off");
      assert.equal(await page.$eval("#aurora-stage", (el) => getComputedStyle(el).display), "none");
      const auroraOffBg = await page.evaluate(() => getComputedStyle(document.body).backgroundImage);
      assert.ok(
        auroraOffBg.includes("radial-gradient"),
        `expected static glacier backdrop restored when Aurora is off, got ${auroraOffBg}`,
      );
      const savedOff = await page.evaluate(() =>
        window.__VIBEBAR_E2E_LOG__
          .filter((e) => e.cmd === "update_settings")
          .some((e) => e.args?.settings?.aurora_enabled === false),
      );
      assert.equal(savedOff, true);
      await page.click("label[for='opt-aurora-enabled']");
      await page.waitForFunction(() => document.documentElement.dataset.aurora === "on");

      // Dark-mode tokens and near-neutral solid base apply cleanly without neon blobs.
      await page.click("#btn-theme");
      await page.waitForFunction(() => document.documentElement.dataset.theme === "dark");
      const darkTokens = await page.evaluate(() => {
        const cs = getComputedStyle(document.documentElement);
        return {
          aRgb: cs.getPropertyValue("--aurora-a-rgb").trim(),
          aPeak: cs.getPropertyValue("--aurora-a-peak").trim(),
          bPeak: cs.getPropertyValue("--aurora-b-peak").trim(),
          cPeak: cs.getPropertyValue("--aurora-c-peak").trim(),
          bg: getComputedStyle(document.body).backgroundImage,
        };
      });
      assert.equal(darkTokens.aRgb, "56, 118, 244");
      assert.equal(darkTokens.aPeak, "0.72");
      assert.equal(darkTokens.bPeak, "0.58");
      assert.equal(darkTokens.cPeak, "0.46");
      assert.ok(
        darkTokens.bg.includes("rgb(11, 16, 27)") && !darkTokens.bg.includes("radial-gradient"),
        `expected dark near-neutral solid base #0b101b, got ${darkTokens.bg}`,
      );
      assert.deepEqual(errors, []);
    } finally {
      await context.close();
    }

    // Reduce Transparency: static light field (no motion).
    const reduced = await openPage("index.html", { width: 1040, height: 640 }, {
      platform: "MacIntel",
      reduceTransparency: true,
      initialSettings: { frosted_glass: true, aurora_enabled: true },
    });
    try {
      await reduced.page.waitForSelector("#view-overview:not(.hidden)");
      assert.equal(await reduced.page.evaluate(() => document.documentElement.dataset.reduceTransparency), "true");
      assert.equal(
        await reduced.page.$eval(".aurora-blob-a", (el) => getComputedStyle(el).animationName),
        "none",
      );
      assert.equal(
        await reduced.page.$eval(".aurora-sheen", (el) => getComputedStyle(el).animationName),
        "none",
      );
      const reducedSheen = await reduced.page.$eval(".aurora-sheen", (el) => parseFloat(getComputedStyle(el).opacity));
      assert.ok(
        Math.abs(reducedSheen - 0.14) < 0.01,
        `expected static reduce-transparency sheen at 0.14, got ${reducedSheen}`,
      );
      assert.deepEqual(reduced.errors, []);
    } finally {
      await reduced.context.close();
    }
  });

  it("runs status-themed opening Aurora flow in the tray flyout and settles after a few seconds", async () => {
    const now = new Date().toISOString();
    const makePayload = (seq, accounts, overrides = {}) => ({
      seq,
      language: "zh",
      theme: "light",
      resolved_theme: "light",
      frosted: true,
      native_liquid_glass: true,
      aurora_enabled: true,
      height_mode: "auto",
      max_height: 620,
      updated_at: now,
      next_refresh_at: null,
      auto_refresh_minutes: 30,
      today_tokens: 12_400_000,
      today_tokens_formatted: "1240万",
      today_turns: 42,
      today_cache_hit_percent: 82.4,
      today_cache_hit_formatted: "82.4%",
      radar: null,
      accounts,
      ...overrides,
    });
    const exhaustedAcc = {
      id: "claude:backup",
      provider: "claude",
      label: "Backup",
      config_dir: "/b",
      enabled: true,
      main: false,
      refreshing: false,
      last_error: null,
      last_attempt_at: now,
      fetched_at: now,
      weekly: { remaining_percent: 0, resets_in: "1h 12m" },
      five_hour: null,
      balance: null,
    };
    const healthyAcc = {
      id: "codex:main",
      provider: "codex",
      label: "Main",
      config_dir: "/m",
      enabled: true,
      main: true,
      refreshing: false,
      last_error: null,
      last_attempt_at: now,
      fetched_at: now,
      weekly: { remaining_percent: 88, resets_in: "4d 2h" },
      five_hour: { remaining_percent: 92, resets_in: "3h 10m" },
      balance: null,
    };
    const tightAcc = {
      id: "claude:work",
      provider: "claude",
      label: "Work",
      config_dir: "/w",
      enabled: true,
      main: true,
      refreshing: false,
      last_error: null,
      last_attempt_at: now,
      fetched_at: now,
      weekly: { remaining_percent: 70, resets_in: "2d 5h" },
      five_hour: { remaining_percent: 9, resets_in: "45m" },
      balance: null,
    };

    const { context, page, errors } = await openPage("tray-panel.html", { width: 376, height: 520 }, {
      platform: "MacIntel",
      language: "zh",
      trayPanelState: makePayload(1, [exhaustedAcc, healthyAcc]),
    });
    try {
      await page.waitForSelector("#tp-shell.ready");
      // Exhausted account drives danger warning top-to-bottom river flow on open.
      const openState = await page.evaluate(() => {
        const shell = document.getElementById("tp-shell");
        const blobA = document.querySelector(".tp-aurora-blob-a");
        const glow = document.querySelector(".tp-aurora-glow");
        const veil = document.querySelector(".tp-aurora-veil");
        const caustics = document.querySelector(".tp-caustics");
        const shellCs = getComputedStyle(shell);
        const blobCs = getComputedStyle(blobA);
        const glowCs = getComputedStyle(glow);
        const veilCs = getComputedStyle(veil);
        return {
          aurora: document.documentElement.dataset.aurora,
          tone: shell.dataset.auroraTone,
          state: shell.dataset.auroraState,
          flowing: shell.classList.contains("is-aurora-flowing"),
          blobCount: document.querySelectorAll("#tp-aurora .tp-aurora-blob").length,
          aRgb: shellCs.getPropertyValue("--tp-aurora-a-rgb").trim(),
          blobAnimName: blobCs.animationName,
          blobAnimDuration: blobCs.animationDuration,
          blobAnimIter: blobCs.animationIterationCount,
          glowAnimName: glowCs.animationName,
          veilAnimName: veilCs.animationName,
          causticsDisplay: getComputedStyle(caustics).display,
          dangerRowBorder: getComputedStyle(document.querySelector('.tp-row[data-account-status="exhausted"]')).borderTopColor,
          okRowBorder: getComputedStyle(document.querySelector('.tp-row[data-account-status="ok"]')).borderTopColor,
        };
      });
      assert.equal(openState.aurora, "on");
      assert.equal(openState.tone, "danger");
      assert.equal(openState.state, "flowing");
      assert.equal(openState.flowing, true);
      assert.equal(openState.blobCount, 3);
      assert.equal(openState.aRgb, "239, 54, 68");
      assert.equal(openState.blobAnimName, "tpRiverStreamA");
      assert.equal(openState.blobAnimDuration, "4.2s");
      assert.equal(openState.blobAnimIter, "1");
      assert.equal(openState.glowAnimName, "tpRiverWave");
      assert.equal(openState.veilAnimName, "tpRiverVeil");
      assert.equal(openState.causticsDisplay, "none");
      assert.notEqual(openState.dangerRowBorder, openState.okRowBorder);

      // After the ~5.6s river flow drains out the bottom, the flyout settles with zero animation & opacity 0.
      await page.waitForFunction(
        () => document.getElementById("tp-shell")?.dataset.auroraState === "settled",
        null,
        { timeout: 7800 },
      );
      const settledState = await page.evaluate(() => {
        const shell = document.getElementById("tp-shell");
        const blobCs = getComputedStyle(document.querySelector(".tp-aurora-blob-a"));
        const glowCs = getComputedStyle(document.querySelector(".tp-aurora-glow"));
        const veilCs = getComputedStyle(document.querySelector(".tp-aurora-veil"));
        return {
          flowing: shell.classList.contains("is-aurora-flowing"),
          settled: shell.classList.contains("is-aurora-settled"),
          blobAnim: blobCs.animationName,
          blobOpacity: parseFloat(blobCs.opacity),
          glowAnim: glowCs.animationName,
          glowOpacity: parseFloat(glowCs.opacity),
          veilAnim: veilCs.animationName,
          veilOpacity: parseFloat(veilCs.opacity),
        };
      });
      assert.equal(settledState.flowing, false);
      assert.equal(settledState.settled, true);
      assert.equal(settledState.blobAnim, "none");
      assert.equal(settledState.blobOpacity, 0);
      assert.equal(settledState.glowAnim, "none");
      assert.equal(settledState.glowOpacity, 0);
      assert.equal(settledState.veilAnim, "none");
      assert.equal(settledState.veilOpacity, 0);

      // Background data update on the same open seq switches theme color (ok) without re-triggering motion.
      await page.evaluate((p) => window.__VIBEBAR_E2E_EMIT_TRAY_PANEL__(p), makePayload(1, [healthyAcc]));
      const sameSeq = await page.evaluate(() => {
        const shell = document.getElementById("tp-shell");
        return {
          tone: shell.dataset.auroraTone,
          state: shell.dataset.auroraState,
          aRgb: getComputedStyle(shell).getPropertyValue("--tp-aurora-a-rgb").trim(),
          blobAnim: getComputedStyle(document.querySelector(".tp-aurora-blob-a")).animationName,
        };
      });
      assert.equal(sameSeq.tone, "ok");
      assert.equal(sameSeq.state, "settled");
      assert.equal(sameSeq.aRgb, "16, 185, 129");
      assert.equal(sameSeq.blobAnim, "none");

      // Next tray-icon open (seq increments to 2) re-triggers the top-to-bottom river with warn amber palette.
      await page.evaluate(
        (p) => window.__VIBEBAR_E2E_EMIT_TRAY_PANEL__(p),
        makePayload(2, [tightAcc], { theme: "dark", resolved_theme: "dark" }),
      );
      const reopened = await page.evaluate(() => {
        const shell = document.getElementById("tp-shell");
        return {
          theme: document.documentElement.dataset.theme,
          tone: shell.dataset.auroraTone,
          state: shell.dataset.auroraState,
          aRgb: getComputedStyle(shell).getPropertyValue("--tp-aurora-a-rgb").trim(),
          blobAnim: getComputedStyle(document.querySelector(".tp-aurora-blob-a")).animationName,
          veilAnim: getComputedStyle(document.querySelector(".tp-aurora-veil")).animationName,
        };
      });
      assert.equal(reopened.theme, "dark");
      assert.equal(reopened.tone, "warn");
      assert.equal(reopened.state, "flowing");
      assert.equal(reopened.aRgb, "245, 158, 11");
      assert.equal(reopened.blobAnim, "tpRiverStreamA");
      assert.equal(reopened.veilAnim, "tpRiverVeil");

      // Reduced motion stops motion immediately and clears the river layers.
      await page.emulateMedia({ reducedMotion: "reduce" });
      assert.equal(
        await page.$eval(".tp-aurora-blob-a", (el) => getComputedStyle(el).animationName),
        "none",
      );
      assert.equal(
        await page.$eval(".tp-aurora-glow", (el) => getComputedStyle(el).animationName),
        "none",
      );
      assert.equal(
        await page.$eval(".tp-aurora-veil", (el) => getComputedStyle(el).animationName),
        "none",
      );
      await page.emulateMedia({ reducedMotion: "no-preference" });

      // Disabling Aurora Flow hides #tp-aurora / #tp-aurora-veil and restores static caustics.
      await page.evaluate(
        (p) => window.__VIBEBAR_E2E_EMIT_TRAY_PANEL__(p),
        makePayload(3, [exhaustedAcc], { aurora_enabled: false }),
      );
      const disabled = await page.evaluate(() => ({
        aurora: document.documentElement.dataset.aurora,
        display: getComputedStyle(document.getElementById("tp-aurora")).display,
        veilDisplay: getComputedStyle(document.getElementById("tp-aurora-veil")).display,
        causticsDisplay: getComputedStyle(document.querySelector(".tp-caustics")).display,
      }));
      assert.equal(disabled.aurora, "off");
      assert.equal(disabled.display, "none");
      assert.equal(disabled.veilDisplay, "none");
      assert.equal(disabled.causticsDisplay, "block");
      assert.deepEqual(errors, []);
    } finally {
      await context.close();
    }

    // Reduce Transparency: static status tint over solid panel, zero opening animation.
    const reduced = await openPage("tray-panel.html", { width: 376, height: 520 }, {
      platform: "MacIntel",
      language: "zh",
      reduceTransparency: true,
      trayPanelState: makePayload(1, [exhaustedAcc], { reduce_transparency: true }),
    });
    try {
      await reduced.page.waitForSelector("#tp-shell.ready");
      const rt = await reduced.page.evaluate(() => {
        const shell = document.getElementById("tp-shell");
        return {
          frosted: document.documentElement.dataset.frosted,
          reduceTransparency: document.documentElement.dataset.reduceTransparency,
          tone: shell.dataset.auroraTone,
          state: shell.dataset.auroraState,
          blobAnim: getComputedStyle(document.querySelector(".tp-aurora-blob-a")).animationName,
          glowAnim: getComputedStyle(document.querySelector(".tp-aurora-glow")).animationName,
        };
      });
      assert.equal(rt.frosted, "off");
      assert.equal(rt.reduceTransparency, "true");
      assert.equal(rt.tone, "danger");
      assert.equal(rt.state, "settled");
      assert.equal(rt.blobAnim, "none");
      assert.equal(rt.glowAnim, "none");
      assert.deepEqual(reduced.errors, []);
    } finally {
      await reduced.context.close();
    }
  });
});
