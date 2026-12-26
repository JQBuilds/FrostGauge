# 多账号额度监视调研（Orca 及同类开源项目）

调研日期：2026-12-25 · 目标：为 FrostGauge 增加"同一 CLI 多账号额度监视"能力做方案准备
约束前提：FrostGauge 的 **Zero-OAuth** 边界（不读钥匙串 / API key / OAuth token，不调厂商 HTTP API，只通过未修改的官方 CLI 查询额度，本地日志只读扫描，网络仅 `updater.rs` 访问 GitHub Releases）

## 0. 结论摘要

- **Orca**（`stablyai/orca`，MIT，TypeScript/Electron，约 21.3 万★，2026-12-25 快照）是当前功能最全的多账号 + 额度监控参考：每个托管账号有**独立 home**（Codex 的 `CODEX_HOME` 语义 / Claude 的独立 config dir），默认 `~/.codex`、`~/.claude` 保留为 **System default** 不被改写；**不合并配额**；状态栏只显示 active 账号，账号切换器 / Usage popover 列出其他账号用量（按"最紧限额"排序），可在确认限额后**自动切换**账号。
- 独立工具里有三种成熟范式：
  1. **只读本地快照**（cloak：Claude statusline 写入的 `usage-limits.json`、Codex `token_count` 事件）；
  2. **用该账号自己的配置目录启动官方 CLI 查询**（ccli：`~/.claude-*` / `~/.codex-*` 自动发现，不读不写凭证；Orca 的 Antigravity 也是官方 `agy -p /usage`）；
  3. **读凭证直调厂商 API**（claude-swap / OpenQuota / piaz-switch）——**违反 FrostGauge 的 Zero-OAuth 边界，直接排除**。
- FrostGauge 现有适配器**已经读取配置目录环境变量**（`CLAUDE_CONFIG_DIR`、`CODEX_HOME`、`GROK_HOME`、`KIMI_CODE_HOME`、`QODER_CONFIG_DIR`/`QODERCN_CONFIG_DIR`、`TRAECLI_HOME`、`DSH_HOME`、`CODEBUDDY_CONFIG_DIR`、`XDG_DATA_HOME`），且 `QuotaSnapshot.account` 已存在——这为"**多账号 = 多个独立配置目录 + 环境变量指向后调用同一官方 CLI**"（范式 2）提供了天然基础，不需要读任何凭证。
- 推荐方案：**Zero-OAuth 多账号只读监控**——账号 = 同一官方 CLI 的另一个独立配置目录；FrostGauge 对每个账号用环境变量指向其目录后调用未修改的官方 CLI 查额度，**不读/不写/不复制凭证，不切换本机登录**；UI 提供账号花名册、主账号选择、按账号提醒与 token 分析。**不做自动切换**（只可选提供只读的启动命令引导）。

## 1. Orca 的多账号方案拆解

### 1.1 基本信息

| 项 | 内容 |
|---|---|
| 仓库 | https://github.com/stablyai/orca（官网 orca.dev / onorca.dev） |
| 许可 | MIT（版权方 Lovecast Inc. / Stably AI） |
| 技术栈 | Electron + TypeScript + React + Vite（另有 `native/` Rust 原生模块、`mobile/`） |
| 定位 | 并行 coding agent 的桌面工作台（ADE），支持 30+ CLI agent（Claude Code、Codex、Cursor CLI、Gemini CLI、OpenCode、Grok…） |
| 相关模块 | `src/main/claude-accounts/{profiles,runtime-auth-service.ts,selection,sign-in,service.ts}`、`codex-accounts/{managed-homes,runtime-home,credentials,login,reset-credits,service.ts}`、`claude-usage/`、`codex-usage/`（transcript / rollout 扫描、聚合、持久化） |

### 1.2 账号隔离机制

