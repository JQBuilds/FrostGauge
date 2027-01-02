(() => {
  const { invoke } = window.__TAURI__.core;
  const { listen } = window.__TAURI__.event;

  const $ = (id) => document.getElementById(id);
  const RING_CIRCUMFERENCE = 2 * Math.PI * 12.5;

  const PROVIDER_ORDER = [
    "claude",
    "codex",
    "antigravity",
    "grok",
    "kimi",
    "minimax",
    "codebuddy",
    "qoder",
    "trae",
    "commandcode",
    "workbuddy",
    "doubaowork",
    "dsh",
    "opencode",
  ];
  const PROVIDER_LABELS = {
    claude: "Claude Code",
    codex: "Codex",
    antigravity: "Antigravity",
    grok: "Grok",
    kimi: "Kimi Code",
    minimax: "MiniMax",
    codebuddy: "CodeBuddy",
    qoder: "Qoder",
    trae: "TRAE CLI",
    commandcode: "Command Code",
    workbuddy: "WorkBuddy",
    doubaowork: "Doubao Work",
    dsh: "DeepSeek Harness",
    opencode: "OpenCode",
  };
  const PROVIDER_ICONS = {
    claude: "./icons/claude-color.svg",
    codex: "./icons/codex-color.svg",
    antigravity: "./icons/antigravity-color.svg",
    grok: "./icons/grok-color.svg",
    kimi: "./icons/kimi-color.svg",
    minimax: "./icons/minimax-color.svg",
    codebuddy: "./icons/codebuddy-color.svg",
    qoder: "./icons/qoder-color.svg",
    trae: "./icons/trae-color.svg",
    commandcode: "./icons/commandcode-color.svg",
    workbuddy: "./icons/workbuddy-color.png",
    doubaowork: "./icons/doubaowork-color.png",
    dsh: "./icons/dsh-color.svg",
    opencode: "./icons/opencode-color.svg",
  };

  const STATUS_LABEL_KEY = {
    ok: "statusOk",
    tight: "statusTight",
    exhausted: "statusExhausted",
    needs_login: "statusNeedsLogin",
    error: "statusError",
    idle: "statusIdle",
    disabled: "statusDisabled",
    refreshing: "statusRefreshing",
  };

  const TEXT = {
    en: {
      refreshing: "Refreshing…",
      justNow: "just now",
      secsAgo: (n) => `${n}s ago`,
      minsAgo: (n) => `${n}m ago`,
      hoursAgo: (n) => `${n}h ago`,
      daysAgo: (n) => `${n}d ago`,
      never: "Not checked yet",
      weeklyShort: "Wk",
      fiveHourShort: "5H",
      weeklyName: "Weekly",
      fiveHourName: "5H",
      resetsIn: (t) => `resets in ${t}`,
      mainBadge: "Primary",
      defaultLabel: "Default",
      statusOk: "Healthy",
      statusTight: "Low Quota",
      statusExhausted: "Depleted",
      statusNeedsLogin: "Auth Required",
      statusError: "Sync Error",
      statusIdle: "Pending",
      statusDisabled: "Disabled",
      statusRefreshing: "Syncing",
      balanceLabel: "Balance",
      details: "Details",
      refreshTitle: "Refresh all accounts",
      switchToLight: "Switch to light",
      switchToDark: "Switch to dark",
      emptyTitle: "No pool accounts yet",
      emptyBody: "Add accounts in Settings → Multi-Account to monitor their quota resets here.",
      emptyCta: "Open Settings",
      lastOk: (t) => `Synced ${t}`,
      nextRefreshIn: (m) => (m <= 1 ? "Next auto refresh <1m" : `Next auto refresh in ${m}m`),
      todayUsageAria: "Today's usage",
      todayTokensLabel: "Today Tokens",
      cacheHitLabel: "Cache Hit",
      turnsCount: (n) => `${n} turns`,
      avgPerTurn: (v) => `Avg ${v}/turn`,
      tierHigh: "Optimal",
      tierMid: "Nominal",
      tierLow: "Low",
      zeroOAuthTitle: "Zero-OAuth · All CLIs summarized offline",
      bestLabel: (pct) => `Peak ${pct}`,
      poolAvail: (ok, total) => `${ok}/${total} active`,
      radarLabel: "Reset Radar",
      radarCodexReset: "Codex Reset Forecast",
      radarAccel: "↑ Accelerating",
      radarHealthOk: "Operational",
      radarHealthIssue: (n) => `${n} issue${n > 1 ? "s" : ""}`,
      radarDeadline: (d) => `Ends ${d}`,
      radarOpenAria: "Open Radar announcements",
      radarSourcePrefix: "Data:",
      radarWindowPrefix: "Window:",
    },
    zh: {
      refreshing: "正在同步…",
      justNow: "刚刚",
      secsAgo: (n) => `${n}s 前`,
      minsAgo: (n) => `${n}m 前`,
      hoursAgo: (n) => `${n}h 前`,
      daysAgo: (n) => `${n}d 前`,
      never: "尚未同步",
      weeklyShort: "周",
      fiveHourShort: "5H",
      weeklyName: "周配额",
      fiveHourName: "5 小时窗口",
      resetsIn: (t) => `${t} 后重置`,
      mainBadge: "主账号",
      defaultLabel: "默认",
      statusOk: "正常",
      statusTight: "低余量",
      statusExhausted: "已耗尽",
      statusNeedsLogin: "未登录",
      statusError: "同步异常",
      statusIdle: "待同步",
      statusDisabled: "已停用",
      statusRefreshing: "同步中",
      balanceLabel: "余额",
      details: "详情",
      refreshTitle: "刷新全部账号",
      switchToLight: "切换到浅色",
      switchToDark: "切换到深色",
      emptyTitle: "暂无号池账号",
      emptyBody: "在「设置 → CLI 与更新 → 多账号」中添加账号后，即可在此监控配额与重置进度。",
      emptyCta: "打开设置",
      lastOk: (t) => `同步于 ${t}`,
      nextRefreshIn: (m) => (m <= 1 ? "下次自动同步 <1 分钟" : `下次自动同步约 ${m} 分钟后`),
      todayUsageAria: "今日用量",
      todayTokensLabel: "今日 Token",
      cacheHitLabel: "缓存命中率",
      turnsCount: (n) => `${n} 轮`,
      avgPerTurn: (v) => `均值 ${v}/轮`,
      tierHigh: "高效",
      tierMid: "常规",
      tierLow: "低效",
      zeroOAuthTitle: "零 OAuth · 全部 CLI 离线汇总",
      bestLabel: (pct) => `最优余量 ${pct}`,
      poolAvail: (ok, total) => `${ok}/${total} 可用`,
      radarLabel: "重置雷达",
      radarCodexReset: "Codex 重置预测",
      radarAccel: "↑ 趋势加速",
      radarHealthOk: "服务正常",
      radarHealthIssue: (n) => `${n} 项异常`,
      radarDeadline: (d) => `截止 ${d}`,
      radarOpenAria: "查看动态雷达",
      radarSourcePrefix: "来源：",
      radarWindowPrefix: "常见窗口：",
    },
  };

  let currentPayload = null;
  let refreshBusyUntil = 0;
  let lastOpenedSeq = null;
  let auroraSettleTimer = 0;
  const TRAY_AURORA_FLOW_MS = 5600;

  function escapeHtml(raw) {
    return String(raw ?? "")
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;")
      .replace(/"/g, "&quot;")
      .replace(/'/g, "&#39;");
  }

  function prefersReducedTransparency() {
    return Boolean(
      window.matchMedia &&
        window.matchMedia("(prefers-reduced-transparency: reduce)").matches,
    );
  }

  function prefersReducedMotion() {
    return Boolean(
      window.matchMedia &&
        window.matchMedia("(prefers-reduced-motion: reduce)").matches,
    );
  }

  function resolveAuroraEnabled(payload) {
    if (typeof payload?.aurora_enabled === "boolean") return payload.aurora_enabled;
    try {
      const raw = window.localStorage && window.localStorage.getItem("frostgauge.aurora");
      if (raw === "off") return false;
      if (raw === "on") return true;
    } catch (_) {}
    return document.documentElement.dataset.aurora !== "off";
  }

  function clearTrayAuroraFlow(shellEl, nextState) {
    if (auroraSettleTimer) {
      clearTimeout(auroraSettleTimer);
      auroraSettleTimer = 0;
    }
    if (!shellEl) return;
    shellEl.classList.remove("is-aurora-flowing");
    if (nextState === "off") {
      shellEl.classList.remove("is-aurora-settled");
      shellEl.dataset.auroraState = "off";
    } else {
      shellEl.classList.add("is-aurora-settled");
      shellEl.dataset.auroraState = "settled";
    }
  }

  function isReducedTransparency(payload) {
    return Boolean(payload?.reduce_transparency) || prefersReducedTransparency();
  }

  function triggerTrayAuroraFlow(shellEl) {
    if (!shellEl) return;
    if (document.documentElement.dataset.aurora !== "on") {
      clearTrayAuroraFlow(shellEl, "off");
      return;
    }
    if (prefersReducedMotion() || isReducedTransparency(currentPayload)) {
      clearTrayAuroraFlow(shellEl, "settled");
      return;
    }
    if (auroraSettleTimer) {
      clearTimeout(auroraSettleTimer);
      auroraSettleTimer = 0;
    }
    shellEl.classList.remove("is-aurora-flowing", "is-aurora-settled");
    // Restart the finite 1-shot opening animations cleanly on each tray-icon click.
    void shellEl.offsetWidth;
    shellEl.classList.add("is-aurora-flowing");
    shellEl.dataset.auroraState = "flowing";
    auroraSettleTimer = setTimeout(() => {
      auroraSettleTimer = 0;
      shellEl.classList.remove("is-aurora-flowing");
      shellEl.classList.add("is-aurora-settled");
      shellEl.dataset.auroraState = "settled";
    }, TRAY_AURORA_FLOW_MS);
  }

  function applyChrome(payload) {
    const rawPref = String(payload?.theme || "").trim().toLowerCase();
    const pref = rawPref === "light" || rawPref === "dark" ? rawPref : "system";
    const resolved =
      payload?.resolved_theme === "dark" || payload?.resolved_theme === "light"
        ? payload.resolved_theme
        : pref === "dark"
          ? "dark"
          : "light";
    const reduced = isReducedTransparency(payload);
    const frosted = Boolean(payload?.frosted) && !reduced;
    const nativeGlass = frosted && Boolean(payload?.native_liquid_glass);
    const auroraOn = resolveAuroraEnabled(payload);
    document.documentElement.dataset.theme = resolved;
    document.documentElement.dataset.themePref = pref;
    document.documentElement.dataset.frosted = frosted ? "on" : "off";
    document.documentElement.dataset.nativeGlass = nativeGlass ? "on" : "off";
    document.documentElement.dataset.reduceTransparency = reduced ? "true" : "false";
    document.documentElement.dataset.aurora = auroraOn ? "on" : "off";
    if (!auroraOn) {
      clearTrayAuroraFlow($("tp-shell"), "off");
    } else if (reduced || prefersReducedMotion()) {
      clearTrayAuroraFlow($("tp-shell"), "settled");
    }
    // Height behavior: "auto" grows the flyout with its content (no wheel scrolling unless the
    // content exceeds the monitor work area); "fixed" caps the shell and scrolls the list.
    const heightMode = payload?.height_mode === "fixed" ? "fixed" : "auto";
    document.documentElement.dataset.panelHeight = heightMode;
    const maxHeight = Number(payload?.max_height);
    if (Number.isFinite(maxHeight) && maxHeight > 0) {
      document.documentElement.style.setProperty(
        "--tp-max-height",
        `${Math.round(Math.max(160, maxHeight))}px`,
      );
    } else {
      document.documentElement.style.removeProperty("--tp-max-height");
    }
    document.documentElement.lang = payload?.language === "zh" ? "zh-CN" : "en";
  }

  function clampPct(v) {
    return Math.max(0, Math.min(100, Number(v) || 0));
  }

  function formatPct(pct) {
    const n = clampPct(pct);
    if (n <= 0) return "0%";
    if (n >= 100) return "100%";
    if (n > 99.5) return "99%";
    if (n < 1) return "<1%";
    return `${Math.round(n)}%`;
  }

  function formatCompactTokens(tokens, isZh) {
    const num = Number(tokens) || 0;
    if (num <= 0) return "0";
    if (isZh) {
      if (num >= 99_995_000) {
        const yi = num / 1e8;
        return `${yi >= 9.995 ? yi.toFixed(1) : yi.toFixed(2)}亿`;
      }
      if (num >= 9_999.5) {
        const wan = num / 1e4;
        return wan >= 99.95
          ? `${Math.round(wan)}万`
          : `${wan.toFixed(1).replace(/\.0$/, "")}万`;
      }
      return String(Math.round(num));
    }
    if (num >= 999_500) return `${(num / 1e6).toFixed(1).replace(/\.0$/, "")}M`;
    if (num >= 999.5) return `${Math.round(num / 1e3)}K`;
    return String(Math.round(num));
  }

  function relativeTime(iso, dict) {
    if (!iso) return dict.never;
    const ms = Date.parse(iso);
    if (!Number.isFinite(ms)) return dict.never;
    const diffSec = Math.max(0, Math.floor((Date.now() - ms) / 1000));
    if (diffSec < 15) return dict.justNow;
    if (diffSec < 60) return dict.secsAgo(diffSec);
    const mins = Math.floor(diffSec / 60);
    if (mins < 60) return dict.minsAgo(mins);
    const hours = Math.floor(mins / 60);
    if (hours < 24) return dict.hoursAgo(hours);
    return dict.daysAgo(Math.floor(hours / 24));
  }

  function isAuthError(err) {
    const s = String(err || "");
    if (/proxy\s+authentication\s+required|\b407\b/i.test(s)) return false;
    return /not logged in|not signed in|sign in|auth login|codex login|agy login|authentication required|not authenticated|login required|session expired|unauthorized/i.test(
      s,
    );
  }

  function windowInfo(win) {
    if (!win || win.remaining_percent == null || win.remaining_percent === "") return null;
    const n = Number(win.remaining_percent);
    if (!Number.isFinite(n)) return null;
    return {
      pct: Math.round(clampPct(n)),
      resetsIn: String(win.resets_in || "").trim(),
    };
  }

  function accountQuota(acc) {
    const weekly = windowInfo(acc.weekly);
    const five = windowInfo(acc.five_hour);
    let balanceText = "";
    if (acc.balance) {
      const recharge = Array.isArray(acc.balance.recharge) ? acc.balance.recharge : [];
      const bonus = Array.isArray(acc.balance.bonus) ? acc.balance.bonus : [];
      if (recharge.length || bonus.length) {
        try {
          const total =
            typeof window.formatWalletTotal === "function"
              ? window.formatWalletTotal(acc.balance)
              : null;
          balanceText = total || window.formatWallets(recharge) || window.formatWallets(bonus) || "—";
        } catch (_) {
          balanceText = "—";
        }
      }
    }
    return { weekly, five, balanceText };
  }

  function pctLevel(pct) {
    if (pct <= 0) return "exhausted";
    if (pct <= 15) return "tight";
    return "ok";
  }

  function accountStatus(acc, quota) {
    if (acc.enabled === false) return "disabled";
    if (acc.refreshing) return "refreshing";
    if (acc.last_error) return isAuthError(acc.last_error) ? "needs_login" : "error";
    if (!acc.fetched_at) return "idle";
    if (quota.balanceText) return "ok";
    const wins = [quota.weekly, quota.five].filter(Boolean);
    if (!wins.length) return "ok";
    const worst = Math.min(...wins.map((w) => w.pct));
    if (worst <= 0) return "exhausted";
    if (worst <= 15) return "tight";
    return "ok";
  }

  function accountBestPct(quota) {
    const wins = [quota.weekly, quota.five].filter(Boolean);
    if (!wins.length) return null;
    // Account usable headroom is constrained by its tightest active window.
    return Math.min(...wins.map((w) => w.pct));
  }

  function setTone(el, tone) {
    if (!el) return;
    if (tone) el.dataset.tone = tone;
    else delete el.dataset.tone;
  }

  // Overall flyout aurora tone tracks the highest-priority live health signal:
  // danger (exhausted / sync error / radar incident) > warn (low quota / auth / radar issue)
  // > ok (healthy active accounts) > info (syncing / reset announcement) > neutral (empty / idle).
  function panelAuroraTone(payload, accounts) {
    const active = accounts
      .filter((acc) => acc.enabled !== false)
      .map((acc) => accountStatus(acc, accountQuota(acc)));
    const radar = payload && payload.radar && typeof payload.radar === "object" ? payload.radar : null;
    const hl = radar && radar.highlight ? radar.highlight : null;
    const hasRadarIssue = Number(radar?.issue_count || 0) > 0;
    if (
      active.some((s) => s === "exhausted" || s === "error") ||
      (hl && hl.category === "incident")
    ) {
      return "danger";
    }
    if (
      active.some((s) => s === "tight" || s === "needs_login") ||
      hasRadarIssue
    ) {
      return "warn";
    }
    if (active.some((s) => s === "ok")) return "ok";
    if (
      active.some((s) => s === "refreshing") ||
      (hl && (hl.category === "reset" || hl.category === "release"))
    ) {
      return "info";
    }
    return "neutral";
  }

  // Section outline tone for a provider capsule: danger > warn > ok > syncing > muted.
  function groupTone(entries) {
    const active = entries.filter((e) => e.acc.enabled !== false);
    if (!active.length) return "muted";
    if (active.some((e) => e.status === "exhausted" || e.status === "error")) return "danger";
    if (
      active.some(
        (e) => e.status === "tight" || e.status === "needs_login" || e.status === "idle",
      )
    ) {
      return "warn";
    }
    if (active.some((e) => e.status === "ok")) return "ok";
    if (active.some((e) => e.status === "refreshing")) return "info";
    return "muted";
  }

  function rowMetaLine(acc, quota, status, dict) {
    if (status === "needs_login" || status === "error") {
      return { text: acc.last_error || dict.statusError, isError: true };
    }
    if (status === "disabled") return null;
    if (status === "refreshing") return { text: dict.refreshing, isError: false };
    if (quota.balanceText && acc.fetched_at) {
      return { text: dict.lastOk(relativeTime(acc.fetched_at, dict)), isError: false };
    }
    if (!quota.weekly && !quota.five) {
      return {
        text: acc.fetched_at ? dict.lastOk(relativeTime(acc.fetched_at, dict)) : dict.never,
        isError: false,
      };
    }
    // Quota countdowns sit directly inside each window meter bar — no duplicate sentence here.
    return null;
  }

  function metersHtml(quota, status, dict) {
    if (quota.balanceText) {
      return `<div class="tp-row-balance">
        <span class="tp-balance-val" title="${escapeHtml(quota.balanceText)}">${escapeHtml(quota.balanceText)}</span>
        <span class="tp-balance-lbl">${escapeHtml(dict.balanceLabel)}</span>
      </div>`;
    }
    const wins = [];
    if (quota.weekly) {
      wins.push({
        key: "weekly",
        label: dict.weeklyShort,
        name: dict.weeklyName,
        ...quota.weekly,
      });
    }
    if (quota.five) {
      wins.push({
        key: "5h",
        label: dict.fiveHourShort,
        name: dict.fiveHourName,
        ...quota.five,
      });
    }
    if (!wins.length) {
      const placeholder = status === "refreshing" ? "…" : "—";
      return `<div class="tp-row-nometer">${escapeHtml(placeholder)}</div>`;
    }
    return wins
      .map((w) => {
        const lvl =
          status === "disabled"
            ? "disabled"
            : status === "refreshing"
              ? "refreshing"
              : pctLevel(w.pct);
        const title = w.resetsIn
          ? `${w.name} · ${dict.resetsIn(w.resetsIn)}`
          : `${w.name} · ${formatPct(w.pct)}`;
        return `<div class="tp-meter" data-window="${w.key}" title="${escapeHtml(title)}">
          <div class="tp-meter-head">
            <span class="tp-meter-k">${escapeHtml(w.label)}</span>
            <span class="tp-meter-reset">${escapeHtml(w.resetsIn)}</span>
            <span class="tp-meter-v is-${lvl}">${escapeHtml(formatPct(w.pct))}</span>
          </div>
          <div class="tp-meter-bar"><span class="tp-meter-fill is-${lvl}" style="width:${w.pct}%"></span></div>
        </div>`;
      })
      .join("");
  }

  function renderRow(acc, quota, status, dict) {
    const statusClass = `is-${status.replace(/_/g, "-")}`;
    const displayName = acc.is_default ? dict.defaultLabel : acc.label || acc.id;
    const mainBadge =
      acc.main && !acc.is_default
        ? `<span class="tp-badge-main">${escapeHtml(dict.mainBadge)}</span>`
        : "";
    // Healthy rows rely on the glowing green dot + meters; only non-ok rows show a chip.
    const stateChip =
      status !== "ok" && status !== "disabled"
        ? `<span class="tp-row-state ${statusClass}">${escapeHtml(dict[STATUS_LABEL_KEY[status] || "statusIdle"] || "")}</span>`
        : status === "disabled"
          ? `<span class="tp-row-state is-disabled">${escapeHtml(dict.statusDisabled)}</span>`
          : "";
    const meta = rowMetaLine(acc, quota, status, dict);
    const metaHtml = meta
      ? `<div class="tp-row-meta${meta.isError ? " is-error" : ""}" title="${escapeHtml(meta.text)}">${escapeHtml(meta.text)}</div>`
      : "";
    return `<div class="tp-row${status === "disabled" ? " is-disabled" : ""}${acc.is_default ? " is-default" : ""}" data-account-id="${escapeHtml(acc.id)}" data-account-status="${escapeHtml(status)}"${acc.is_default ? ' data-account-default="1"' : ""}>
      <div class="tp-row-main">
        <div class="tp-row-title">
          <span class="tp-status-dot ${statusClass}" aria-hidden="true"></span>
          <div class="tp-row-name-wrap">
            <span class="tp-row-name" title="${escapeHtml(displayName)}">${escapeHtml(displayName)}</span>
            ${mainBadge}
            ${stateChip}
          </div>
        </div>
        ${metaHtml}
      </div>
      <div class="tp-row-meters">${metersHtml(quota, status, dict)}</div>
    </div>`;
  }

  function groupSummaryChip(entries, dict, tone) {
    const active = entries.filter((e) => e.acc.enabled !== false);
    if (active.length < 2) return "";
    const okCount = active.filter((e) => e.status === "ok" || e.status === "tight").length;
    const pcts = active
      .map((e) => accountBestPct(e.quota))
      .filter((v) => typeof v === "number");
    const best = pcts.length ? Math.max(...pcts) : null;
    // Chip color follows the capsule's outline tone so summary and border never disagree.
    const toneCls =
      tone === "danger" ? "is-exhausted" : tone === "warn" ? "is-tight" : tone === "ok" ? "is-ok" : "";
    if (best == null) {
      if (okCount === active.length) return "";
      const cls = okCount === 0 ? "is-exhausted" : "is-tight";
      return `<span class="tp-group-summary ${cls}">${escapeHtml(dict.poolAvail(okCount, active.length))}</span>`;
    }
    const text =
      okCount < active.length
        ? `${dict.poolAvail(okCount, active.length)} · ${formatPct(best)}`
        : dict.bestLabel(formatPct(best));
    return `<span class="tp-group-summary${toneCls ? ` ${toneCls}` : ""}">${escapeHtml(text)}</span>`;
  }

  function renderList(payload, dict) {
    const accounts = Array.isArray(payload.accounts) ? payload.accounts : [];
    if (!accounts.length) {
      return `<div class="tp-glass-card tp-empty">
        <span class="tp-empty-icon" aria-hidden="true">
          <svg viewBox="0 0 24 24" width="20" height="20" fill="none">
            <circle cx="9" cy="8.5" r="3.2" stroke="currentColor" stroke-width="1.6"/>
            <path d="M3.6 19c.6-3.1 2.8-4.8 5.4-4.8s4.8 1.7 5.4 4.8" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/>
            <path d="M16.2 6.6h4.2M18.3 4.5v4.2" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/>
          </svg>
        </span>
        <div class="tp-empty-title">${escapeHtml(dict.emptyTitle)}</div>
        <div class="tp-empty-body">${escapeHtml(dict.emptyBody)}</div>
        <button type="button" class="tp-empty-btn" id="tp-empty-cta">${escapeHtml(dict.emptyCta)}</button>
      </div>`;
    }
    const known = new Set(PROVIDER_ORDER);
    const order = [
      ...PROVIDER_ORDER,
      ...Array.from(new Set(accounts.map((a) => a.provider))).filter((p) => !known.has(p)),
    ];
    return order
      .map((pid) => {
        const items = accounts
          .filter((a) => a.provider === pid)
          .sort((a, b) => {
            const defaultDiff = (b.is_default ? 1 : 0) - (a.is_default ? 1 : 0);
            if (defaultDiff) return defaultDiff;
            const mainDiff = (b.main ? 1 : 0) - (a.main ? 1 : 0);
            if (mainDiff) return mainDiff;
            const disDiff = (a.enabled === false ? 1 : 0) - (b.enabled === false ? 1 : 0);
            if (disDiff) return disDiff;
            return String(a.label || "").localeCompare(String(b.label || ""));
          });
        if (!items.length) return "";
        const entries = items.map((acc) => {
          const quota = accountQuota(acc);
          const status = accountStatus(acc, quota);
          return { acc, quota, status };
        });
        const icon = PROVIDER_ICONS[pid] || PROVIDER_ICONS.claude;
        const tone = groupTone(entries);
        return `<section class="tp-glass-card tp-group" data-provider="${escapeHtml(pid)}" data-tone="${tone}">
          <header class="tp-group-head">
            <div class="tp-group-head-left">
              <span class="tp-group-icon-well" aria-hidden="true">
                <img class="tp-group-icon is-${escapeHtml(pid)}" src="${icon}" width="14" height="14" alt="" />
              </span>
              <span class="tp-group-name">${escapeHtml(PROVIDER_LABELS[pid] || pid)}</span>
              <span class="tp-group-count">${items.length}</span>
            </div>
            ${groupSummaryChip(entries, dict, tone)}
          </header>
          <div class="tp-group-body">${entries.map((e) => renderRow(e.acc, e.quota, e.status, dict)).join("")}</div>
        </section>`;
      })
      .join("");
  }

  function updateListScrollState() {
    const list = $("tp-list");
    if (!list) return;
    const scrollable = list.scrollHeight > list.clientHeight + 1;
    list.classList.toggle("is-scrollable", scrollable);
    list.classList.toggle("at-top", list.scrollTop <= 1);
    list.classList.toggle(
      "at-bottom",
      list.scrollTop + list.clientHeight >= list.scrollHeight - 1,
    );
  }

  function panelMaxHeight() {
    const raw = Number(currentPayload && currentPayload.max_height);
    if (Number.isFinite(raw) && raw >= 160) return raw;
    return 620;
  }

  function syncWindowHeight() {
    const shell = $("tp-shell");
    if (!shell) return;
    const desired = Math.ceil(shell.scrollHeight);
    const clamped = Math.max(160, Math.min(panelMaxHeight(), desired));
    const current = Math.round(window.innerHeight || 0);
    if (Math.abs(clamped - current) < 1) return;
    invoke("resize_tray_panel", { height: clamped }).catch(() => {});
  }

  function scheduleHeightSync() {
    requestAnimationFrame(() => {
      syncWindowHeight();
      updateListScrollState();
      setTimeout(() => {
        syncWindowHeight();
        updateListScrollState();
      }, 140);
    });
  }

  function render(payload) {
    if (!payload || typeof payload !== "object") return false;
    currentPayload = payload;
    applyChrome(payload);
    const isZh = payload.language === "zh";
    const dict = isZh ? TEXT.zh : TEXT.en;
    const accounts = Array.isArray(payload.accounts) ? payload.accounts : [];
    const anyRefreshing = accounts.some((a) => a.refreshing);
    const spinning = anyRefreshing || Date.now() < refreshBusyUntil;

    const refreshBtn = $("tp-refresh-btn");
    refreshBtn.classList.toggle("is-spinning", spinning);
    refreshBtn.disabled = spinning || !accounts.length;
    refreshBtn.title = dict.refreshTitle;
    refreshBtn.setAttribute("aria-label", dict.refreshTitle);
    const themeBtn = $("tp-theme-btn");
    const isDark = document.documentElement.dataset.theme === "dark";
    const themeTitle = isDark ? dict.switchToLight : dict.switchToDark;
    themeBtn.title = themeTitle;
    themeBtn.setAttribute("aria-label", themeTitle);

    const list = $("tp-list");
    list.innerHTML = renderList(payload, dict);
    $("tp-details-text").textContent = dict.details;

    // Hero KPI Tile 1: Today Tokens + Turns pill + derived avg/turn
    const todayStrip = $("tp-today-strip");
    todayStrip.setAttribute("aria-label", dict.todayUsageAria);
    todayStrip.title = dict.zeroOAuthTitle;
    $("tp-today-tok-label").textContent = dict.todayTokensLabel;
    $("tp-cache-hit-label").textContent = dict.cacheHitLabel;

    const tokValEl = $("tp-today-tok-val");
    const turnsEl = $("tp-today-turns");
    const avgEl = $("tp-today-avg");
    setTone(document.querySelector(".tp-kpi-tokens"), payload.today_tokens_formatted ? "info" : "muted");
    if (payload.today_tokens_formatted) {
      tokValEl.textContent = payload.today_tokens_formatted;
      tokValEl.classList.remove("is-muted");
    } else {
      tokValEl.textContent = "--";
      tokValEl.classList.add("is-muted");
    }
    const turns = typeof payload.today_turns === "number" ? payload.today_turns : 0;
    if (turns > 0) {
      turnsEl.textContent = dict.turnsCount(turns);
      turnsEl.classList.remove("hidden");
    } else {
      turnsEl.textContent = "";
      turnsEl.classList.add("hidden");
    }
    if (typeof payload.today_tokens === "number" && payload.today_tokens > 0 && turns > 0) {
      const avg = formatCompactTokens(payload.today_tokens / turns, isZh);
      avgEl.textContent = dict.avgPerTurn(avg);
      avgEl.classList.remove("hidden");
    } else {
      avgEl.textContent = "";
      avgEl.classList.add("hidden");
    }

    // Hero KPI Tile 2: Cache Hit Rate + SVG Ring Gauge
    const hitValEl = $("tp-cache-hit-val");
    const hitTierEl = $("tp-cache-hit-tier");
    const ringArc = $("tp-cache-ring-arc");
    const cacheTile = document.querySelector(".tp-kpi-cache");
    hitValEl.classList.remove("is-muted", "hit-high", "hit-mid", "hit-low");
    hitTierEl.classList.remove("hidden", "hit-high", "hit-mid", "hit-low");
    ringArc.classList.remove("is-muted", "hit-mid", "hit-low");
    if (
      typeof payload.today_cache_hit_percent === "number" &&
      Number.isFinite(payload.today_cache_hit_percent) &&
      payload.today_cache_hit_formatted
    ) {
      const rate = Math.max(0, Math.min(100, payload.today_cache_hit_percent));
      hitValEl.textContent = payload.today_cache_hit_formatted;
      const offset = RING_CIRCUMFERENCE * (1 - rate / 100);
      ringArc.setAttribute("stroke-dashoffset", offset.toFixed(2));
      ringArc.dataset.pct = rate.toFixed(1);
      if (rate >= 50) {
        hitValEl.classList.add("hit-high");
        hitTierEl.classList.add("hit-high");
        hitTierEl.textContent = dict.tierHigh;
        setTone(cacheTile, "ok");
      } else if (rate < 20) {
        hitValEl.classList.add("hit-low");
        hitTierEl.classList.add("hit-low");
        hitTierEl.textContent = dict.tierLow;
        ringArc.classList.add("hit-low");
        setTone(cacheTile, "danger");
      } else {
        hitValEl.classList.add("hit-mid");
        hitTierEl.classList.add("hit-mid");
        hitTierEl.textContent = dict.tierMid;
        ringArc.classList.add("hit-mid");
        setTone(cacheTile, "warn");
      }
    } else {
      hitValEl.textContent = "--";
      hitValEl.classList.add("is-muted");
      hitTierEl.classList.add("hidden");
      hitTierEl.textContent = "";
      ringArc.classList.add("is-muted");
      ringArc.setAttribute("stroke-dashoffset", RING_CIRCUMFERENCE.toFixed(2));
      ringArc.dataset.pct = "0";
      setTone(cacheTile, "muted");
    }

    // Footer freshness pill (with next auto-refresh tooltip when scheduled)
    const updatedEl = $("tp-updated");
    const updatedTextEl = $("tp-updated-text");
    updatedEl.classList.remove("hidden", "is-refreshing", "is-warn");
    const anyError = accounts.some((a) => a.enabled !== false && Boolean(a.last_error));
    let nextTip = "";
    if (payload.auto_refresh_minutes > 0 && payload.next_refresh_at) {
      const nextMs = Date.parse(payload.next_refresh_at);
      if (Number.isFinite(nextMs)) {
        const diffMin = Math.max(1, Math.ceil((nextMs - Date.now()) / 60000));
        nextTip = dict.nextRefreshIn(diffMin);
      }
    }
    updatedEl.title = nextTip;
    if (anyRefreshing) {
      updatedEl.classList.add("is-refreshing");
      updatedTextEl.textContent = dict.refreshing;
    } else if (payload.updated_at) {
      if (anyError) updatedEl.classList.add("is-warn");
      updatedTextEl.textContent = relativeTime(payload.updated_at, dict);
    } else {
      updatedEl.classList.add("hidden");
      updatedTextEl.textContent = "";
    }

    // Reset Radar Glass Card: probability micro-meters, accelerating chip, health & highlight
    const shellEl = $("tp-shell");
    const radarStrip = $("tp-radar-strip");
    const radar = payload.radar && typeof payload.radar === "object" ? payload.radar : null;
    if (radar && (radar.forecast || radar.highlight || (radar.healthy_count || 0) + (radar.issue_count || 0) > 0)) {
      shellEl.classList.add("has-radar");
      radarStrip.classList.remove("hidden", "is-incident");
      radarStrip.setAttribute("aria-label", dict.radarOpenAria);

      const dotEl = $("tp-radar-dot");
      dotEl.classList.remove("is-ok", "is-warn", "is-incident");
      const hl = radar.highlight;
      const hasIssue = Number(radar.issue_count || 0) > 0;
      const dlMs = hl && hl.usable_until ? Date.parse(hl.usable_until) : NaN;
      const hasActiveDeadline = Number.isFinite(dlMs) && dlMs > Date.now();
      // Radar outline tracks the live signal: incident = red, service issue / promo deadline = amber,
      // reset or release announcement = blue, otherwise all-clear green.
      let radarTone = "ok";
      if (hl && hl.category === "incident") radarTone = "danger";
      else if (hasIssue || hasActiveDeadline) radarTone = "warn";
      else if (hl && (hl.category === "reset" || hl.category === "release")) radarTone = "info";
      setTone(radarStrip, radarTone);
      if ((hl && hl.category === "incident") || hasIssue) {
        dotEl.classList.add("is-incident");
        if (hl && hl.category === "incident") radarStrip.classList.add("is-incident");
      } else if (hasActiveDeadline) {
        dotEl.classList.add("is-warn");
      } else if (!hl || hl.category !== "reset") {
        dotEl.classList.add("is-ok");
      }

      const fc = radar.forecast;
      $("tp-radar-label").textContent =
        fc && fc.provider === "codex" ? dict.radarCodexReset : dict.radarLabel;
      const accelEl = $("tp-radar-accel");
      if (fc && fc.accelerating) {
        accelEl.textContent = dict.radarAccel;
        accelEl.classList.remove("hidden");
      } else {
        accelEl.classList.add("hidden");
      }

      const probsEl = $("tp-radar-probs");
      if (fc && (fc.prob_24h != null || fc.prob_48h != null)) {
        const blocks = [];
        if (fc.prob_24h != null) {
          const p = Math.max(0, Math.min(100, Math.round(fc.prob_24h)));
          blocks.push(`<div class="tp-prob-meter">
            <span class="tp-prob-k">24h</span>
            <div class="tp-prob-bar"><span class="tp-prob-fill" style="width:${p}%"></span></div>
            <span class="tp-prob-v">${p}%</span>
          </div>`);
        }
        if (fc.prob_48h != null) {
          const p = Math.max(0, Math.min(100, Math.round(fc.prob_48h)));
          blocks.push(`<div class="tp-prob-meter">
            <span class="tp-prob-k">48h</span>
            <div class="tp-prob-bar"><span class="tp-prob-fill" style="width:${p}%"></span></div>
            <span class="tp-prob-v">${p}%</span>
          </div>`);
        }
        probsEl.innerHTML = blocks.join("");
        probsEl.classList.remove("hidden");
      } else {
        probsEl.innerHTML = "";
        probsEl.classList.add("hidden");
      }

      const healthEl = $("tp-radar-health");
      const totalHealth = Number(radar.healthy_count || 0) + Number(radar.issue_count || 0);
      if (totalHealth > 0) {
        healthEl.classList.remove("hidden", "is-issue");
        if (hasIssue) {
          healthEl.classList.add("is-issue");
          healthEl.textContent = dict.radarHealthIssue(radar.issue_count);
        } else {
          healthEl.textContent = dict.radarHealthOk;
        }
      } else {
        healthEl.classList.add("hidden");
      }

      const unreadEl = $("tp-radar-unread");
      const unread = Number(radar.unread_count || 0);
      if (unread > 0) {
        unreadEl.classList.remove("hidden");
        unreadEl.textContent = unread > 99 ? "99+" : String(unread);
      } else {
        unreadEl.classList.add("hidden");
      }

      const msgRow = $("tp-radar-msg-row");
      const msgIcon = $("tp-radar-msg-icon");
      const msgEl = $("tp-radar-msg");
      const msgTail = $("tp-radar-msg-tail");
      if (hl && hl.title) {
        const iconSrc = PROVIDER_ICONS[hl.provider];
        if (iconSrc) {
          msgIcon.setAttribute("src", iconSrc);
          msgIcon.classList.remove("hidden");
        } else {
          msgIcon.classList.add("hidden");
        }
        msgEl.textContent = hl.title;
        msgTail.classList.remove("hidden", "is-deadline");
        if (hasActiveDeadline) {
          const d = new Date(dlMs);
          msgTail.textContent = dict.radarDeadline(`${d.getMonth() + 1}/${d.getDate()}`);
          msgTail.classList.add("is-deadline");
        } else if (hl.published_at) {
          msgTail.textContent = relativeTime(hl.published_at, dict);
        } else {
          msgTail.classList.add("hidden");
          msgTail.textContent = "";
        }
        msgRow.classList.remove("hidden");
      } else {
        msgEl.textContent = "";
        msgTail.textContent = "";
        msgRow.classList.add("hidden");
      }

      const tipParts = [dict.radarOpenAria];
      if (fc && fc.time_window) tipParts.push(`${dict.radarWindowPrefix} ${fc.time_window}`);
      const attrParts = [];
      if (fc && fc.source_name) attrParts.push(fc.source_name);
      if (hl && hl.source_name && hl.source_name !== (fc && fc.source_name)) {
        attrParts.push(hl.source_name);
      }
      if (attrParts.length) tipParts.push(`${dict.radarSourcePrefix}${attrParts.join(" / ")}`);
      radarStrip.title = tipParts.join(" · ");
    } else {
      shellEl.classList.remove("has-radar");
      radarStrip.classList.add("hidden");
      radarStrip.classList.remove("is-incident");
      setTone(radarStrip, null);
    }

    const auroraTone = panelAuroraTone(payload, accounts);
    shellEl.dataset.auroraTone = auroraTone;
    document.documentElement.dataset.auroraTone = auroraTone;

    const seq = typeof payload.seq === "number" && payload.seq > 0 ? payload.seq : 0;
    const isNewOpen = lastOpenedSeq === null || (seq > 0 && seq !== lastOpenedSeq);
    if (isNewOpen) {
      lastOpenedSeq = seq;
      triggerTrayAuroraFlow(shellEl);
    } else if (document.documentElement.dataset.aurora !== "on") {
      clearTrayAuroraFlow(shellEl, "off");
    } else if (shellEl.dataset.auroraState === "off") {
      clearTrayAuroraFlow(shellEl, "settled");
    }

    shellEl.classList.add("ready");
    scheduleHeightSync();
    return true;
  }

  async function openMain(view) {
    try {
      await invoke("open_main_from_tray_panel", view ? { view } : {});
    } catch (_) {}
  }

  async function init() {
    const refreshBtn = $("tp-refresh-btn");
    refreshBtn.addEventListener("click", () => {
      if (refreshBtn.disabled) return;
      refreshBusyUntil = Date.now() + 3000;
      refreshBtn.classList.add("is-spinning");
      refreshBtn.disabled = true;
      invoke("refresh_tray_panel_accounts").catch(() => {});
      setTimeout(() => {
        if (currentPayload) render(currentPayload);
      }, 3100);
    });

    $("tp-theme-btn").addEventListener("click", () => {
      const isDark = document.documentElement.dataset.theme === "dark";
      const next = isDark ? "light" : "dark";
      invoke("update_settings", { theme: next }).catch(() => {});
    });

    $("tp-details-btn").addEventListener("click", () => {
      void openMain(null);
    });

    $("tp-radar-strip").addEventListener("click", () => {
      void openMain("radar");
    });

    $("tp-list").addEventListener("click", (ev) => {
      const target = ev.target && ev.target.closest ? ev.target.closest("#tp-empty-cta") : null;
      if (target) void openMain("settings");
    });

    document.addEventListener("keydown", (ev) => {
      if (ev.key === "Escape") {
        ev.preventDefault();
        invoke("hide_tray_panel").catch(() => {});
      }
    });

    window.addEventListener("resize", () => syncWindowHeight());
    $("tp-list").addEventListener("scroll", updateListScrollState, { passive: true });

    if (window.matchMedia) {
      const mq = window.matchMedia("(prefers-reduced-transparency: reduce)");
      const onMq = () => {
        if (currentPayload) applyChrome(currentPayload);
      };
      if (mq.addEventListener) mq.addEventListener("change", onMq);
      else if (mq.addListener) mq.addListener(onMq);

      const mqMotion = window.matchMedia("(prefers-reduced-motion: reduce)");
      const onMotion = () => {
        if (prefersReducedMotion()) {
          clearTrayAuroraFlow($("tp-shell"), document.documentElement.dataset.aurora === "on" ? "settled" : "off");
        }
      };
      if (mqMotion.addEventListener) mqMotion.addEventListener("change", onMotion);
      else if (mqMotion.addListener) mqMotion.addListener(onMotion);
    }

    await listen("tray-panel-update", (event) => {
      if (event && event.payload) render(event.payload);
    });

    try {
      const pending = await invoke("get_tray_panel_state");
      if (pending) render(pending);
      else showFatal();
    } catch (_) {
      showFatal();
    }
  }

  function showFatal() {
    const shell = $("tp-shell");
    if (!shell) return;
    const list = $("tp-list");
    if (list && !list.innerHTML.trim()) {
      list.innerHTML = `<div class="tp-glass-card tp-empty">
        <div class="tp-empty-title">FrostGauge</div>
        <div class="tp-empty-body">Could not load account pool. Open the app for details.</div>
      </div>`;
    }
    shell.classList.add("ready");
  }

  init().catch(() => showFatal());
})();
