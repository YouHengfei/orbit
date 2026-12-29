//! Interactive TTY flows for zero-skill cold start (`orbit init-task` and `orbit bind`).
//!
//! Compiles cleanly across all feature combinations (`--no-default-features`, `--features tui`,
//! `--features daemon`, and default `tui+daemon`). Non-TTY invocations remain strictly fail-closed.

use std::collections::HashSet;
use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};

use orbit_core::OrbitError;
use orbit_core::install::resolve_ui_language;
use orbit_core::storage::{JsonlDirStorage, OpenMode, Storage};
use orbit_core::v4::reader::is_valid_task_id;
use orbit_core::v5::acp_catalog::{load_acp_catalog, resolve_acp_command};
use orbit_core::v5::schema::{ExecutionMode, TaskMode};
use orbit_core::v5::sessions::TransportKind;

use crate::setup::prompts::{prompt_line, prompt_yes_no};

#[derive(Debug, Clone)]
pub(crate) struct PickOption {
    pub(crate) id: String,
    pub(crate) label: String,
    pub(crate) badge: Option<String>,
    pub(crate) description: Option<String>,
}

/// Convert a natural-language task goal into a valid `snake_case` Orbit task ID
/// (`[a-z][a-z0-9_]{1,47}`), avoiding collisions against `existing_ids`.
pub(crate) fn slugify_task_id(goal: &str, existing_ids: &HashSet<String>) -> String {
    let mut slug = String::new();
    let mut prev_underscore = false;
    for ch in goal.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            prev_underscore = false;
        } else if !prev_underscore && !slug.is_empty() {
            slug.push('_');
            prev_underscore = true;
        }
    }
    let mut base = slug.trim_matches('_').to_string();
    if base.len() > 38 {
        base.truncate(38);
        base = base.trim_end_matches('_').to_string();
    }
    if base.is_empty() {
        base = "new_task".to_string();
    } else if !base.as_bytes()[0].is_ascii_lowercase() {
        base = format!("task_{base}");
    }
    if base.len() < 2 {
        base = format!("task_{base}");
    }
    if !is_valid_task_id(&base) {
        base = "new_task".to_string();
    }
    if !existing_ids.contains(&base) {
        return base;
    }
    for idx in 2..=999 {
        let candidate = format!("{base}_{idx}");
        if !existing_ids.contains(&candidate) && is_valid_task_id(&candidate) {
            return candidate;
        }
    }
    format!("{base}_next")
}

pub(crate) fn is_interactive_tty() -> bool {
    io::stdin().is_terminal() && io::stderr().is_terminal()
}

/// Interactive single-select helper: reuses `orbit_tui::wizard::run_single_select_tty`
/// (arrow-key single-select picker) when compiled with `tui`, with a numbered-menu TTY
/// fallback when compiled `--no-default-features`.
pub(crate) fn pick_one_tty(
    title: &str,
    options: &[PickOption],
    default_idx: usize,
    is_zh: bool,
) -> Result<Option<String>, OrbitError> {
    if options.is_empty() {
        return Ok(None);
    }
    let default_idx = default_idx.min(options.len().saturating_sub(1));

    #[cfg(feature = "tui")]
    {
        let items: Vec<orbit_tui::wizard::ChoiceItem> = options
            .iter()
            .map(|o| orbit_tui::wizard::ChoiceItem {
                id: o.id.clone(),
                label: o.label.clone(),
                badge: o.badge.clone(),
                description: o.description.clone(),
            })
            .collect();
        let mut picker = orbit_tui::wizard::SingleSelectState::new(title, items, default_idx);
        let lang = if is_zh {
            orbit_tui::i18n::UiLang::Zh
        } else {
            orbit_tui::i18n::UiLang::En
        };
        let ascii = orbit_tui::symbols::detect_ascii_mode(false);
        if orbit_tui::wizard::run_single_select_tty(&mut picker, lang, ascii)? {
            Ok(picker.selected_id().map(str::to_string))
        } else {
            Ok(None)
        }
    }

    #[cfg(not(feature = "tui"))]
    {
        let mut err = io::stderr();
        writeln!(err)?;
        writeln!(err, "{title}")?;
        for (idx, opt) in options.iter().enumerate() {
            let num = idx + 1;
            let mark = if idx == default_idx { "*" } else { " " };
            let badge = opt
                .badge
                .as_deref()
                .map(|b| format!(" [{b}]"))
                .unwrap_or_default();
            writeln!(err, "  {mark} [{num}] {}{badge}", opt.label)?;
            if let Some(ref desc) = opt.description {
                writeln!(err, "        {desc}")?;
            }
        }
        let prompt = if is_zh {
            format!("选择编号 [默认 {}，输入 q 取消]: ", default_idx + 1)
        } else {
            format!("Select number [default {}, q to cancel]: ", default_idx + 1)
        };
        let stdin = io::stdin();
        let mut reader = io::BufReader::new(stdin.lock());
        loop {
            let raw = prompt_line(&mut reader, &prompt)?;
            if raw.is_empty() {
                return Ok(Some(options[default_idx].id.clone()));
            }
            if matches!(raw.to_ascii_lowercase().as_str(), "q" | "quit" | "cancel") {
                return Ok(None);
            }
            if let Ok(n) = raw.parse::<usize>()
                && (1..=options.len()).contains(&n)
            {
                return Ok(Some(options[n - 1].id.clone()));
            }
            if let Some(found) = options.iter().find(|o| o.id.eq_ignore_ascii_case(&raw)) {
                return Ok(Some(found.id.clone()));
            }
            writeln!(
                err,
                "{}",
                if is_zh {
                    "无效选项，请输入列表中的编号。"
                } else {
                    "Invalid selection; enter a number from the list."
                }
            )?;
        }
    }
}

