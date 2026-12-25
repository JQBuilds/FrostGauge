# Sharkode 风格与液态玻璃调研（FrostGauge UI 风格构建参考）

调研日期：2026-12-25 · 来源：`github.com/challmy/Sharkode`（本地浅克隆审阅）与 `liquidglass.onemorethink.dev` / `github.com/bilalgursen/liquid-glass`

## 0. 一句话结论

- Sharkode 的"液态玻璃"不是一套 CSS，而是 **三层东西的组合**：iOS 26 原生 SwiftUI `.glassEffect()`（系统 Liquid Glass，低版本回退 `.regularMaterial`）、自研 **Metal 着色器**（会员卡的液态金属 + 钻石光线追踪）、以及它致谢的两个 MIT 项目——**Liquid Glass UI**（React + WebGL2 折射透镜）与 **DistortionWavesKit**（SwiftUI + Metal 光波折射转场）。
- Sharkode 自身的 **Web 控制台并不是液态玻璃**（是纸面编辑风：Bootstrap 5 + 纸白/墨色/细线 + WebGL dither 流场），所以 Web 端液态玻璃的技术参考应看 Liquid Glass UI。
- **许可证提醒**：Sharkode 是"个人非商业使用许可 1.0"（source-available，**不是** OSI 开源），FrostGauge 是 MIT 可分发项目，**不能复制其代码或素材**，只能借鉴设计语言与交互思路。Liquid Glass UI、DistortionWavesKit 均为 MIT，可参考/移植并保留版权声明。

## 1. Sharkode 是什么

| 项 | 内容 |
|---|---|
| 仓库 | https://github.com/challmy/Sharkode（2026-12-17 公开社区版，约 541★） |
| 定位 | 用手机/平板远程接手电脑上的 Codex、Cursor 会话：Core（远程桌面）、Canvas（AI 对话/审批）、SkyDive（语音）、Pilot（语音操作） |
| 架构 | Cloud（配对/信令）+ Peer（WebRTC/ICE）+ Host（Mac/Windows 采集）；Go + Swift + Java + Web 控制台 |
| 许可 | 个人非商业使用许可 1.0（允许个人使用/修改/分享，禁止商用、企业内部使用与对外再分发） |

## 2. Sharkode 的视觉语言

从 `docs/images/*.png` 截图与 `Web/admin-style.css`、`Web/console-kit/ledger/ledger.css` 归纳：

- **纸面底色 + 高对比黑白**：`--paper #fff`、`--ground #f6f6f7`、`--ink #191b1e`、`--quiet #65686c`、`--line #dcdddf`；暗色对应 `--ink #f0f0f1`、`--soft #252629`、`--line #424347`、`--active #343539`。
- **字体**：Public Sans（UI 正文）+ Lora / Noto Serif SC（衬线标题与品牌字）；标题用 580–600 字重、负字距（-0.035em ~ -0.06em）、`clamp()` 字号。
- **编辑式排版**：细分割线、编号（01 / 02）、大写小标签（`SHARKODE / WORKSPACE`）、大量留白；封面是 ASCII/抖动点阵鲨鱼图案（SharkScene）。
- **克制强调色**：黑白灰为主，强调仅用于链接与状态（蓝 `#275ee6`、绿 `#07856f`、橙 `#bd7028`），红色小圆点作标记。
- **材质层次（移动端截图）**：暖白底上叠大圆角（24–26pt）半透明白玻璃卡片 + 背景柔焦彩色渐变 + 黑色胶囊主按钮；卡片内是"图标 + 文字行 + 细分割线 + 蓝色链接"。
- **动效气质**：弹簧物理、按压鼓起、液滴粘性融合（gooey）、整页彩色波浪转场、按需渲染（静止即停）、`prefers-reduced-motion` 冻结。

## 3. 液态玻璃在 Sharkode 中的三种实现

### 3.1 Apple 原生 Liquid Glass（SwiftUI `.glassEffect`）

`Phone/AgentConversation.swift`、`Phone/PhoneApp.swift`、`Phone/RadioControl.swift` 等：

