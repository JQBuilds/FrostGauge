# Aurora Flow (流光氛围) — v0.9.3 preview (single-layer halftone particles)

Branch: `feat/aurora-flow` (based on v0.8.0 / `7dae420`). Preview build only — not released; official `main`, `dist/FrostGauge.app` and GitHub Releases remain on v0.8.0. The earlier Quiet Instrument redesign (`feat/ui-quiet-instrument`) was discarded; the v0.8.0 UI is unchanged.

## What it is

An optional animated ambient background behind the existing Liquid Glass interface:

- **Smooth light fields**: five pre-softened radial blobs (light: ice blue / indigo / violet / cyan / rose; dark: deep blue + indigo on top, rose / magenta / violet bottom glow) drifting on 20–32s alternating loops, plus a 58s rotating ribbon sheen. Only `transform` / `opacity`.
- **Single-layer halftone particle field** (`ui/aurora-particles.js`): ONE pre-rendered bitmap on a single regular dot grid (pitch ≈ 6.6–7.5px, dots ≈ 1–7px diameter) — no second grid, no staggered rows, so there is no overlapping/moiré look. Dot radius and brightness follow slow interference bands (plus gentle grid warping), producing the flowing halftone waves of the reference artwork. Colours: dark = light lavender / violet / pink dots; light = tinted blue / violet / rose dots.
- **Zero per-frame JS**: the particle bitmap is painted once (load / resize / theme change, debounced); the drift is a compositor-only CSS transform animation (`auroraFieldA`, 52s). Canvas 2D only — no WebGL, no network assets, no blur filters, no per-card animation.
- **Calm center**: an elliptical mask on `#aurora-stage` dims the center so content stays readable while the grain pools at the edges and bottom.

When Aurora Flow is on, the old static `--lg-glow / --lg-aurora` backdrop is replaced by a calm base (`#e8eef9` light / `#0a0f1a` dark). Turning it off restores the exact v0.8.0 static backdrop.

## Controls & fallbacks

- Setting: **Settings → General → Appearance → Aurora Flow** (`AppSettings.aurora_enabled`, default **on**), persisted via `update_settings`, mirrored to `localStorage` (`frostgauge.aurora`) and applied before first paint in `theme-init.js`.
- Pauses on window blur / hidden (`html[data-window-inactive="true"]` → `animation-play-state: paused` for blobs, sheen and the particle layer).
- `prefers-reduced-motion: reduce`: animations off, particle sheet + light field stay static.
- Reduce Transparency (`prefers-reduced-transparency` / `data-reduce-transparency="true"`): static field, solid surface fallback.
- Hover card and alert toast windows do not load `aurora.css` / `aurora-particles.js` and keep their native sizes.
- Demo override: `FROSTGAUGE_DEMO_AURORA=on|off` (with `FROSTGAUGE_DEMO_FROSTED=0` for solid mode).

## Files

- `ui/aurora.css` — ambient layer styles, particle layer animation, fallbacks
- `ui/aurora-particles.js` — single-layer halftone bitmap renderer + theme/resize handling, debug hook `window.__AURORA_PARTICLES__`
- `ui/index.html` — `#aurora-stage` markup (5 blobs, sheen, `#aurora-particles`), `aurora.css` link, appearance toggle row
- `ui/app.js`, `ui/theme-init.js` — setting apply/persist, window-activity pause, early localStorage mirror, i18n (`auroraLabel`, `auroraSub`)
- `src-tauri/src/storage.rs`, `lib.rs`, `demo_data.rs` — `aurora_enabled` setting (default true), IPC merge, demo env override
- `scripts/build-macos-app.sh` — optional `FROSTGAUGE_APP_NAME` / `FROSTGAUGE_BUNDLE_ID` for preview builds

## Screenshots

`docs/aurora-flow/before/` = Aurora off (identical to v0.8.0); `docs/aurora-flow/after/` = Aurora on with single-layer halftone particles. 10 scenarios each (headless Chromium 1255, DPR 2, mocked Tauri IPC): overview light/dark 1040×640, overview light/dark 1280×800, frosted light/dark 1040×640, overview light en 1040×640, settings (appearance), models, requests.

## Test record

| Check | Result | Notes |
|---|---|---|
| `node scripts/ci-ui-check.mjs` | **PASS** 6/6 | version parity v0.9.3, JS syntax (includes `aurora-particles.js`), i18n parity, IPC parity |
| `cargo test --locked` | **PASS** 372 passed, 14 ignored | includes `aurora_enabled_defaults_on_and_roundtrips_through_json` + sanitize update |
| Clippy (CI flags) | **PASS** (exit 0) | pre-existing style warnings only |
| E2E Playwright | **PASS** 43/43 | 42 existing v0.8.0 tests + 1 new: aurora toggle/persist, single particle layer + dense dots, blur pause, reduced motion static, reduce transparency static |
| Screenshot comparison | **PASS** | 10 before / 10 after, headless Chromium mock (not real WKWebView) |
| Aurora perf proxy (headless Chromium CDP, 60s each) | **PASS** | main-thread CPU 51.1 ms/min on vs 27.2 ms/min off (Δ 23.9 ms/min ≈ 0.04% of one core); script 0.4 vs 0.8 ms/min; JS heap 3.56 MB both. Raw: `docs/aurora-flow/aurora-measurement.json` |
| Real WKWebView visual acceptance / 10–30 min desktop CPU+GPU soak | **NOT EXECUTED** | `ps` / `top` / `powermetrics` blocked in this sandbox (`operation not permitted`). Preview app launches and stays alive in demo mode; run manual soak on desktop (commands below). |

### Manual verification

```bash
# Preview app with Aurora Flow (solid surface so particles are clearly visible)
FROSTGAUGE_DEMO=1 FROSTGAUGE_DEMO_FROSTED=0 FROSTGAUGE_DEMO_AURORA=on \
  ./dist/FrostGauge-Preview.app/Contents/MacOS/FrostGauge

# Baseline without Aurora
FROSTGAUGE_DEMO=1 FROSTGAUGE_DEMO_FROSTED=0 FROSTGAUGE_DEMO_AURORA=off \
  ./dist/FrostGauge-Preview.app/Contents/MacOS/FrostGauge
```

## Preview build

- `dist/FrostGauge-Preview.app` — bundle id `com.jqbuilds.FrostGauge.preview`, version 0.9.3
- `dist/FrostGauge-Preview-0.9.3-macos-arm64.zip` / `.dmg` / `.sha256`
- Build: `FROSTGAUGE_APP_NAME=FrostGauge-Preview FROSTGAUGE_BUNDLE_ID=com.jqbuilds.FrostGauge.preview ./scripts/build-macos-app.sh`
