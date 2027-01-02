# Aurora Flow (流光氛围)

An optional, compositor-only ambient light field behind FrostGauge's Liquid Glass surfaces — rendered in both the main window (calm continuous natural light) and the menu bar / taskbar tray flyout (status-themed opening flow for the first few seconds after each click).

## Main Window — Calm Natural Light Field

Rebuilt from the legacy 5-blob + rotating ribbon sheen implementation into a subdued 1-main + 2-supporting light field designed to feel like natural light through frosted glass:

- **1 main + 2 supporting blobs** (`ui/aurora.css`, `ui/index.html`):
  - **A (main, top-left)**: light `96,140,235 / 0.50`, dark `58,98,200 / 0.42` — `64s` linear circular orbit (`5vmax` radius via offset `transform-origin`), `23s` opacity breath (`0.86–1`).
  - **B (supporting, top-right)**: light `142,128,228 / 0.34`, dark `84,78,176 / 0.30` — `83s` counter-clockwise linear circular orbit (`5vmax` radius), `31s` opacity breath (`0.86–1`).
  - **C (warm support, bottom)**: light `226,170,190 / 0.22`, dark `150,84,120 / 0.20` — `101s` linear circular orbit (`4vmax` radius), `37s` opacity breath (`0.86–1`).
  - Smooth 6-stop radial falloff at `0% / 20% / 40% / 60% / 80% / 100%` (`1 / 0.82 / 0.45 / 0.17 / 0.04 / 0` of peak).
  - Blobs D & E, `auroraDrift*`, `auroraSpin`, and duplicate light overrides in `ui/glass-refine.css` are removed.
- **Top-left directional sheen** (`.aurora-sheen`): single-color radial soft light (`255,255,255` light / `176,200,255` dark), no rotation, breathing gently between `0.10` and `0.20` over `53s`.
- **Static halftone grain** (`ui/aurora-particles.js` + `.aurora-particle-layer`): one pre-rendered halftone bitmap painted once on load/resize/theme change; motion (`auroraFieldA`) removed, opacity fixed at `0.30` purely as fine texture to prevent gradient banding.
- **Calm center mask**: elliptical mask keeps central text and charts crisp (`0.40 / 0.68 / 1` light, `0.40 / 0.66 / 0.95` dark).
- **Near-neutral solid backdrop & directional glass**: when Aurora is on and Frosted Glass is off, a near-neutral linear gradient (`#e6ebf8 → #ebe8f6 → #e6eef8` light, `#0b101b → #0e0f1d → #0a111c` dark) replaces the static colored blobs; card and sidebar gradients lean `160deg` toward the top-left main light. Turning Aurora off restores the static glacier backdrop untouched.

## Tray Flyout — Status-Themed Opening Flow

Added to `ui/tray-panel.html`, `ui/tray-panel.css`, and `ui/tray-panel.js`:

- **Opening-only motion**: each time the user clicks the menu bar / taskbar icon to open the flyout (`TrayPanelPayload.seq` increments in `show_tray_panel`), 3 status-tinted soft radial blobs and a top-left glow glide smoothly across the flyout backdrop for ~`4.6–5.4s` (`animation-iteration-count: 1; forwards`), then settle cleanly at ~`5.5s` into a quiet static resting halo with `animation: none` and `will-change: auto` (zero ongoing CPU/GPU cost while open).
- **No replay on background refresh**: live data refreshes pushed while the flyout is already open keep the same `seq`, updating the status color tone seamlessly without restarting the opening sweep.
- **Status-linked color themes** (`data-aurora-tone` on `#tp-shell`):
  - `danger` (crimson / coral-rose warning flow): any enabled account is exhausted (`0%`) or in sync error, or Radar reports an active incident.
  - `warn` (warm amber / honey caution flow): any enabled account has low quota (`≤15%`) or needs login, or Radar reports active service issues.
  - `ok` (fresh emerald / glacier-teal healthy flow): enabled accounts are healthy with no warnings or errors.
  - `info` (crisp sky-blue flow): accounts are actively syncing, or Radar highlights a reset/release announcement with no enabled accounts.
  - `neutral` (calm ice-blue / soft lavender matching the main window): empty pool or idle accounts.

## Controls & Fallbacks

- **Global toggle**: **Settings → General → Appearance → Aurora Flow** (`AppSettings.aurora_enabled`, default `true`), persisted via `update_settings`, mirrored to `localStorage` (`frostgauge.aurora`), propagated in `TrayPanelPayload.aurora_enabled`, and applied before first paint in `ui/theme-init.js` for both main and tray flyout windows (alert toasts stay excluded).
- **Window inactive pause** (main window): `html[data-window-inactive="true"]` pauses all main-window aurora animations.
- **`prefers-reduced-motion: reduce`**: disables motion in both main window (static sheen `0.15`, blobs `0.92`) and tray flyout (static settled status tint).
- **Reduce Transparency** (`prefers-reduced-transparency: reduce` / `data-reduce-transparency="true"`): disables motion in both main window (static sheen `0.12`, blobs `0.80`) and tray flyout (static settled status tint over solid glass).

## Files

- `ui/aurora.css` — main-window 3-blob calm light field, near-neutral solid backdrop, fallbacks
- `ui/glass-refine.css` — `160deg` card/sidebar glass gradients; duplicate light-mode aurora overrides removed
- `ui/index.html` — `#aurora-stage` markup (3 blobs, sheen, `#aurora-particles`)
- `ui/aurora-particles.js` — pre-rendered single-layer halftone texture (unchanged)
- `ui/tray-panel.html`, `ui/tray-panel.css`, `ui/tray-panel.js` — status-themed opening aurora layer (`#tp-aurora`) and `seq`-driven opening trigger
- `ui/theme-init.js` — early `data-aurora` initialization for main + tray flyout windows
- `src-tauri/src/tray_panel.rs`, `src-tauri/src/lib.rs` — `TrayPanelPayload.aurora_enabled` propagation
- `tests/e2e/e2e.spec.mjs` — main-window and tray-flyout Aurora Flow E2E tests
