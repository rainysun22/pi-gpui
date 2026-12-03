//! Every modal surface: model/thinking pickers, compaction, bash, attachments,
//! session rename/switch/fork, stats, skills and the runtime/about dialog.

use super::platform::load_image;
use super::util::*;
use super::*;
use gpui_kit::component::input::Position;

impl PiApp {
    // ------------------------------------------------------------ dialogs

    /// Re-send the most recent user message.
    pub(super) fn retry_last(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.status.streaming {
            self.warn_banner("pi is still working — stop it first");
            cx.notify();
            return;
        }
        let text = self
            .conv
            .messages
            .iter()
            .rev()
            .find(|m| m.role == Role::User)
            .map(|m| m.text())
            .unwrap_or_default();
        if text.trim().is_empty() {
            self.warn_banner("Nothing to retry yet");
            cx.notify();
            return;
        }
        self.status.streaming = true;
        self.activity = "Retrying".into();
        let rollback = super::transport::PromptRollback {
            text: text.clone(),
            images: Vec::new(),
            was_streaming: false,
        };
        let id = rpc::client(cx).request("prompt", json!({ "message": text }));
        self.pending.insert(id, rollback);
        cx.notify();
    }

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

    /// Read-only view of the pi installation, packages and skills.
    pub(super) fn open_skill_dialog(
        &mut self,
        name: String,
        path: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let doc = model::skill_doc(&path);
        let title = format!("{name}  ·  {path}");
        window.open_dialog(cx, move |dialog, _, _| {
            dialog
                .title(title.clone())
                .w(px(760.))
                .child(
                    div()
                        .id("skill-doc")
                        .max_h(px(560.))
                        .overflow_y_scroll()
                        .child(
                            TextView::markdown("skill-doc-md", doc.clone())
                                .selectable(true)
                                .scrollable(false),
                        ),
                )
                .footer(DialogFooter::new().gap_2().child(
                    DialogClose::new().child(Button::new("skill-close").label("Close").outline()),
                ))
        });
    }

    /// Skills pi reports for this workspace. `get_commands` is the authority —
    /// it has already applied pi's discovery rules (project dirs, user dirs,
    /// package skills) — so the on-disk scan is only a fallback for the window
    /// before pi answers, or when it is not running.
    pub(super) fn skills(&self) -> Vec<model::SkillRef> {
        let reported: Vec<model::SkillRef> = self
            .commands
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
            .collect();
        if reported.is_empty() {
            model::scan_skills(&self.cwd)
        } else {
            reported
        }
    }

