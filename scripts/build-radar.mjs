#!/usr/bin/env node
/**
 * Zero-dependency public radar feed aggregator for FrostGauge.
 *
 * Fetches strictly public, unauthenticated announcements, reset trackers,
 * official status feeds, model metadata, and CLI release Atom feeds, then
 * writes a compact attributed `radar.json` consumed by FrostGauge clients.
 *
 * Usage:
 *   node scripts/build-radar.mjs --out radar.json [--prev prev-radar.json]
 */

import fs from "node:fs";
import path from "node:path";

const USER_AGENT = "FrostGauge-Radar/1.0 (+https://github.com/JQBuilds/FrostGauge)";
const FETCH_TIMEOUT_MS = 15_000;
const SCHEMA_VERSION = 1;

const MODEL_PROVIDER_MAP = {
  openai: "codex",
  anthropic: "claude",
  google: "antigravity",
  xai: "grok",
  deepseek: "dsh",
  moonshotai: "kimi",
  minimax: "minimax",
};

const CLAUDE_RESETS_PROVIDER_MAP = {
  claude: "claude",
  codex: "codex",
  gemini: "antigravity",
  grok: "grok",
};

const CLI_RELEASE_FEEDS = [
  {
    id: "gh-claude-code",
    name: "Claude Code Releases",
    provider: "claude",
    url: "https://github.com/anthropics/claude-code/releases.atom",
    pageUrl: "https://github.com/anthropics/claude-code/releases",
  },
  {
    id: "gh-codex",
    name: "OpenAI Codex Releases",
    provider: "codex",
    url: "https://github.com/openai/codex/releases.atom",
    pageUrl: "https://github.com/openai/codex/releases",
  },
  {
    id: "gh-gemini-cli",
    name: "Gemini CLI Releases",
    provider: "antigravity",
    url: "https://github.com/google-gemini/gemini-cli/releases.atom",
    pageUrl: "https://github.com/google-gemini/gemini-cli/releases",
  },
  {
    id: "gh-kimi-code",
    name: "Kimi Code Releases",
    provider: "kimi",
    url: "https://github.com/MoonshotAI/kimi-code/releases.atom",
    pageUrl: "https://github.com/MoonshotAI/kimi-code/releases",
  },
  {
    id: "gh-minimax-cli",
    name: "MiniMax CLI Releases",
    provider: "minimax",
    url: "https://github.com/MiniMax-AI/cli/releases.atom",
    pageUrl: "https://github.com/MiniMax-AI/cli/releases",
  },
  {
    id: "gh-qoder-cli",
    name: "Qoder CLI Releases",
    provider: "qoder",
    url: "https://github.com/QoderAI/changelog-CLI/releases.atom",
    pageUrl: "https://github.com/QoderAI/changelog-CLI/releases",
  },
  {
    id: "gh-opencode",
    name: "OpenCode Releases",
    provider: "opencode",
    url: "https://github.com/anomalyco/opencode/releases.atom",
    pageUrl: "https://github.com/anomalyco/opencode/releases",
  },
];

