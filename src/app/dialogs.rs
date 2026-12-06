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

    /// Settings, in two separate areas: pi's own configuration, read straight
    /// from pi's files and never merged into a "runtime value", and GPUI's own
    /// preferences, which we store ourselves.
    pub(super) fn open_settings_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let skills = self.skills();
        let status = self.status.clone();
        let stats = self.stats.clone();
        let disconnected = self.disconnected;
        let cwd = self.cwd.clone();
        let session_cwd = self.session_workdir();
        let program = self.client.program().to_string();
        let version = self.pi_version.clone();
        let config = self.pi_config.clone();
        let prefs = self.prefs.clone();
        let sessions = self.sessions.len();
        let skipped = self.index_diagnostics.len();
        let files = self.index_files;
        let model_count = self.models.len();
        let thinking_count = self.thinking_levels.len();
        let steering_pending = self.steering_request.pending();
        let follow_up_pending = self.follow_up_request.pending();
        let setting = |key: &str| -> Option<String> {
            let value = config.as_ref()?.global.as_ref()?.value()?.get(key)?;
            Some(match value {
                serde_json::Value::String(text) => text.clone(),
                other => other.to_string(),
            })
        };
        let default_model = setting("defaultModel")
            .map(|model| match setting("defaultProvider") {
                Some(provider) => format!("{model} · {provider}"),
                None => model,
            })
            .unwrap_or_else(|| "not set in settings.json".to_string());
        let default_thinking = setting("defaultThinkingLevel")
            .unwrap_or_else(|| "not set in settings.json".to_string());
        let me = self.me.clone();
        window.open_dialog(cx, move |dialog, _, cx| {
            let theme = cx.theme().clone();
            let mut rows = v_flex().gap_1();

            // --------------------------------------------------- model
            // `/model`, `/thinking`, `/login`, `/logout` and `/scoped-models`
            // all describe one thing — which model pi runs and with what
            // credentials — so they live together, here.
            rows = rows.child(section(&theme, "MODEL"));
            let in_use = status
                .model
                .as_ref()
                .map(|info| {
                    if info.provider.is_empty() {
                        info.name.clone()
                    } else {
                        format!("{} · {}", info.name, info.provider)
                    }
                })
                .unwrap_or_else(|| "pi has not reported a model".to_string());
            rows = rows
                .child(field_row(&theme, "In use", in_use))
                .child(field_row(
                    &theme,
                    "Thinking",
                    if status.thinking_level.is_empty() {
                        "default".to_string()
                    } else {
                        status.thinking_level.clone()
                    },
                ))
                .child(field_row(&theme, "Default model", default_model.clone()))
                .child(field_row(&theme, "Default thinking", default_thinking.clone()))
                .child(field_row(
                    &theme,
                    "Available",
                    format!("{model_count} model(s) · {thinking_count} thinking level(s)"),
                ))
                .child(note(
                    &theme,
                    "Signing in, signing out and the Ctrl+P cycle set live in pi's own store: use /login, /logout and /scoped-models in pi's TUI. This client only switches the model and the level, over the RPC.",
                ));

            // ------------------------------------------------ behaviour
            rows = rows.child(section(&theme, "BEHAVIOUR (SENT TO PI)"));
            rows = rows
                .child(
                    Switch::new("settings-auto-compaction")
                        .checked(status.auto_compaction)
                        .label(format!(
                            "Auto-compaction · {}",
                            if status.auto_compaction { "on" } else { "off" }
                        ))
                        .on_change(|checked, _, cx| {
                            rpc::client(cx).request(
                                "set_auto_compaction",
                                json!({ "enabled": *checked }),
                            );
                        }),
                )
                .child(
                    Switch::new("settings-auto-retry")
                        .checked(status.auto_retry)
                        .label(format!(
                            "Auto-retry · {}",
                            if status.auto_retry { "on" } else { "off" }
                        ))
                        .on_change(|checked, _, cx| {
                            rpc::client(cx).request(
                                "set_auto_retry",
                                json!({ "enabled": *checked }),
                            );
                        }),
                )
                .child(
                    h_flex()
                        .gap_2()
                        .pt_1()
                        .child(
                            Button::new("settings-steering")
                                .small()
                                .outline()
                                .loading(steering_pending)
                                .label(format!(
                                    "Steer: {}",
                                    dash(&status.steering_mode)
                                ))
                                .on_click({
                                    let me = me.clone();
                                    move |_, _, cx| {
                                        let _ = me.update(cx, |app, cx| {
                                            app.toggle_steering_mode(cx)
                                        });
                                    }
                                }),
                        )
                        .child(
                            Button::new("settings-follow-up")
                                .small()
                                .outline()
                                .loading(follow_up_pending)
                                .label(format!(
                                    "Queue: {}",
                                    dash(&status.follow_up_mode)
                                ))
                                .on_click({
                                    let me = me.clone();
                                    move |_, _, cx| {
                                        let _ = me.update(cx, |app, cx| {
                                            app.toggle_follow_up_mode(cx)
                                        });
                                    }
                                }),
                        ),
                );

            rows = rows.child(section(&theme, "THIS CLIENT"));
            rows = rows
                .child(field_row(&theme, "Launch cwd", cwd.clone()))
                .child(field_row(
                    &theme,
                    "Session cwd",
                    if session_cwd == "unknown" {
                        "unknown (pi did not report one)".to_string()
                    } else {
                        session_cwd.clone()
                    },
                ))
                .child(field_row(&theme, "pi program", program.clone()))
                .child(field_row(
                    &theme,
                    "Pi version",
                    version.clone().unwrap_or_else(|| "not reported".to_string()),
                ))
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
                    "Connections",
                    if disconnected {
                        "pi exited".to_string()
                    } else {
                        "connected".to_string()
                    },
                ));
            if stats.context_window > 0 {
                rows = rows.child(field_row(
                    &theme,
                    "Context",
                    format!(
                        "{:.0}% of {}",
                        stats.percent(),
                        format_tokens(stats.context_window)
                    ),
                ));
            }

            match &config {
                None => {
                    rows = rows.child(note(
                        &theme,
                        "pi's files have not been read yet (first scan still running).",
                    ));
                }
                Some(config) => {
                    rows = rows.child(field_row(
                        &theme,
                        "Agent dir",
                        config.agent.display().to_string(),
                    ));
                    rows = rows.child(field_row(
                        &theme,
                        "Session store",
                        format!("{} · {files} file(s), {sessions} indexed", config.sessions.display()),
                    ));
                    if skipped > 0 {
                        rows = rows.child(note(
                            &theme,
                            &format!("{skipped} file(s) were skipped; see the sidebar footer."),
                        ));
                    }

                    // ------------------------------------------------- trust
                    rows = rows.child(section(&theme, "PROJECT TRUST (READ-ONLY)"));
                    if let Some(trust) = &config.trust {
                        rows = rows.child(field_row(
                            &theme,
                            "Decision",
                            format!("{} — {}", trust.label(), trust.detail()),
                        ));
                    }
                    rows = rows.child(field_row(
                        &theme,
                        "Store",
                        config
                            .agent
                            .join("trust.json")
                            .display()
                            .to_string(),
                    ));
                    if let Some(approval) = config.approval {
                        rows = rows.child(field_row(
                            &theme,
                            "This launch",
                            if approval {
                                "--approve (one run only — not saved)".to_string()
                            } else {
                                "--no-approve (one run only)".to_string()
                            },
                        ));
                    }
                    match config.trust.as_ref().and_then(|trust| trust.trusted()) {
                        Some(false) => rows = rows.child(note_warning(
                            &theme,
                            "The project is not trusted, so pi ignores .pi/settings.json, .pi/mcp.json and project extensions/skills for this run.",
                        )),
                        None => rows = rows.child(note_warning(
                            &theme,
                            "No recorded decision. pi decides at startup; approve it with the pi TUI (/trust) rather than here.",
                        )),
                        Some(true) => {}
                    }
                    let present: Vec<String> = config
                        .resources
                        .iter()
                        .filter(|resource| resource.exists)
                        .map(|resource| resource.label.to_string())
                        .collect();
                    rows = rows.child(field_row(
                        &theme,
                        "Trust-gated",
                        if present.is_empty() {
                            "none present".to_string()
                        } else {
                            present.join(", ")
                        },
                    ));

                    // ------------------------------------------------- settings
                    let global = config.global.as_ref();
                    let project = config.project.as_ref();
                    rows = rows.child(section(&theme, "PI SETTINGS · GLOBAL (READ-ONLY)"));
                    rows = Self::append_file_rows(&theme, rows, global, 12);
                    rows = rows.child(section(&theme, "PI SETTINGS · PROJECT (READ-ONLY)"));
                    rows = Self::append_file_rows(&theme, rows, project, 8);
                    if config.trust.as_ref().and_then(|trust| trust.trusted()) != Some(true) {
                        rows = rows.child(note(
                            &theme,
                            "Project values are shown as written; pi only applies them while the project is trusted.",
                        ));
                    }

                    rows = rows.child(section(&theme, "MODELS.JSON (READ-ONLY)"));
                    let providers = config
                        .models
                        .as_ref()
                        .map(|file| file.providers())
                        .unwrap_or_default();
                    if providers.is_empty() {
                        rows = rows.child(note(&theme, "No custom providers in models.json."));
                    }
                    for provider in providers.iter().take(6) {
                        let detail = format!(
                            "{} · {} model(s)",
                            provider
                                .base_url
                                .clone()
                                .or_else(|| provider.api.clone())
                                .unwrap_or_else(|| "no endpoint".to_string()),
                            provider.models.len()
                        );
                        rows = rows.child(
                            h_flex()
                                .gap_2()
                                .child(div().text_sm().child(provider.name.clone()))
                                .child(
                                    div()
                                        .min_w_0()
                                        .truncate()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .child(detail),
                                ),
                        );
                    }
                }
            }

            // ----------------------------------------------------- gpui
            rows = rows.child(section(&theme, "GPUI SETTINGS (STORED BY THIS APP)"));
            rows = rows.child(field_row(
                &theme,
                "Theme",
                if prefs.dark() {
                    "dark".to_string()
                } else {
                    "light".to_string()
                },
            ));
            rows = rows.child(field_row(
                &theme,
                "Text size",
                format!(
                    "{:.0}px · mono {:.0}px",
                    prefs.font_size, prefs.mono_font_size
                ),
            ));
            rows = rows.child(field_row(
                &theme,
                "Panels",
                format!(
                    "sidebar {} · inspector {}",
                    if prefs.show_sidebar { "on" } else { "off" },
                    if prefs.show_inspector { "on" } else { "off" }
                ),
            ));
            rows = rows.child(field_row(
                &theme,
                "Config file",
                model::path()
                    .map(|path| path.display().to_string())
                    .unwrap_or_else(|| "no config directory".to_string()),
            ));
            let mut prefs_buttons = h_flex().pt_1().gap_2();
            prefs_buttons = prefs_buttons.child(
                Button::new("prefs-theme")
                    .small()
                    .outline()
                    .icon(if prefs.dark() {
                        IconName::Sun
                    } else {
                        IconName::Moon
                    })
                    .label(if prefs.dark() { "Light theme" } else { "Dark theme" })
                    .on_click({
                        let me = me.clone();
                        move |_, window, cx| {
                            window.close_dialog(cx);
                            let _ = me.update(cx, |app, cx| {
                                app.prefs.theme = if app.prefs.dark() {
                                    "light".to_string()
                                } else {
                                    "dark".to_string()
                                };
                                app.save_prefs(cx);
                                app.open_settings_dialog(window, cx);
                            });
                        }
                    }),
            );
            for (label, delta) in [("Smaller", -1.0_f32), ("Larger", 1.0_f32)] {
                let id = format!("prefs-size-{label}");
                prefs_buttons = prefs_buttons.child(
                    Button::new(id)
                        .small()
                        .outline()
                        .label(label)
                        .on_click({
                            let me = me.clone();
                            move |_, window, cx| {
                                window.close_dialog(cx);
                                let _ = me.update(cx, |app, cx| {
                                    app.prefs.font_size =
                                        (app.prefs.font_size + delta).clamp(11.0, 22.0);
                                    app.prefs.mono_font_size =
                                        (app.prefs.mono_font_size + delta).clamp(10.0, 20.0);
                                    app.save_prefs(cx);
                                    app.open_settings_dialog(window, cx);
                                });
                            }
                        }),
                );
            }
            for (label, key) in [("Toggle sidebar", "sidebar"), ("Toggle inspector", "inspector")] {
                let id = format!("prefs-panel-{key}");
                prefs_buttons = prefs_buttons.child(
                    Button::new(id)
                        .small()
                        .outline()
                        .label(label)
                        .on_click({
                            let me = me.clone();
                            move |_, window, cx| {
                                window.close_dialog(cx);
                                let _ = me.update(cx, |app, cx| {
                                    if key == "sidebar" {
                                        app.prefs.show_sidebar = !app.prefs.show_sidebar;
                                        app.show_sidebar = app.prefs.show_sidebar;
                                    } else {
                                        app.prefs.show_inspector = !app.prefs.show_inspector;
                                        app.show_inspector = app.prefs.show_inspector;
                                    }
                                    app.save_prefs(cx);
                                    app.open_settings_dialog(window, cx);
                                });
                            }
                        }),
                );
            }
            rows = rows.child(prefs_buttons);

            rows = rows.child(field_row(&theme, "Skills", skills.len().to_string()));
            for skill in skills.iter().take(10) {
                rows = rows.child(
                    h_flex()
                        .gap_2()
                        .child(div().text_sm().child(skill.name.clone()))
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(format!("{} · {}", skill.scope, skill.path)),
                        ),
                );
            }
            rows = rows.child(note(
                &theme,
                "pi's files are only read. Nothing here writes into pi's configuration, and the client never merges global and project values into a claimed runtime value.",
            ));

            dialog
                .title("Settings")
                .w(px(620.))
                .child(rows)
                .footer(
                    DialogFooter::new()
                        .gap_2()
                        .justify_between()
                        .child(
                            h_flex()
                                .gap_2()
                                .child(
                                    Button::new("settings-model")
                                        .small()
                                        .outline()
                                        .icon(IconName::Bot)
                                        .label("Model…")
                                        .on_click({
                                            let me = me.clone();
                                            move |_, window, cx| {
                                                window.close_dialog(cx);
                                                let _ = me.update(cx, |app, cx| {
                                                    app.open_model_dialog(window, cx)
                                                });
                                            }
                                        }),
                                )
                                .child(
                                    Button::new("settings-thinking")
                                        .small()
                                        .outline()
                                        .icon(IconName::Brain)
                                        .label("Thinking…")
                                        .on_click({
                                            let me = me.clone();
                                            move |_, window, cx| {
                                                window.close_dialog(cx);
                                                let _ = me.update(cx, |app, cx| {
                                                    app.open_thinking_dialog(window, cx)
                                                });
                                            }
                                        }),
                                ),
                        )
                        .child(
                            h_flex()
                                .gap_2()
                                .child(
                                    Button::new("settings-reload")
                                        .small()
                                        .outline()
                                        .icon(IconName::RefreshCw)
                                        .label("Reload files")
                                        .on_click({
                                            let me = me.clone();
                                            move |_, window, cx| {
                                                window.close_dialog(cx);
                                                let _ = me.update(cx, |app, cx| {
                                                    app.load_facts(cx);
                                                    app.open_settings_dialog(window, cx);
                                                });
                                            }
                                        }),
                                )
                                .child(
                                    Button::new("settings-reconnect")
                                        .small()
                                        .outline()
                                        .icon(IconName::RefreshCw)
                                        .label("Reconnect")
                                        .on_click({
                                            let me = me.clone();
                                            move |_, window, cx| {
                                                let _ = me
                                                    .update(cx, |app, cx| app.reconnect(window, cx));
                                            }
                                        }),
                                )
                                .child(
                                    DialogClose::new().child(
                                        Button::new("settings-close").label("Close"),
                                    ),
                                ),
                        ),
                )
        });
    }

    pub(super) fn open_workdir_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let field = self.path_input.clone();
        let cwd = self.cwd.clone();
        field.update(cx, |state, cx| state.set_value("", window, cx));
        let me = self.me.clone();
        let submit = field.clone();
        window.open_dialog(cx, move |dialog, window, cx| {
            let _ = window;
            let theme = cx.theme().clone();
            let input = Input::new(&field).cleanable(true);
            dialog
                .title("Working directory")
                .w(px(560.))
                .child(
                    v_flex()
                        .gap_2()
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(format!("pi currently runs in {cwd}. The new directory restarts pi there; its session store and project config follow.")),
                        )
                        .child(input),
                )
                .footer(
                    DialogFooter::new().gap_2().child(
                        Button::new("workdir-apply")
                            .small()
                            .primary()
                            .label("Use this directory")
                            .on_click({
                                let me = me.clone();
                                let submit = submit.clone();
                                move |_, window, cx| {
                                    let path = submit.read(cx).value().trim().to_string();
                                    if path.is_empty() {
                                        return;
                                    }
                                    window.close_dialog(cx);
                                    let _ = me.update(cx, |app, cx| {
                                        app.restart_in(&path, window, cx)
                                    });
                                }
                            }),
                    ),
                )
        });
    }

    fn append_file_rows(
        theme: &Theme,
        mut rows: Div,
        file: Option<&crate::pi_files::SettingsFile>,
        limit: usize,
    ) -> Div {
        let Some(file) = file else {
            return rows.child(note(theme, "not read"));
        };
        rows = rows.child(field_row(theme, "Path", file.path.display().to_string()));
        let rows_out = file.rows();
        if rows_out.is_empty() {
            return rows.child(note(theme, &format!("No entries ({})", file.status())));
        }
        for (key, value) in rows_out.iter().take(limit) {
            rows = rows.child(
                h_flex()
                    .gap_2()
                    .child(
                        div()
                            .w(px(190.))
                            .flex_shrink_0()
                            .truncate()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(key.clone()),
                    )
                    .child(div().min_w_0().truncate().text_sm().child(value.clone())),
            );
        }
        if rows_out.len() > limit {
            rows = rows.child(note(
                theme,
                &format!("{} more key(s) not shown", rows_out.len() - limit),
            ));
        }
        rows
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

    /// The session log as a trajectory: a lane strip of what happened, the
    /// branch structure pi reports, and every entry in session order.
    ///
    /// The dialog reads the app every time it renders, so switching the view or
    /// typing in the filter updates it without being reopened.
    pub(super) fn open_tree_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let me = self.me.clone();
        let filter = self.tree_filter.clone();
        filter.update(cx, |state, cx| state.set_value("", window, cx));

        window.open_dialog(cx, move |dialog, _window, cx| {
            let theme = cx.theme().clone();
            let Some(app) = me.upgrade() else {
                return dialog.title("Tree").w(px(940.));
            };
            let (view, entries, tree, query) = {
                let state = app.read(cx);
                (
                    state.tree_view,
                    state.entries.clone(),
                    state.tree.clone(),
                    state.tree_filter.read(cx).value().to_lowercase(),
                )
            };

            let lane_color = |lane: model::Lane| match lane {
                model::Lane::Input => theme.accent,
                model::Lane::Model => theme.success,
                model::Lane::Tool => theme.warning,
                model::Lane::Other => theme.muted_foreground,
            };

            let views = h_flex().gap_1().children(TreeView::ALL.iter().map(|candidate| {
                let picked = *candidate;
                let me = me.clone();
                Button::new(format!("tree-view-{}", picked.label()))
                    .xsmall()
                    .ghost()
                    .selected(picked == view)
                    .label(picked.label())
                    .on_click(move |_: &ClickEvent, _, cx: &mut App| {
                        let _ = me.update(cx, |app, cx| {
                            app.tree_view = picked;
                            cx.notify();
                        });
                    })
            }));

            let first_clock = entries
                .iter()
                .find(|entry| !entry.clock.is_empty())
                .map(|entry| entry.clock.clone())
                .unwrap_or_default();
            let last_clock = entries
                .iter()
                .rev()
                .find(|entry| !entry.clock.is_empty())
                .map(|entry| entry.clock.clone())
                .unwrap_or_default();

            // The track places every entry at its own timestamp, so a pause
            // shows up as a gap instead of being flattened into a list of
            // evenly spaced ticks.
            const BAND: f32 = 640.0;
            let (first, last) = entries
                .iter()
                .filter(|entry| entry.stamp_ms > 0.0)
                .fold((f64::MAX, f64::MIN), |(low, high), entry| {
                    (low.min(entry.stamp_ms), high.max(entry.stamp_ms))
                });
            let mut track: Vec<Div> = Vec::new();
            for lane in [
                model::Lane::Input,
                model::Lane::Model,
                model::Lane::Tool,
                model::Lane::Other,
            ] {
                let mut blocks: Vec<Div> = Vec::new();
                let mut count = 0usize;
                for entry in entries.iter().filter(|entry| entry.lane() == lane) {
                    if blocks.len() == 400 {
                        break;
                    }
                    count += 1;
                    let left = model::track_left(entry.stamp_ms, first, last, BAND);
                    blocks.push(
                        div()
                            .absolute()
                            .left(px(left))
                            .top(px(4.))
                            .w(px(3.))
                            .h(px(12.))
                            .rounded(px(1.))
                            .bg(lane_color(lane)),
                    );
                }
                let total = entries.iter().filter(|entry| entry.lane() == lane).count();
                track.push(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(
                            div()
                                .w(px(52.))
                                .flex_shrink_0()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(lane.label()),
                        )
                        .child(
                            div()
                                .relative()
                                .w(px(BAND))
                                .h(px(20.))
                                .children(blocks),
                        )
                        .child(
                            div()
                                .w(px(64.))
                                .flex_shrink_0()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(if total > count {
                                    format!("{count}+ / {total}")
                                } else {
                                    format!("{total} {}", if total == 1 { "entry" } else { "entries" })
                                }),
                        ),
                );
            }

            let ticks = h_flex()
                .gap_2()
                .items_center()
                .child(div().w(px(52.)).flex_shrink_0())
                .child(
                    h_flex()
                        .w(px(BAND))
                        .justify_between()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(first_clock.clone())
                        .child(if entries.is_empty() {
                            String::new()
                        } else {
                            last_clock.clone()
                        }),
                );
            let rows: Vec<model::EntryRow> = entries
                .iter()
                .filter(|row| view.wants(row))
                .filter(|row| query.is_empty() || row.haystack().contains(&query))
                .cloned()
                .collect();

            let mut list: Vec<Div> = Vec::new();
            for entry in &rows {
                let lane = lane_color(entry.lane());
                list.push(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .py_0p5()
                        .text_xs()
                        .child(
                            div()
                                .w(px(58.))
                                .flex_shrink_0()
                                .font_family(theme.mono_font_family.clone())
                                .text_color(theme.muted_foreground)
                                .child(if entry.clock.is_empty() {
                                    "--:--:--".to_string()
                                } else {
                                    entry.clock.clone()
                                }),
                        )
                        .child(div().w(px(7.)).h(px(7.)).rounded_full().bg(lane))
                        .child(
                            div()
                                .w(px(96.))
                                .flex_shrink_0()
                                .truncate()
                                .font_family(theme.mono_font_family.clone())
                                .text_color(if entry.lane() == model::Lane::Tool {
                                    theme.warning
                                } else {
                                    theme.foreground
                                })
                                .child(if entry.tool.is_empty() {
                                    entry.kind.clone()
                                } else {
                                    entry.tool.clone()
                                }),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_color(theme.foreground)
                                .child(truncate(&entry.preview, 130)),
                        ),
                );
            }
            if list.is_empty() {
                list.push(
                    div()
                        .p_2()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(if entries.is_empty() {
                            "pi has not reported any session entries yet."
                        } else {
                            "No entries match this view and filter."
                        }),
                );
            }

            let mut branches: Vec<Div> = Vec::new();
            for entry in &tree {
                branches.push(
                    h_flex()
                        .gap_1()
                        .items_center()
                        .py_0p5()
                        .pl(px(8.0 * entry.depth as f32))
                        .text_xs()
                        .child(
                            div()
                                .text_color(theme.muted_foreground)
                                .child(entry_icon(&entry.kind)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_color(if entry.depth == 0 {
                                    theme.foreground
                                } else {
                                    theme.muted_foreground
                                })
                                .child(truncate(&entry.label, 42)),
                        )
                        .when(entry.depth == 0, |this| {
                            this.child(
                                div()
                                    .flex_shrink_0()
                                    .font_family(theme.mono_font_family.clone())
                                    .text_color(theme.muted_foreground)
                                    .child(truncate(&entry.id, 8)),
                            )
                        }),
                );
            }
            if branches.is_empty() {
                branches.push(
                    div()
                        .p_2()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child("pi has not reported a branch yet."),
                );
            }

            let summary = format!(
                "{} of {} entries · {} in the branch",
                rows.len(),
                entries.len(),
                tree.len()
            );

            dialog
                .title("Tree")
                .w(px(940.))
                .child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .justify_between()
                        .child(views)
                        .child(div().w(px(260.)).child(Input::new(&filter))),
                )
                .child(
                    div()
                        .p_2()
                        .rounded(theme.radius)
                        .bg(theme.muted)
                        .child(v_flex().gap_1().child(v_flex().gap_0().children(track)).child(ticks)),
                )
                .child(
                    h_flex()
                        .gap_3()
                        .items_start()
                        .child(
                            v_flex()
                                .gap_1()
                                .w(px(250.))
                                .flex_shrink_0()
                                .child(section(&theme, "BRANCH"))
                                .child(
                                    div()
                                        .id("tree-branches")
                                        .h(px(360.))
                                        .overflow_y_scroll()
                                        .child(v_flex().gap_0().children(branches)),
                                ),
                        )
                        .child(
                            v_flex()
                                .gap_1()
                                .flex_1()
                                .min_w_0()
                                .child(section(&theme, "ENTRIES"))
                                .child(
                                    div()
                                        .id("tree-entries")
                                        .h(px(360.))
                                        .overflow_y_scroll()
                                        .child(v_flex().gap_0().children(list)),
                                ),
                        ),
                )
                .footer(
                    DialogFooter::new()
                        .gap_2()
                        .justify_between()
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(summary),
                        )
                        .child(
                            h_flex()
                                .gap_2()
                                .items_center()
                                .child(Button::new("tree-load-entries").ghost().xsmall().label("Load entries").on_click({
                                    let me = me.clone();
                                    move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                                        let _ = me.update(cx, |app, cx| {
                                            app.action(UiAction::LoadEntries, window, cx)
                                        });
                                    }
                                }))
                                .child(
                                    DialogClose::new()
                                        .child(Button::new("tree-close").label("Close")),
                                ),
                        ),
                )
        });
    }
}
