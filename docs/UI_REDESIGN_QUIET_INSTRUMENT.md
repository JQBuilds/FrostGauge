# FrostGauge UI/UX Redesign — Quiet Instrument (v0.9 preview)

Branch: `feat/ui-quiet-instrument` (based on v0.8.0 / `7dae420`). Preview build only — **not released**; official `main` and installed app are untouched.

## 1. Direction

"Quiet Instrument": calm, precise, neutral. Neutral surfaces, restrained accents, quiet typography, low-chrome borders and radii, stable layout. Reference hierarchy from Codex desktop, typography/neutral palette from Claude desktop, macOS native material — without copying any brand.

### Tokens (in `ui/quiet.css`)

| Token group | Light | Dark |
|---|---|---|
| Background / surface / soft / muted | `#F7F7F8` / `#FFFFFF` / `#F4F5F7` / `#ECEEF1` | `#121418` / `#191C22` / `#1F232A` / `#262B33` |
| Ink / secondary / tertiary | `#18212D` / `#5C6572` / `#8A929F` | `#F2F4F7` / `#A6AEB9` / `#7C8592` |
| Accent / green / amber / red | `#2F6FEB` / `#1F9D61` / `#B97614` / `#C94040` | `#7BA4F2` / `#4CC38A` / `#E0A548` / `#EF7B7B` |
| Lines | `rgba(24,33,45,.10/.065/.17)` | `rgba(255,255,255,.09/.06/.16)` |
| Radii | controls 6–8px, panels 8–12px, sidebar/cards 12px, settings group 10px | same |
| Type | system SF Pro / PingFang stack; body 13px, aux 12px, meta 11px, card title 14px, page 21px, gauge metric 28–30px; tabular numerals | same |
| Spacing / controls | 4/8/12/16/20 tokens; buttons 27–30px; list rows 34px; settings rows 48px | same |

All legacy tokens (`--canvas`, `--surface*`, `--ink*`, `--border*`, `--accent*`, `--lg-*`, `--seg-*`, `--cta-*`, `--feature-*`, `--radius-*`) are remapped in the same file, so old components adopt the new palette without per-page hardcoding. `styles.css` remains the base structural sheet; the old always-on clip-path block was replaced by radii-matched clipping in `quiet.css` (12/12/10/10).

### Surface modes

- **Solid** (`data-frosted="off"`): opaque surfaces over `#F7F7F8` / `#121418`.
- **Frosted** (`data-frosted="on"`): native vibrancy shows through translucent panels; no CSS `backdrop-filter` on composited ancestors (WebKit safeguard preserved).
- **Aurora Flow** (`data-aurora="on"`): panels become lightly translucent over the ambient field.
- **Reduce Transparency** (`data-reduce-transparency="true"` / `prefers-reduced-transparency`): opaque solid tokens; aurora animation disabled.

## 2. What changed

- **Interface Scale (90/100/110/125%, default 100%, resettable)**: `AppSettings.ui_scale` (Rust `ALLOWED_UI_SCALES`, sanitized), mirrored to `localStorage` and applied as `--ui-scale` in `theme-init.js` before first paint. `quiet.css` consumes `--q-scale` for font/spacing/control tokens — no `transform`/`zoom`. Larger scales widen the sidebar and stack the hero KPI row. Hover/toast/share windows do not load `quiet.css` and keep native dimensions.
- **Aurora Flow**: new `#aurora-stage` with three pre-softened radial-gradient blobs (28s/36s/40s, transform/opacity only) + static masked dot grain. Toggle in Appearance (`aurora_enabled`, default on). Pauses on blur / hidden (`data-window-inactive`), static under `prefers-reduced-motion` and Reduce Transparency. No network resources, no per-card animation.
- **Overview**: stable 3-column KPI grid (`.is-balance` gives currency slot extra room), compact 204px gauge card, quiet "Models & Quota Pools" card (no dark contrast block), bounded chart (max 268px), reduced hero whitespace.
- **Models**: content-driven grid (`align-items: start`, `overflow-y: auto`), no forced equal-height sparse panels, single column ≤900px, top row uses pale accent tint, long model names wrap instead of truncating.
- **Requests**: compact wrapping filter rail, preset filters in a collapsible `<details>` disclosure (open by default ≥900px), sticky table header + independently scrolling body, right-aligned tabular numeric columns, 34px rows (5+ rows visible at 640px height), quiet KPI cards (hero number no longer white-on-white).
- **Settings**: unified 48px rows and 10px groups, new Interface Scale + Aurora Flow rows, tray custom CLI chips auto-size (DeepSeek/OpenCode no longer truncated to `DeepSe...`), privacy mode masks CLI paths, account folder paths and the managed-accounts root hint.
- **Tray / Share**: hover.css and toast.css palettes aligned to the quiet palette (footer flattened to a quiet surface); sizes and tray behavior unchanged; share card canvas dimensions untouched.
- **Account Pool**: unchanged functionality, restyled to quiet tokens.

## 3. Before / after captures

Mocked Tauri IPC, headless Chromium 1255 (Playwright), DPR 2. `before/` = v0.8.0 (`7dae420`), `after/` = this branch.

- `docs/ui-redesign/before/` — 20 captures (baseline)
- `docs/ui-redesign/after/` — 33 captures

Coverage in `after/`:
- Overview: light/dark, zh/en, Antigravity/Codex/DeepSeek, 700×460, 800×600, 1040×640, 1040×720, 1280×800, 1440×900, solid/frosted/aurora, 90%/125% scale, pool accounts with ok/tight/exhausted/needs-login/disabled states
- Models: light + dark
- Requests: light zh 1040×640, light en 1280×800 aurora, dark 1040×640
- Settings: general / menu bar / CLI & Updates / pool panel, custom tray chips, dark, aurora
- Share studio, hover card (324×298), alert toast (368×96)

