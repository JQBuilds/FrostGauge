# FrostGauge (霜仪) — Design & Architecture Notes

FrostGauge (`com.jqbuilds.FrostGauge`) is an independent open-source derivative of [NanmiCoder/VibeBar](https://github.com/NanmiCoder/VibeBar) (v0.1.19, MIT License), focused on a calm macOS frosted-glass aesthetic, comfortable reading typography, and strict local/account isolation.

## 1. Brand & Iconography

- **Project Identity**: **FrostGauge** (Chinese: **霜仪**), independent bundle ID `com.jqbuilds.FrostGauge`, independent data directory (`~/Library/Application Support/frostgauge` on macOS / `~/.config/frostgauge` on Linux, overridable via `FROSTGAUGE_DATA_DIR`), and independent single-instance lock.
- **Original Mark**: A pure monochrome black-and-white geometric hexagonal frost-crystal cross-section subdivided by negative-space calibration cuts (12 o'clock meridian and `-30°` cleavage channel) and pierced by a faceted diamond gauge needle (`assets/brand/frostgauge-mark-master.svg`). Zero blue, zero gradients, and zero outer frame/border around UI marks — placed directly on transparent ground in crisp `#0B0C0E` (light) / `#F5F6F8` (dark). Exported from the single master via `scripts/render-brand-icons.mjs` to the stark monochrome macOS app icon (`src-tauri/icons/*`), top-left sidebar mark (`ui/icons/frostgauge-mark.svg`), hover preview, Share Studio watermark, Replay dialog mark (`ui/replay/frostgauge.png`), README icon (`assets/readme/app-icon.png`), and 44x44 `@2x` macOS menu bar template icon (`assets/brand/frostgauge-tray-template.svg`).
- **Vendor Icons**: All third-party AI provider icons (`ui/icons/*-color.*` and `src-tauri/icons/tray-*.png` per provider) remain untouched.

## 2. Frosted Glass Vibrancy & Palette

- **Color System**: Low-saturation cool glacier grays paired with cool cobalt (`#2563EB` in light mode) and sky-ice (`#60A5FA` in dark mode) accents. Primary text uses deep slate (`#0F172A` light / `#F1F5F9` dark) and secondary text uses balanced cool slate (`#424D5E` light / `#B4C0D0` dark) to preserve crisp contrast over blurred wallpapers.
- **Native macOS Vibrancy**: Uses Tauri v2's `window::EffectsBuilder` (`NSVisualEffectView` with `Effect::UnderWindowBackground` for the main window and `Effect::Popover` for hover/toast surfaces) combined with translucent layered CSS surfaces (`html[data-frosted="on"]`).
- **Solid Fallback & Accessibility**:
  - Users can switch freely between **Frosted** (`磨砂玻璃`) and **Solid** (`实色标准`) under **Settings → General → Appearance → Window Surface**.
  - Both native macOS (`NSWorkspace.sharedWorkspace.accessibilityDisplayShouldReduceTransparency`) and CSS (`@media (prefers-reduced-transparency: reduce)`) automatically fall back to crisp opaque surfaces with zero blur.

## 3. Typography, Layout & Responsiveness

- **Reading Comfort**: Tuned toward native macOS & VS Code comfort — primary copy/row titles/table cells at `14–15 CSS px`, secondary descriptions/metadata at `12–13 CSS px`, generous `1.4–1.5` line heights, and `32–36px` click targets for tabs, buttons, and segmented controls.
- **Bilingual Segmented Controls**: Status bar mode/metric and appearance segmented controls use `minmax(max-content, 1fr)` grids so both English (`Follow Active`, `Weekly`) and Chinese (`跟随当前`, `最低优先`) labels stay clear without clipping.
- **Narrow Window Wrapping & Scrolling**: Overview, Models, Requests, and Settings wrap multi-column grids and control rows cleanly below `880px` / `760px` and scroll vertically rather than truncating or hiding charts.

## 4. Security, Privacy & Release Isolation

- **Zero-OAuth Preserved**: No Keychain reads, no API key harvesting, no vendor HTTP API calls; `reqwest` and `tauri-plugin-updater` are completely removed from the Rust crate graph.
- **Release & Update Safety**: Upstream GitHub release workflows and signed self-replacement remain disabled. FrostGauge's own updater (`src-tauri/src/updater.rs`) talks only to `JQBuilds/FrostGauge` GitHub Releases through the system `curl` binary: it checks `releases/latest`, downloads the matching macOS zip, verifies the release SHA-256 checksum, then swaps `FrostGauge.app` via a rollback-capable helper script and relaunches. Non-macOS or unbundled runs fall back to opening the Releases page. No Gatekeeper bypass is used; local builds use standard ad-hoc signing (`codesign --sign -`).
- **Deterministic Demo / QA Mode**: Launching with `FROSTGAUGE_DEMO=1` (or `--demo`) serves deterministic synthetic quotas, token logs, request latency metrics, and retention data using an ephemeral temp directory — never spawning user CLIs, never touching user accounts or logs, and never colliding with a running instance.

## 5. Liquid Glass Theme (v0.2)

- **Backdrop**: A glacier-aurora gradient (`--lg-aurora` plus `--lg-glow` radial light pools in cool blue, lilac and cyan) fills the window in Solid mode (`data-frosted="off"`); in Frosted mode the same glow is layered at low opacity over the native `NSVisualEffectView` so the desktop still shows through.
- **Glass Surfaces**: Sidebar, `.bento-card`, `.settings-group` and `.tray-preview-bar` use translucent white glass (`--lg-bg`, `--lg-bg-soft`) with a 1px white highlight border, inset top highlight (`--lg-inner`) and blue-tinted shadows (`--lg-shadow`); dark mode swaps to deep navy glass. The feature `obsidian-card` becomes deep blue glass with a glacier glow.
- **Controls**: Segmented controls and nav pills use a glass track (`--lg-track`) with a sliding lens thumb (solid `--seg-active-bg` + gradient `--seg-active-grad` + inset highlight/shadow); round buttons and light pill buttons are glass; primary CTAs are glossy dark-glass capsules (`--cta-bg` + `--cta-grad`); sidebar active items are glass capsules with a gradient glacier progress bar; headline metrics use gradient ink (`--lg-ink-grad`).
- **Fallbacks & Constraints**: Solid shows the full aurora; Frosted relies on native vibrancy without CSS `backdrop-filter` (WebKit layer-drop safeguard — `backdrop-filter` is never enabled on composited ancestors, including `.sidebar`); `prefers-reduced-transparency` / `data-reduce-transparency="true"` swap all glass tokens to crisp solid colors and remove gradients. Pure color tokens (`--seg-active-bg`, `--cta-bg`, `--bar-fill`) stay solid so `backgroundColor` checks and SVG `fill="var(--bar-fill)"` keep working; gradients live in separate `*-grad` tokens.
- **Reference**: Style research in `docs/UI_RESEARCH_SHARKODE.md`; concept comparison in `docs/ui-concepts.html` (Scheme B); in-app captures in `docs/ui-liquid-glass-light.png` and `docs/ui-liquid-glass-dark.png`.

## 6. Multi-Account & Responsive Scale (v0.3)

- **Accounts**: `AccountProfile { id, provider, label, config_dir, enabled, main }` stored in `AppSettings.accounts` (Claude Code, Codex and Antigravity). A secondary account is just another isolated config folder: `claude_quota::fetch_live_quota_for_dir` / `codex_quota::fetch_live_quota_for_dir` set `CLAUDE_CONFIG_DIR` / `CODEX_HOME`; `pty_quota::fetch_live_quota_for_dir` sets `ANTIGRAVITY_GEMINI_DIR` + `AGY_CLI_FORCE_FILE_TOKEN_STORAGE=1` so the unmodified `agy` reads a per-folder file-backed token and runs `agy usage --json`. FrostGauge never reads, copies or writes credential files and never switches the system login.
- **Discovery & refresh**: `accounts.rs` scans `~/.claude-*` / `~/.codex-*` folders by structure only (`projects/`, `sessions/`, config files). `discover_accounts` and `refresh_account` IPC commands; per-account runtime state lives in `SharedState.accounts` and is exposed as `AppStateSnapshot.accounts` (snapshot / refreshing / last_error / last_attempt_at). Sidebar shows the main account's label and quota; the Overview gauge card shows account chips and switches the viewed account locally (no login changes).
- **Responsive scale**: `setupUiScale()` computes `--ui-scale = clamp(min(w/1040, h/640), 0.78, 1.0)` on init and resize (never above 1.0: large/fullscreen windows keep the 1040×640 typography and icon sizes and simply get more layout room); `html { --ui-scale }` drives `.shell { zoom: var(--ui-scale) }` so every control scales with the window while layout keeps its logical size. CSS `zoom` (not `transform: scale()`) is used deliberately: a transform on a composited ancestor makes WKWebView clip rounded cards with square corners. WebKit still mis-clips rounded cards under non-1.0 zoom, so `html[data-ui-scaled="true"]` applies `clip-path: inset(0 round <radius>)` to `.sidebar`, `.bento-card`, `.settings-group` and `.tray-preview-bar` (the outer shadow is clipped on scaled windows as a trade-off).
- **Reference**: research in `docs/MULTI_ACCOUNT_RESEARCH.md`; captures in `docs/ui-multi-account*.png`, `docs/ui-scale-720x460.png`, `docs/ui-scale-1440x900.png`.
