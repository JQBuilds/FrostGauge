# FrostGauge v0.12.5 — 菜单栏状态项与任务栏快捷面板视觉优化记录

## 范围

本次仅优化 macOS 菜单栏状态项（`src-tauri/src/tray_render.rs` + 设置页实时预览）与点击任务栏图标展开的号池面板（`ui/tray-panel.*`、`src-tauri/src/tray_panel.rs`）。未改动：凭证访问（Zero-OAuth）、提供商数据抓取、额度/余额计算口径、更新机制、用户设置与排序/显示选项。

## 菜单栏状态项（Before → After）

| 项目 | Before (v0.12.4) | After (v0.12.5) |
| --- | --- | --- |
| 提供商图标 | 统一 15pt（DSH 18.5pt），Codex/Qoder 偏重、Grok/Kimi 偏细 | 按字形视觉重量校准：Codex 14.0、Qoder 13.8、Antigravity/MiniMax 15.5、Grok/Kimi/OpenCode 16.0、Claude 15.0、DSH 18.5；Kimi 字形向右偏移补偿 -1pt |
| 标签 | 8.5pt medium，alpha 0.68，左对齐 | 8.0pt semibold，alpha 0.72，在槽位内居中 |
| 数值 | 11pt semibold 等宽数字，左对齐 | 11pt semibold 等宽数字，在槽位内居中；百分比预留 `100%` 宽度，跨 9%/10%/100% 宽度不变 |
| DeepSeek 余额 | 13pt medium | 12.5pt semibold 等宽数字，单行居中 |
| 分隔线 | 13pt / alpha 0.28 | 14pt / alpha 0.30 |
| 上下间距 | label_y 10.8 / value_y 0.5 | label_y 11.8 / value_y 0.3（更清晰的两行层次） |
| 设置页预览 | 8.5/9.5px 标签、混合字重 | 与原生渲染一致的 semibold 层级、14–18.5px 图标视觉尺寸、分隔线与单行余额 |

离线渲染对比（AppKit 模板位图渲染后叠加到模拟的浅色/深色菜单栏底色，非真实屏幕截图）：

- `docs/tray-refine/before/menubar-multi-tokens-{light,dark}.png` → `docs/tray-refine/after/menubar-multi-tokens-{light,dark}.png`
- `docs/tray-refine/before/menubar-mixed-dsh-{light,dark}.png` → `docs/tray-refine/after/menubar-mixed-dsh-{light,dark}.png`
- `docs/tray-refine/before/menubar-all-six-light.png` → `docs/tray-refine/after/menubar-all-six-light.png`
- `docs/tray-refine/before/menubar-dsh-only-light.png` → `docs/tray-refine/after/menubar-dsh-only-light.png`

## 任务栏号池面板（Before → After）

截图由无头 Chromium + 模拟 Tauri IPC + 模拟桌面壁纸生成（`tests/e2e/capture.mjs`），毛玻璃/壁纸为离线模拟，非真实 WKWebView 截屏：

- 常规浅/深色、英文：`docs/tray-refine/before|after/tray-panel-{light-zh,dark-zh,light-en,solid-dark-zh}.png`
- 单账号精简版：`docs/tray-refine/before|after/tray-panel-compact-{light-zh,dark-en}.png`
- 14 个提供商完整列表（含滚动到底部）：`docs/tray-refine/before|after/tray-panel-full-{light-zh,dark-zh,dark-zh-bottom}.png`
- 设置页顶部状态栏预览：`docs/tray-refine/after/settings-menubar-{light,dark}-zh-1040x640.png`

### 具体改进