pub(crate) struct InteractiveInitTaskInput {
    pub(crate) task: String,
    pub(crate) goal: String,
    pub(crate) by: String,
    pub(crate) mode: TaskMode,
    pub(crate) execution_mode: ExecutionMode,
    pub(crate) offer_bind: bool,
}

pub(crate) fn resolve_init_task_inputs(
    root: &Path,
    task: Option<String>,
    goal: Option<String>,
    by: Option<String>,
    mode: Option<String>,
    execution: Option<String>,
) -> Result<InteractiveInitTaskInput, OrbitError> {
    let default_exec = orbit_core::install::resolve_default_execution_mode(Some(root));
    // Non-interactive (or complete flag-based invocation): stay strictly flag-driven.
    if let (Some(t), Some(g)) = (&task, &goal) {
        let parsed_mode = match mode.as_deref() {
            Some(raw) => TaskMode::parse_str(raw)?,
            None => TaskMode::Cowork,
        };
        let parsed_exec = match execution.as_deref() {
            Some(raw) => ExecutionMode::parse_str(raw)?,
            None => default_exec,
        };
        let actor = match by {
            Some(b) if !b.trim().is_empty() => b,
            _ if is_interactive_tty() => {
                if parsed_mode == TaskMode::Solo {
                    "solo".to_string()
                } else {
                    "planner".to_string()
                }
            }
            _ => {
                return Err(OrbitError::invalid(
                    "--by is required in non-interactive mode (e.g. --by planner)",
                ));
            }
        };
        return Ok(InteractiveInitTaskInput {
            task: t.clone(),
            goal: g.clone(),
            by: actor,
            mode: parsed_mode,
            execution_mode: parsed_exec,
            offer_bind: false,
        });
    }

    if !is_interactive_tty() {
        return Err(OrbitError::invalid(
            "--task, --goal, and --by are required in non-interactive mode (or run `orbit init-task` on a terminal for guided setup)",
        ));
    }

    let is_zh = resolve_ui_language(Some(root)) == "zh";
    let existing_ids: HashSet<String> = JsonlDirStorage::open(root, OpenMode::ReadOnly)
        .ok()
        .and_then(|ro| ro.list_tasks(true).ok())
        .unwrap_or_default()
        .into_iter()
        .map(|t| t.task_id)
        .collect();

    let stdin = io::stdin();
    let mut reader = io::BufReader::new(stdin.lock());
    let mut err = io::stderr();
    writeln!(
        err,
        "{}",
        if is_zh {
            "=== 创建 Orbit 任务 ==="
        } else {
            "=== Create Orbit Task ==="
        }
    )?;

    let resolved_goal = match goal {
        Some(g) if !g.trim().is_empty() => g,
        _ => loop {
            let g = prompt_line(
                &mut reader,
                if is_zh {
                    "任务目标 (Goal): "
                } else {
                    "Task goal: "
                },
            )?;
            if !g.is_empty() {
                break g;
            }
            writeln!(
                err,
                "{}",
                if is_zh {
                    "请输入简短的任务目标。"
                } else {
                    "Please enter a short goal."
                }
            )?;
        },
    };

    let suggested_id = slugify_task_id(&resolved_goal, &existing_ids);
    let resolved_task = match task {
        Some(t) if !t.trim().is_empty() => t,
        _ => loop {
            let prompt = if is_zh {
                format!("任务 ID [{suggested_id}]: ")
            } else {
                format!("Task ID [{suggested_id}]: ")
            };
            let raw = prompt_line(&mut reader, &prompt)?;
            let candidate = if raw.is_empty() {
                suggested_id.clone()
            } else {
                raw
            };
            if is_valid_task_id(&candidate) {
                break candidate;
            }
            writeln!(
                err,
                "{}",
                if is_zh {
                    "任务 ID 需为 snake_case（小写字母、数字和下划线，例如 fix_login）。"
                } else {
                    "Task ID must be snake_case (lowercase letters, digits, and underscores, e.g. fix_login)."
                }
            )?;
        },
    };
    drop(reader);

    let resolved_mode = match mode.as_deref() {
        Some(raw) => TaskMode::parse_str(raw)?,
        None => {
            let mode_opts = vec![
                PickOption {
                    id: "cowork".into(),
                    label: if is_zh {
                        "Cowork（Planner + Executor 协同）".into()
                    } else {
                        "Cowork (Planner + Executor collaboration)".into()
                    },
                    badge: Some(if is_zh { "推荐" } else { "Recommended" }.into()),
                    description: None,
                },
                PickOption {
                    id: "solo".into(),
                    label: if is_zh {
                        "Solo（单会话独立推进）".into()
                    } else {
                        "Solo (single session owns task end-to-end)".into()
                    },
                    badge: None,
                    description: None,
                },
            ];
            let chosen = pick_one_tty(
                if is_zh {
                    "协作模式："
                } else {
                    "Collaboration mode:"
                },
                &mode_opts,
                0,
                is_zh,
            )?
            .ok_or_else(|| OrbitError::invalid("cancelled"))?;
            TaskMode::parse_str(&chosen)?
        }
    };

    let resolved_exec = match execution.as_deref() {
        Some(raw) => ExecutionMode::parse_str(raw)?,
        None => {
            let default_idx = if default_exec == ExecutionMode::AlwaysOn {
                0
            } else {
                1
            };
            let exec_opts = vec![
                PickOption {
                    id: "auto-wake".into(),
                    label: if is_zh {
                        "Auto-wake（交接后自动唤醒对方角色）".into()
                    } else {
                        "Auto-wake (automatically wake next role on handoff)".into()
                    },
                    badge: Some(if is_zh { "推荐" } else { "Recommended" }.into()),
                    description: None,
                },
                PickOption {
                    id: "manual".into(),
                    label: if is_zh {
                        "Manual（仅手动唤醒）".into()
                    } else {
                        "Manual (explicit wake only)".into()
                    },
                    badge: None,
                    description: None,
                },
            ];
            let chosen = pick_one_tty(
                if is_zh {
                    "唤醒模式："
                } else {
                    "Wake mode:"
                },
                &exec_opts,
                default_idx,
                is_zh,
            )?
            .ok_or_else(|| OrbitError::invalid("cancelled"))?;
            ExecutionMode::parse_str(&chosen)?
        }
    };

    let resolved_by = by.filter(|s| !s.trim().is_empty()).unwrap_or_else(|| {
        if resolved_mode == TaskMode::Solo {
            "solo".to_string()
        } else {
            "planner".to_string()
        }
    });

    Ok(InteractiveInitTaskInput {
        task: resolved_task,
        goal: resolved_goal,
        by: resolved_by,
        mode: resolved_mode,
        execution_mode: resolved_exec,
        offer_bind: true,
    })
}

