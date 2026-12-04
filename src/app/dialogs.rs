//! Every modal surface: model/thinking pickers, compaction, bash, attachments,
//! session rename/switch/fork, stats, skills and the runtime/about dialog.

use super::platform::load_image;
use super::util::*;
use super::*;
use gpui_kit::component::input::Position;

impl PiApp {
    // ------------------------------------------------------------ dialogs

    /// Detail view of token and cost accounting, including the last messages.
    pub(super) fn open_stats_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let stats = self.stats.clone();
        let messages: Vec<(String, String)> = self
            .conv
            .messages
            .iter()
            .rev()
            .take(12)
            .map(|m| {
                let usage = m
                    .usage
                    .as_ref()
                    .map(|u| {
                        format!(
                            "in {} · out {} · ${:.4}",
                            format_tokens(u.input),
                            format_tokens(u.output),
                            u.cost
                        )
                    })
                    .unwrap_or_else(|| m.stop.clone());
                (
                    format!(
                        "{} · {}",
                        m.role.label(),
                        if m.model.is_empty() {
                            String::new()
                        } else {
                            m.model.clone()
                        }
                    ),
                    usage,
                )
            })
            .collect();
        window.open_dialog(cx, move |dialog, _, cx| {
            let theme = cx.theme().clone();
            let mut rows = v_flex().gap_1();
            rows = rows
                .child(field_row(&theme, "Input", format_tokens(stats.tokens_in)))
                .child(field_row(&theme, "Output", format_tokens(stats.tokens_out)))
                .child(field_row(
                    &theme,
                    "Cache read",
                    format_tokens(stats.cache_read),
                ))
                .child(field_row(
                    &theme,
                    "Total tokens",
                    format_tokens(stats.tokens_in + stats.tokens_out + stats.cache_read),
                ))
                .child(field_row(&theme, "Cost", format_cost(stats.cost)))
                .child(field_row(
                    &theme,
                    "Context",
                    match (stats.context_tokens, stats.context_window) {
                        (Some(tokens), context_window) if context_window > 0 => format!(
                            "{} / {}  ({:.1}%)",
                            format_tokens(tokens),
                            format_tokens(context_window),
                            stats.context_percent.unwrap_or(0.0)
                        ),
                        _ => "—".to_string(),
                    },
                ))
                .child(field_row(
                    &theme,
                    "Messages",
                    format!(
                        "{} user · {} assistant · {} tool",
                        stats.user_messages, stats.assistant_messages, stats.tool_calls
                    ),
                ));
            rows = rows.child(divider(&theme));
            for (label, detail) in messages.iter() {
                rows = rows.child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .text_xs()
                        .child(
                            div()
                                .w(px(150.))
                                .flex_shrink_0()
                                .truncate()
                                .text_color(theme.muted_foreground)
                                .child(label.clone()),
                        )
                        .child(div().flex_1().truncate().child(detail.clone())),
                );
            }
            dialog.title("Token usage").w(px(460.)).child(rows).footer(
                DialogFooter::new()
                    .gap_2()
                    .child(DialogClose::new().child(Button::new("stats-close").label("Close"))),
            )
        });
    }

    /// Skills pi reports for this workspace. `get_commands` is the authority:
    /// pi has already applied its discovery rules (project dirs, user dirs,
    /// package skills), so the client neither scans directories nor adds rows
    /// pi did not report.
    pub(super) fn skills(&self) -> Vec<model::SkillRef> {
        self.commands
            .iter()
            .filter(|command| command.is_skill())
            .map(|command| model::SkillRef {
                name: command.skill_name(),
                path: command.path.clone(),
                scope: if command.scope.is_empty() {
                    "session".to_string()
                } else {
                    command.scope.clone()
                },
            })
            .collect()
    }

    /// Facts the RPC reports about this connection. Pi's install version,
    /// packages and MCP servers are deliberately absent: `get_state`,
    /// `get_session_stats` and `get_commands` do not expose them, and reading
    /// pi's files to fill the gap would create a second source of truth.
    pub(super) fn open_about_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let skills = self.skills();
        let models = self.models.len();
        let commands = self.commands.len();
        let status = self.status.clone();
        let stats = self.stats.clone();
        let disconnected = self.disconnected;
        let env = self.env.clone();
        let cli = self.cli.clone();
        let session_count = self.sessions.len();
        let bridge_global = self.bridge_global;
        let bridge_available = self.bridge_available();
        let cwd = self.cwd.clone();
        let me = self.me.clone();
        window.open_dialog(cx, move |dialog, _, cx| {
            let theme = cx.theme().clone();
            let model = status
                .model
                .as_ref()
                .map(|model| format!("{} / {}", model.provider, model.display()))
                .unwrap_or_else(|| "none selected".to_string());
            let context = if stats.context_window == 0 {
                "no context usage reported".to_string()
            } else {
                format!(
                    "{:.0}% of {} used",
                    stats.percent(),
                    format_tokens(stats.context_window)
                )
            };
            let mut rows = v_flex().gap_1();
            rows = rows
                .child(field_row(&theme, "Model", model))
                .child(field_row(
                    &theme,
                    "Thinking",
                    if status.thinking_level.is_empty() {
                        "default".to_string()
                    } else {
                        status.thinking_level.clone()
                    },
                ))
                .child(field_row(
                    &theme,
                    "Steering",
                    format!(
                        "{} · follow-up {}",
                        status.steering_mode, status.follow_up_mode
                    ),
                ))
                .child(field_row(&theme, "Context", context))
                .child(field_row(
                    &theme,
                    "Session",
                    if status.session_id.is_empty() {
                        "not started".to_string()
                    } else {
                        status.session_id.clone()
                    },
                ))
                .child(field_row(
                    &theme,
                    "Session file",
                    if status.session_file.is_empty() {
                        "not started".to_string()
                    } else {
                        status.session_file.clone()
                    },
                ))
                .child(field_row(
                    &theme,
                    "Messages",
                    status.message_count.to_string(),
                ))
                .child(field_row(
                    &theme,
                    "Connected",
                    if disconnected {
                        "no — pi exited".to_string()
                    } else {
                        "yes".to_string()
                    },
                ))
                .child(field_row(&theme, "Models", models.to_string()))
                .child(field_row(&theme, "Commands", commands.to_string()))
                .child(field_row(&theme, "Working dir", cwd.clone()))
                .child(field_row(
                    &theme,
                    "Pi version",
                    cli.version
                        .clone()
                        .unwrap_or_else(|| "not reported".to_string()),
                ))
                .child(field_row(
                    &theme,
                    "Project trusted",
                    match env.as_ref().and_then(|env| env.trusted) {
                        Some(true) => "yes".to_string(),
                        Some(false) => "no".to_string(),
                        None => "not reported".to_string(),
                    },
                ))
                .child(field_row(
                    &theme,
                    "Packages",
                    match env.as_ref() {
                        Some(env) if env.packages.is_empty() => "none".to_string(),
                        Some(env) => env.packages.join(", "),
                        None => "not reported".to_string(),
                    },
                ))
                .child(field_row(&theme, "Sessions", session_count.to_string()))
                .child(field_row(
                    &theme,
                    "Bridge",
                    if !bridge_available {
                        "not loaded by pi".to_string()
                    } else if bridge_global {
                        "installed in pi's extensions dir".to_string()
                    } else {
                        "private copy, passed with -e".to_string()
                    },
                ));
            // MCP: the CLI knows connection state; the extension only knows the
            // servers other extensions registered. Show whichever pi reported.
            let mcp: Vec<(String, String)> = if !cli.mcp.is_empty() {
                cli.mcp
                    .iter()
                    .map(|server| (format!("{} · {}", server.name, server.scope), server.detail()))
                    .collect()
            } else {
                env.as_ref()
                    .map(|env| {
                        env.mcp
                            .iter()
                            .map(|server| {
                                (
                                    format!("{} · {}", server.name, server.scope),
                                    format!("registered · {}", server.transport),
                                )
                            })
                            .collect()
                    })
                    .unwrap_or_default()
            };
            rows = rows.child(
                div()
                    .pt_1()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(format!("MCP SERVERS ({})", mcp.len())),
            );
            if mcp.is_empty() {
                let note = if cli.error.is_empty() {
                    "None reported by pi.".to_string()
                } else {
                    format!("Could not ask the pi CLI: {}", cli.error)
                };
                rows = rows.child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(note),
                );
            }
            for (name, detail) in &mcp {
                rows = rows.child(
                    h_flex()
                        .gap_2()
                        .child(div().text_sm().child(name.clone()))
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(detail.clone()),
                        ),
                );
            }

            rows = rows.child(
                div()
                    .pt_1()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(format!("CREDENTIALS ({})", cli.auth.len())),
            );
            for status in &cli.auth {
                rows = rows.child(
                    h_flex()
                        .gap_2()
                        .child(div().text_sm().child(status.provider.clone()))
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_xs()
                                .text_color(if status.ready {
                                    theme.muted_foreground
                                } else {
                                    theme.warning
                                })
                                .child(if status.ready {
                                    format!("ready · {}", status.detail)
                                } else {
                                    status.detail.clone()
                                }),
                        ),
                );
            }

            if let Some(env) = env.as_ref()
                && !env.settings.is_empty()
            {
                rows = rows.child(
                    div()
                        .pt_1()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(format!("SETTINGS ({})", env.settings.len())),
                );
                for (key, value) in &env.settings {
                    rows = rows.child(
                        h_flex()
                            .gap_2()
                            .child(div().w(px(140.)).text_xs().child(key.clone()))
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(value.clone()),
                            ),
                    );
                }
            }

            rows = rows.child(
                div()
                    .pt_1()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(format!("SKILLS ({})", skills.len())),
            );
            if skills.is_empty() {
                rows = rows.child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child("No skills reported by the agent."),
                );
            }
            for skill in &skills {
                // Everything here came from `get_commands`; the body is not
                // part of the protocol, so the row only offers what pi sent.
                rows = rows.child(
                    v_flex()
                        .gap_0()
                        .child(div().text_sm().child(if skill.scope.is_empty() {
                            skill.name.clone()
                        } else {
                            format!("{} · {}", skill.name, skill.scope)
                        }))
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(skill.path.clone()),
                        ),
                );
            }
            rows = rows.child(
                div()
                    .pt_1()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(
                        "Version, packages, trust, settings and the session store come from the read-only pi-gpui bridge extension; MCP state and credentials come from the pi CLI. Neither is guessed locally.",
                    ),
            );
            let dark = theme.mode.is_dark();
            rows = rows.child(
                h_flex()
                    .pt_2()
                    .gap_2()
                    .child(
                        Button::new("about-theme")
                            .small()
                            .outline()
                            .icon(if dark { IconName::Sun } else { IconName::Moon })
                            .label(if dark { "Light theme" } else { "Dark theme" })
                            .on_click(|_, _, cx| {
                                let next = if cx.theme().mode.is_dark() {
                                    ThemeMode::Light
                                } else {
                                    ThemeMode::Dark
                                };
                                Theme::change(next, None, cx);
                            }),
                    )
                    .when(bridge_global, |this| {
                        this.child(
                            Button::new("about-bridge-remove")
                                .small()
                                .outline()
                                .label("Remove bridge from pi")
                                .on_click({
                                    let me = me.clone();
                                    move |_, window, cx| {
                                        window.close_dialog(cx);
                                        let _ = me.update(cx, |app, cx| {
                                            app.action(UiAction::RemoveBridge, window, cx)
                                        });
                                    }
                                }),
                        )
                    })
                    .when(!bridge_global, |this| {
                        this.child(
                            Button::new("about-bridge-install")
                                .small()
                                .outline()
                                .label("Install bridge into pi")
                                .on_click({
                                    let me = me.clone();
                                    move |_, window, cx| {
                                        window.close_dialog(cx);
                                        let _ = me.update(cx, |app, cx| {
                                            app.action(UiAction::InstallBridge, window, cx)
                                        });
                                    }
                                }),
                        )
                    })
                    .child(
                        Button::new("about-reconnect")
                            .small()
                            .outline()
                            .icon(IconName::RefreshCw)
                            .label("Reconnect")
                            .on_click({
                                let me = me.clone();
                                move |_, window, cx| {
                                    let _ = me.update(cx, |app, cx| app.reconnect(window, cx));
                                }
                            }),
                    ),
            );
            dialog.title("pi runtime").w(px(520.)).child(rows).footer(
                DialogFooter::new()
                    .gap_2()
                    .child(DialogClose::new().child(Button::new("about-close").label("Close"))),
            )
        });
    }

    pub(super) fn open_model_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let models = self.models.clone();
        let current = self.status.model.clone();
        let theme = cx.theme().clone();
        window.open_dialog(cx, move |dialog, _window, _cx| {
            let mut rows: Vec<AnyElement> = Vec::new();
            for info in &models {
                let selected = current
                    .as_ref()
                    .map(|c| c.provider == info.provider && c.id == info.id)
                    .unwrap_or(false);
                let row_provider = info.provider.clone();
                let row_id = info.id.clone();
                let caption = if info.provider.is_empty() {
                    format!(
                        "{} in · {} out · {} ctx",
                        format_cost(info.cost_in),
                        format_cost(info.cost_out),
                        format_tokens(info.context_window)
                    )
                } else {
                    format!(
                        "{} · {} in · {} out · {} ctx",
                        info.provider,
                        format_cost(info.cost_in),
                        format_cost(info.cost_out),
                        format_tokens(info.context_window)
                    )
                };
                let name_color = if selected {
                    theme.primary
                } else {
                    theme.foreground
                };
                rows.push(
                    v_flex()
                        .id(ElementId::Name(
                            format!("model-row-{}-{}", info.provider, info.id).into(),
                        ))
                        .w_full()
                        .gap_0p5()
                        .px_2()
                        .py_1p5()
                        .rounded_md()
                        .cursor_pointer()
                        .when(selected, |this| this.bg(theme.primary.opacity(0.1)))
                        .hover(|this| this.bg(theme.muted.opacity(0.7)))
                        .child(
                            h_flex()
                                .w_full()
                                .justify_between()
                                .items_center()
                                .child(
                                    div()
                                        .text_sm()
                                        .font_medium()
                                        .text_color(name_color)
                                        .child(info.name.clone()),
                                )
                                .when(selected, |this| {
                                    this.child(
                                        Icon::new(IconName::Check)
                                            .xsmall()
                                            .text_color(theme.primary),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(caption),
                        )
                        .on_click(move |_, window, cx| {
                            rpc::client(cx).request(
                                "set_model",
                                json!({ "provider": row_provider, "modelId": row_id }),
                            );
                            window.close_dialog(cx);
                        })
                        .into_any_element(),
                );
            }
            let body: AnyElement = if rows.is_empty() {
                div()
                    .py_4()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child("No models reported by the agent")
                    .into_any_element()
            } else {
                div()
                    .id("model-rows")
                    .max_h(px(460.))
                    .overflow_y_scroll()
                    .child(v_flex().gap_0p5().children(rows))
                    .into_any_element()
            };
            dialog.title("Select model").w(px(560.)).child(body)
        });
    }

    pub(super) fn open_thinking_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let levels = if self.thinking_levels.is_empty() {
            vec![
                "off".to_string(),
                "low".to_string(),
                "medium".to_string(),
                "high".to_string(),
            ]
        } else {
            self.thinking_levels.clone()
        };
        let current = self.status.thinking_level.clone();
        let theme = cx.theme().clone();
        window.open_dialog(cx, move |dialog, _window, _cx| {
            let mut rows: Vec<AnyElement> = Vec::new();
            for level in &levels {
                let value = level.clone();
                let selected = *level == current;
                let color = if selected {
                    theme.primary
                } else {
                    theme.foreground
                };
                rows.push(
                    h_flex()
                        .id(ElementId::Name(format!("thinking-row-{level}").into()))
                        .w_full()
                        .justify_between()
                        .items_center()
                        .px_2()
                        .h(px(32.))
                        .rounded_md()
                        .cursor_pointer()
                        .when(selected, |this| this.bg(theme.primary.opacity(0.1)))
                        .hover(|this| this.bg(theme.muted.opacity(0.7)))
                        .child(div().text_sm().text_color(color).child(level.clone()))
                        .when(selected, |this| {
                            this.child(
                                Icon::new(IconName::Check)
                                    .xsmall()
                                    .text_color(theme.primary),
                            )
                        })
                        .on_click(move |_, window, cx| {
                            rpc::client(cx)
                                .request("set_thinking_level", json!({ "level": value }));
                            window.close_dialog(cx);
                        })
                        .into_any_element(),
                );
            }
            dialog
                .title("Thinking level")
                .w(px(320.))
                .child(v_flex().gap_0p5().children(rows))
        });
    }

    pub(super) fn open_compact_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = self.compact_input.clone();
        input.update(cx, |state, cx| state.set_value("", window, cx));
        let first_focus = Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            let field = input.clone();
            let run = input.clone();
            if first_focus.replace(false) {
                field.update(cx, |state, cx| state.focus(window, cx));
            }
            dialog
                .title("Compact session")
                .w(px(520.))
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child("Replace the transcript with a summary. Optionally steer what it keeps."),
                )
                .child(Textarea::new(&field).h(px(96.)))
                .footer(
                    DialogFooter::new()
                        .gap_2()
                        .child(DialogClose::new().child(
                            Button::new("compact-cancel").outline().label("Cancel"),
                        ))
                        .child(DialogAction::new().child(
                            Button::new("compact-run")
                                .primary()
                                .label("Compact")
                                .on_click(move |_, window, cx| {
                                    let instructions =
                                        run.read(cx).value().trim().to_string();
                                    let mut params = json!({});
                                    if !instructions.is_empty() {
                                        params["customInstructions"] = json!(instructions);
                                    }
                                    rpc::client(cx).request("compact", params);
                                    window.close_dialog(cx);
                                }),
                        )),
                )
        });
    }

    pub(super) fn open_bash_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = self.bash_input.clone();
        input.update(cx, |state, cx| state.set_value("", window, cx));
        let first_focus = Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            let field = input.clone();
            let run = input.clone();
            let run_hidden = input.clone();
            if first_focus.replace(false) {
                field.update(cx, |state, cx| state.focus(window, cx));
            }
            dialog
                .title("Run shell command")
                .w(px(560.))
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child("Output is added to the model context unless you hide it."),
                )
                .child(Textarea::new(&field).h(px(72.)))
                .footer(
                    DialogFooter::new()
                        .gap_2()
                        .child(DialogClose::new().child(
                            Button::new("bash-cancel").outline().label("Cancel"),
                        ))
                        .child(DialogAction::new().child(
                            Button::new("bash-run-hidden")
                                .outline()
                                .label("Run hidden")
                                .on_click(move |_, window, cx| {
                                    let command = run_hidden.read(cx).value().trim().to_string();
                                    if !command.is_empty() {
                                        rpc::client(cx).request(
                                            "bash",
                                            json!({ "command": command, "excludeFromContext": true }),
                                        );
                                    }
                                    window.close_dialog(cx);
                                }),
                        ))
                        .child(DialogAction::new().child(
                            Button::new("bash-run").primary().label("Run").on_click(
                                move |_, window, cx| {
                                    let command = run.read(cx).value().trim().to_string();
                                    if !command.is_empty() {
                                        rpc::client(cx)
                                            .request("bash", json!({ "command": command }));
                                    }
                                    window.close_dialog(cx);
                                },
                            ),
                        )),
                )
        });
    }

    pub(super) fn open_attach_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = self.path_input.clone();
        input.update(cx, |state, cx| state.set_value("", window, cx));
        let me = self.me.clone();
        let first_focus = Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            let field = input.clone();
            let add = input.clone();
            let me = me.clone();
            if first_focus.replace(false) {
                field.update(cx, |state, cx| state.focus(window, cx));
            }
            dialog
                .title("Attach image")
                .w(px(520.))
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child("Path to a PNG, JPEG, GIF or WebP file."),
                )
                .child(Input::new(&field).cleanable(true))
                .footer(
                    DialogFooter::new()
                        .gap_2()
                        .child(
                            DialogClose::new()
                                .child(Button::new("attach-cancel").outline().label("Cancel")),
                        )
                        .child(
                            DialogAction::new().child(
                                Button::new("attach-add")
                                    .primary()
                                    .label("Attach")
                                    .on_click(move |_, window, cx| {
                                        let path = add.read(cx).value().trim().to_string();
                                        let loaded = load_image(&path);
                                        let _ = me.update(cx, |app, cx| {
                                            match loaded {
                                                Ok((mime, data)) => {
                                                    app.pending_images.push((path, mime, data));
                                                    app.banner = Some("Image attached".into());
                                                }
                                                Err(error) => app.banner = Some(error),
                                            }
                                            cx.notify();
                                        });
                                        window.close_dialog(cx);
                                    }),
                            ),
                        ),
                )
        });
    }

    pub(super) fn open_rename_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let current = self.status.session_name.clone();
        let input = self.name_input.clone();
        input.update(cx, |state, cx| {
            state.set_value(current.clone(), window, cx);
            // Prefilled text is a starting point for editing, so leave the caret
            // after the last character instead of at the start of the line.
            let end = current.chars().count() as u32;
            state.set_cursor_position(Position::new(0, end), window, cx);
        });
        let me = self.me.clone();
        let first_focus = Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            let field = input.clone();
            let save = input.clone();
            let me = me.clone();
            if first_focus.replace(false) {
                field.update(cx, |state, cx| state.focus(window, cx));
            }
            dialog
                .title("Rename session")
                .w(px(460.))
                .child(Input::new(&field).cleanable(true))
                .footer(
                    DialogFooter::new()
                        .gap_2()
                        .child(
                            DialogClose::new()
                                .child(Button::new("rename-cancel").outline().label("Cancel")),
                        )
                        .child(DialogAction::new().child(
                            Button::new("rename-save").primary().label("Save").on_click(
                                move |_, window, cx| {
                                    let name = save.read(cx).value().trim().to_string();
                                    let _ = me.update(cx, |app, cx| {
                                        if name.is_empty() {
                                            app.banner =
                                                Some("Session name cannot be empty".into());
                                        } else {
                                            // pi echoes no name; the header follows
                                            // `get_state`/`session_info_changed`, so
                                            // nothing is shown before pi confirms.
                                            let id = rpc::client(cx).request(
                                                "set_session_name",
                                                json!({ "name": name }),
                                            );
                                            app.rename_request.issue(&id);
                                        }
                                        cx.notify();
                                    });
                                    window.close_dialog(cx);
                                },
                            ),
                        )),
                )
        });
    }

    pub(super) fn open_export_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let default = model::default_export_path(&self.cwd, &self.status.session_id);
        let field = self.export_input.clone();
        field.update(cx, |state, cx| {
            state.set_value(default.clone(), window, cx);
            let end = default.chars().count() as u32;
            state.set_cursor_position(Position::new(0, end), window, cx);
        });
        let me = self.me.clone();
        let first_focus = Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            if first_focus.replace(false) {
                field.update(cx, |state, cx| state.focus(window, cx));
            }
            let path = field.read(cx).value().trim().to_string();
            let problem = model::export_path_problem(&path);
            let hint: AnyElement = match &problem {
                Some(problem) => div()
                    .text_xs()
                    .text_color(cx.theme().danger)
                    .child(problem.clone())
                    .into_any_element(),
                None => div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(format!("pi writes this file · {path}"))
                    .into_any_element(),
            };
            let submit_path = path.clone();
            let submit_me = me.clone();
            dialog
                .title("Export transcript")
                .w(px(560.))
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child("pi renders the HTML; pi-gpui only picks where it goes."),
                )
                .child(Input::new(&field).cleanable(true))
                .child(hint)
                .footer(
                    DialogFooter::new()
                        .gap_2()
                        .child(
                            DialogClose::new()
                                .child(Button::new("export-cancel").outline().label("Cancel")),
                        )
                        .child(
                            DialogAction::new().child(
                                Button::new("export-run")
                                    .primary()
                                    .label("Export")
                                    .on_click(move |_, window, cx| {
                                        let target = submit_path.clone();
                                        let me = submit_me.clone();
                                        let _ = me.update(cx, |app, cx| {
                                            if let Some(problem) =
                                                model::export_path_problem(&target)
                                            {
                                                // Keep the dialog open so the path can be fixed.
                                                app.warn_banner(problem);
                                                cx.notify();
                                                return;
                                            }
                                            rpc::client(cx).request(
                                                "export_html",
                                                json!({ "outputPath": target }),
                                            );
                                            app.say("Exporting transcript…");
                                        });
                                        window.close_dialog(cx);
                                    }),
                            ),
                        ),
                )
        });
    }

    /// A new session, optionally seeded from an existing session's transcript.
    /// pi owns the fork: it receives `new_session.parentSession` and loads the
    /// file itself. The path is typed because no RPC lists sessions.
    pub(super) fn open_new_session_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = self.path_input.clone();
        input.update(cx, |state, cx| state.set_value("", window, cx));
        let me = self.me.clone();
        let first_focus = Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            let field = input.clone();
            let open = input.clone();
            let me = me.clone();
            if first_focus.replace(false) {
                field.update(cx, |state, cx| state.focus(window, cx));
            }
            dialog
                .title("New session")
                .w(px(560.))
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(
                            "Leave the path empty for an empty session, or name a session \
                             JSONL file to continue from it.",
                        ),
                )
                .child(Input::new(&field).cleanable(true))
                .footer(
                    DialogFooter::new()
                        .gap_2()
                        .child(
                            DialogClose::new()
                                .child(Button::new("new-cancel").outline().label("Cancel")),
                        )
                        .child(
                            Button::new("new-blank")
                                .outline()
                                .label("Start empty")
                                .on_click({
                                    let me = me.clone();
                                    move |_, window, cx| {
                                        let _ = me.update(cx, |app, cx| {
                                            app.begin_session_switch();
                                            rpc::client(cx).request("new_session", json!({}));
                                        });
                                        window.close_dialog(cx);
                                    }
                                }),
                        )
                        .child(
                            DialogAction::new().child(
                                Button::new("new-start")
                                    .primary()
                                    .label("Continue")
                                    .on_click(move |_, window, cx| {
                                        let path = open.read(cx).value().trim().to_string();
                                        let _ = me.update(cx, |app, cx| {
                                            if path.is_empty() {
                                                app.banner =
                                                    Some("Session path is required".into());
                                            } else {
                                                app.begin_session_switch();
                                                rpc::client(cx).request(
                                                    "new_session",
                                                    json!({ "parentSession": path }),
                                                );
                                            }
                                            cx.notify();
                                        });
                                        window.close_dialog(cx);
                                    }),
                            ),
                        ),
                )
        });
    }

    pub(super) fn open_switch_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = self.path_input.clone();
        input.update(cx, |state, cx| state.set_value("", window, cx));
        let me = self.me.clone();
        let first_focus = Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            let field = input.clone();
            let open = input.clone();
            let me = me.clone();
            if first_focus.replace(false) {
                field.update(cx, |state, cx| state.focus(window, cx));
            }
            dialog
                .title("Switch session")
                .w(px(560.))
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child("Path to a session JSONL file (absolute or relative)."),
                )
                .child(Input::new(&field).cleanable(true))
                .footer(
                    DialogFooter::new()
                        .gap_2()
                        .child(
                            DialogClose::new()
                                .child(Button::new("switch-cancel").outline().label("Cancel")),
                        )
                        .child(DialogAction::new().child(
                            Button::new("switch-open").primary().label("Open").on_click(
                                move |_, window, cx| {
                                    let path = open.read(cx).value().trim().to_string();
                                    let _ = me.update(cx, |app, cx| {
                                        if path.is_empty() {
                                            app.banner = Some("Session path is required".into());
                                        } else {
                                            app.switch_session_to(&path, cx);
                                        }
                                        cx.notify();
                                    });
                                    window.close_dialog(cx);
                                },
                            ),
                        )),
                )
        });
    }

    pub(super) fn open_fork_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let me = self.me.clone();
        window.open_dialog(cx, move |dialog, _window, cx| {
            // `get_fork_messages` is answered after the dialog opens, so the
            // list has to be read per frame instead of captured here.
            let points = me
                .upgrade()
                .map(|app| app.read(cx).fork_points.clone())
                .unwrap_or_default();
            let rows: Vec<Button> = points
                .iter()
                .rev()
                .take(40)
                .map(|point| {
                    let entry = point.entry_id.clone();
                    let label = truncate(&point.text, 90);
                    let me = me.clone();
                    Button::new(format!("fork-{}", entry))
                        .ghost()
                        .small()
                        .w_full()
                        .label(if label.is_empty() {
                            "(empty message)".to_string()
                        } else {
                            label
                        })
                        .on_click(move |_, window, cx| {
                            let _ = me.update(cx, |app, cx| {
                                app.begin_session_switch();
                                rpc::client(cx).request("fork", json!({ "entryId": entry }));
                            });
                            window.close_dialog(cx);
                        })
                })
                .collect();
            let body: AnyElement = if rows.is_empty() {
                div()
                    .p_2()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child("No user messages in this session yet.")
                    .into_any_element()
            } else {
                v_flex().gap_0p5().children(rows).into_any_element()
            };
            dialog.title("Fork from a message").w(px(560.)).child(
                div()
                    .id("fork-rows")
                    .max_h(px(440.))
                    .overflow_y_scroll()
                    .child(body),
            )
        });
    }
}