- **分组标题**：提供商真实彩色图标放入 24px 玻璃图标槽；数量胶囊改为无边框柔底，避免与图标/名称争抢视觉。
- **分隔与留白**：分组分隔线改为左右渐隐的内缩细线；列表内边距、行间距重新平衡，紧凑版和完整版都不显松散或拥挤。
- **对比度与层级**：浅色主题次级文字加深（`#3d495c` / `#5e6a7d`），琥珀/绿色文字与进度条填充拆分为独立令牌（浅色琥珀文字 `#b45309`，绿色文字 `#15803d`）；深色主题次级文字提亮（`#8f9cb0`），浅/深毛玻璃下状态与重置倒计时更易读。
- **数字排版与稳定性**：进度条列固定 154px、百分比列固定 40px、余额列固定上限并右对齐；等宽数字（tabular-nums）+ 固定列宽，8% / 82% / 100% 之间行布局与列宽完全一致（E2E 断言三种位数下 `.tp-meter-v`、`.tp-row-meters`、`.tp-meter-bar` 宽度集合唯一）。
- **长名称不截断**：账号名改为自动换行（`white-space: normal; overflow-wrap: anywhere`），重置倒计时与错误文本同样允许换行；标题行可折行保持「主」徽标与状态文字对齐。
- **DeepSeek 余额语义**：面板余额改为调用 `window.formatWalletTotal`，按币种合计充值 + 赠金（示例：¥7.87 充值 + ¥2.00 赠金 = ¥9.87），与菜单栏 `format_balance_total_for_tray` 口径一致；余额数字 15px 加粗并带「余额 / Balance」标签。
- **滚动体验**：14 个提供商超过 552px 列表上限时保持底部工具栏固定，列表上下边缘按滚动位置柔和渐隐（`.is-scrollable` / `.at-top` / `.at-bottom`）。
- **自适应高度**：面板最小窗口高度从 180px 降到 160px，单账号精简面板窗口紧贴内容不再留空；其余保持「渲染后按实际内容高度同步窗口」逻辑。
- **交互不变**：底部左侧刷新/主题切换圆形按钮、右侧「详情」主按钮；点击外部收起（全局鼠标监听）、Esc 收起、主题直接切换并持久化、空状态跳转设置。

## 测试矩阵与结果

| 项目 | 结果 |
| --- | --- |
| `node scripts/ci-ui-check.mjs` | 6/6 通过（版本一致性 v0.12.5、JS 语法、HTML 资源、i18n、DOM ID、IPC 对齐） |
| `cargo test --locked` | 354 passed, 0 failed（新增：菜单栏百分比 1/2/3 位宽度一致、光学图标尺寸与 Kimi 偏移、提供商分组计数） |
| `cargo clippy --locked --all-targets -- -D correctness -D suspicious -D unused_imports -D unused_variables -D dead_code` | exit 0 |
| `node --test tests/e2e/e2e.spec.mjs` | 40/40 通过（新增：长名称换行不截断、余额合计、列宽稳定、14 提供商滚动与边缘渐隐） |
| 菜单栏渲染 | 浅色/深色、多提供商、混合 DeepSeek、仅余额、Tokens-only、2 项、6 项模板位图均重新生成并人工核对 |
| 面板渲染 | 浅色/深色毛玻璃、纯色深色、中/英、精简 1 行、完整 14 提供商（顶部/底部）、设置页预览浅/深色 |
| 更新兼容性 | 沿用现有发布流程，产物 `FrostGauge-0.12.5-macos-arm64.{dmg,zip,sha256}`，上传后以 GitHub API digest 与本地 SHA-256 对照，并解压 zip 校验 `Info.plist` 版本为 0.12.5 |

## 局限

- 沙箱无法启动真实 macOS 桌面会话，因此未在真实菜单栏/真实 WKWebView 毛玻璃上截屏或做 CPU/GPU soak；菜单栏对比为 AppKit 模板位图离线合成，面板对比为无头 Chromium 离线渲染。
- 真实设备上的点击外部收起、主题切换后的原生 vibrancy 材质变化与多显示器贴边对齐已在代码路径与单元测试层面覆盖，仍需用户在升级后实际点按确认手感。
