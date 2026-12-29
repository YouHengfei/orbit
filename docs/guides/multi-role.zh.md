# 多角色团队与角色注册表

Orbit 支持**可插拔自定义角色**、**同角色多并发席位**（例如 `executor:backend`、`executor:ui`、`reviewer:security`）、**显式区分 `handoff` 与 `notify`**、**零额外轮次的团队感知（`## Team`）**以及**安全的席位/角色退休**——同时保持常驻 `AGENTS.md` 零膨胀。

---

## 核心三层分离：角色定义 · 任务目标 · 席位分工

为了让角色定义可跨任务复用，并保证 `/compact` 或重开会话后不丢上下文，Orbit 严格分离三层信息：

| 层级 | 存储位置 | 职责 |
|---|---|---|
| **角色定义** | 4 层 `ROLE.md` 注册表 | 可复用的专长与「何时找我」触发条件（内置 `planner`/`executor`/`reviewer`/`tracker`/`solo` 或自定义角色） |
| **任务目标与团队** | `.orbit/tasks/<id>/state.md` + `stages/` | 当前任务要做什么，以及自动投影的 **`## Team`** 表（只列当前任务已绑定的席位） |
| **席位分工** | `## Slices`（`Owner` + `Scope`）+ `handoff` / `notify` | 具体哪个席位（`executor:backend`、`reviewer:security`）负责哪个模块以及下一步由谁执行 |

---

## 1. 内置角色与 4 层 `ROLE.md` 注册表

Orbit 开箱内置 **5 个标准角色**：

| 角色 | 默认「何时使用（Use when）」描述 |
|---|---|
| `planner` | 范围界定、方案设计、计划拆分、核心代码或最终验收 |
| `executor` | 边界清晰的子切片实现、测试运行、压测或原始证据回报 |
| `reviewer` | 对 Diff、测试、安全边界或边界情况做独立只读审计 |
| `tracker` | 跟踪 Issue、PR、CI 流水线、过期资源锁或运行日志 |
| `solo` | 单会话端到端负责规划、代码修改与验证 |

### 4 层覆盖优先级（同 `id` 高层覆盖低层）

1. **任务级：** `.orbit/tasks/<task_id>/roles/<id>/ROLE.md`
2. **仓库级：** `.orbit/roles/<id>/ROLE.md` *（若未创建 `.orbit/roles/reviewer/ROLE.md`，自动回退兼容旧 `.orbit/reviewer.md`）*
3. **全局级：** `~/.config/orbit/roles/<id>/ROLE.md`
4. **内置层：** 编译内置在 `orbit` 中

### 单文件 `ROLE.md` 格式

每个自定义角色或覆盖均为单个带严格 YAML Frontmatter 的 Markdown 文件（写错未知字段会直接报错）：

```markdown
---
id: security_reviewer
description: Auth, permissions, token handling, or security-sensitive diffs
status: active
---
Do not edit source code. Inspect authentication boundaries, symlink/path guards,
secret handling, and negative tests. Return PASS | WARN | BLOCK with file:line evidence.
```

!!! tip "把 `description` 写成「什么时候找我」"
    `description`（单行，`≤ 120` 字符）会直接投影进 `state.md` 的 `## Team` 表。写成明确的派活触发条件（例如 *"鉴权、权限、Token 处理或安全敏感改动"*），比静态头衔更容易让 Planner 准确调度。

### CLI 管理角色注册表

```bash
# 查看活跃角色（加 --all 查看已退休角色；支持 --format text|json|compact）
orbit role list --format text

# 查看某个角色解析后的描述、正文说明与生效层级
orbit role show security_reviewer --format text

# 注册或更新角色（--scope global|repo|task；task 作用域需配合 --task <id>）
orbit role register security_reviewer \
  --desc "Auth, permissions, token handling, or security-sensitive diffs" \
  --brief "Do not edit source code. Audit auth boundaries and return PASS|WARN|BLOCK." \
  --scope repo

# 软退休（阻止新绑定但保留历史可读）与恢复
orbit role retire security_reviewer --scope repo
orbit role restore security_reviewer --scope repo
```

---

## 2. 同角色多席位（`<role>:<slot>`）与纵向模块归属

`cowork` 模式下，任意已注册角色都可通过 `--slot <name>` 绑定**多个并发席位**（席位键为 `<role>:<slot>`）：

```bash
# 同时绑定两个并行 Executor 与一个安全审计 Reviewer
orbit bind --task auth_v2 --role executor --slot backend --session executor:backend/pi-1 \
  --harness pi --transport rex_block
orbit bind --task auth_v2 --role executor --slot ui --session executor:ui/pi-2 \
  --harness pi --transport rex_block
orbit bind --task auth_v2 --role reviewer --slot security --session reviewer:security/c1 \
  --harness claude-code --transport rex_block
```

*（在 `/bind-task` 与 `/create-task` 引导技能中同样支持选择自定义角色与 `--slot <name>`。）*

搭配**切片粘性归属（`--owner` + `--write-scope`）**，Planner 可以把后续返工精准派回当初写该模块的暖会话：

```bash
orbit slice upsert --task auth_v2 --slice api \
  --title "Token refresh endpoints" \
  --owner executor:backend --write-scope "crates/api/**" --by planner/p1

orbit slice upsert --task auth_v2 --slice web \
  --title "Login form & error states" \
  --owner executor:ui --write-scope "web/src/auth/**" --by planner/p1
```

---

## 3. 显式调度：`orbit handoff --to` 对比 `orbit notify --to`

