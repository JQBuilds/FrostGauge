# Aurora Flow (流光氛围) — v0.9.1 preview

Branch: `feat/aurora-flow` (based on v0.8.0 / `7dae420`). Preview build only — not released; official `main`, `dist/FrostGauge.app` and GitHub Releases remain on v0.8.0. The earlier Quiet Instrument redesign (`feat/ui-quiet-instrument`) was discarded; the v0.8.0 UI is unchanged.

## What it is

An optional animated ambient background behind the existing Liquid Glass interface:

- **Four soft radial light fields** (pre-softened gradients, no CSS blur filters) drifting on 20–32s alternating loops with translate/scale/rotate + opacity:
  - Light: ice blue `#468CFF`, indigo `#7C68FF`, violet `#B078FF`, cyan `#3CC8FF`
  - Dark: deep blue, indigo, violet, teal at slightly lower alpha
- **One slowly rotating ribbon sheen** (`auroraSpin`, 58s linear) for a flowing directional feel
- **Static masked dot grain** at the edges
- Only `transform` / `opacity` animate; no network assets, no per-card animation, no `backdrop-filter` added.

When Aurora Flow is on, the old static `--lg-glow / --lg-aurora` backdrop is replaced by a calm base (`#e8eef9` light / `#0a0f1a` dark) so the animated field is clearly visible through the translucent glass panels in both Solid and Frosted modes. Turning it off restores the exact v0.8.0 static backdrop.

## Controls & fallbacks

- Setting: **Settings → General → Appearance → Aurora Flow** (`AppSettings.aurora_enabled`, default **on**), persisted via `update_settings`, mirrored to `localStorage` (`frostgauge.aurora`) and applied before first paint in `theme-init.js`.
- Pauses on window blur / hidden (`html[data-window-inactive="true"]` → `animation-play-state: paused`).
- `prefers-reduced-motion: reduce`: animations off, light field stays visible statically.
- Reduce Transparency (`prefers-reduced-transparency` / `data-reduce-transparency="true"`): static light field, solid surface fallback.
- Hover card and alert toast windows do not load `aurora.css` and keep their native sizes.
- Demo override: `FROSTGAUGE_DEMO_AURORA=on|off` (with `FROSTGAUGE_DEMO_FROSTED=0` for solid mode).

## Files

- `ui/aurora.css` — ambient layer styles, animations, fallbacks
- `ui/index.html` — `#aurora-stage` markup, `aurora.css` link, appearance toggle row
- `ui/app.js`, `ui/theme-init.js` — setting apply/persist, window-activity pause, early localStorage mirror, i18n (`auroraLabel`, `auroraSub`)
- `src-tauri/src/storage.rs`, `lib.rs`, `demo_data.rs` — `aurora_enabled` setting (default true), IPC merge, demo env override
- `scripts/build-macos-app.sh` — optional `FROSTGAUGE_APP_NAME` / `FROSTGAUGE_BUNDLE_ID` for preview builds

## Screenshots

`docs/aurora-flow/before/` = Aurora off (identical to v0.8.0); `docs/aurora-flow/after/` = Aurora on. 10 scenarios each (headless Chromium 1255, DPR 2, mocked Tauri IPC):

- overview light / dark 1040×640
- overview light / dark 1280×800
- overview frosted light / dark 1040×640
- overview light en 1040×640
- settings (appearance with Aurora Flow toggle) light 1040×640
- models light 1040×640
- requests light 1040×640

## Test record

| Check | Result | Notes |
|---|---|---|
| `node scripts/ci-ui-check.mjs` | **PASS** 6/6 | version parity v0.9.1, i18n parity (new `auroraLabel`/`auroraSub`), IPC parity |
| `cargo test --locked` | **PASS** 372 passed, 14 ignored | includes new `aurora_enabled_defaults_on_and_roundtrips_through_json` + updated sanitize test |
| Clippy (CI flags) | **PASS** (exit 0) | pre-existing style warnings only |
| E2E Playwright | **PASS** 43/43 | 42 existing v0.8.0 tests + 1 new: aurora toggle/persist, blur pause, reduced motion static, reduce transparency static |
| Screenshot comparison | **PASS** | 10 before / 10 after, headless Chromium mock (not real WKWebView) |
| Aurora perf proxy (headless Chromium CDP, 60s each) | **PASS** | main-thread CPU 52.3 ms/min on vs 28.5 ms/min off (Δ 23.8 ms/min ≈ 0.04% of one core); script 0.4 vs 1.7 ms/min; layout count 2/min both; JS heap 3.52 MB both. Raw: `docs/aurora-flow/aurora-measurement.json` |
| Real WKWebView visual acceptance / 10–30 min desktop CPU+GPU soak | **NOT EXECUTED** | `ps` / `top` / `powermetrics` blocked in this sandbox (`operation not permitted`). Preview app launches and stays alive in demo mode; run manual soak on desktop (commands below). |

### Manual verification

```bash
# Preview app with stronger Aurora Flow (solid surface so it is clearly visible)
FROSTGAUGE_DEMO=1 FROSTGAUGE_DEMO_FROSTED=0 FROSTGAUGE_DEMO_AURORA=on \
  ./dist/FrostGauge-Preview.app/Contents/MacOS/FrostGauge

# Baseline without Aurora
FROSTGAUGE_DEMO=1 FROSTGAUGE_DEMO_FROSTED=0 FROSTGAUGE_DEMO_AURORA=off \
  ./dist/FrostGauge-Preview.app/Contents/MacOS/FrostGauge
```

## Preview build

- `dist/FrostGauge-Preview.app` — bundle id `com.jqbuilds.FrostGauge.preview`, version 0.9.1
- `dist/FrostGauge-Preview-0.9.1-macos-arm64.zip` / `.dmg` / `.sha256`
- Build: `FROSTGAUGE_APP_NAME=FrostGauge-Preview FROSTGAUGE_BUNDLE_ID=com.jqbuilds.FrostGauge.preview ./scripts/build-macos-app.sh`