pub(crate) fn ask_offer_bind_after_init(root: &Path) -> Result<bool, OrbitError> {
    if !is_interactive_tty() {
        return Ok(false);
    }
    let is_zh = resolve_ui_language(Some(root)) == "zh";
    let stdin = io::stdin();
    let mut reader = io::BufReader::new(stdin.lock());
    prompt_yes_no(
        &mut reader,
        if is_zh {
            "是否立即为此任务绑定一个角色会话？"
        } else {
            "Bind a session seat to this task now?"
        },
        true,
    )
}

#[derive(Debug, Clone)]
pub(crate) struct DiscoveredBindChoice {
    pub(crate) id: String,
    pub(crate) label: String,
    pub(crate) badge: String,
    pub(crate) description: Option<String>,
    pub(crate) transport: TransportKind,
    pub(crate) handle: Option<String>,
    pub(crate) harness: Option<String>,
    pub(crate) pid: Option<u32>,
    pub(crate) cwd: Option<PathBuf>,
    pub(crate) is_current: bool,
}

/// Discover live terminal seats (`discover_seats()` across Rex, Herdr, tmux), available ACP
/// harnesses, and `external_card` (manual wake), clearly tagging `[auto-wake]` vs `[manual wake only]`.
pub(crate) fn discover_bind_choices(root: &Path) -> Vec<DiscoveredBindChoice> {
    let mut choices: Vec<DiscoveredBindChoice> = Vec::new();

    #[cfg(feature = "daemon")]
    {
        use orbitd::transport::{
            HerdrPaneTransport, RexBlockTransport, TmuxPaneTransport, WakeTransport,
        };

        let cur_rex = std::env::var("REX_BLOCK_ID")
            .ok()
            .filter(|s| !s.trim().is_empty());
        let cur_herdr = std::env::var("HERDR_PANE_ID")
            .or_else(|_| std::env::var("HERDR_PANE"))
            .ok()
            .filter(|s| !s.trim().is_empty());
        let cur_tmux = std::env::var("TMUX_PANE")
            .ok()
            .filter(|s| !s.trim().is_empty());

        let cfg = orbitd::TransportConfig::for_root(Some(root));
        if let Ok(rt) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            let discovered = rt.block_on(async {
                let mut all = Vec::new();
                let rex = RexBlockTransport;
                all.extend(rex.discover_seats(&cfg).await);
                let herdr = HerdrPaneTransport;
                all.extend(herdr.discover_seats(&cfg).await);
                let tmux = TmuxPaneTransport;
                all.extend(tmux.discover_seats(&cfg).await);
                all
            });

            for (idx, seat) in discovered.into_iter().enumerate() {
                let is_current = seat.is_current
                    || match seat.transport {
                        TransportKind::RexBlock => cur_rex
                            .as_deref()
                            .is_some_and(|id| seat.handle.contains(id)),
                        TransportKind::HerdrPane => cur_herdr
                            .as_deref()
                            .is_some_and(|id| seat.handle.contains(id)),
                        TransportKind::TmuxPane => cur_tmux
                            .as_deref()
                            .is_some_and(|id| seat.handle.contains(id)),
                        _ => false,
                    };
                let badge = if is_current {
                    format!("current · {} · auto-wake", seat.transport.as_str())
                } else {
                    format!("{} · auto-wake", seat.transport.as_str())
                };
                let desc = seat
                    .cwd
                    .as_deref()
                    .map(|c| format!("handle={} · cwd={c}", seat.handle))
                    .or_else(|| Some(format!("handle={}", seat.handle)));
                choices.push(DiscoveredBindChoice {
                    id: format!("live:{idx}"),
                    label: seat.label,
                    badge,
                    description: desc,
                    transport: seat.transport,
                    handle: Some(seat.handle),
                    harness: None,
                    pid: seat.pid,
                    cwd: seat.cwd.map(PathBuf::from),
                    is_current,
                });
            }
        }
    }

    // Current detected pane/block comes first!
    choices.sort_by_key(|c| !c.is_current);

    // Add available ACP adapters (headless auto-wake).
    for spec in load_acp_catalog(Some(root)) {
        if let Ok(resolved) = resolve_acp_command(Some(&spec.id), None, Some(root))
            && resolved.available
        {
            let via = if resolved.source == "npx" {
                "acp · npx · auto-wake"
            } else {
                "acp · auto-wake"
            };
            choices.push(DiscoveredBindChoice {
                id: format!("acp:{}", spec.id),
                label: format!("ACP: {} ({})", spec.name, spec.id),
                badge: via.to_string(),
                description: Some(format!("command: {}", resolved.argv.join(" "))),
                transport: TransportKind::Acp,
                handle: None,
                harness: Some(spec.id),
                pid: None,
                cwd: None,
                is_current: false,
            });
        }
    }

    // Always include manual external_card fallback with explicit manual-wake label.
    choices.push(DiscoveredBindChoice {
        id: "manual:external_card".to_string(),
        label: "Current terminal / manual session (external_card)".to_string(),
        badge: "manual wake only".to_string(),
        description: Some(
            "Tracks role ownership without auto-wake (no Rex/Herdr/tmux/ACP injection).".into(),
        ),
        transport: TransportKind::ExternalCard,
        handle: None,
        harness: None,
        pid: None,
        cwd: None,
        is_current: false,
    });

    choices
}