- **每个托管账号一个独立 home**：Codex 账号各自使用独立 home（`CODEX_HOME` 语义）；Claude Code 账号各自使用独立 config dir。默认 `~/.codex`、`~/.claude` 叫 **System default**，Orca 不重写你的本机登录。
- **配置镜像**：托管 Codex 账号会把真实 `~/.codex/config.toml` 镜像进活动 runtime home；源文件缺失/为空/不可读时保留"最后一次成功同步"的设置并告警。
- **凭据不共享、不拷贝**：文件存储模式下 MCP 的 `.credentials.json` 不随配置复制；文档明确警告**不要**在账号间拷贝 `.credentials.json`（refresh token 会轮换）。推荐用 Orca 自己的 MCP servers（一次登录全账号通用）或 `mcp_oauth_credentials_store = "keyring"`。
- **不做配额池化（no quota pooling）**：每个账号计入自己的套餐，Orca 只通过自动切换把任务挪到下一个账号。
- **Antigravity 例外**：它切换的是同一个共享 `agy` 登录，不是隔离账号。

### 1.3 切换与自动切换

- **手动**：状态栏 Codex / Claude chip 下拉，或 `Settings → AI Provider Accounts` 选账号。新会话立即用新账号；已运行的终端保持原账号直到重启；已打开的 Chat 在下一条消息前切过去（正在跑的那一轮先跑完）。
- **自动**：打开 **Switch accounts automatically** 后，Codex 触发"确认的额度上限"时，可在**当前 turn 结束后**把符合条件的 chat / 终端 / worker 重启到下一个已存账号；聊天里的限额卡片也有 **Auto-switch** 按钮。
- **Claude 切换 guard**：避免与 Claude Code 自身 token 刷新并发重叠；切换保留共享 MCP server 登录态。
- **CLI**：`orca account add --agent claude|codex`、`orca account list [--json]`、`orca account switch --to <email|id>`、`orca account select --agent claude --account <email>`（`system` 表示 System default）；`--json` 供插件读取缓存额度。

### 1.4 额度查询（按 provider 分叉，没有统一接口）

| Provider | 取数路径 | 是否隔离账号 |
|---|---|---|
| Claude Code | 网络：`https://api.anthropic.com/api/oauth/usage`（复用已有 Claude Code 登录的 OAuth token）；可在设置里关闭 polling，改用 Claude Code statusline 数据 | 是（独立 config dir） |
| Codex | 各托管账号自己的登录（含 credits） | 是（独立 home） |
| Antigravity | 官方 CLI `agy -p /usage`（≥ 1.1.11） | 否（共享登录） |
| Cursor | 读本机已有 Cursor sign-in（不代登录） | 否（单机登录） |
| OpenCode Go | Console API，需完整 `opencode.ai` Cookie（含 `__Host-console_session`） | — |
| DeepSeek | 预付余额 API key（或 `DEEPSEEK_API_KEY`） | — |
| GLM Coding Plan | 设置里填 plan API key（优先于 ZCode CLI 登录） | — |
| Muse Code | 本地会话日志（纯本地 token 记账） | — |
| 其他 | GitHub Copilot CLI credits、ZCode Coding Plan 等 | — |

### 1.5 UI 呈现

- **状态栏常驻 chip** 只反映**当前活动账号**的用量；窄窗口时先隐 mini bars / 标签，再折叠成 `+N`；模式 Detailed / Compact 可切；`% used` / `% remaining` 可切。
- **账号切换器**（点状态栏 chip）：列出其他已保存账号及各自用量（展开时拉取其他账号数据）。
- **Usage popover（用量花名册）**：列出每个被追踪 provider——图标、名称、套餐、最快重置时间、各窗口进度条，**按"最紧限额"排在前**；表头全局刷新、行级单独刷新；有可用 reset 时可点 **Use reset**；可钻到账号切换 / Manage accounts。
- **异常态**明确：`Loading usage…` / `not signed in` / `Usage unavailable` / `No usage data`，不显示假数据；没有余额显示 unavailable 而非 0。
- **设置 → AI Provider Accounts**：每个已保存账号卡片带用量、刷新、Use reset；Add Account 走浏览器登录，每个账号保留自己的登录上下文（加一个不会把另一个挤掉）。

### 1.6 可借鉴 / 不照搬