```swift
if #available(iOS 26, *) {
  content.glassEffect(.regular.tint(.black.opacity(0.22)).interactive(), in: shape)
} else {
  content.background(.regularMaterial, in: shape)   // 低版本回退
}
```

- 用 `.regular` / `.clear` 两种材质 + `.tint()` + `.interactive()`；无 iOS 26 时回退 `.regularMaterial` / `.ultraThinMaterial`。
- 提供 `solid` 开关：开启后直接填 `Station.paper` / `secondarySystemBackground`（不透明）——即"实色回退"。
- 用于浮动胶囊按钮、底部面板、悬浮提示、输入区、控制圆钮等；正文/列表仍放在不透明或高不透明度表面上。

### 3.2 自研 Metal 着色器：`Phone/MembershipChrome.metal`

真正的"液态"部分，用于会员卡（不是全应用通用玻璃）：

- `chromeHash` / `chromeNoise`：值噪声；
- `liquidHeight(p, flow)`：`curl` 域扭曲 + 双层噪声叠加成高度场；
- `liquidMetal(position, bounds, phase, tilt)`：高度场求梯度 → 法线 → `reflect()` → `smoothstep` 主光 + 边缘 rim → 金属亮度；
- `[[stitchable]] half4 membershipChrome(...)`：作为 SwiftUI 背景着色器，`phase` 随时间流动、`tilt` 随设备倾斜；
- `membershipDiamond`：八面明亮式切割钻石的解析光线求交（4 次内部反射 + 5 段光谱色散 + 闪烁）。

### 3.3 MIT 第三方：光波转场与 Web 液态玻璃

- **DistortionWavesKit**（Jakub Antalik，MIT，`ThirdParty/DistortionWavesKit/`）：`DistortionWaveShaders.metal` 的 `waveLens`——所有效果都从"到波前的有符号距离 d"派生：swell 隆起、渐进模糊、5 段光谱色散、重力/边缘 rim；用于整屏切换转场。
- **Liquid Glass UI**（`bilalgursen/liquid-glass`，MIT，约 8.1k★）——Sharkode 致谢中的"玻璃质感与交互灵感，尤其 Sweep 与 Action Button"。这是 **Web 端液态玻璃的真正技术参考**，见下一节。

## 4. Liquid Glass UI：Web 端液态玻璃的实现（MIT，可借鉴）

- 技术栈：React 19 + Tailwind CSS v4 + 纯 TypeScript 内联 GLSL WebGL2 引擎；无 npm 包，通过 shadcn registry 复制源码（`npx shadcn@4.24.1 add https://liquidglass.onemorethink.dev/r/liquid-glass.json`）；MIT。
- 设计原则 **"one verb each"**：每个组件只做一个动作——Button(press)、Action Button(merge，箭头液滴融进按钮)、Tabs(travel，选中态是一枚滑动透镜)、Tab Bar(navigate)、Badge(flow)、Slide to Confirm(drag)、Card(hold)、Button Group、Dropdown/Popover/Menu/Dialog/Accordion/Toast、Slider/Switch/Checkbox、Search/Input/Select、Date Reel、`sweepPage`（整页波浪转场，View Transitions + WebGL）。

### 4.1 引擎架构（`src/components/liquid-glass/`，约 19,000 行）

| 层 | 文件 | 职责 |
|---|---|---|
| 引擎 | `engine.ts`（~3185 行） | 单例 WebGL2 上下文、镜片着色器、弹簧、光、按需渲染循环；接口 `add/remove/wake/drive/light/resolveColor` |
| 纹理 | `dom-snapshot.ts`（~846 行） | 把目标 DOM 子树按屏幕位置重画到 Canvas2D（背景/渐变/圆角边框/逐行文本/SVG/图片/video/backdrop blur/clip-path），上传为 `uBack`/`uFront` 纹理 |
| 玻璃层 | `glass-layer.tsx`（~1312 行） | 通用底座：canvas 定位、指针交互、每帧 `GlassLens`；通用旋钮 `material(clear/tinted) / tint / blur / backdrop / live / slack / trigger / swell / pulse / pull / optics` |
| 动画内核 | `glass-lens.tsx`、`glass-popup.tsx`、`glass-gather.ts`、`glass-sweep.ts` | 镜片滑动、粘液弹层、页面收拢、整页转场 |
| 组件 | `glass-*.tsx`、`controls/*` | 只写布局、类名和该组件独有的动作 |