pub(crate) struct InteractiveBindSelection {
    pub(crate) task: String,
    pub(crate) role: String,
    pub(crate) session: String,
    pub(crate) harness: Option<String>,
    pub(crate) transport: String,
    pub(crate) handle: Option<String>,
    pub(crate) latest: bool,
    pub(crate) new_session: bool,
    pub(crate) cwd: Option<PathBuf>,
    pub(crate) pid: Option<u32>,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn resolve_bind_inputs(
    root: &Path,
    task: Option<String>,
    role: Option<String>,
    session: Option<String>,
    harness: Option<String>,
    transport: Option<String>,
    handle: Option<String>,
    acp_session: Option<String>,
    latest: bool,
    new_session: bool,
    cwd: Option<PathBuf>,
    pid: Option<u32>,
) -> Result<InteractiveBindSelection, OrbitError> {
    // Complete explicit invocation: stay 100% flag-driven (zero prompts).
    if let (Some(t), Some(r), Some(s)) = (&task, &role, &session) {
        return Ok(InteractiveBindSelection {
            task: t.clone(),
            role: r.clone(),
            session: s.clone(),
            harness,
            transport: transport.unwrap_or_else(|| "external_card".to_string()),
            handle,
            latest,
            new_session,
            cwd,
            pid,
        });
    }

    if !is_interactive_tty() {
        return Err(OrbitError::invalid(
            "--task, --role, and --session are required in non-interactive mode (or run `orbit bind` on a terminal for the interactive seat picker)",
        ));
    }

    let is_zh = resolve_ui_language(Some(root)) == "zh";

    // 1. Resolve task (auto-pick if only 1 active task exists).
    let resolved_task = match task {
        Some(t) if !t.trim().is_empty() => t,
        _ => {
            let ro = JsonlDirStorage::open(root, OpenMode::ReadOnly)?;
            let tasks = ro.list_tasks(false)?;
            if tasks.is_empty() {
                return Err(OrbitError::invalid(
                    "no active tasks found; run `orbit init-task` first",
                ));
            }
            if tasks.len() == 1 {
                tasks[0].task_id.clone()
            } else {
                let opts: Vec<PickOption> = tasks
                    .iter()
                    .map(|t| PickOption {
                        id: t.task_id.clone(),
                        label: format!("{} ({})", t.task_id, t.state.as_str()),
                        badge: Some(t.mode.as_str().to_string()),
                        description: Some(t.goal.clone()),
                    })
                    .collect();
                pick_one_tty(
                    if is_zh {
                        "选择任务："
                    } else {
                        "Select task:"
                    },
                    &opts,
                    0,
                    is_zh,
                )?
                .ok_or_else(|| OrbitError::invalid("cancelled"))?
            }
        }
    };

    // 2. Resolve role.
    let resolved_role = match role {
        Some(r) if !r.trim().is_empty() => r,
        _ => {
            let role_opts = vec![
                PickOption {
                    id: "planner".into(),
                    label: "planner".into(),
                    badge: Some(
                        if is_zh {
                            "规划/审查"
                        } else {
                            "design & review"
                        }
                        .into(),
                    ),
                    description: None,
                },
                PickOption {
                    id: "executor".into(),
                    label: "executor".into(),
                    badge: Some(
                        if is_zh {
                            "执行/测试"
                        } else {
                            "build & test"
                        }
                        .into(),
                    ),
                    description: None,
                },
                PickOption {
                    id: "reviewer".into(),
                    label: "reviewer".into(),
                    badge: Some(
                        if is_zh {
                            "独立审计"
                        } else {
                            "independent audit"
                        }
                        .into(),
                    ),
                    description: None,
                },
                PickOption {
                    id: "solo".into(),
                    label: "solo".into(),
                    badge: Some(if is_zh { "单会话" } else { "single owner" }.into()),
                    description: None,
                },
            ];
            pick_one_tty(
                if is_zh {
                    "选择角色："
                } else {
                    "Select role to bind:"
                },
                &role_opts,
                0,
                is_zh,
            )?
            .ok_or_else(|| OrbitError::invalid("cancelled"))?
        }
    };

    // 3. Resolve seat / transport (unless user already specified --transport).
    let (
        mut resolved_transport,
        mut resolved_handle,
        mut resolved_harness,
        mut resolved_pid,
        mut resolved_cwd,
        mut resolved_latest,
        mut resolved_new_session,
    ) = (transport, handle, harness, pid, cwd, latest, new_session);

    if resolved_transport.is_none() {
        let choices = discover_bind_choices(root);
        let pick_opts: Vec<PickOption> = choices
            .iter()
            .map(|c| PickOption {
                id: c.id.clone(),
                label: c.label.clone(),
                badge: Some(c.badge.clone()),
                description: c.description.clone(),
            })
            .collect();
        let chosen_id = pick_one_tty(
            if is_zh {
                "选择要绑定的会话/通道（标注 auto-wake 表示支持自动唤醒）："
            } else {
                "Select session / wake transport (auto-wake vs manual wake):"
            },
            &pick_opts,
            0,
            is_zh,
        )?
        .ok_or_else(|| OrbitError::invalid("cancelled"))?;

        if let Some(chosen) = choices.into_iter().find(|c| c.id == chosen_id) {
            resolved_transport = Some(chosen.transport.as_str().to_string());
            if resolved_handle.is_none() {
                resolved_handle = chosen.handle;
            }
            if resolved_harness.is_none() {
                resolved_harness = chosen.harness;
            }
            if resolved_pid.is_none() {
                resolved_pid = chosen.pid;
            }
            if resolved_cwd.is_none() {
                resolved_cwd = chosen.cwd;
            }
            if chosen.transport == TransportKind::Acp
                && acp_session.is_none()
                && !resolved_latest
                && !resolved_new_session
            {
                let acp_opts = vec![
                    PickOption {
                        id: "new".into(),
                        label: if is_zh {
                            "新建 ACP 会话 (--new-session)".into()
                        } else {
                            "Create fresh ACP session (--new-session)".into()
                        },
                        badge: Some(if is_zh { "推荐" } else { "Recommended" }.into()),
                        description: None,
                    },
                    PickOption {
                        id: "latest".into(),
                        label: if is_zh {
                            "绑定最近的已有 ACP 会话 (--latest)".into()
                        } else {
                            "Attach most recent ACP session (--latest)".into()
                        },
                        badge: None,
                        description: None,
                    },
                ];
                let mode_id = pick_one_tty(
                    if is_zh {
                        "ACP 会话方式："
                    } else {
                        "ACP session mode:"
                    },
                    &acp_opts,
                    0,
                    is_zh,
                )?
                .ok_or_else(|| OrbitError::invalid("cancelled"))?;
                if mode_id == "new" {
                    resolved_new_session = true;
                } else {
                    resolved_latest = true;
                }
            }
        }
    }

    let final_transport = resolved_transport.unwrap_or_else(|| "external_card".to_string());
    let resolved_session = session.filter(|s| !s.trim().is_empty()).unwrap_or_else(|| {
        let suffix = match final_transport.as_str() {
            "rex_block" => "rex",
            "herdr_pane" => "herdr",
            "tmux_pane" => "tmux",
            "acp" => resolved_harness
                .as_deref()
                .map(|h| match h {
                    "claude-code" => "claude-acp",
                    "antigravity" => "agy-acp",
                    other => other,
                })
                .unwrap_or("acp"),
            _ => "manual",
        };
        format!("{resolved_role}/{suffix}")
    });

    Ok(InteractiveBindSelection {
        task: resolved_task,
        role: resolved_role,
        session: resolved_session,
        harness: resolved_harness,
        transport: final_transport,
        handle: resolved_handle,
        latest: resolved_latest,
        new_session: resolved_new_session,
        cwd: resolved_cwd,
        pid: resolved_pid,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugifies_goals_and_deduplicates_task_ids() {
        let mut existing = HashSet::new();
        assert_eq!(
            slugify_task_id("Fix Windows PowerShell 5.1 install & ACP!", &existing),
            "fix_windows_powershell_5_1_install_acp"
        );
        assert_eq!(
            slugify_task_id("2026 release prep", &existing),
            "task_2026_release_prep"
        );
        assert_eq!(slugify_task_id("修复中文登录按钮", &existing), "new_task");

        existing.insert("fix_login".to_string());
        assert_eq!(slugify_task_id("Fix login", &existing), "fix_login_2");
        existing.insert("fix_login_2".to_string());
        assert_eq!(slugify_task_id("Fix login", &existing), "fix_login_3");
    }

    #[test]
    fn discover_bind_choices_always_includes_manual_fallback_with_explicit_label() {
        let tmp = std::env::temp_dir().join(format!("orbit_bind_choices_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&tmp);
        let choices = discover_bind_choices(&tmp);
        let manual = choices
            .iter()
            .find(|c| c.transport == TransportKind::ExternalCard)
            .expect("external_card fallback must always exist");
        assert!(manual.badge.contains("manual wake"));
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