    pub(super) fn open_about_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let info = model::runtime_info(&self.cwd);
        let skills = self.skills();
        let session_id = self.status.session_id.clone();
        let disconnected = self.disconnected;
        let me = self.me.clone();
        window.open_dialog(cx, move |dialog, _, cx| {
            let theme = cx.theme().clone();
            let mut rows = v_flex().gap_1();
            rows = rows
                .child(field_row(&theme, "pi version", info.version.clone()))
                .child(field_row(
                    &theme,
                    "Default",
                    format!("{} / {}", info.provider, info.model),
                ))
                .child(field_row(
                    &theme,
                    "Thinking",
                    format!("{} · steering {}", info.thinking, info.steering_mode),
                ))
                .child(field_row(&theme, "Session", session_id.clone()))
                .child(field_row(
                    &theme,
                    "Connected",
                    if disconnected {
                        "no — pi exited".to_string()
                    } else {
                        "yes".to_string()
                    },
                ))
                .child(field_row(
                    &theme,
                    "Install",
                    truncate(&info.install_dir, 60),
                ))
                .child(field_row(
                    &theme,
                    "Settings",
                    truncate(&info.settings_path, 60),
                ))
                .child(divider(&theme));
            rows = rows.child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(format!("PACKAGES ({})", info.packages.len())),
            );
            for package in &info.packages {
                rows = rows.child(
                    div()
                        .text_xs()
                        .font_family(theme.mono_font_family.clone())
                        .child(package.clone()),
                );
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
                        .child("none found"),
                );
            }
            for skill in &skills {
                let name = skill.name.clone();
                let path = skill.path.clone();
                let label = format!("{}  ·  {}", skill.name, skill.scope);
                let me_open = me.clone();
                rows = rows.child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_xs()
                                .child(label.clone()),
                        )
                        .child(
                            Button::new(format!("skill-{name}"))
                                .ghost()
                                .xsmall()
                                .label("view")
                                .on_click(move |_: &ClickEvent, window, cx| {
                                    window.close_dialog(cx);
                                    let name = name.clone();
                                    let path = path.clone();
                                    let _ = me_open.update(cx, |app, cx| {
                                        app.open_skill_dialog(name, path, window, cx)
                                    });
                                }),
                        ),
                );
            }
            if !info.providers.is_empty() {
                rows = rows.child(
                    div()
                        .pt_1()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(format!("PROVIDERS ({})", info.providers.len())),
                );
                for (id, kind, models) in &info.providers {
                    rows = rows.child(field_row(&theme, id, format!("{kind} · {models} models")));
                }
            }
            rows = rows.child(
                div()
                    .pt_1()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(format!("MCP SERVERS ({})", info.mcp_servers.len())),
            );
            if info.mcp_servers.is_empty() {
                rows = rows.child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child("none configured"),
                );
            }
            for server in &info.mcp_servers {
                rows = rows.child(field_row(&theme, "server", server.clone()));
            }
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
                                            rpc::client(cx).request(
                                                "set_session_name",
                                                json!({ "name": name }),
                                            );
                                            app.status.session_name = name;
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

    /// A new session seeded from an existing one: pi receives
    /// `new_session.parentSession` and does the forking itself.
    pub(super) fn open_new_session_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut options: Vec<(String, String)> = vec![(String::new(), "Blank session".to_string())];
        for project in &self.projects {
            for session in &project.sessions {
                if session.path.is_empty() {
                    continue;
                }
                if options.iter().any(|(path, _)| path == &session.path) {
                    continue;
                }
                let title = if session.title.is_empty() {
                    "untitled".to_string()
                } else {
                    truncate(&session.title, 52)
                };
                options.push((
                    session.path.clone(),
                    format!("{} · {}", project.label, title),
                ));
            }
        }
        let me = self.me.clone();
        window.open_dialog(cx, move |dialog, _window, cx| {
            let rows: Vec<Button> = options
                .iter()
                .map(|(path, label)| {
                    let parent = path.clone();
                    let me = me.clone();
                    Button::new(if parent.is_empty() {
                        "new-blank-session".to_string()
                    } else {
                        format!("new-from-{parent}")
                    })
                    .ghost()
                    .small()
                    .w_full()
                    .label(label.clone())
                    .on_click(move |_, window, cx| {
                        let parent = parent.clone();
                        let _ = me.update(cx, |app, cx| {
                            app.begin_session_switch();
                            let params = if parent.is_empty() {
                                json!({})
                            } else {
                                json!({ "parentSession": parent })
                            };
                            rpc::client(cx).request("new_session", params);
                        });
                        window.close_dialog(cx);
                    })
                })
                .collect();
            dialog
                .title("New session")
                .w(px(620.))
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child("Continue from an earlier session, or start empty."),
                )
                .child(
                    div()
                        .id("new-session-rows")
                        .v_flex()
                        .gap_1()
                        .max_h(px(420.))
                        .overflow_y_scroll()
                        .children(rows),
                )
                .footer(DialogFooter::new().child(
                    DialogClose::new().child(Button::new("new-cancel").outline().label("Close")),
                ))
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
                                            app.begin_session_switch();
                                            rpc::client(cx).request(
                                                "switch_session",
                                                json!({ "sessionPath": path }),
                                            );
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