- 可借鉴：**独立目录 = 账号**、System default 不污染、不合并配额、花名册按最紧排序、行级刷新、异常态不撒谎、`+N` 折叠、`orca account list --json` 式的账号列表接口。
- 不照搬：Electron 体量、浏览器登录流程、写入/切换凭据、OAuth 轮询（FrostGauge 不读 OAuth token、不调厂商 API）、自动重启会话（FrostGauge 只是监控器）。

## 2. 同类开源项目横向对比

| 工具 | 多账号载体 | 查额度方式 | 是否改用户凭证 | UI | 许可 |
|---|---|---|---|---|---|
| **cloak** `juniormartinxo/cloak` | 自建 profile 目录 `~/.config/cloak/profiles/<p>/<cli>/` + `.cloak` 绑定 repo；`CLAUDE_CONFIG_DIR` / `CODEX_HOME` 注入后 exec | 只读本地快照：Claude `usage-limits.json`（statusline 写入）、Codex `token_count` 事件；不调 API | 否（只读 `.credentials.json`/`auth.json` 做身份提示） | 终端 `limits` / `limits rank`（过期标 `expired *`） | Apache-2.0 |
| **ccli** `lr00rl/ccli` | 不自建目录；发现各工具 home（`~/.claude-*`、`~/.codex-*` 等 21 平台，`CCLI_*_DIRS` 可覆盖），一个 home = 一个账号 | `--offline` 读缓存；否则**在空目录启动该账号自己的官方 CLI** 询问 | 从不读写 Claude/Codex 凭证（启动的 CLI 自身会写自己的缓存）；Cursor 例外读 `state.vscdb` token 调 `api2.cursor.sh` | 终端 TUI，按账号展示会话/额度 | AGPL-3.0 |
| **claude-swap** `realiti4/claude-swap` | 自有备份库 `~/.claude-swap-backup/`（sequence.json / configs / credentials）；session 模式用 `CLAUDE_CONFIG_DIR` 隔离 profile | OAuth token 直调 Anthropic usage API（`oauth.py` 刷新 + 查询） | **是**：`switch` 事务式写回 `~/.claude` + Keychain/文件；带锁与回滚 | `list` / `watch` / TUI / menu bar | MIT |
| **token-monitor** `Javis603/token-monitor` | 应用 settings 中每 provider 多账号（GUI 账号面板）；额外 `CLAUDE_CONFIG_DIR` 通过扫描路径 / `TOKSCALE_EXTRA_DIRS` 纳入 | OAuth 凭证 + Web session cookie（可续期）+ 隔离 CLI 探测，多来源回退 | 会写自身托管账号/凭据；对官方登录只读复用；Codex 可切本机账号 | Limits 页多账号并排；托盘/刘海/小部件 | MIT |
| **OpenQuota** `deviffyy/OpenQuota` | 不建目录；**自动发现使用自定义 `CLAUDE_CONFIG_DIR` 的 Claude Code 登录**，同名账号自动合并 | 读取 CLI 维护的凭证直调接口；sessionKey cookie 兜底 | **会**（刷新后写回原来源）；API key 存 OS 凭据库 | Tauri 托盘/悬浮弹窗，每账号一张卡 | MIT |
| **piaz-switch** `benpiaz/piaz-switch` | `~/.pitstop/vault/` AES-256-GCM 加密登录 + OS keystore | 用 vault 里停放登录查各服务限额（`--offline` 不请求） | **会**：`use` 写回活跃位置；`enroll`/`renew` 停放与刷新登录 | Rust 托盘：工具分组 + "All accounts together" 加权汇总 → 逐账号 | NOASSERTION（MIT + Commons Clause） |
| **CodeZeno/Claude-Code-Usage-Monitor** | Claude Code / Codex 多账号 | 任务栏 widget | — | Windows 任务栏 | MIT |

**许可证提示**：ccli 是 AGPL-3.0、piaz-switch 带 Commons Clause——**不能复制其代码**，只借鉴思路；Orca / cloak / claude-swap / token-monitor / OpenQuota 为 MIT 或 Apache-2.0，可参考并保留声明。