### 4.2 关键做法

1. **共享一个 WebGL2 上下文**：一屏所有玻璃由同一上下文绘制，再 `drawImage` 拷回各自 2D `<canvas>`（浏览器上下文数量有限）。
2. **DOM 快照**：WebGL 读不到页面像素，所以先把玻璃背后的区域"复印"成 Canvas2D 纹理（按 `region` 只画与玻璃相交的元素；不处理阴影、锥形渐变、旋转、伪元素；跨域图片需 CORS）。
3. **镜片着色器**：圆角矩形 SDF 的 `bevel`（斜面）+ `band`（折射环带）；靠近边缘按法线方向偏移采样（`bendMode`: edge / radial / bezel）→ 放大、弯折、色散；`frost` 磨砂（降采样 mip）、`blur`、`reflection` 边缘环境反射（节流重拍 120ms、600ms 交叉淡入）、`glow` 按压点透光。
4. **弹簧物理 + 按需渲染**：尺寸/圆角/位置由弹簧驱动（按下鼓起、拉伸回弹）；循环只在"弹簧在动 / 表面脏 / 光标光变化"时运行，静止零 GPU 开销（IntersectionObserver、重复帧跳过、scissor 局部绘制、纹理复用、画布尺寸缓存）。
5. **CSS 回退**：无 WebGL2 / `prefers-reduced-motion` / 首帧前 / `webglcontextlost` → 退回普通 CSS 毛玻璃外观，绝不白屏。
6. **外观常量**：以 120 设计单位高为基准，集中在 `GLOW / LIGHT / PULL / COHESION / SPRINGS / BUD` 等对象（源码注释强调不要随手改）。

### 4.3 对 FrostGauge 的可用性判断

- 官方仅支持 **React 19 + Tailwind v4**（Vue/Svelte 等未发布）；FrostGauge 是**无打包器的原生 HTML/CSS/JS**，**不能直接安装使用**。
- 但引擎是框架无关的纯 TypeScript + GLSL，**MIT 许可允许参考/移植**（官方 AI 规范建议不要"重写或简化"引擎——若要用就整段沿用并保留许可声明；若自研则只借鉴架构与光学思路）。
- 其他可参考的 vanilla 路线：`@fluritheme/liquid-glass`（第三方 JS 封装，MIT 上游）、`liquid-glass-ui`（零依赖 CSS + 原生 JS，高光跟随指针）、`you-want/liquid-glass`（SVG + Canvas + `backdrop-filter` + `feDisplacementMap`）。

## 5. Sharkode Web 控制台里另一个可借鉴元素：dither 流场

`Web/console-kit/dither/`（WebGL）：

- 片元着色器：fbm 噪声 + `curl` 域扭曲 + `ribbon` 正弦光带 + 光斑 → 数值场；再用 **Bayer 8×8 有序抖动** 量化到 `levels` 级，映射到 3 色调色板；支持 `ordered / dots / grain` 三种图案。
- 调色板：`jade 翡翠流光`、`ember 熔金热浪`、`cobalt 钴蓝电波`、`rose 玫瑰星云`。
- 用途：指标卡背景的流动光场；`canvas[data-dither]` 懒挂载、离屏销毁。
- 与 FrostGauge 的契合点：年度回顾 / 分享卡片 / 空态背景的"流光"氛围，比大面积玻璃折射更轻、更可控。

## 6. 对 FrostGauge 下一阶段 UI 风格构建的建议

### 6.1 现状与约束

