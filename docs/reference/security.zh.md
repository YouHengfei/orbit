# 信任与安全

Orbit 围绕**显式人工同意、保留优先的文件操作与失败闭环校验**构建。

---

## 1. 自动执行边界与全局配置隔离

- **显式 `auto-wake` 授权（`trust.json` 已下线）：** `~/.config/orbit/trust.json` 不再作为执行门槛（`orbit trust` 仅保留为隐藏的兼容空操作）。在任务上显式启用 `auto-wake`（兼容别名 `always-on`）即代表你的自动化授权，随时可通过 `orbit mode --task <id> --execution manual`（或在 `orbit tui` 点击左下角 `auto-wake`）切回手动模式。
- **可执行文件与 Socket 路径仅限全局配置：** 后端二进制与 Socket 覆盖项（`backends.*.bin`、`backends.*.socket`）**严格仅从全局 `~/.config/orbit/settings.json` 读取**，绝不从仓库目录加载，避免克隆外部仓库劫持本地命令。
- **关键边界说明：** Orbit 是协同与自动化调度层，**而非 OS 内核沙箱**。被唤醒的 Agent 以其自身 Harness 的权限与沙箱策略运行。随时运行 `orbit guide trust` 离线查看。

---

## 2. ACP 权限策略（`supervised` vs `workspace_auto`）

- **`supervised`** *（默认）*：每次工具权限请求都会暂停并在 `orbit tui` Tab `2`（`Live`）生成交互审批卡（`a`/`y`/`n`）。
- **`workspace_auto`**：自动放行仓库与 linked worktree 内的安全读/写/测试命令，但对以下高风险行为**始终拦截并请人审批**：
  - `git push`、破坏性命令（`rm`、`mv`）、Shell 串联/管道/命令替换/重定向（`;`、`|`、`$(...)`、反引号、`>`）；
  - 敏感凭据与配置文件（`~/.ssh`、`~/.aws`、`~/.gnupg`、`~/.netrc`、`~/.kube`、`~/.npmrc`、`~/.pypirc`、`.env`）；
  - 任何解析到当前仓库及 linked worktree 之外的路径。

---

## 3. 二进制供应链校验

官方安装脚本（`install.sh`、`install.ps1`）与 `orbit update` 在落盘前强制校验 `SHA256SUMS`；若校验不匹配则以退出码 `3`（`checksum_mismatch`）失败退出，保持原有二进制与配置字节级不变。

---

## 4. 本地优先与密钥卫生

- 所有任务板、日志与 ACP 事件流均保存在本地 `.orbit/`（默认被 Git 忽略），**切勿提交 `.orbit/`** 或在任务板中粘贴密钥/Token。
- `/learn-from-target` 与 `/dream-reflect` 读取的外部仓库、技能和 PR 评论一律按**不可信数据**处理。

安全漏洞报告请参阅 GitHub 仓库 [SECURITY.md](https://github.com/orbit-harness/orbit/blob/main/SECURITY.md)。