Key comparisons:
- `before/overview-light-zh-1040x640.png` vs `after/overview-light-zh-1040x640.png`
- `before/overview-dark-zh-1040x640.png` vs `after/overview-aurora-dark-zh-1040x640.png`
- `before/models-light-zh-1040x640.png` vs `after/models-light-zh-1040x640.png`
- `before/requests-light-zh-1040x640.png` vs `after/requests-light-zh-1040x640.png`
- `before/settings-menubar-custom-light-zh-1040x640.png` vs `after/settings-menubar-custom-light-zh-1040x640.png`
- `before/settings-clis-pool-light-zh-1040x720.png` vs `after/settings-clis-pool-light-zh-1040x720.png`
- `before/hover-light.png` vs `after/hover-light.png`

## 4. Test record

| Check | Result | Notes |
|---|---|---|
| `node scripts/ci-ui-check.mjs` | **PASS** 6/6 | version parity v0.9.0, JS syntax, 97 asset links, 536 i18n keys en/zh parity, 46 DOM IDs, 46 IPC commands / 47 Rust handlers |
| `cargo test --locked` | **PASS** 372 passed, 14 ignored | includes new `preserves_supported_ui_scales_and_defaults_others` + updated sanitize test |
| Clippy (project CI flags) | **PASS** (exit 0) | only pre-existing `clippy::field_reassign_with_default` style warnings, no denied lints |
| E2E suite (Playwright Chromium) | **PASS** 45/45 | 42 existing + 3 new: UI scale & Aurora Flow/motion/transparency fallbacks; responsive no-overflow & stacking at 6 sizes × 4 views; privacy path masking |
| Static captures (33 after / 20 before) | **PASS** | headless Chromium + mocked IPC only — not real WKWebView |
| Aurora performance (proxy, headless Chromium CDP) | **PASS** | 60s ON vs 60s OFF: main-thread CPU 76.1 vs 20.7 ms/min (Δ ≈ 55 ms/min ≈ 0.09% of one core), script 0.7 vs 0.5 ms/min, layout count 2/min both, JS heap 3.52 MB both; animation is compositor-only (transform/opacity). See `docs/ui-redesign/aurora-measurement.json`. |
| Real WKWebView visual acceptance (screenshots, drag-resize, theme switching, menu-bar popover, keyboard nav) | **NOT EXECUTED** | This environment cannot capture the macOS desktop/real window; requires manual review of the preview app. |
| Real desktop 10–30 min CPU/GPU soak (Aurora on vs off) | **NOT EXECUTED** | `ps` / `top` / `powermetrics` are blocked in this sandbox (`operation not permitted`). Preview app was verified to launch and stay alive in demo mode. Run the manual soak below. |
| GPU utilization numbers | **NOT EXECUTED** | `powermetrics` requires root; not available here. |

### Manual verification commands (for the reviewer)

```bash
# Preview app (demo mode, solid surface so Aurora is visible, 125% scale optional)
FROSTGAUGE_DEMO=1 FROSTGAUGE_DEMO_FROSTED=0 FROSTGAUGE_DEMO_AURORA=on \
  ./dist/FrostGauge-Preview.app/Contents/MacOS/FrostGauge
# Baseline with Aurora off
FROSTGAUGE_DEMO=1 FROSTGAUGE_DEMO_FROSTED=0 FROSTGAUGE_DEMO_AURORA=off \
  ./dist/FrostGauge-Preview.app/Contents/MacOS/FrostGauge

# 10–30 min CPU/GPU soak (two terminals):
# 1) sample CPU/RSS of the preview app + WebKit GPU helper every 10s
while true; do
  date +%T
  ps -axo pid,%cpu,rss,comm | grep -E "FrostGauge-Preview|WebKit\\.(GPU|WebContent)" | grep -v grep
  sleep 10
done
# 2) GPU / energy (needs sudo)
sudo powermetrics --samplers gpu_power,cpu_power -i 10000 -n 60 | grep -E "GPU|CPU Power|Combined"
```

## 5. Preview build

- `dist/FrostGauge-Preview.app` — bundle id `com.jqbuilds.FrostGauge.preview`, version 0.9.0
- `dist/FrostGauge-Preview-0.9.0-macos-arm64.zip` / `.dmg` / `.sha256`
- Official artifacts (`dist/FrostGauge.app`, `dist/FrostGauge-0.8.0-*`) and GitHub Releases remain untouched.
- Build command: `FROSTGAUGE_APP_NAME=FrostGauge-Preview FROSTGAUGE_BUNDLE_ID=com.jqbuilds.FrostGauge.preview ./scripts/build-macos-app.sh`
- Demo env flags added for QA: `FROSTGAUGE_DEMO_AURORA=on|off`, `FROSTGAUGE_DEMO_SCALE=90|100|110|125` (alongside existing `FROSTGAUGE_DEMO_FROSTED`, `FROSTGAUGE_DEMO_THEME`, `FROSTGAUGE_DEMO_LANG`).

## 6. Known limitations / next steps

- Real WKWebView visual pass and 10–30 min CPU/GPU soak still need to be run on a desktop session with process sampling permission (commands above).
- `styles.css` still carries historical layers; `quiet.css` overrides them by cascade order. A follow-up can fold the legacy glass/typography blocks into `quiet.css` and delete dead rules once the visual direction is approved.
- Share card canvas rendering and replay film keep their existing palettes/sizes; only surrounding chrome inherits the quiet tokens.
