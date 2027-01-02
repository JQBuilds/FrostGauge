# Aurora Flow (流光氛围)

An optional, compositor-only ambient light field behind FrostGauge's Liquid Glass surfaces — rendered in both the main window (vivid flowing natural light) and the menu bar / taskbar tray flyout (status-themed top-to-bottom river flow for the first few seconds after each click).

## Main Window — Vivid Flowing Light Field

- **1 main + 2 supporting luminous currents** (`ui/aurora.css`, `ui/index.html`):
  - **A (main, top-left)**: light `74,132,248 / 0.78`, dark `56,118,244 / 0.72` — `24s` linear circular sweep (`~11vmax` radius), `11s` opacity breath (`0.78–1`).
  - **B (supporting, top-right)**: light `132,108,242 / 0.62`, dark `108,86,224 / 0.58` — `31s` counter-clockwise linear circular sweep (`~11vmax` radius), `14s` opacity breath (`0.78–1`).
  - **C (glacier accent, bottom)**: light `56,192,232 / 0.50`, dark `44,178,214 / 0.46` — `39s` linear circular sweep (`~9.5vmax` radius), `17s` opacity breath (`0.78–1`).
  - Smooth 6-stop radial falloff (`1 / 0.86 / 0.54 / 0.24 / 0.07 / 0`).
- **Flowing silk ribbon sheen** (`.aurora-sheen`): diagonal glacier light band gliding continuously from top-left to bottom-right (`auroraSheenFlow`, `14s linear infinite`, `0.14–0.44` opacity).
- **Static halftone grain** (`ui/aurora-particles.js` + `.aurora-particle-layer`): one pre-rendered halftone bitmap painted once on load/resize/theme change; static at `0.34` opacity to keep gradients smooth without banding.
- **Balanced center mask & crystalline cards**: elliptical mask (`0.58 / 0.80 / 1` light, `0.56 / 0.78 / 0.96 / 1` dark) paired with `160deg` frosted glass cards lets the flowing light read clearly while keeping text contrast high.

## Tray Flyout — Top-to-Bottom River Opening Flow & Nested Tinted Cards

Implemented in `ui/tray-panel.html`, `ui/tray-panel.css`, and `ui/tray-panel.js`:

- **Top-to-bottom river choreography**: each time the user clicks the menu bar / taskbar icon (`TrayPanelPayload.seq` increments), a multi-layer status-colored river of light (leading waterfall wave `.tp-aurora-glow`, 3 meandering vertical currents `.tp-aurora-blob-{a,b,c}`, and a silky glass-surface glaze `.tp-aurora-veil`) pours in from the top edge, meanders down through the flyout for ~`3.6–5.4s`, and drains completely off the bottom edge (`opacity: 0`). At `5.6s`, `#tp-shell` transitions to `.is-aurora-settled` with `animation: none` and `will-change: auto` (zero idle motion cost).
- **No replay on background refresh**: live data refreshes on the same `seq` recolor smoothly without replaying the river.
- **Status-linked river palettes** (`data-aurora-tone` on `#tp-shell`):
  - `danger` (vivid crimson / coral-orange warning river): exhausted (`0%`), sync error, or Radar incident.
  - `warn` (rich amber / golden caution river): low quota (`≤15%`), needs login, or Radar issue.
  - `ok` (luminous emerald / sky-aqua healthy river): healthy active accounts.
  - `info` (vibrant sapphire / glacier-cyan river): syncing or Radar announcement without active accounts.
  - `neutral` (glacier-blue / soft violet river): empty pool or idle accounts.
- **Nested pastel-tinted telemetry cards**: KPI tiles carry glowing status dots and floating pills, Radar probability meters sit inside a recessed frosted well, and account rows render as soft status-tinted nested sub-cards with luminous ringed status dots and sleek 4px rounded progress bars.

## Controls & Fallbacks

- **Global toggle**: **Settings → General → Appearance → Aurora Flow** (`AppSettings.aurora_enabled`, default `true`), persisted via `update_settings`, mirrored to `localStorage` (`frostgauge.aurora`), propagated in `TrayPanelPayload.aurora_enabled`, and applied before first paint in `ui/theme-init.js`.
- **Window inactive pause** (main window): `html[data-window-inactive="true"]` pauses all main-window aurora animations.
- **`prefers-reduced-motion: reduce` & Reduce Transparency**: disables all animations in both windows (main window keeps calm static sheen `0.18` / `0.14`; tray flyout clears the river layers to `opacity: 0` while keeping status card outlines).