## 3. 三种"不破坏主账号"的查询范式

1. **只读本地快照**（cloak）：依赖用户最近在该 profile 用过 CLI（statusline 写入 / `token_count` 事件）；闲置账号数据会过期，需要提示"过期"。
2. **空目录启动该账号自己的官方 CLI**（ccli / Orca 的 Antigravity）：每个账号用环境变量指向独立目录后调用官方 CLI；不读不写凭证；官方 CLI 自身会刷新它自己的缓存（ccli 在文档中明确说明这一点）。
3. **读凭证直调厂商 API**（claude-swap / OpenQuota / piaz-switch）：能力最强但直接触碰 OAuth token 与厂商接口——**FrostGauge 明确排除**。

## 4. FrostGauge 现状与约束

### 4.1 Zero-OAuth 边界（AGENTS.md）

- 不读 OS Keychain、API key、OAuth token；不调用 AI 厂商 HTTP API；
- 额度只通过未修改的官方 CLI 获取；本地日志/SQLite 只读扫描；
- 网络调用仅限 `updater.rs` 访问 GitHub Releases。

### 4.2 已有基础（有利条件）

| 能力 | 现状 |
|---|---|
| 配置目录环境变量 | 适配器已读：`CLAUDE_CONFIG_DIR`、`CODEX_HOME`、`GROK_HOME`、`KIMI_CODE_HOME`、`QODER_CONFIG_DIR`/`QODERCN_CONFIG_DIR`、`TRAECLI_HOME`/`TRAECLI_STATE_DIR`、`DSH_HOME`、`CODEBUDDY_CONFIG_DIR`、`XDG_DATA_HOME`（opencode） |
| 账号字段 | `QuotaSnapshot.account: Option<String>`、`plan`、`balance` 已存在；`mask_account` 隐私开关已有 |
| 刷新分发 | `fetch_provider_quota_once(provider_id, custom_path, timeout)` 按 provider 分发；每个 provider 独立 `snapshot/refreshing/last_error/cooldown` |
| 并发与超时 | 已有 worker 池、`QUERY_TIMEOUT_SECS=22`、cooldown、自动扫描 `AutoSweep` |
| 沙盒运行 | Claude / Codex 等在独立 sandbox 目录运行 CLI（不污染项目目录） |
| 托盘渲染 | `tray_render.rs` 按 `TrayRenderPlan.quota_items` 渲染（provider → 百分比/DSH 余额）；hover 卡 `hover_preview.rs` |
| Token 分析 | `token_index.rs` 的 `ScanRoots` 目前是**单目录**字段（`codex_dir`、`claude_projects_dir`…）；`request_metrics.rs` 同源 |

### 4.3 缺口

- 没有账号（profile）数据模型；适配器从**进程环境**读目录，无法按账号传参；
- `ScanRoots` 单目录，不能按账号拆分本地 Token；
- 前端 `view.providers[pid]` 是单对象；侧栏 `ALL_PROVIDERS` 固定；托盘/悬停/提醒都按 provider 维度；
- 设置页没有账号管理入口。

## 5. 推荐方案：Zero-OAuth 多账号只读监控

### 5.1 原则

- **账号 = 同一官方 CLI 的另一个独立配置目录**（如 `~/.claude-work`、`~/.codex-personal`）。FrostGauge 通过环境变量（`CLAUDE_CONFIG_DIR` / `CODEX_HOME` …）把目录指给**未修改的官方 CLI**，由 CLI 用它自己的登录态查询额度。
- **不读、不写、不复制凭证**（不碰 `.credentials.json`、`auth.json`、Keychain、`state.vscdb`）；**不切换/不修改本机登录**；**不调用厂商 API**；**不做自动切换**。
- 可选引导：提供"用该账号启动 CLI"的只读命令提示（例如复制 `CLAUDE_CONFIG_DIR=~/.claude-work claude`），由用户自己执行——不改任何文件。

### 5.2 数据模型