- 产品是**信息密集的桌面监控仪表盘**（概览 / 模型 / 请求 / 分享 / 设置 + 悬停卡 / Toast / 菜单栏），不是手机端消费级界面；大面积折射会伤害表格与图表可读性。
- 技术：Tauri v2 macOS WKWebView（Safari 引擎）+ 原生 HTML/CSS/JS；已有 **NSVisualEffectView 原生磨砂**、磨砂/实色切换、深浅主题、`prefers-reduced-transparency` 回退；设计令牌为冷灰 + 钴蓝（`#2563eb`）+ 黑白强调。
- WKWebView 注意点：**不支持** `backdrop-filter: url(#svg)`（Chromium-only）；支持 CSS `backdrop-filter: blur()` 与 WebGL2；项目已有教训——在合成祖先上切换 `backdrop-filter` 曾导致 WebKit 丢层（见 `ui/styles.css` 7149 行注释），玻璃效果必须渐进增强、可回退、避免在祖先链上反复开关。
- 品牌"霜仪 / FrostGauge"（六角冰晶 + 指针）与液态玻璃天然契合：冰川纸面 + 液态玻璃 + 冷钴蓝高光。

### 6.2 风格方向（借鉴 Sharkode 的气质，不照搬代码）

1. **编辑式排版**：纸面/冰川底色 + 高对比黑白标题 + 细线 + 编号标签 + 大留白（参考 Sharkode 封面与 `admin-style.css`），与现有冷灰蓝体系融合。
2. **液态玻璃做增强层，不做全页折射**：只用于关键表面——侧边栏激活项、分段控件滑块（Tabs travel）、主按钮/更新按钮（Action Button merge）、卡片边缘高光、悬停卡 / Toast、设置开关与 chip。
3. **三层渐进实现**：
   - **L1 CSS 玻璃基线（全平台可回退）**：半透明表面 + `backdrop-filter: blur() saturate()`（谨慎、局部）+ `inset` 顶部高光棱 + 1px 发丝边 + 指针跟随高光（`--glass-light-x/y`）+ 连续圆角（squircle）。
   - **L2 光学边缘增强**：边缘折射带（渐变位移近似 / 内联 SVG `feDisplacementMap` 用于装饰层，不依赖 Chromium-only 的 `backdrop-filter: url()`）；Tabs 镜片滑块用 Canvas 2D 或 WebGL 小透镜实现"经过时弯折文字"。
   - **L3 可选 WebGL2 透镜层**：参考 Liquid Glass UI 的"共享上下文 + DOM 快照 + 按需停帧"做一个只服务少量控件的轻量版；无 WebGL2 / reduced-motion / 实色模式 → 回退 L1；保留实色回退与截图回归基线。
4. **交互动效**：按压弹簧鼓起、Tabs 透镜滑动、更新按钮液滴融合、分享/回放/年度回顾的 Sweep 转场（可选）、年度回顾/分享卡片的 dither 流场背景。
5. **可访问性与性能**：`prefers-reduced-motion` 冻结弹簧、`prefers-reduced-transparency` 自动实色、正文/表格保持高不透明度表面；静止零开销；E2E 增加玻璃/实色双模式截图回归。

### 6.3 分阶段落地（建议）

| 阶段 | 内容 | 验收 |
|---|---|---|
| P0 设计令牌 | 玻璃 token（高光/边/折射/模糊/圆角/指针光）、squircle 圆角、细线与编号排版、暗色校准 | `ci-ui-check` + 截图基线 |
| P1 CSS 玻璃皮肤 | 侧边栏/卡片/分段控件/按钮/开关/chip 的 L1 玻璃 + 指针高光 + 按压弹簧 | 浅/深/磨砂/实色 四态 E2E 截图对比 |
| P2 光学增强 | 边缘折射带、Tabs 镜片滑块、更新按钮液滴、悬停卡/Toast 玻璃化 | reduced-motion / 实色回退断言 |
| P3 可选高级 | Sweep 转场（分享/回放）、dither 流场背景（年度回顾/分享卡片） | 性能预算：静止零开销、无 WebGL2 回退 |

## 7. 合规清单

- Sharkode：仅借鉴设计语言与交互模式，**不复制**任何源码/素材/字体文件；其 LICENSE 为非商业许可，不适用于 FrostGauge。
- Liquid Glass UI：MIT，如移植引擎/着色器需保留版权与许可声明。
- DistortionWavesKit：MIT，同上。
- dither 调色板/着色器：Sharkode 自有代码（非商业许可），如需类似效果按原理自行实现，不直接复制。