function decodeXmlEntities(raw) {
  return String(raw || "")
    .replace(/<!\[CDATA\[([\s\S]*?)\]\]>/g, "$1")
    .replace(/&#x([0-9a-fA-F]+);/g, (_, hex) => String.fromCodePoint(parseInt(hex, 16)))
    .replace(/&#(\d+);/g, (_, dec) => String.fromCodePoint(parseInt(dec, 10)))
    .replace(/&nbsp;/g, " ")
    .replace(/&quot;/g, '"')
    .replace(/&apos;|&#39;/g, "'")
    .replace(/&lt;/g, "<")
    .replace(/&gt;/g, ">")
    .replace(/&amp;/g, "&");
}

function stripHtml(raw) {
  const unescaped = decodeXmlEntities(raw);
  return unescaped
    .replace(/<script[\s\S]*?<\/script>/gi, " ")
    .replace(/<style[\s\S]*?<\/style>/gi, " ")
    .replace(/<[^>]+>/g, " ")
    .replace(/\s+/g, " ")
    .trim();
}

function truncate(raw, maxLen = 220) {
  const text = String(raw || "").replace(/\s+/g, " ").trim();
  if (text.length <= maxLen) return text;
  return `${text.slice(0, maxLen - 1).trimEnd()}…`;
}

function safeHttpsUrl(raw, fallback = null) {
  const trimmed = String(raw || "").trim();
  if (!trimmed) return fallback;
  try {
    const parsed = new URL(trimmed);
    return parsed.protocol === "https:" ? parsed.toString() : fallback;
  } catch {
    return fallback;
  }
}

function toIsoDate(raw) {
  if (!raw) return null;
  const s = String(raw).trim();
  if (!s) return null;
  // Normalize bare YYYY-MM-DD dates from models.dev as UTC noon for stable sorting.
  const normalized = /^\d{4}-\d{2}-\d{2}$/.test(s) ? `${s}T12:00:00Z` : s;
  const ms = Date.parse(normalized);
  if (!Number.isFinite(ms)) return null;
  return new Date(ms).toISOString();
}

function extractTag(block, tagName) {
  const re = new RegExp(`<${tagName}(?:\\s[^>]*)?>([\\s\\S]*?)<\\/${tagName}>`, "i");
  const m = block.match(re);
  return m ? decodeXmlEntities(m[1]).trim() : "";
}

function extractAtomLink(block) {
  const altMatch = block.match(
    /<link[^>]*rel=["']alternate["'][^>]*href=["']([^"']+)["'][^>]*\/?>/i,
  );
  if (altMatch) return decodeXmlEntities(altMatch[1]);
  const hrefMatch = block.match(/<link[^>]*href=["']([^"']+)["'][^>]*\/?>/i);
  if (hrefMatch) return decodeXmlEntities(hrefMatch[1]);
  return "";
}

function parseAtomEntries(xml) {
  const entries = [];
  const re = /<entry(?:\s[^>]*)?>([\s\S]*?)<\/entry>/gi;
  let m;
  while ((m = re.exec(xml)) !== null) {
    const body = m[1];
    entries.push({
      id: extractTag(body, "id"),
      title: stripHtml(extractTag(body, "title")),
      updated: extractTag(body, "updated") || extractTag(body, "published"),
      summary: stripHtml(extractTag(body, "summary") || extractTag(body, "content")),
      url: safeHttpsUrl(extractAtomLink(body)),
    });
  }
  return entries;
}

function parseRssItems(xml) {
  const items = [];
  const re = /<item(?:\s[^>]*)?>([\s\S]*?)<\/item>/gi;
  let m;
  while ((m = re.exec(xml)) !== null) {
    const body = m[1];
    items.push({
      id: extractTag(body, "guid") || extractTag(body, "link"),
      title: stripHtml(extractTag(body, "title")),
      updated: extractTag(body, "pubDate") || extractTag(body, "dc:date"),
      summary: stripHtml(extractTag(body, "description") || extractTag(body, "content:encoded")),
      url: safeHttpsUrl(extractTag(body, "link")),
    });
  }
  return items;
}

async function fetchText(url, accept = "*/*") {
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), FETCH_TIMEOUT_MS);
  try {
    const res = await fetch(url, {
      headers: {
        "User-Agent": USER_AGENT,
        Accept: accept,
      },
      signal: controller.signal,
    });
    if (!res.ok) {
      throw new Error(`HTTP ${res.status}`);
    }
    return await res.text();
  } finally {
    clearTimeout(timer);
  }
}

async function fetchJson(url) {
  const text = await fetchText(url, "application/json, text/plain;q=0.9, */*;q=0.5");
  return JSON.parse(text);
}

function extractTweetId(urlOrId) {
  const m = String(urlOrId || "").match(/(\d{15,22})/);
  return m ? m[1] : null;
}

function prevItemsForSource(prev, sourceId) {
  if (!prev || !Array.isArray(prev.items)) return [];
  return prev.items.filter((item) => item && item.source_id === sourceId);
}

function prevStatusForProvider(prev, provider) {
  if (!prev || !Array.isArray(prev.provider_status)) return null;
  return prev.provider_status.find((s) => s && s.provider === provider) || null;
}

function prevForecastForProvider(prev, provider) {
  if (!prev || !Array.isArray(prev.forecasts)) return null;
  return prev.forecasts.find((f) => f && f.provider === provider) || null;
}

function normalizeStatusIndicator(raw) {
  const v = String(raw || "").toLowerCase();
  if (v === "none" || v === "operational") return "none";
  if (v === "minor" || v === "degraded_performance" || v === "degraded") return "minor";
  if (v === "major" || v === "partial_outage") return "major";
  if (v === "critical" || v === "major_outage") return "critical";
  if (v === "maintenance" || v === "under_maintenance") return "maintenance";
  return "none";
}

function formatModelSummary(model) {
  const parts = [];
  const ctx = Number(model?.limit?.context);
  if (Number.isFinite(ctx) && ctx > 0) {
    parts.push(ctx >= 1_000_000 ? `${(ctx / 1_000_000).toFixed(ctx % 1_000_000 === 0 ? 0 : 1)}M ctx` : `${Math.round(ctx / 1000)}K ctx`);
  }
  const inputCost = Number(model?.cost?.input);
  const outputCost = Number(model?.cost?.output);
  if (Number.isFinite(inputCost) && Number.isFinite(outputCost) && (inputCost > 0 || outputCost > 0)) {
    parts.push(`$${inputCost}/$${outputCost} per 1M`);
  }
  if (model?.open_weights === true) {
    parts.push("Open weights");
  }
  const desc = truncate(model?.description || "", 120);
  if (desc) parts.push(desc);
  return parts.join(" · ");
}

async function fetchCodexReset(prev, sources, items, forecasts) {
  const sourceId = "codex-reset";
  const sourceName = "codex-reset.com";
  const sourceUrl = "https://codex-reset.com/";
  let okForecast = false;
  let okFeed = false;

  try {
    const forecast = await fetchJson("https://codex-reset.com/api/forecast");
    const probs = forecast?.probabilities || {};
    const tw = forecast?.time_window?.label
      ? `${forecast.time_window.label} ${forecast.time_window.timezone || "UTC"}`.trim()
      : null;
    const p24 = Number(probs.model_24h ?? probs.rounded_24h);
    const p48 = Number(probs.model_48h ?? probs.rounded_48h);
    if (Number.isFinite(p24) || Number.isFinite(p48)) {
      forecasts.push({
        provider: "codex",
        prob_24h: Number.isFinite(p24) ? Math.max(0, Math.min(100, Math.round(p24))) : null,
        prob_48h: Number.isFinite(p48) ? Math.max(0, Math.min(100, Math.round(p48))) : null,
        confidence: typeof forecast.confidence === "string" ? forecast.confidence : null,
        last_reset_at: toIsoDate(forecast.last_reset_at),
        median_days: Number.isFinite(Number(forecast?.cadence?.recent_median_days))
          ? Number(forecast.cadence.recent_median_days)
          : null,
        accelerating: Boolean(forecast?.cadence?.accelerating),
        time_window: tw,
        source_name: sourceName,
        source_url: sourceUrl,
      });
      okForecast = true;
    }
  } catch (err) {
    console.warn(`[radar] codex-reset forecast failed: ${err.message}`);
    const fallback = prevForecastForProvider(prev, "codex");
    if (fallback) forecasts.push(fallback);
  }

  try {
    const xml = await fetchText("https://codex-reset.com/feed.xml", "application/atom+xml, application/xml, text/xml");
    const entries = parseAtomEntries(xml).slice(0, 10);
    for (const e of entries) {
      const tweetId = extractTweetId(e.url || e.id);
      const publishedAt = toIsoDate(e.updated);
      if (!e.title || !publishedAt) continue;
      items.push({
        id: `codex-reset:${tweetId || e.id || publishedAt}`,
        dedup_key: tweetId ? `tweet:${tweetId}` : null,
        source_id: sourceId,
        category: "reset",
        provider: "codex",
        kind: "reset",
        title: truncate(e.title, 120),
        summary: truncate(e.summary, 240),
        published_at: publishedAt,
        usable_until: null,
        scope: null,
        url: safeHttpsUrl(e.url, sourceUrl),
        source_name: sourceName,
        source_url: sourceUrl,
        trust: "community",
      });
    }
    okFeed = true;
  } catch (err) {
    console.warn(`[radar] codex-reset feed failed: ${err.message}`);
    items.push(...prevItemsForSource(prev, sourceId));
  }

  sources.push({
    id: sourceId,
    name: sourceName,
    url: sourceUrl,
    ok: okForecast || okFeed,
  });
}

async function fetchClaudeResets(prev, sources, items) {
  const sourceId = "claude-resets";
  const sourceName = "claude-resets.com";
  const sourceUrl = "https://claude-resets.com/";
  try {
    const data = await fetchJson("https://claude-resets.com/api/resets");
    const providers = data?.providers || {};
    let count = 0;
    for (const [upstreamKey, mappedProvider] of Object.entries(CLAUDE_RESETS_PROVIDER_MAP)) {
      const events = Array.isArray(providers[upstreamKey]?.events) ? providers[upstreamKey].events : [];
      const recent = events
        .slice()
        .sort((a, b) => Date.parse(b?.date || 0) - Date.parse(a?.date || 0))
        .slice(0, mappedProvider === "claude" ? 8 : 5);
      for (const ev of recent) {
        const publishedAt = toIsoDate(ev?.date);
        if (!publishedAt) continue;
        const tweetId = extractTweetId(ev?.url || ev?.id);
        const kind = ev?.resetType === "banked"
          ? "banked_reset"
          : ev?.kind === "policy"
            ? "policy"
            : "reset";
        const providerLabel = mappedProvider === "antigravity"
          ? "Gemini / Antigravity"
          : mappedProvider.charAt(0).toUpperCase() + mappedProvider.slice(1);
        const kindLabel = kind === "banked_reset"
          ? "banked limit reset"
          : kind === "policy"
            ? "quota policy / promotion"
            : "usage limit reset";
        const title = ev?.title
          ? truncate(ev.title, 120)
          : `${providerLabel} ${kindLabel}${ev?.scope ? ` (${ev.scope})` : ""}`;
        items.push({
          id: `claude-resets:${upstreamKey}:${ev?.id || publishedAt}`,
          dedup_key: tweetId ? `tweet:${tweetId}` : null,
          source_id: sourceId,
          category: "reset",
          provider: mappedProvider,
          kind,
          title,
          summary: truncate(ev?.note || "", 260),
          published_at: publishedAt,
          usable_until: toIsoDate(ev?.usableUntil),
          scope: typeof ev?.scope === "string" ? ev.scope : null,
          url: safeHttpsUrl(ev?.url, sourceUrl),
          source_name: sourceName,
          source_url: sourceUrl,
          trust: "community",
        });
        count += 1;
      }
    }
    sources.push({ id: sourceId, name: sourceName, url: sourceUrl, ok: count > 0 });
  } catch (err) {
    console.warn(`[radar] claude-resets failed: ${err.message}`);
    items.push(...prevItemsForSource(prev, sourceId));
    sources.push({ id: sourceId, name: sourceName, url: sourceUrl, ok: false });
  }
}

async function fetchStatuspage(prev, sources, items, statuses, config) {
  const { sourceId, sourceName, provider, summaryUrl, pageUrl } = config;
  try {
    const data = await fetchJson(summaryUrl);
    const indicator = normalizeStatusIndicator(data?.status?.indicator);
    const description = truncate(data?.status?.description || "Unknown", 100);
    statuses.push({
      provider,
      indicator,
      description,
      updated_at: toIsoDate(data?.page?.updated_at),
      source_url: pageUrl,
    });
    const incidents = Array.isArray(data?.incidents) ? data.incidents : [];
    for (const inc of incidents.slice(0, 5)) {
      const updates = Array.isArray(inc?.incident_updates) ? inc.incident_updates : [];
      const latestBody = updates[0]?.body || inc?.status || "";
      const publishedAt = toIsoDate(inc?.updated_at || inc?.created_at);
      if (!inc?.name || !publishedAt) continue;
      items.push({
        id: `${sourceId}:${inc.id || publishedAt}`,
        dedup_key: null,
        source_id: sourceId,
        category: "incident",
        provider,
        kind: "incident",
        title: truncate(inc.name, 120),
        summary: truncate(stripHtml(latestBody), 240),
        published_at: publishedAt,
        usable_until: null,
        scope: inc?.impact ? String(inc.impact) : null,
        url: safeHttpsUrl(inc?.shortlink, pageUrl),
        source_name: sourceName,
        source_url: pageUrl,
        trust: "official",
      });
    }
    sources.push({ id: sourceId, name: sourceName, url: pageUrl, ok: true });
  } catch (err) {
    console.warn(`[radar] ${sourceId} failed: ${err.message}`);
    const fallbackStatus = prevStatusForProvider(prev, provider);
    if (fallbackStatus) statuses.push(fallbackStatus);
    items.push(...prevItemsForSource(prev, sourceId));
    sources.push({ id: sourceId, name: sourceName, url: pageUrl, ok: false });
  }
}

async function fetchStatusFeed(prev, sources, items, statuses, config) {
  const { sourceId, sourceName, provider, feedUrl, pageUrl, format, filterRe } = config;
  try {
    const xml = await fetchText(feedUrl, "application/rss+xml, application/atom+xml, application/xml, text/xml");
    const rawEntries = format === "atom" ? parseAtomEntries(xml) : parseRssItems(xml);
    const entries = filterRe
      ? rawEntries.filter((e) => filterRe.test(`${e.title} ${e.summary}`))
      : rawEntries;
    const latest = entries[0] || null;
    const recentMs = Date.now() - 48 * 3600 * 1000;
    const looksActive = latest
      && toIsoDate(latest.updated)
      && Date.parse(toIsoDate(latest.updated)) >= recentMs
      && !/resolved|completed|operational|restored/i.test(`${latest.title} ${latest.summary}`);
    if (statuses) {
      statuses.push({
        provider,
        indicator: looksActive ? "minor" : "none",
        description: looksActive ? truncate(latest.title, 80) : "Operational",
        updated_at: latest ? toIsoDate(latest.updated) : null,
        source_url: pageUrl,
      });
    }
    for (const e of entries.slice(0, 4)) {
      const publishedAt = toIsoDate(e.updated);
      if (!e.title || !publishedAt) continue;
      items.push({
        id: `${sourceId}:${e.id || publishedAt}`,
        dedup_key: null,
        source_id: sourceId,
        category: "incident",
        provider,
        kind: "incident",
        title: truncate(e.title, 120),
        summary: truncate(e.summary, 240),
        published_at: publishedAt,
        usable_until: null,
        scope: null,
        url: safeHttpsUrl(e.url, pageUrl),
        source_name: sourceName,
        source_url: pageUrl,
        trust: "official",
      });
    }
    sources.push({ id: sourceId, name: sourceName, url: pageUrl, ok: true });
  } catch (err) {
    console.warn(`[radar] ${sourceId} failed: ${err.message}`);
    if (statuses) {
      const fallbackStatus = prevStatusForProvider(prev, provider);
      if (fallbackStatus) statuses.push(fallbackStatus);
    }
    items.push(...prevItemsForSource(prev, sourceId));
    sources.push({ id: sourceId, name: sourceName, url: pageUrl, ok: false });
  }
}

async function fetchModelsDev(prev, sources, items) {
  const sourceId = "models-dev";
  const sourceName = "models.dev";
  const sourceUrl = "https://models.dev/";
  try {
    const data = await fetchJson("https://models.dev/api.json");
    const collected = [];
    const seenCanonical = new Set();
    for (const [upstreamKey, mappedProvider] of Object.entries(MODEL_PROVIDER_MAP)) {
      const modelsObj = data?.[upstreamKey]?.models;
      if (!modelsObj || typeof modelsObj !== "object") continue;
      for (const model of Object.values(modelsObj)) {
        if (!model || !model.id || !model.name) continue;
        const rel = toIsoDate(model.release_date || model.last_updated);
        if (!rel) continue;
        const canonical = String(model.canonical_model_id || `${mappedProvider}:${model.id}`);
        if (seenCanonical.has(canonical)) continue;
        seenCanonical.add(canonical);
        collected.push({
          id: `models-dev:${upstreamKey}:${model.id}`,
          dedup_key: `model:${canonical}`,
          source_id: sourceId,
          category: "release",
          provider: mappedProvider,
          kind: "model",
          title: truncate(String(model.name), 100),
          summary: truncate(formatModelSummary(model), 220),
          published_at: rel,
          usable_until: null,
          scope: model.family ? String(model.family) : null,
          url: safeHttpsUrl(data?.[upstreamKey]?.doc, sourceUrl),
          source_name: sourceName,
          source_url: sourceUrl,
          trust: "community",
        });
      }
    }
    collected.sort((a, b) => Date.parse(b.published_at) - Date.parse(a.published_at));
    items.push(...collected.slice(0, 24));
    sources.push({ id: sourceId, name: sourceName, url: sourceUrl, ok: collected.length > 0 });
  } catch (err) {
    console.warn(`[radar] models.dev failed: ${err.message}`);
    items.push(...prevItemsForSource(prev, sourceId));
    sources.push({ id: sourceId, name: sourceName, url: sourceUrl, ok: false });
  }
}

async function fetchCliRelease(prev, sources, items, feed) {
  try {
    const xml = await fetchText(feed.url, "application/atom+xml, application/xml, text/xml");
    const entries = parseAtomEntries(xml)
      .filter((e) => e.title && !/^nightly\b/i.test(e.title))
      .slice(0, 3);
    for (const e of entries) {
      const publishedAt = toIsoDate(e.updated);
      if (!publishedAt) continue;
      items.push({
        id: `${feed.id}:${e.id || e.title}`,
        dedup_key: null,
        source_id: feed.id,
        category: "release",
        provider: feed.provider,
        kind: "cli",
        title: truncate(`${feed.name.replace(/ Releases$/, "")} ${e.title}`, 120),
        summary: truncate(e.summary, 220),
        published_at: publishedAt,
        usable_until: null,
        scope: null,
        url: safeHttpsUrl(e.url, feed.pageUrl),
        source_name: feed.name,
        source_url: feed.pageUrl,
        trust: "official",
      });
    }
    sources.push({ id: feed.id, name: feed.name, url: feed.pageUrl, ok: true });
  } catch (err) {
    console.warn(`[radar] ${feed.id} failed: ${err.message}`);
    items.push(...prevItemsForSource(prev, feed.id));
    sources.push({ id: feed.id, name: feed.name, url: feed.pageUrl, ok: false });
  }
}

function dedupAndTrimItems(rawItems) {
  const seenIds = new Set();
  const seenKeys = new Set();
  // Prefer official / codex-reset entries over secondary mirrors when tweet IDs collide.
  const ranked = rawItems.slice().sort((a, b) => {
    const rank = (it) => (it.trust === "official" ? 0 : it.source_id === "codex-reset" ? 1 : 2);
    const rDiff = rank(a) - rank(b);
    if (rDiff !== 0) return rDiff;
    return Date.parse(b.published_at || 0) - Date.parse(a.published_at || 0);
  });
  const kept = [];
  for (const item of ranked) {
    if (!item || !item.id || !item.published_at) continue;
    if (seenIds.has(item.id)) continue;
    if (item.dedup_key && seenKeys.has(item.dedup_key)) continue;
    seenIds.add(item.id);
    if (item.dedup_key) seenKeys.add(item.dedup_key);
    const { dedup_key: _drop, ...clean } = item;
    kept.push(clean);
  }
  const resets = kept
    .filter((i) => i.category === "reset")
    .sort((a, b) => Date.parse(b.published_at) - Date.parse(a.published_at))
    .slice(0, 24);
  const models = kept
    .filter((i) => i.category === "release" && i.kind === "model")
    .sort((a, b) => Date.parse(b.published_at) - Date.parse(a.published_at))
    .slice(0, 24);
  const clis = kept
    .filter((i) => i.category === "release" && i.kind === "cli")
    .sort((a, b) => Date.parse(b.published_at) - Date.parse(a.published_at))
    .slice(0, 21);
  const incidents = kept
    .filter((i) => i.category === "incident")
    .sort((a, b) => Date.parse(b.published_at) - Date.parse(a.published_at))
    .slice(0, 15);
  return [...resets, ...models, ...clis, ...incidents].sort((a, b) => {
    const dt = Date.parse(b.published_at) - Date.parse(a.published_at);
    return dt !== 0 ? dt : String(a.id).localeCompare(String(b.id));
  });
}

function stablePayloadString(payload) {
  const { generated_at: _ts, ...rest } = payload;
  return JSON.stringify(rest);
}

async function main() {
  const args = process.argv.slice(2);
  const outIdx = args.indexOf("--out");
  const prevIdx = args.indexOf("--prev");
  const outPath = path.resolve(outIdx >= 0 ? args[outIdx + 1] : "radar.json");
  const prevPath = prevIdx >= 0 ? path.resolve(args[prevIdx + 1]) : null;

  let prev = null;
  if (prevPath && fs.existsSync(prevPath)) {
    try {
      prev = JSON.parse(fs.readFileSync(prevPath, "utf8"));
    } catch (err) {
      console.warn(`[radar] could not read previous feed ${prevPath}: ${err.message}`);
    }
  }

  const sources = [];
  const items = [];
  const forecasts = [];
  const statuses = [];

  await Promise.allSettled([
    fetchCodexReset(prev, sources, items, forecasts),
    fetchClaudeResets(prev, sources, items),
    fetchStatuspage(prev, sources, items, statuses, {
      sourceId: "status-openai",
      sourceName: "status.openai.com",
      provider: "codex",
      summaryUrl: "https://status.openai.com/api/v2/summary.json",
      pageUrl: "https://status.openai.com/",
    }),
    fetchStatuspage(prev, sources, items, statuses, {
      sourceId: "status-claude",
      sourceName: "status.claude.com",
      provider: "claude",
      summaryUrl: "https://status.claude.com/api/v2/summary.json",
      pageUrl: "https://status.claude.com/",
    }),
    fetchStatusFeed(prev, sources, items, statuses, {
      sourceId: "status-xai",
      sourceName: "status.x.ai",
      provider: "grok",
      feedUrl: "https://status.x.ai/feed.xml",
      pageUrl: "https://status.x.ai/",
      format: "rss",
    }),
    fetchStatusFeed(prev, sources, items, null, {
      sourceId: "status-google-cloud",
      sourceName: "Google Cloud Status",
      provider: "antigravity",
      feedUrl: "https://status.cloud.google.com/en/feed.atom",
      pageUrl: "https://status.cloud.google.com/",
      format: "atom",
      filterRe: /gemini|vertex\s*ai|generative\s*ai|antigravity|ai\s*studio/i,
    }),
    fetchStatusFeed(prev, sources, items, statuses, {
      sourceId: "status-deepseek",
      sourceName: "status.deepseek.com",
      provider: "dsh",
      feedUrl: "https://status.deepseek.com/feed.rss",
      pageUrl: "https://status.deepseek.com/",
      format: "rss",
    }),
    fetchModelsDev(prev, sources, items),
    ...CLI_RELEASE_FEEDS.map((feed) => fetchCliRelease(prev, sources, items, feed)),
  ]);

  sources.sort((a, b) => a.id.localeCompare(b.id));
  statuses.sort((a, b) => a.provider.localeCompare(b.provider));
  forecasts.sort((a, b) => a.provider.localeCompare(b.provider));

  const payload = {
    schema_version: SCHEMA_VERSION,
    generated_at: new Date().toISOString(),
    sources,
    forecasts,
    provider_status: statuses,
    items: dedupAndTrimItems(items),
  };

  if (prev && stablePayloadString(prev) === stablePayloadString(payload)) {
    payload.generated_at = prev.generated_at;
    console.log(`[radar] unchanged (${payload.items.length} items, ${sources.filter((s) => s.ok).length}/${sources.length} sources ok)`);
  } else {
    console.log(`[radar] updated (${payload.items.length} items, ${sources.filter((s) => s.ok).length}/${sources.length} sources ok)`);
  }

  fs.mkdirSync(path.dirname(outPath), { recursive: true });
  fs.writeFileSync(outPath, `${JSON.stringify(payload, null, 2)}\n`, "utf8");
}

main().catch((err) => {
  console.error(`[radar] fatal: ${err.stack || err.message}`);
  process.exit(1);
});