```rust
pub struct AccountProfile {
    pub id: String,            // 稳定 id：<provider>:<slug 或 hash>
    pub provider: String,      // "claude" / "codex" / "grok" ...
    pub label: String,         // 可编辑：Work / Personal ...
    pub config_dir: Option<String>, // None = 默认目录（System default）
    pub enabled: bool,
    pub created_at: String,
}
```

- `AppSettings.accounts: Vec<AccountProfile>`（默认空 → 行为与现在完全一致）。
- `ProviderQuotaState` 增加 `accounts: BTreeMap<String, AccountQuotaState>`（每账号独立 `snapshot/refreshing/last_error/cooldown`）；`snapshot` 仍指向"主账号"以兼容现有前端。
- 前端 `view.providers[pid]` 增加 `accounts` 数组；`active_account`（仅视图/托盘选择）。

### 5.3 账号发现与添加

- **自动发现**（参考 ccli 命名规则，仅收录结构合法的目录）：
  - `~/.claude-*`、`~/.codex-*`、`~/.grok-*`、`~/.kimi-*`、`~/.qoder*`、`~/.dsh-*`、`~/.codebuddy-*` 等；校验特征子目录（如 Claude 的 `projects/`、Codex 的 `sessions/`）避免把备份/无关目录误判。
  - 不读凭证文件；身份（email / 套餐）从**官方 CLI 输出**解析（现有适配器已解析 `account`、`plan`）。
- **手动添加**：设置页选目录/输入路径；可重命名、隐藏、移除、设为该 provider 的主账号（托盘/侧栏显示用）。
- 账号状态提示：目录不存在 / 未登录（CLI 输出未登录）/ 不支持多账号。

### 5.4 查询机制改造

- 适配器函数增加可选参数：`fetch_*_quota(custom_path, config_dir: Option<&Path>, timeout)`（或 `env_overrides: &[(key, value)]`）；在 spawn CLI 时 `cmd.env("CLAUDE_CONFIG_DIR", dir)` / `CODEX_HOME` / `GROK_HOME` / `KIMI_CODE_HOME` / `DSH_HOME` / `CODEBUDDY_CONFIG_DIR` / `QODER_CONFIG_DIR` / `TRAECLI_HOME` / `XDG_DATA_HOME` 等，沙盒目录独立。
- **支持多账号的 provider**：Claude、Codex、Grok、Kimi、DSH、CodeBuddy、Qoder、TRAE、OpenCode（均有目录环境变量）。
- **不支持/受限**：Antigravity（共享 `agy` 登录，Orca 同样如此）、Minimax、CommandCode、WorkBuddy、DoubaoWork（桌面端或单目录）→ UI 标注"该 CLI 不支持多账号隔离"，只显示默认账号。
- 刷新：每个账号独立 cooldown / 错误 / 重试；单账号失败不影响主账号与其他账号；并发上限沿用现有 worker 池（账号数 × provider 数需限流，例如每 provider 串行、跨 provider 并发）。

### 5.5 UI 设计（参考 Orca / OpenQuota / piaz-switch）

- **侧栏**：provider 项仍显示主账号；有多账号时项下显示账号摘要（如 `Work 78% · Personal 41%`）或可展开子行；点击账号切换**查看**对象（仅前端状态，不改本机登录）。
- **概览页**：额度卡跟随当前查看账号；新增"账号花名册"（卡或抽屉）：按**最紧额度**排序，每行 = 账号标签、套餐、5h/周进度、重置时间、行级刷新；异常态明确（未登录 / 不支持多账号 / 查询失败）。
- **悬停卡**：当前 provider 的多账号列表（label + 百分比 + 重置时间），按最紧排序。
- **托盘/菜单栏**：每个 provider 只显示**主账号**（或用户指定账号），避免菜单栏变宽；悬停卡与 popover 列出全部账号；`tray_quota_accounts` 可选映射（默认主账号）。
- **提醒**：低额度提醒带账号 label（"Claude · Work 剩余 8%"），按账号触发；同一账号的冷却独立。
- **设置 → CLI 与更新**：新增"账号"区块（每个 provider 的账号卡片：label、config dir、身份、检测状态、刷新、隐藏、设为主账号、移除；"+ 添加账号" + 自动发现结果列表）。
- 可选：复制"用该账号启动 CLI"命令（只读提示，不写凭证）。