Orbit 将**移交归属**与**并行提醒**彻底分离——两者均采用显式路由（不做自动事件订阅，避免唤醒风暴）；`handoff` 可从 `--next` 推导目标（`--to` 可选），而 `notify` 始终要求显式 `--to`：

| 原语 | 是否改变 `State` / `Next`？ | 适用场景 |
|---|---|---|
| **`orbit handoff --to <seat>`** | **是**（未传 `--next` 时自动将 `Next` 设为目标席位；同时传 `--to X --next Y` 时，`Next` 记录 `Y` 而唤醒显式路由给 `X`） | 将当前回合移交给 `executor:backend`、`reviewer:security` 或交回 `planner` |
| **`orbit notify --to <seat>`** | **否**（`Next`/`State`/`Stage` 不变；记入 `## Notices`） | 保留当前归属的同时，并行提醒同伴做审计、跟踪或协作 |

```bash
# 将归属移交给指定 slot
orbit handoff --task auth_v2 --by planner/p1 --state ready --to executor:backend \
  --msg "Implement token refresh slice and run cargo test -p api"

# 不改归属地并行通知安全审计席位
orbit notify --task auth_v2 --by planner/p1 --to reviewer:security \
  --msg "Please audit crates/api/src/jwt.rs diff"
```

### 队列合并与安全规则

- **无歧义裸角色解析：** 若某角色下只有 **1 个在线席位**（例如 `executor:ui` 在线而 `executor:backend` 已退出），传裸角色 `executor` 会自动解析到 `executor:ui`；若有 **≥ 2 个在线席位**，`handoff`/`notify` 会安全降级为 `role_ambiguous` 决策卡（`orbit wake`/`watch` 返回退出码 `2` 并列出全部 `<role>:<slot>`）。
- **合并时 `wake` 优先于 `notify`：** 同一席位忙碌时若同时堆积了交接 `wake` 与后到的 `notify`，`orbitd` 保留最新 `wake` 作为主消息，并把最新 `notify` 摘要附在后面，绝不会用通知降级交接。
- **禁止自发通知：** `orbit notify` 会在写入事件前按席位粒度拦截自发通知，同时允许兄弟席位互发（如 `executor:backend` → `executor:ui`）。

---

## 4. 零浪费团队感知（`## Team` 与 `roster-seen/`）

任务中途加入或退休角色时，Orbit 在**不浪费空闲轮次**的前提下确保 Planner 与同伴第一时间知情：

1. **`state.md` 自动投影 `## Team` 表：** 只列出当前任务已绑定的席位及其 1 行 `Use when` 职责（单席位 `solo` 任务省略；`orbit tui` 看板因上方已有原生席位栏会自动去重）：
   ```markdown
   ## Team
   | Seat | Use when |
   |---|---|
   | executor:backend | Bounded implementation slices, test runs, benchmarks, or raw evidence |
   | planner | Scope, design, plans, core code, task splits, or final acceptance |
   | reviewer:security | Auth, permissions, token handling, or security-sensitive diffs |
   ```
2. **本地已读快照 `roster-seen/<seat>.json`（不污染修订号，slot 使用 `.` 分隔，如 `roster-seen/executor.ui.json`）：** 仅哈希同伴的 `seat_key`、`role` 与 `ROLE.md` 的 `description`，忽略上下线抖动、PID 或换模型噪声。
   - `orbitd` 下次向该席位投递唤醒/通知时，会在 240 字符上限内完整保留 `| Team: +reviewer:security (see ## Team)` 后缀，且**只在确认 `EffectStatus::Delivered` 后**更新快照（被 defer 时不丢失提醒）。
   - 执行 `handoff`、`notify` 时，CLI 会在文本末尾附带 `Team changed: ...`（JSON 同时附带 `team_delta`）；`slice upsert` 在其 JSON 输出中返回 `team_delta`；三者均会落盘快照。
   - 只读命令 `orbit status --task <id> --role <r>` 仅展示 `Team note: ...`，**绝不写磁盘或拿写锁**。
3. **按需即时通知：** `orbit bind` 默认静默，避免连续绑定多个窗格时白跑轮次；需要立刻让在线 Planner 重新分工时，传入 **`--notify`**（或在无参交互式 `orbit bind` 向导中确认 `y`）。

---

## 5. 安全退休席位与角色

使用 **`orbit seat retire`**（或 **`orbit unbind --seat`**）安全退休已完成职责的席位：

```bash
# 若 Next 仍指向该席位或持有未释放资源锁，将以退出码 3 拒绝退休
orbit seat retire --task auth_v2 --seat reviewer:security --by planner/p1

# 一步原子更新 Next 并释放资源锁
orbit seat retire --task auth_v2 --seat executor:backend --by planner/p1 \
  --next "planner/p1 — audit final diff" --release-claims
```

退休操作会原子完成：
1. 校验过期 `Next`（`seat_owns_next`，退出码 `3`），除非显式传 `--next` 或 `--force`（绝不擅自转给随机同伴；`--force` 将 `Next` 交回 `human`）。
2. 校验活跃资源锁（`seat_holds_claims`，退出码 `3`），除非显式传 `--release-claims` 或 `--force`。
3. 取消该席位排队中的非强制 `wake`/`notify` 票据（标记为 `superseded`，原因 `seat_retired`）。
4. 从 `.orbit/sessions.json` 移除绑定、更新 `state.md`、清理其 `roster-seen/` 快照并记录 `SeatUpdated { action: "retired" }`。

在编程 Agent 对话中，也可以直接对已绑定窗格运行 **`/bind-task`** 选择 **`Retire / leave task`**（或直接输入 `/bind-task retire`）。
