<div align="center">
  <img src="./assets/readme/app-icon.png" width="112" height="112" alt="FrostGauge 霜仪图标" />
  <h1>FrostGauge（霜仪）</h1>
  <p><strong>macOS 原生磨砂玻璃桌面与顶部状态栏 AI 编程 CLI 额度及离线本地 Token 监控工具。</strong></p>
  <p>
    <a href="./README.md">English</a> ·
    <a href="./docs/DESIGN.md">设计说明</a> ·
    <a href="./LICENSE">MIT 协议</a> ·
    <a href="https://github.com/JQBuilds/FrostGauge/releases">GitHub Releases</a>
  </p>
</div>

---

## 来源与致谢

**FrostGauge（霜仪）**（Bundle ID：`com.jqbuilds.FrostGauge`）是基于 **[NanmiCoder/VibeBar](https://github.com/NanmiCoder/VibeBar) v0.1.19**（MIT License）独立制作的开源衍生版，完整保留上游版权与 MIT 许可（见 [LICENSE](./LICENSE)）。

FrostGauge 拥有独立的 Bundle ID、独立的数据目录（`frostgauge`）、独立的单实例锁与安装包名称（`FrostGauge.app`），可与原版 VibeBar、CodexBar 安全共存，绝不修改原版应用或数据。

## 核心特性

- **多账号额度监视（Claude Code / Codex / Antigravity）**：为同一官方 CLI 的多个独立配置目录（`CLAUDE_CONFIG_DIR` / `CODEX_HOME` / `ANTIGRAVITY_GEMINI_DIR`）分别监控额度；设置页可扫描 `~/.claude-*`、`~/.codex-*`、`~/.gemini-*` 目录、手动添加、重命名、设为主账号与按账号刷新，概览额度卡可切换查看各账号；添加栏支持「添加并登录」、每个账号行带「登录」按钮，可直接在软件内跳转官方 CLI 浏览器登录并自动刷新。全程只读，不读取或写入凭证，不切换本机登录。
- **响应式布局**：不使用整页缩放，布局由 CSS 媒体查询自适应（小窗口单列可滚动）；大屏/全屏下图表保持最大尺寸，字号与图标在窗口和全屏模式一致。
- **原创黑白几何品牌标志**：简约纯黑白六角冰晶截面与负形刻度分割、切面指针（零蓝色、零渐变、界面内无外框/底壳，透明底直出），由统一矢量母版（`assets/brand/frostgauge-mark-master.svg`）导出至应用图标、左上角标志、悬停浮窗、分享卡片印记、年度回顾头图、README 图标与 44×44 `@2x` macOS 菜单栏模板图标；各 AI 厂商图标保持原样。
- **液态玻璃主题 + macOS 原生磨砂**：冰川极光背景配半透明玻璃卡片、玻璃侧栏与滑动镜片分段控件，浅色/深色模式均清晰易读；磨砂模式基于原生 `NSVisualEffectView`（`UnderWindowBackground` / `Popover`），设置中提供 **磨砂玻璃 / 实色标准** 切换，并在系统开启「减少透明度」时自动回退实色。
- **舒适排版与窄窗适配**：参考 macOS 原生与 VS Code 读感，正文 14–15 CSS px、辅助字 12–13 CSS px，提高对比度、行高与点击区域；优化顶部状态栏设置中的双语分段控件；缩窄窗口时自动折行并可滚动，不截断内容。
- **零 OAuth 与仅限 GitHub 的软件内更新**：不读取系统钥匙串、API 密钥或私有 OAuth，不调用厂商 HTTP API（`reqwest` 与 `tauri-plugin-updater` 仍未引入）；软件内更新仅通过系统 `curl` 访问 [JQBuilds/FrostGauge Releases](https://github.com/JQBuilds/FrostGauge/releases)：检查最新版本 → 下载 macOS 更新包 → 校验 SHA-256 → 替换 `FrostGauge.app` 并重启；仍禁用上游自动发布 Actions 与签名自替换机制。
- **确定性 Demo / QA 模式**：通过 `FROSTGAUGE_DEMO=1` 或 `--demo` 启动完全脱离真实账号与本地日志的合成数据模式，用于桌面验收与截图。

## 合成数据 Demo / QA 启动方式

```bash
# 以纯合成数据启动，绝不调用真实 CLI 或读取个人日志
FROSTGAUGE_DEMO=1 ./dist/FrostGauge.app/Contents/MacOS/frostgauge

# 可选验收参数：
#   FROSTGAUGE_START_VIEW=overview|models|requests|share|settings|settings:menubar|settings:clis
#   FROSTGAUGE_DEMO_THEME=light|dark|system
#   FROSTGAUGE_DEMO_LANG=en|zh
#   FROSTGAUGE_DEMO_FROSTED=on|off
#   FROSTGAUGE_DEMO_WIDTH=720 FROSTGAUGE_DEMO_HEIGHT=560
FROSTGAUGE_DEMO=1 FROSTGAUGE_DEMO_LANG=zh FROSTGAUGE_START_VIEW=settings:menubar \
  ./dist/FrostGauge.app/Contents/MacOS/frostgauge
```

## 开发、测试与打包

```bash
# 前端静态完整性与 IPC 契约检查
node scripts/ci-ui-check.mjs

# Playwright 无头 Chromium E2E 测试
npm --prefix tests/e2e ci && npm --prefix tests/e2e test

# Rust 单元测试与 Clippy 静态检查
cd src-tauri && cargo test --locked
cd src-tauri && cargo clippy --locked --all-targets -- \
  -D clippy::correctness -D clippy::suspicious -D unused_imports -D unused_variables -D dead_code

# 构建 Apple Silicon FrostGauge.app、ZIP/DMG 与 SHA256 校验文件
./scripts/build-macos-app.sh
```

> **签名说明**：社区版采用本地 ad-hoc 签名，不依赖付费 Apple 开发者证书，也不会绕过 Gatekeeper。首次打开未公证社区版请按 macOS「系统设置 → 隐私与安全性」常规方式允许运行。

## 开源协议

MIT License — 详见 [LICENSE](./LICENSE)。
