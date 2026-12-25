<div align="center">
  <img src="./assets/readme/app-icon.png" width="112" height="112" alt="FrostGauge App Icon" />
  <h1>FrostGauge (霜仪)</h1>
  <p><strong>Frosted-glass macOS &amp; cross-platform desktop/menu bar monitor for AI coding CLI quotas and offline local token analytics.</strong></p>
  <p>
    <a href="./README.zh-CN.md">简体中文</a> ·
    <a href="./docs/DESIGN.md">Design Notes</a> ·
    <a href="./LICENSE">MIT License</a> ·
    <a href="https://github.com/JQBuilds/FrostGauge/releases">GitHub Releases</a>
  </p>
</div>

---

## Origin & Attribution

**FrostGauge** (`com.jqbuilds.FrostGauge`) is an independent open-source derivative of **[NanmiCoder/VibeBar](https://github.com/NanmiCoder/VibeBar) v0.1.19** (MIT License). All upstream copyright notices and MIT license terms are preserved in [LICENSE](./LICENSE).

FrostGauge uses its own bundle identifier (`com.jqbuilds.FrostGauge`), isolated configuration directory (`frostgauge`), independent single-instance lock, and independent app bundle (`FrostGauge.app`), so it coexists cleanly alongside VibeBar or CodexBar without modifying their apps or data.

## Key Enhancements

- **Multi-Account Monitoring (Claude Code / Codex / Antigravity)**: Track extra accounts by pointing the unmodified official CLI at isolated config folders (`CLAUDE_CONFIG_DIR` / `CODEX_HOME` / `ANTIGRAVITY_GEMINI_DIR`); scan `~/.claude-*`, `~/.codex-*`, `~/.gemini-*`, add/rename/set-main/refresh per account in Settings, switch the viewed account on the Overview gauge card, and use **Add & Sign in** or the per-account **Sign in** button to launch the official CLI browser login flow and auto-refresh. Read-only — credentials are never read or written and the system login is never switched.
- **Responsive Layout**: No whole-page zoom — layout adapts with CSS media queries (small windows become a single scrollable column), charts keep a bounded size on large/fullscreen windows, and typography/icon sizes stay identical in windowed and fullscreen modes.
- **Original Monochrome Brand Mark**: Pure black-and-white geometric hexagonal frost-crystal cross-section with negative-space gauge cuts and a faceted needle (zero color, zero gradients, zero outer box in UI), exported from a single vector master (`assets/brand/frostgauge-mark-master.svg`) across the app icon, borderless top-left sidebar mark, hover preview, Share Studio stamp, Replay header, README icon, and monochrome macOS menu bar template icon. All third-party AI vendor icons remain unchanged.
- **Liquid Glass Theme + Native macOS Vibrancy**: A glacier-aurora backdrop with translucent glass cards, glass sidebar and sliding lens segmented controls, legible in both light and dark modes. Frosted mode uses real macOS `NSVisualEffectView` (`UnderWindowBackground` / `Popover`); Settings includes a **Window Surface (Frosted / Solid)** toggle and automatic solid fallback when macOS **Reduce Transparency** is enabled.
- **Comfortable Reading Typography & Narrow-Window Layout**: Upgraded 14–15 CSS px body text and 12–13 CSS px secondary copy, higher contrast and hit targets, clean bilingual (EN/ZH) segmented controls in Menu Bar settings, and graceful wrapping + scrolling when the window narrows.
- **Zero-OAuth & GitHub-Only Updates**: Never reads OS Keychains, API keys, or OAuth tokens, and never calls AI vendor HTTP APIs (`reqwest` and `tauri-plugin-updater` remain out of the crate graph). In-app updates talk only to [JQBuilds/FrostGauge Releases](https://github.com/JQBuilds/FrostGauge/releases) through the system `curl` binary: check `releases/latest`, download the macOS zip, verify its SHA-256, then replace `FrostGauge.app` and relaunch automatically. Upstream auto-release workflows and signed self-replacement remain disabled.
- **Deterministic Demo / QA Mode**: Launch with `FROSTGAUGE_DEMO=1` or `--demo` to run with 100% synthetic quotas, token charts, request latency telemetry, and ephemeral temp storage — never spawning real CLIs or touching personal logs.

## Launching in Demo / QA Mode

```bash
# Launch built macOS app with deterministic synthetic data (never touches real accounts or logs)
FROSTGAUGE_DEMO=1 ./dist/FrostGauge.app/Contents/MacOS/frostgauge

# Optional helpers for deterministic QA inspection:
#   FROSTGAUGE_START_VIEW=overview|models|requests|share|settings|settings:menubar|settings:clis
#   FROSTGAUGE_DEMO_THEME=light|dark|system
#   FROSTGAUGE_DEMO_LANG=en|zh
#   FROSTGAUGE_DEMO_FROSTED=on|off
#   FROSTGAUGE_DEMO_WIDTH=720 FROSTGAUGE_DEMO_HEIGHT=560
FROSTGAUGE_DEMO=1 FROSTGAUGE_DEMO_LANG=zh FROSTGAUGE_START_VIEW=settings:menubar \
  ./dist/FrostGauge.app/Contents/MacOS/frostgauge
```

## Development, Testing & Packaging

```bash
# Static UI, I18N, DOM, and Tauri IPC contract checks
node scripts/ci-ui-check.mjs

# Headless Playwright UI E2E tests
npm --prefix tests/e2e ci && npm --prefix tests/e2e test

# Rust unit tests & Clippy lint
cd src-tauri && cargo test --locked
cd src-tauri && cargo clippy --locked --all-targets -- \
  -D clippy::correctness -D clippy::suspicious -D unused_imports -D unused_variables -D dead_code

# Build Apple Silicon FrostGauge.app, ZIP/DMG, and SHA256 checksums (ad-hoc signed, no paid cert)
./scripts/build-macos-app.sh
```

> **macOS Signing Note**: Community builds are ad-hoc signed without a paid Apple Developer ID certificate. FrostGauge does not bypass macOS Gatekeeper; follow standard macOS System Settings → Privacy & Security approval when opening unsigned community releases.

## License

MIT License — see [LICENSE](./LICENSE).
