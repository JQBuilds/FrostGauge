# Multi-Account Panel Redesign (v0.9.4)

Reference: Orca's "AI Accounts" layout (grouped provider sections, quiet rows, overflow actions) — adapted to FrostGauge's existing Liquid Glass settings panel without copying it.

## Before → after

- Before: every account was a flat card-like row mixing label input, provider tag, main/managed badges, status pill, large percentage, meta line, full wrapping path and six inline buttons (login / refresh / set main / copy launch command / disable / remove). Different providers were interleaved, so the panel read as a wall of controls.
- After: accounts are grouped by provider (Claude Code → Codex → Antigravity) in collapsible sections with an icon, name, account count, pool summary and a "+" add shortcut; each row is a calm two-column line with an inline-editable name, small badges, right-aligned percentage + thin bar, a single meta line (status pill + reset countdown + last success) and a one-line truncated folder path. Actions moved into a compact "⋯" overflow menu (portal, fixed position) so rows stay uncluttered.

## Layout details

- **Header / add row**: existing add row (provider select + name/path input + Add + Add & Sign in) kept; inputs restyled to 32px / 9px radius.
- **Pool summary**: unchanged chips (Available / Tight / Exhausted / Needs attention / Disabled) + Suggested account; placed above the toolbar.
- **Toolbar**: new client-side search (`#accounts-search`) filtering by label, provider, folder or status; sort select (main first / tightest / earliest reset / name) applies within each provider group; Refresh all refreshes every enabled account.
- **Provider section**: `.account-group[data-account-group]` with toggle (`data-account-group-toggle`) and add shortcut (`data-account-group-add`, selects the provider in the add row and focuses the folder input). Empty providers stay visible with count 0 so new accounts can be added from the section header.
- **Row**: `.account-row[data-account-id][data-account-status]` keeps `.account-label-input`, `.account-provider-tag` (kept in DOM, visually hidden since the group header shows the provider), `.account-main-badge`, `.account-managed-badge`, `.account-pct`, `.account-bar`, `.account-row-meta`, `.account-status-pill`, `.account-dir` (ellipsis + title tooltip).
- **Overflow menu**: `#account-action-menu` portal with `data-account-action` items — login, refresh, set main, copy launch command, disable/enable, remove (danger tone). Closes on action, outside click, Escape, resize or user scroll.
- **Privacy**: no path/account masking was present in v0.9.3; this release does not add any new data exposure — paths remain local-only and only shown in Settings as before.

## Tests

- New/updated E2E: grouped order + counts, row menu actions (login / set main / remove / copy launch / disable), search + empty state, provider collapse/expand, provider "+" focus, Escape closes menu.
- `node scripts/ci-ui-check.mjs` 6/6; `cargo test --locked` 372 passed; E2E 44/44.
- Screenshots: `docs/accounts-panel/before/` (v0.9.3 flat layout) and `docs/accounts-panel/after/` (light/dark 1040×720, mock IPC, headless Chromium).
