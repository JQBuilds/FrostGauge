(() => {
  const { invoke } = window.__TAURI__.core;
  const { listen } = window.__TAURI__.event;

  const $ = (id) => document.getElementById(id);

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
      weeklyResets: (t) => `Wk resets ${t}`,
      fiveResets: (t) => `5H resets ${t}`,
      mainBadge: "Main",
      defaultLabel: "Default",
      statusOk: "Available",
      statusTight: "Tight",
      statusExhausted: "Exhausted",
      statusNeedsLogin: "Sign-in needed",
      statusError: "Error",
      statusIdle: "Not checked",
      statusDisabled: "Disabled",
      statusRefreshing: "Refreshing",
      balanceLabel: "Balance",
      details: "Details",
      refreshTitle: "Refresh all accounts",
      switchToLight: "Switch to light",
      switchToDark: "Switch to dark",
      emptyTitle: "No pool accounts yet",
      emptyBody: "Add accounts in Settings → Multi-Account to monitor their quota resets here.",
      emptyCta: "Open Settings",
      lastOk: (t) => `Last OK ${t}`,
      todayUsageAria: "Today's usage",
      todayTokensLabel: "Today Tokens",
      cacheHitLabel: "Cache Hit",
      turnsCount: (n) => `${n} turns`,
      zeroOAuthTitle: "Zero-OAuth · All CLIs summarized offline",
      radarLabel: "Reset Radar",
      radarCodexReset: "Codex reset",
      radarHealthOk: "All OK",
      radarHealthIssue: (n) => `${n} issue${n > 1 ? "s" : ""}`,
      radarDeadline: (d) => `by ${d}`,
      radarOpenAria: "Open Radar announcements",
    },
    zh: {
      refreshing: "正在刷新…",
      justNow: "刚刚",
      secsAgo: (n) => `${n}s 前`,
      minsAgo: (n) => `${n}m 前`,
      hoursAgo: (n) => `${n}h 前`,
      daysAgo: (n) => `${n}d 前`,
      never: "尚未刷新",
      weeklyShort: "周",
      fiveHourShort: "5H",
      weeklyName: "周额度",
      fiveHourName: "5 小时",
      resetsIn: (t) => `${t} 后重置`,
      weeklyResets: (t) => `周 ${t} 后重置`,
      fiveResets: (t) => `5H ${t} 后重置`,
      mainBadge: "主",
      defaultLabel: "默认",
      statusOk: "可用",
      statusTight: "偏紧",
      statusExhausted: "耗尽",
      statusNeedsLogin: "需登录",
      statusError: "刷新失败",
      statusIdle: "待刷新",
      statusDisabled: "已停用",
      statusRefreshing: "刷新中",
      balanceLabel: "余额",
      details: "详情",
      refreshTitle: "刷新全部账号",
      switchToLight: "切换到浅色",
      switchToDark: "切换到深色",
      emptyTitle: "还没有号池账号",
      emptyBody: "在「设置 → CLI 与更新 → 多账号」中添加账号后，这里会显示额度与重置时间。",
      emptyCta: "打开设置",
      lastOk: (t) => `上次成功 ${t}`,
      todayUsageAria: "今日用量",
      todayTokensLabel: "今日 Token",
      cacheHitLabel: "缓存命中率",
      turnsCount: (n) => `${n} 轮`,
      zeroOAuthTitle: "零 OAuth · 全部 CLI 离线汇总",
      radarLabel: "重置雷达",
      radarCodexReset: "Codex 重置",
      radarHealthOk: "服务正常",
      radarHealthIssue: (n) => `${n} 项异常`,
      radarDeadline: (d) => `截止 ${d}`,
      radarOpenAria: "查看动态雷达",
    },
  };

  let currentPayload = null;
  let refreshBusyUntil = 0;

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

  function applyChrome(payload) {
    const rawPref = String(payload?.theme || "").trim().toLowerCase();
    const pref = rawPref === "light" || rawPref === "dark" ? rawPref : "system";
    const resolved =
      payload?.resolved_theme === "dark" || payload?.resolved_theme === "light"
        ? payload.resolved_theme
        : pref === "dark"
          ? "dark"
          : "light";
    const reduced = prefersReducedTransparency();
    const frosted = Boolean(payload?.frosted) && !reduced;
    document.documentElement.dataset.theme = resolved;
    document.documentElement.dataset.themePref = pref;
    document.documentElement.dataset.frosted = frosted ? "on" : "off";
    document.documentElement.dataset.reduceTransparency = reduced ? "true" : "false";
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
          // Match the menu bar / tray semantics: total = recharge + bonus per currency.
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

  function resetsLine(acc, quota, status, dict) {
    if (status === "needs_login" || status === "error") {
      return acc.last_error || dict.statusError;
    }
    const parts = [];
    if (quota.weekly && quota.weekly.resetsIn) {
      parts.push(dict.weeklyResets(quota.weekly.resetsIn));
    }
    if (quota.five && quota.five.resetsIn) {
      parts.push(dict.fiveResets(quota.five.resetsIn));
    }
    if (parts.length) return parts.join(" · ");
    if (status === "disabled") return dict.statusDisabled;
    if (status === "refreshing") return dict.refreshing;
    if (acc.fetched_at) return dict.lastOk(relativeTime(acc.fetched_at, dict));
    return dict.never;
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
          <span class="tp-meter-k">${escapeHtml(w.label)}</span>
          <div class="tp-meter-bar"><span class="tp-meter-fill is-${lvl}" style="width:${w.pct}%"></span></div>
          <span class="tp-meter-v is-${lvl}">${escapeHtml(formatPct(w.pct))}</span>
        </div>`;
      })
      .join("");
  }

  function renderRow(acc, dict) {
    const quota = accountQuota(acc);
    const status = accountStatus(acc, quota);
    const statusClass = `is-${status.replace(/_/g, "-")}`;
    const statusLabel = dict[STATUS_LABEL_KEY[status] || "statusIdle"] || "";
    const resetText = resetsLine(acc, quota, status, dict);
    const isErrorText = status === "needs_login" || status === "error";
    const displayName = acc.is_default ? dict.defaultLabel : acc.label || acc.id;
    const mainBadge =
      acc.main && !acc.is_default
        ? `<span class="tp-badge-main">${escapeHtml(dict.mainBadge)}</span>`
        : "";
    return `<div class="tp-row${status === "disabled" ? " is-disabled" : ""}${acc.is_default ? " is-default" : ""}" data-account-id="${escapeHtml(acc.id)}" data-account-status="${escapeHtml(status)}"${acc.is_default ? ' data-account-default="1"' : ""}>
      <div class="tp-row-main">
        <div class="tp-row-title">
          <span class="tp-status-dot ${statusClass}" aria-hidden="true"></span>
          <span class="tp-row-name" title="${escapeHtml(displayName)}">${escapeHtml(displayName)}</span>
          ${mainBadge}
          <span class="tp-row-state ${statusClass}">${escapeHtml(statusLabel)}</span>
        </div>
        <div class="tp-row-resets${isErrorText ? " is-error" : ""}" title="${escapeHtml(resetText)}">${escapeHtml(resetText)}</div>
      </div>
      <div class="tp-row-meters">${metersHtml(quota, status, dict)}</div>
    </div>`;
  }

  function renderList(payload, dict) {
    const accounts = Array.isArray(payload.accounts) ? payload.accounts : [];
    if (!accounts.length) {
      return `<div class="tp-empty">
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
        const icon = PROVIDER_ICONS[pid] || PROVIDER_ICONS.claude;
        return `<section class="tp-group" data-provider="${escapeHtml(pid)}">
          <header class="tp-group-head">
            <span class="tp-group-icon-well" aria-hidden="true">
              <img class="tp-group-icon is-${escapeHtml(pid)}" src="${icon}" width="15" height="15" alt="" />
            </span>
            <span class="tp-group-name">${escapeHtml(PROVIDER_LABELS[pid] || pid)}</span>
            <span class="tp-group-count">${items.length}</span>
          </header>
          <div class="tp-group-body">${items.map((acc) => renderRow(acc, dict)).join("")}</div>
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

  function syncWindowHeight() {
    const shell = $("tp-shell");
    if (!shell) return;
    const desired = Math.ceil(shell.scrollHeight);
    const clamped = Math.max(160, Math.min(620, desired));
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
    const dict = payload.language === "zh" ? TEXT.zh : TEXT.en;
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

    // Today Tokens & Cache Hit Rate strip (ported from legacy hover preview).
    const todayStrip = $("tp-today-strip");
    todayStrip.setAttribute("aria-label", dict.todayUsageAria);
    todayStrip.title = dict.zeroOAuthTitle;
    $("tp-today-tok-label").textContent = dict.todayTokensLabel;
    $("tp-cache-hit-label").textContent = dict.cacheHitLabel;

    const tokValEl = $("tp-today-tok-val");
    const turnsEl = $("tp-today-turns");
    if (payload.today_tokens_formatted) {
      tokValEl.textContent = payload.today_tokens_formatted;
      tokValEl.classList.remove("is-muted");
    } else {
      tokValEl.textContent = "--";
      tokValEl.classList.add("is-muted");
    }
    turnsEl.textContent =
      typeof payload.today_turns === "number" && payload.today_turns > 0
        ? dict.turnsCount(payload.today_turns)
        : "";

    const hitValEl = $("tp-cache-hit-val");
    const hitBarEl = $("tp-cache-hit-bar");
    hitValEl.classList.remove("is-muted", "hit-high", "hit-mid", "hit-low");
    hitBarEl.classList.remove("hit-mid", "hit-low");
    if (
      typeof payload.today_cache_hit_percent === "number" &&
      Number.isFinite(payload.today_cache_hit_percent) &&
      payload.today_cache_hit_formatted
    ) {
      const rate = Math.max(0, Math.min(100, payload.today_cache_hit_percent));
      hitValEl.textContent = payload.today_cache_hit_formatted;
      hitBarEl.style.width = `${rate.toFixed(1)}%`;
      if (rate >= 50) {
        hitValEl.classList.add("hit-high");
      } else if (rate < 20) {
        hitValEl.classList.add("hit-low");
        hitBarEl.classList.add("hit-low");
      } else {
        hitValEl.classList.add("hit-mid");
        hitBarEl.classList.add("hit-mid");
      }
    } else {
      hitValEl.textContent = "--";
      hitValEl.classList.add("is-muted");
      hitBarEl.style.width = "0%";
    }

    // Quiet freshness indicator in the footer (ported from legacy hover preview header).
    const updatedEl = $("tp-updated");
    const updatedTextEl = $("tp-updated-text");
    updatedEl.classList.remove("hidden", "is-refreshing", "is-warn");
    const anyError = accounts.some((a) => a.enabled !== false && Boolean(a.last_error));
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

    // Compact official reset probability & key signal strip (opens main Radar tab on click).
    const shellEl = $("tp-shell");
    const radarStrip = $("tp-radar-strip");
    const radar = payload.radar && typeof payload.radar === "object" ? payload.radar : null;
    if (radar && (radar.forecast || radar.highlight || (radar.healthy_count || 0) + (radar.issue_count || 0) > 0)) {
      shellEl.classList.add("has-radar");
      todayStrip.classList.add("has-radar");
      radarStrip.classList.remove("hidden", "is-incident", "has-msg");
      radarStrip.setAttribute("aria-label", dict.radarOpenAria);

      const dotEl = $("tp-radar-dot");
      dotEl.classList.remove("is-ok", "is-warn", "is-incident");
      const hl = radar.highlight;
      const hasIssue = Number(radar.issue_count || 0) > 0;
      const dlMs = hl && hl.usable_until ? Date.parse(hl.usable_until) : NaN;
      const hasActiveDeadline = Number.isFinite(dlMs) && dlMs > Date.now();
      if ((hl && hl.category === "incident") || hasIssue) {
        dotEl.classList.add("is-incident");
        if (hl && hl.category === "incident") radarStrip.classList.add("is-incident");
      } else if (hasActiveDeadline) {
        dotEl.classList.add("is-warn");
      } else if (hl && hl.category === "reset") {
        // Default accent pulse dot for reset probability/announcement.
      } else {
        dotEl.classList.add("is-ok");
      }

      const fc = radar.forecast;
      $("tp-radar-label").textContent =
        fc && fc.provider === "codex" ? dict.radarCodexReset : dict.radarLabel;
      const probsEl = $("tp-radar-probs");
      if (fc && (fc.prob_24h != null || fc.prob_48h != null)) {
        const chips = [];
        if (fc.prob_24h != null) chips.push(`<span class="tp-radar-prob">24h ${Math.round(fc.prob_24h)}%</span>`);
        if (fc.prob_48h != null) chips.push(`<span class="tp-radar-prob">48h ${Math.round(fc.prob_48h)}%</span>`);
        probsEl.innerHTML = chips.join("");
      } else {
        probsEl.innerHTML = "";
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

      const msgEl = $("tp-radar-msg");
      if (hl && hl.title) {
        const pName = PROVIDER_LABELS[hl.provider] || hl.provider || "";
        const age = hl.published_at ? relativeTime(hl.published_at, dict) : "";
        let tail = age;
        if (hasActiveDeadline) {
          const d = new Date(dlMs);
          tail = dict.radarDeadline(`${d.getMonth() + 1}/${d.getDate()}`);
        }
        const parts = [pName ? `${pName}: ${hl.title}` : hl.title, tail].filter(Boolean);
        msgEl.textContent = parts.join(" · ");
        msgEl.classList.remove("hidden");
        radarStrip.classList.add("has-msg");
      } else {
        msgEl.textContent = "";
        msgEl.classList.add("hidden");
      }

      const attrParts = [];
      if (fc && fc.source_name) attrParts.push(fc.source_name);
      if (hl && hl.source_name && hl.source_name !== (fc && fc.source_name)) {
        attrParts.push(hl.source_name);
      }
      radarStrip.title = attrParts.length ? `${dict.radarOpenAria} · Data: ${attrParts.join(" / ")}` : dict.radarOpenAria;
    } else {
      shellEl.classList.remove("has-radar");
      todayStrip.classList.remove("has-radar");
      radarStrip.classList.add("hidden");
      radarStrip.classList.remove("is-incident", "has-msg");
    }

    $("tp-shell").classList.add("ready");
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
    // Never leave an invisible glass shell if IPC or the page script fails unexpectedly.
    const shell = $("tp-shell");
    if (!shell) return;
    const list = $("tp-list");
    if (list && !list.innerHTML.trim()) {
      list.innerHTML = `<div class="tp-empty">
        <div class="tp-empty-title">FrostGauge</div>
        <div class="tp-empty-body">Could not load account pool. Open the app for details.</div>
      </div>`;
    }
    shell.classList.add("ready");
  }

  init().catch(() => showFatal());
})();