### 5.6 本地 Token / 请求分析（第二阶段）

- `ScanRoots` 扩展为多账号：`Vec<AccountScanRoot { account_id, provider, roots... }>`；索引条目带 `account_id`；`token_usage` / `request_metrics` 可按账号筛选/汇总。
- 注意去重：各账号目录独立；如未来支持共享历史（如 claude-swap session 模式共享 `projects/`）需要按文件去重。
- UI：概览/模型/请求/分享的 provider 范围增加"账号"维度（全部账号 / 指定账号）。

### 5.7 边界与风险

- **Zero-OAuth 不变**：不读凭证、不调厂商 API、不写用户目录；调用官方 CLI 时 CLI 自身可能刷新其缓存（如 `.claude.json` 缓存、Codex 数据库）——在文档中说明，与 ccli 的处理一致。
- **路径安全**：账号目录只做只读扫描；不跟随可疑 symlink；目录存在性/结构校验。
- **性能**：账号数增加 → 每 provider 串行刷新、全局并发上限、独立 cooldown；启动不阻塞主账号。
- **兼容**：无 `accounts` 时行为完全不变；旧设置自动迁移为"仅默认账号"。

## 6. 分阶段计划（建议）

| 阶段 | 内容 | 验收 |
|---|---|---|
| **P0 数据模型 + 适配器参数化** | `AccountProfile` / `AppSettings.accounts` / `ProviderQuotaState.accounts`；Claude/Codex/Grok/Kimi/DSH/CodeBuddy/Qoder/TRAE/OpenCode 适配器支持 `config_dir` override；单测（临时目录 + 假 config 验证 env 传递） | 现有测试全绿 + 新单测；无账号时行为不变 |
| **P1 发现 + 刷新 + 侧栏/概览 UI** | 自动发现命名目录、设置页账号管理、按账号刷新/冷却、侧栏账号摘要、概览账号花名册（最紧排序）、E2E mock | `ci-ui-check` + E2E（浅/深/磨砂/实色） |
| **P2 托盘 / 悬停 / 提醒** | 托盘主账号选择、悬停卡多账号行、提醒带账号 label | 托盘渲染单测 + 悬停卡 E2E |
| **P3 Token 分析按账号** | `ScanRoots` 多目录 + `account_id` 维度；概览/模型/请求/分享按账号筛选 | 索引/聚合单测 + 分享卡片回归 |
| **P4 可选** | "用该账号启动 CLI"只读命令提示；账号健康检查（目录/登录状态） | 文档 + E2E |

## 7. 参考链接与许可证

- Orca：https://github.com/stablyai/orca （MIT）· 文档：usage-tracking / codex-hot-swap / claude-code（orca.dev/docs）
- cloak：https://github.com/juniormartinxo/cloak （Apache-2.0）
- ccli：https://github.com/lr00rl/ccli （AGPL-3.0，不复制代码）
- claude-swap：https://github.com/realiti4/claude-swap （MIT）
- token-monitor：https://github.com/Javis603/token-monitor （MIT）
- OpenQuota：https://github.com/deviffyy/OpenQuota （MIT）
- piaz-switch：https://github.com/benpiaz/piaz-switch （NOASSERTION：MIT + Commons Clause，不复制代码）
- CodeZeno/Claude-Code-Usage-Monitor：https://github.com/CodeZeno/Claude-Code-Usage-Monitor （MIT）

## 8. 直接读取 Orca 已添加的账号（v0.6）

- **Orca 账号落盘位置（macOS）**：Electron `userData` 为 `~/Library/Application Support/orca`（Windows `%APPDATA%/orca`，Linux `~/.config/orca`）。
  - **Codex 托管账号**：`codex-accounts/<uuid>/home`（即 `CODEX_HOME`，内含 `config.toml` / `auth.json` / `sessions`）。
  - **Claude 托管账号**：`claude-profiles/<uuid>/home`（即 `CLAUDE_CONFIG_DIR`，新版可能使用 `claude-accounts/<uuid>/home`，两种都扫描）。
  - **Antigravity 账号**：`antigravity-accounts/vault` 是 v10 加密文件，Orca 通过切换共享 `agy` 登录使用；不读取/不解密，保持 Zero-OAuth。
- **FrostGauge 做法**：`accounts::discover_orca_accounts_in` 扫描上述 `codex-accounts` / `claude-profiles` / `claude-accounts` 目录，校验结构后作为额外账号返回（`codex:orca-<uuid8>` / `claude:orca-<uuid8>`）；`discover_accounts` 已合并 Orca 结果，设置页「扫描本地目录」直接可见并一键导入。
- **标签来源**：只读 Orca `profiles/local-default/profile-state.db` 中 `settings` 文档的非敏感字段（`managedAccountDisplayNames`、`workspaceLabel`、`organizationName`、`email` 取 @ 前部分），数据库缺失/被锁/结构变化时回退为 `Orca Codex <id>`；绝不读取凭证文件或加密 vault。
- **查询方式不变**：导入后仍是 `CODEX_HOME` / `CLAUDE_CONFIG_DIR` 指向该目录后调用未修改官方 CLI 查额度；不复制/不修改凭证，不切换 Orca 或本机登录。Orca 运行中同时查询可能共享其 `auth.lock`，官方 CLI 自身会处理。
- **本机实测**：Orca 数据中仅发现 1 个 Codex 托管账号（`Personal (Plus)`，`.../orca/codex-accounts/df4149c9.../home`）；Claude 托管目录为空；Antigravity 的 3 个账号在加密 vault 中无法导入，需用 `~/.gemini-*` 独立登录。

## 9. FrostGauge 专用账号管理文件夹（v0.7）

- **目录**：`<app data>/accounts/<provider>/<slug>`（macOS：`~/Library/Application Support/frostgauge/accounts/…`；可用 `FROSTGAUGE_DATA_DIR` 覆盖根目录）。与 Orca 的 `codex-accounts/<id>/home` 思路一致，但目录本身就是配置目录，不再往 home 根散落 `~/.claude-*`。
- **添加**：设置 → 多账号的输入框支持两种输入——纯名称（如 `work`）调用 `create_managed_account_dir` 在专用目录下创建唯一文件夹并作为账号；含 `~` / `.` / `/` / `:` 的输入仍按外部路径处理。创建后「添加并登录」直接以该目录跑官方 CLI 登录。
- **发现**：`discover_managed_accounts_in` 扫描专用目录并合并进 `discover_accounts`；账号行对专用目录显示「专用」徽标，设置页显示专用目录路径。
- **边界**：目录内凭证仍完全由官方 CLI 自己写入；FrostGauge 只创建空文件夹、保存路径与名称，不读写凭证。

## 10. 号池面板（v0.8）

- **状态机**（前端由账号运行时状态推导）：`ok`（剩余 > 15%）、`tight`（≤ 15%）、`exhausted`（0%）、`needs_login`（错误匹配登录态）、`error`、`idle`（尚无快照）、`disabled`（enabled=false）、`refreshing`。
- **池摘要**：可用 n/总数、偏紧、耗尽、需处理、已停用计数；「建议使用」= 已启用且有额度数据中剩余最高者（并列取最早重置）。
- **排序**：主账号优先（默认）/ 最紧优先（剩余升序）/ 最早重置（解析 `resets_in`）/ 名称；停用账号始终排最后。
- **行**：状态徽标、剩余进度条、重置倒计时（`resets_in`）、上次成功相对时间、目录、错误信息；操作：登录、刷新、设为主账号、复制启动命令（`CLAUDE_CONFIG_DIR`/`CODEX_HOME`/`ANTIGRAVITY_GEMINI_DIR + AGY_CLI_FORCE_FILE_TOKEN_STORAGE=1`）、停用/启用、移除。
- **批量刷新**：`#btn-accounts-refresh-all` 顺序调用 `refresh_account`（跳过停用账号），完成后提示已刷新数量。
