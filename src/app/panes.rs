//! Layout regions: header, sidebar, transcript, composer and inspector.

use super::util::*;
use super::*;

impl PiApp {
    pub(super) fn header(&self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        let model_name = self
            .status
            .model
            .as_ref()
            .map(|m| m.display())
            .unwrap_or_else(|| "No model".to_string());
        let session_name = if self.status.session_name.is_empty() {
            "Untitled session".to_string()
        } else {
            self.status.session_name.clone()
        };
        let dark = theme.mode.is_dark();

        h_flex()
            .h(px(48.))
            .flex_shrink_0()
            .px_3()
            .gap_2()
            .items_center()
            .bg(theme.title_bar)
            .border_b_1()
            .border_color(theme.title_bar_border)
            .child(
                Button::new("toggle-sidebar")
                    .ghost()
                    .small()
                    .icon(IconName::PanelLeft)
                    .tooltip("Commands")
                    .selected(self.show_sidebar)
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.action(UiAction::ToggleSidebar, window, cx)
                    })),
            )
            .child(
                h_flex()
                    .gap_1()
                    .items_center()
                    .child(Icon::new(IconName::Bot).small().text_color(theme.primary))
                    .child(
                        Button::new("session-name")
                            .ghost()
                            .small()
                            .label(session_name)
                            .tooltip("Rename session")
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.action(UiAction::Rename, window, cx)
                            })),
                    ),
            )
            .child(div().flex_1())
            .child(
                Button::new("cycle-model-prev")
                    .ghost()
                    .xsmall()
                    .icon(IconName::ChevronLeft)
                    .tooltip("Cycle model")
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.action(UiAction::CycleModel, window, cx)
                    })),
            )
            .child(
                Button::new("pick-model")
                    .ghost()
                    .small()
                    .icon(IconName::Cpu)
                    .label(truncate(&model_name, 40))
                    .tooltip("Select model")
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.action(UiAction::PickModel, window, cx)
                    })),
            )
            .child(
                Button::new("cycle-thinking")
                    .ghost()
                    .xsmall()
                    .icon(IconName::ArrowLeftRight)
                    .tooltip("Cycle thinking level")
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.action(UiAction::CycleThinking, window, cx)
                    })),
            )
            .child(
                Button::new("pick-thinking")
                    .ghost()
                    .small()
                    .icon(IconName::Brain)
                    .label(if self.status.thinking_level.is_empty() {
                        "off".to_string()
                    } else {
                        self.status.thinking_level.clone()
                    })
                    .tooltip("Thinking level")
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.action(UiAction::PickThinking, window, cx)
                    })),
            )
            .child(self.context_chip(&theme))
            .child(
                Button::new("new-session")
                    .ghost()
                    .small()
                    .icon(IconName::Plus)
                    .tooltip("New session")
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.action(UiAction::NewSession, window, cx)
                    })),
            )
            .child(
                // The bundled icon font has no glyph for the git icons, so a
                // glyph-only button rendered as an invisible target; a label
                // keeps it discoverable.
                Button::new("fork-session")
                    .ghost()
                    .xsmall()
                    .label("fork")
                    .tooltip("Fork from a message")
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.action(UiAction::Fork, window, cx)
                    })),
            )
            .child(
                Button::new("toggle-theme")
                    .ghost()
                    .small()
                    .icon(if dark { IconName::Sun } else { IconName::Moon })
                    .tooltip(if dark { "Light theme" } else { "Dark theme" })
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.action(UiAction::ToggleTheme, window, cx)
                    })),
            )
            .child(
                Button::new("about")
                    .ghost()
                    .small()
                    .icon(IconName::Settings)
                    .tooltip("About this pi session")
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.action(UiAction::About, window, cx)
                    })),
            )
            .child(
                Button::new("toggle-inspector")
                    .ghost()
                    .small()
                    .icon(IconName::PanelRight)
                    .tooltip("Inspector")
                    .selected(self.show_inspector)
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.action(UiAction::ToggleInspector, window, cx)
                    })),
            )
    }

    pub(super) fn context_chip(&self, theme: &Theme) -> Div {
        let percent = if self.stats.context_window > 0 {
            self.stats.percent()
        } else {
            0.0
        };
        let color = if percent > 90.0 {
            theme.danger
        } else if percent > 70.0 {
            theme.warning
        } else {
            theme.primary
        };
        h_flex()
            .gap_2()
            .items_center()
            .child(
                Progress::new("context-progress")
                    .value(percent)
                    .color(color)
                    .w(px(64.)),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(format!("{percent:.0}%")),
            )
    }

    /// Sessions from the read-only index, grouped by the cwd recorded in each
    /// session header. Clicking a row switches pi to that file; the caption
    /// shows the cwd the file claims, never the launch directory.
    fn session_list(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let groups = self.session_groups(cx);
        let current = self.status.session_file.clone();
        let mut rows: Vec<Div> = Vec::new();
        for (project, sessions) in &groups {
            let mut body: Vec<Div> = Vec::new();
            for session in sessions {
                let session = session.clone();
                let is_current =
                    !current.is_empty() && current == session.path.display().to_string();
                let label = session.label();
                let meta = format!(
                    "{} · {} msg · {}",
                    crate::session_index::ago(session.modified, crate::session_index::now_ms()),
                    session.messages,
                    session.id.chars().take(8).collect::<String>()
                );
                let path = session.path.display().to_string();
                let full_cwd = session
                    .cwd
                    .clone()
                    .unwrap_or_else(|| "cwd unknown".to_string());
                body.push(
                    v_flex()
                        .gap_0()
                        .child(
                            Button::new(format!("session-{path}"))
                                .ghost()
                                .xsmall()
                                .w_full()
                                .tooltip(full_cwd.clone())
                                .label(if is_current {
                                    format!("• {label}")
                                } else {
                                    label
                                })
                                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                    this.open_session(session.clone(), cx)
                                })),
                        )
                        .child(
                            div()
                                .px_2()
                                .truncate()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(meta),
                        ),
                );
            }
            rows.push(
                v_flex()
                    .gap_0()
                    .child(
                        div()
                            .px_2()
                            .pt_1()
                            .truncate()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(format!("{project} ({})", sessions.len())),
                    )
                    .child(v_flex().gap_0().children(body)),
            );
        }
        if rows.is_empty() {
            let reason = if self.index_files == 0 {
                match &self.pi_config {
                    Some(config) => format!("No session files in {}.", config.sessions.display()),
                    None => "Reading pi's session store…".to_string(),
                }
            } else {
                "No sessions match the filter.".to_string()
            };
            rows.push(
                div()
                    .px_2()
                    .py_1()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(reason),
            );
        }
        if !self.index_diagnostics.is_empty() {
            rows.push(
                div()
                    .px_2()
                    .py_1()
                    .text_xs()
                    .text_color(theme.warning)
                    .child(format!(
                        "{} file(s) skipped: {}",
                        self.index_diagnostics.len(),
                        truncate(&self.index_diagnostics[0], 40)
                    )),
            );
        }
        div()
            .id("session-list")
            .flex_shrink_0()
            .max_h(px(260.))
            .overflow_y_scroll()
            .child(v_flex().gap_0p5().children(rows))
    }

    /// The one line that answers "which directory is pi in?" — the launch cwd,
    /// plus the open session's own cwd when pi could confirm it.
    fn workdir_line(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let session_cwd = self.session_workdir();
        let confirmed = session_cwd != "unknown";
        h_flex()
            .px_2()
            .pb_1()
            .gap_1()
            .items_center()
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(format!("cwd {}", truncate(&self.cwd, 30))),
            )
            .when(confirmed && session_cwd != self.cwd, |this| {
                this.child(
                    div()
                        .truncate()
                        .text_xs()
                        .text_color(theme.warning)
                        .child(format!("session {}", truncate(&session_cwd, 26))),
                )
            })
            .child(
                Button::new("pick-workdir")
                    .ghost()
                    .xsmall()
                    .label("cd")
                    .tooltip("Run pi in another directory…")
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.action(UiAction::PickWorkdir, window, cx)
                    })),
            )
    }

    pub(super) fn sidebar(&self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();

        v_flex()
            .w(px(232.))
            .h_full()
            .flex_shrink_0()
            .border_r_1()
            .border_color(theme.sidebar_border)
            .bg(theme.sidebar)
            .p_2()
            .gap_1()
            .child(
                h_flex()
                    .px_2()
                    .py_1()
                    .justify_between()
                    .items_center()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child("SESSIONS")
                    .child(
                        h_flex()
                            .gap_0p5()
                            .items_center()
                            .child(format!("{}", self.sessions.len()))
                            .child(
                                Button::new("refresh-sessions")
                                    .ghost()
                                    .xsmall()
                                    .icon(IconName::RotateCw)
                                    .tooltip("Reload the session store and pi's facts")
                                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                        this.action(UiAction::Refresh, window, cx)
                                    })),
                            )
                            .child(
                                Button::new("new-session-from")
                                    .ghost()
                                    .xsmall()
                                    .icon(IconName::Plus)
                                    .tooltip("New session, optionally from an earlier one…")
                                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                        this.action(UiAction::NewSessionFrom, window, cx)
                                    })),
                            ),
                    ),
            )
            .child(div().px_1().child(Input::new(&self.session_filter)))
            .child(self.workdir_line(&theme, cx))
            .child(self.session_list(&theme, cx))
            .child(div().flex_1())
            .child(
                div()
                    .border_t_1()
                    .border_color(theme.sidebar_border)
                    .pt_1()
                    .child(
                        Button::new("open-commands")
                            .ghost()
                            .xsmall()
                            .w_full()
                            .icon(IconName::SlidersHorizontal)
                            .label(format!("Commands · {}", self.commands.len()))
                            .tooltip("Slash commands (type / in the prompt, or press Ctrl+K)")
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.action(UiAction::PickCommand, window, cx)
                            })),
                    )
                    .child(
                        Button::new("sidebar-bash")
                            .ghost()
                            .xsmall()
                            .w_full()
                            .icon(IconName::Terminal)
                            .label("Run bash")
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.action(UiAction::Bash, window, cx)
                            })),
                    )
                    .child(
                        Button::new("sidebar-switch")
                            .ghost()
                            .xsmall()
                            .w_full()
                            .icon(IconName::FolderOpen)
                            .label("Switch session")
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.action(UiAction::SwitchSession, window, cx)
                            })),
                    ),
            )
    }

    pub(super) fn transcript(&self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        let entity = cx.entity().clone();
        let scroller = MessageScroller::new(
            "transcript",
            self.scroller.clone(),
            move |ix, window, cx| entity.update(cx, |app, cx| app.render_message(ix, window, cx)),
        )
        .scrollbar(true)
        .jump_button(true)
        .with_bottom_fade(theme.background);

        v_flex()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .h_full()
            .bg(theme.background)
            .child(scroller)
    }

    /// pi's editor shows a short list under the prompt: commands while a slash
    /// name is typed, project files after `@`, and the ways into those two menus
    /// when the prompt is still empty. Nothing here submits on its own; every
    /// entry either runs one RPC command or writes text into the prompt.
    fn suggestions(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let text = self.composer.read(cx).value().to_string();
        let trimmed = text.trim().to_string();

        if trimmed.is_empty() {
            return vec![
                Button::new("suggest-commands")
                    .xsmall()
                    .outline()
                    .icon(IconName::SlidersHorizontal)
                    .label("Commands")
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.action(UiAction::PickCommand, window, cx)
                    }))
                    .into_any_element(),
                Button::new("suggest-mention")
                    .xsmall()
                    .outline()
                    .label("@ file")
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.action(UiAction::PickMention, window, cx)
                    }))
                    .into_any_element(),
                Button::new("suggest-compact")
                    .xsmall()
                    .outline()
                    .label("Compact")
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.action(UiAction::Compact, window, cx)
                    }))
                    .into_any_element(),
                Button::new("suggest-settings")
                    .xsmall()
                    .outline()
                    .label("Settings")
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.action(UiAction::Settings, window, cx)
                    }))
                    .into_any_element(),
            ];
        }

        let slash = trimmed
            .strip_prefix('/')
            .filter(|rest| !rest.is_empty() && !rest.chars().any(char::is_whitespace));
        if let Some(rest) = slash {
            {
                let needle = rest.to_lowercase();
                return self
                    .commands
                    .iter()
                    .filter(|command| command.name.to_lowercase().contains(&needle))
                    .take(6)
                    .map(|command| {
                        let name = command.name.clone();
                        Button::new(format!("suggest-cmd-{name}"))
                            .xsmall()
                            .ghost()
                            .label(format!("/{name}"))
                            .tooltip(command.description.clone())
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                this.run_command(&name, window, cx)
                            }))
                            .into_any_element()
                    })
                    .collect();
            }
        }

        if let Some(start) = trimmed.rfind('@') {
            let query = trimmed[start + 1..].to_string();
            if !query.chars().any(char::is_whitespace) {
                return self
                    .mention_matches(&query, 6)
                    .into_iter()
                    .map(|path| {
                        let path = path.clone();
                        Button::new(format!("suggest-file-{path}"))
                            .xsmall()
                            .ghost()
                            .label(format!("@{path}"))
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                this.insert_mention(&path, window, cx)
                            }))
                            .into_any_element()
                    })
                    .collect();
            }
        }

        Vec::new()
    }

    pub(super) fn composer_view(&self, _window: &mut Window, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        let streaming = self.status.streaming;
        let mut chips: Vec<Div> = Vec::new();
        for text in self.steering.iter() {
            chips.push(self.queue_chip("steer", text, theme.info));
        }
        for text in self.follow_up.iter() {
            chips.push(self.queue_chip("next", text, theme.warning));
        }
        // Typed while pi compacted: held locally and replayed once it finishes.
        for prompt in self.held.items() {
            let color = if prompt.follow_up {
                theme.warning
            } else {
                theme.info
            };
            chips.push(self.queue_chip("held", &prompt.text, color));
        }
        for (path, _, _) in self.pending_images.iter() {
            let name = PathBuf::from(path)
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| path.clone());
            chips.push(
                h_flex()
                    .gap_1()
                    .items_center()
                    .px_2()
                    .rounded_full()
                    .bg(theme.muted)
                    .text_xs()
                    .child(Icon::new(IconName::Image).xsmall())
                    .child(name),
            );
        }

        let mut box_view = v_flex()
            .rounded(theme.radius_lg)
            .border_1()
            .border_color(if self.status.streaming {
                theme.primary.opacity(0.45)
            } else {
                theme.border
            })
            .bg(theme.popover)
            .p_2()
            .gap_1()
            .child({
                let suggestions = self.suggestions(cx);
                h_flex()
                    .flex_wrap()
                    .gap_1()
                    .px_1()
                    .when(!suggestions.is_empty(), |this| this.children(suggestions))
            })
            .child(Textarea::new(&self.composer).h(px(68.)).appearance(false))
            .child(
                h_flex()
                    .gap_1()
                    .items_center()
                    .px_1()
                    .child(
                        Button::new("attach")
                            .ghost()
                            .xsmall()
                            .icon(IconName::Image)
                            .tooltip("Attach image")
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.action(UiAction::AttachImage, window, cx)
                            })),
                    )
                    .child(
                        Button::new("paste-image")
                            .ghost()
                            .xsmall()
                            .icon(IconName::Clipboard)
                            .tooltip("Paste image from clipboard (Ctrl+Shift+V)")
                            .on_click(
                                cx.listener(|this, _: &ClickEvent, _, cx| this.paste_image(cx)),
                            ),
                    )
                    .child(
                        Button::new("open-bash")
                            .ghost()
                            .xsmall()
                            .icon(IconName::Terminal)
                            .tooltip("Run bash")
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.action(UiAction::Bash, window, cx)
                            })),
                    )
                    .child(
                        Button::new("mention-file")
                            .ghost()
                            .xsmall()
                            .label("@")
                            .tooltip("Mention a project file")
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.action(UiAction::PickMention, window, cx)
                            })),
                    )
                    .child(
                        Button::new("compact")
                            .ghost()
                            .xsmall()
                            .icon(IconName::Layers)
                            .tooltip("Compact session")
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.action(UiAction::Compact, window, cx)
                            })),
                    )
                    .child(div().flex_1())
                    .when(streaming, |this| {
                        this.child(
                            Button::new("queue-follow-up")
                                .small()
                                .outline()
                                .icon(IconName::CornerUpRight)
                                .label("Queue")
                                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                    this.submit(Submit::FollowUp, window, cx)
                                })),
                        )
                        .child(
                            Button::new("stop")
                                .small()
                                .danger()
                                .icon(IconName::CircleStop)
                                .label("Stop")
                                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                    this.action(UiAction::Stop, window, cx)
                                })),
                        )
                    })
                    .when(!streaming, |this| {
                        this.child(
                            Button::new("send")
                                .small()
                                .primary()
                                .icon(IconName::ArrowUp)
                                .label("Send")
                                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                    this.submit(Submit::Send, window, cx)
                                })),
                        )
                    }),
            );

        if !chips.is_empty() {
            box_view = box_view.child(
                h_flex()
                    .gap_1()
                    .flex_wrap()
                    .px_1()
                    .children(chips)
                    .child(div().flex_1())
                    .child(
                        Button::new("clear-queue")
                            .ghost()
                            .xsmall()
                            .icon(IconName::X)
                            .tooltip("Clear queued messages")
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.action(UiAction::ClearQueue, window, cx)
                            })),
                    ),
            );
        }

        v_flex()
            .flex_shrink_0()
            .px_4()
            .pb_3()
            .pt_2()
            .gap_2()
            .when_some(self.banner.clone(), |this, banner| {
                let (color, icon) = match self.banner_kind {
                    BannerKind::Info => (theme.info, IconName::Info),
                    BannerKind::Warning => (theme.warning, IconName::TriangleAlert),
                    BannerKind::Error => (theme.danger, IconName::CircleAlert),
                };
                this.child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .px_3()
                        .py_2()
                        .rounded_md()
                        .bg(color.opacity(0.1))
                        .text_xs()
                        .text_color(color)
                        .child(Icon::new(icon).xsmall())
                        .child(div().flex_1().min_w_0().child(banner))
                        .child(
                            Button::new("dismiss-banner")
                                .ghost()
                                .xsmall()
                                .icon(IconName::X)
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.banner = None;
                                    cx.notify();
                                })),
                        ),
                )
            })
            .children(self.widget_rows("aboveEditor", &theme))
            .child(box_view)
            .children(self.widget_rows("belowEditor", &theme))
            .child(
                h_flex()
                    .justify_between()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(self.cwd.to_string())
                    .child({
                        let hint = if streaming {
                            "Enter steers · Ctrl+Enter queues"
                        } else {
                            "Enter to send · Ctrl+Enter to queue · / commands · ! bash"
                        };
                        if self.activity.is_empty() {
                            hint.to_string()
                        } else {
                            format!("{hint}  ·  {}", self.activity)
                        }
                    }),
            )
    }

    pub(super) fn widget_rows(&self, placement: &str, theme: &Theme) -> Vec<AnyElement> {
        self.widgets
            .iter()
            .filter(|(_, place, _)| place == placement)
            .map(|(_, _, lines)| {
                v_flex()
                    .px_1()
                    .text_xs()
                    .font_family(theme.mono_font_family.clone())
                    .text_color(theme.muted_foreground)
                    .children(lines.iter().map(|line| div().child(line.clone())))
                    .into_any_element()
            })
            .collect()
    }

    pub(super) fn queue_chip(&self, tag: &str, text: &str, color: Hsla) -> Div {
        h_flex()
            .gap_1()
            .items_center()
            .px_2()
            .rounded_full()
            .bg(color.opacity(0.12))
            .text_xs()
            .text_color(color)
            .child(tag.to_string())
            .child(truncate(text, 48))
    }

    pub(super) fn inspector(&self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        let selected = match self.inspector_tab {
            InspectorTab::Session => 0,
            InspectorTab::Tree => 1,
            InspectorTab::Bash => 2,
        };
        let tabs = TabBar::new("inspector-tabs")
            .selected_index(selected)
            .on_click(cx.listener(|this, index: &usize, window, cx| {
                let action = match index {
                    1 => UiAction::TabTree,
                    2 => UiAction::TabBash,
                    _ => UiAction::TabSession,
                };
                this.action(action, window, cx);
            }))
            .child(Tab::new().label("Session"))
            .child(Tab::new().label("Tree"))
            .child(Tab::new().label("Bash"));

        v_flex()
            .w(px(316.))
            .h_full()
            .flex_shrink_0()
            .border_l_1()
            .border_color(theme.border)
            .bg(theme.sidebar)
            .child(div().px_2().pt_2().child(tabs))
            .child({
                let body: AnyElement = match self.inspector_tab {
                    InspectorTab::Session => self.inspector_session(&theme, cx).into_any_element(),
                    InspectorTab::Tree => self.inspector_tree(&theme, cx).into_any_element(),
                    InspectorTab::Bash => self.inspector_bash(&theme, cx).into_any_element(),
                };
                body
            })
    }

    pub(super) fn inspector_session(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let percent = self.stats.percent();
        let mut rows: Vec<Div> = Vec::new();
        rows.push(field_row(
            theme,
            "Session",
            if self.status.session_name.is_empty() {
                "Untitled".to_string()
            } else {
                self.status.session_name.clone()
            },
        ));
        rows.push(field_row(
            theme,
            "Id",
            truncate(&self.status.session_id, 20),
        ));
        rows.push(field_row(
            theme,
            "Model",
            self.status
                .model
                .as_ref()
                .map(|m| m.display())
                .unwrap_or_default(),
        ));
        rows.push(field_row(
            theme,
            "Thinking",
            self.status.thinking_level.clone(),
        ));
        rows.push(field_row(theme, "Cwd", truncate(&self.cwd, 28)));
        rows.push(field_row(
            theme,
            "Messages",
            format!(
                "{} user · {} assistant · {} tools",
                self.stats.user_messages, self.stats.assistant_messages, self.stats.tool_calls
            ),
        ));
        rows.push(field_row(
            theme,
            "Tokens",
            format!(
                "{} in · {} out",
                model::format_tokens(self.stats.tokens_in),
                model::format_tokens(self.stats.tokens_out)
            ),
        ));
        if self.stats.cache_read > 0 {
            rows.push(field_row(
                theme,
                "Cache read",
                model::format_tokens(self.stats.cache_read),
            ));
        }
        rows.push(field_row(
            theme,
            "Cost",
            model::format_cost(self.stats.cost),
        ));
        if self.stats.context_window > 0 {
            rows.push(field_row(
                theme,
                "Context",
                format!(
                    "{:.0}% of {}",
                    percent,
                    model::format_tokens(self.stats.context_window)
                ),
            ));
        }
        rows.push(field_row(
            theme,
            "Auto-compact",
            on_off(self.status.auto_compaction),
        ));
        if self.status.compacting {
            rows.push(field_row(
                theme,
                "Compacting",
                if self.status.auto_compacting {
                    "automatic (context full)".to_string()
                } else {
                    "requested".to_string()
                },
            ));
        }
        if let Some(note) = &self.compaction_note {
            rows.push(field_row(theme, "Last compaction", truncate(note, 40)));
        }
        rows.push(field_row(
            theme,
            "Auto-retry",
            on_off(self.status.auto_retry),
        ));

        let mut actions = v_flex().gap_1().pt_2();
        actions = actions
            .child(
                Button::new("compact-now")
                    .small()
                    .outline()
                    .w_full()
                    .icon(IconName::Layers)
                    .label("Compact…")
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.action(UiAction::Compact, window, cx)
                    })),
            )
            .child(
                Button::new("export-html")
                    .small()
                    .outline()
                    .w_full()
                    .icon(IconName::Download)
                    .label("Export HTML…")
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.action(UiAction::ExportHtml, window, cx)
                    })),
            )
            .when_some(self.last_export.clone(), |this, path| {
                this.child(
                    h_flex()
                        .gap_1()
                        .child(
                            Button::new("export-open")
                                .xsmall()
                                .ghost()
                                .flex_1()
                                .icon(IconName::FileText)
                                .label("Open")
                                .tooltip(format!("Open {path}"))
                                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                    this.action(UiAction::OpenExportFile, window, cx)
                                })),
                        )
                        .child(
                            Button::new("export-reveal")
                                .xsmall()
                                .ghost()
                                .flex_1()
                                .icon(IconName::FolderOpen)
                                .label("Locate")
                                .tooltip("Show in the file manager")
                                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                    this.action(UiAction::RevealExportFile, window, cx)
                                })),
                        ),
                )
            })
            .child(
                Button::new("clone-session")
                    .small()
                    .outline()
                    .w_full()
                    .icon(IconName::Copy)
                    .label("Clone session")
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.action(UiAction::Clone, window, cx)
                    })),
            )
            .when(self.disconnected, |this| {
                this.child(
                    Button::new("reconnect")
                        .small()
                        .danger()
                        .w_full()
                        .icon(IconName::RefreshCw)
                        .label("Reconnect to pi")
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.action(UiAction::Reconnect, window, cx)
                        })),
                )
            })
            .child(
                Button::new("token-details")
                    .small()
                    .outline()
                    .w_full()
                    .icon(IconName::Gauge)
                    .label("Token details…")
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.action(UiAction::Stats, window, cx)
                    })),
            )
            .child(
                Button::new("copy-last-reply")
                    .small()
                    .outline()
                    .w_full()
                    .icon(IconName::Copy)
                    .label("Copy last reply")
                    .tooltip("Copy the authoritative last assistant reply")
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.action(UiAction::CopyLastReply, window, cx)
                    })),
            )
            .child(
                Button::new("refresh")
                    .small()
                    .outline()
                    .w_full()
                    .icon(IconName::RefreshCw)
                    .label("Refresh")
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.action(UiAction::Refresh, window, cx)
                    })),
            )
            .child(
                divider(theme).child(
                    Button::new("retry-abort")
                        .small()
                        .ghost()
                        .w_full()
                        .label("Abort retry")
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.action(UiAction::AbortRetry, window, cx)
                        })),
                ),
            );

        let mut toggles = v_flex().gap_1().pt_2();
        toggles = toggles
            .child(
                Switch::new("auto-compaction")
                    .checked(self.status.auto_compaction)
                    .label("Auto-compaction")
                    .on_change(|checked, _, cx| {
                        rpc::client(cx)
                            .request("set_auto_compaction", json!({ "enabled": *checked }));
                    }),
            )
            .child(
                Switch::new("auto-retry")
                    .checked(self.status.auto_retry)
                    .label("Auto-retry")
                    .on_change(|checked, _, cx| {
                        rpc::client(cx).request("set_auto_retry", json!({ "enabled": *checked }));
                    }),
            );

        v_flex()
            .id("inspector-session")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p_2()
            .gap_2()
            .child(v_flex().gap_0().children(rows))
            .child(toggles)
            .child(actions)
            .child(
                h_flex()
                    .gap_1()
                    .pt_1()
                    .child(
                        Button::new("steering-mode")
                            .xsmall()
                            .outline()
                            .w_full()
                            .loading(self.steering_request.pending())
                            .label(format!("Steer: {}", dash(&self.status.steering_mode)))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.toggle_steering_mode(cx)
                            })),
                    )
                    .child(
                        Button::new("followup-mode")
                            .xsmall()
                            .outline()
                            .w_full()
                            .loading(self.follow_up_request.pending())
                            .label(format!("Queue: {}", dash(&self.status.follow_up_mode)))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.toggle_follow_up_mode(cx)
                            })),
                    ),
            )
    }

    pub(super) fn inspector_tree(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let mut rows: Vec<AnyElement> = Vec::new();
        for entry in &self.tree {
            let indent = 8.0 * entry.depth as f32;
            rows.push(
                h_flex()
                    .id(format!("tree-{}", entry.id))
                    .gap_1()
                    .items_center()
                    .py_0p5()
                    .pl(px(indent))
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
                            .child(truncate(&entry.label, 60)),
                    )
                    .into_any_element(),
            );
        }
        if rows.is_empty() {
            rows.push(
                div()
                    .p_2()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child("No entries yet.")
                    .into_any_element(),
            );
        }
        let mut entry_rows: Vec<Div> = Vec::new();
        for entry in &self.entries {
            entry_rows.push(
                v_flex()
                    .py_1()
                    .gap_0p5()
                    .child(
                        h_flex()
                            .gap_1()
                            .items_center()
                            .text_xs()
                            .child(
                                div()
                                    .text_color(theme.muted_foreground)
                                    .child(entry_icon(&entry.kind)),
                            )
                            .child(
                                div()
                                    .font_family(theme.mono_font_family.clone())
                                    .text_color(theme.muted_foreground)
                                    .child(truncate(&entry.id, 10)),
                            )
                            .child(div().flex_1())
                            .child(
                                div()
                                    .text_color(theme.muted_foreground)
                                    .child(entry.kind.clone()),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.foreground)
                            .child(truncate(&entry.preview, 90)),
                    ),
            );
        }
        v_flex()
            .flex_1()
            .min_h_0()
            .p_2()
            .gap_2()
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .text_xs()
                    .child(
                        div()
                            .flex_1()
                            .text_color(theme.muted_foreground)
                            .child("SESSION TREE"),
                    )
                    .child(
                        Button::new("entries-load")
                            .ghost()
                            .xsmall()
                            .label("entries")
                            .tooltip("Load session entries")
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.action(UiAction::LoadEntries, window, cx)
                            })),
                    )
                    .child(
                        Button::new("tree-refresh")
                            .ghost()
                            .xsmall()
                            .icon(IconName::RefreshCw)
                            .tooltip("Refresh tree")
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.action(UiAction::Refresh, window, cx)
                            })),
                    ),
            )
            .child(
                div()
                    .id("inspector-tree")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .gap_0p5()
                    .child(v_flex().gap_0().children(rows)),
            )
            .when(!self.entries.is_empty(), |this| {
                this.child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(format!("SESSION ENTRIES  {}", self.entries.len())),
                )
                .child(
                    div()
                        .id("inspector-entries")
                        .max_h(px(200.))
                        .flex_shrink_0()
                        .overflow_y_scroll()
                        .child(v_flex().gap_0().children(entry_rows)),
                )
            })
    }

    pub(super) fn inspector_bash(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let mut rows: Vec<Div> = Vec::new();
        for record in self.bash_log.iter().rev() {
            let status_color = if record.running {
                theme.warning
            } else if record.exit_code.unwrap_or(0) == 0 {
                theme.success
            } else {
                theme.danger
            };
            rows.push(
                v_flex()
                    .rounded_md()
                    .border_1()
                    .border_color(theme.border)
                    .p_2()
                    .gap_1()
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .text_xs()
                            .child(Icon::new(IconName::Terminal).xsmall())
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .font_family(theme.mono_font_family.clone())
                                    .child(truncate(&record.command, 70)),
                            )
                            .child(div().text_color(status_color).child(if record.running {
                                "running".to_string()
                            } else {
                                format!("exit {}", record.exit_code.unwrap_or(-1))
                            }))
                            .when(record.running, |this| {
                                this.child(
                                    Button::new(format!("abort-bash-{}", record.id))
                                        .ghost()
                                        .xsmall()
                                        .icon(IconName::X)
                                        .tooltip("Cancel command")
                                        .on_click(cx.listener(
                                            |this, _: &ClickEvent, window, cx| {
                                                this.action(UiAction::AbortBash, window, cx)
                                            },
                                        )),
                                )
                            }),
                    )
                    .when(!record.output.trim().is_empty(), |this| {
                        this.child(
                            div()
                                .max_h(px(160.))
                                .overflow_hidden()
                                .font_family(theme.mono_font_family.clone())
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(truncate(&record.output, 1600)),
                        )
                    }),
            );
        }
        if rows.is_empty() {
            rows.push(
                div()
                    .p_2()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child("Run a shell command with the terminal button."),
            );
        }
        v_flex()
            .id("inspector-bash")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p_2()
            .gap_2()
            .child(
                Button::new("bash-new")
                    .small()
                    .outline()
                    .w_full()
                    .icon(IconName::Terminal)
                    .label("Run command…")
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.action(UiAction::Bash, window, cx)
                    })),
            )
            .child(v_flex().gap_2().children(rows))
    }

    pub(super) fn status_bar(&self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        let state = if self.status.streaming {
            "Streaming"
        } else if self.status.compacting {
            "Compacting"
        } else if !self.activity.is_empty() {
            self.activity.as_str()
        } else {
            "Ready"
        };
        let color = if self.status.streaming || self.status.compacting {
            theme.primary
        } else if self.activity.is_empty() {
            theme.success
        } else {
            theme.warning
        };
        h_flex()
            .h(px(28.))
            .flex_shrink_0()
            .px_3()
            .gap_3()
            .items_center()
            .bg(theme.status_bar)
            .border_t_1()
            .border_color(theme.status_bar_border)
            .text_xs()
            .text_color(theme.muted_foreground)
            .child(
                h_flex()
                    .gap_1()
                    .items_center()
                    .child(div().size_1p5().rounded_full().bg(color))
                    .child(state.to_string()),
            )
            .child(format!(
                "{} messages",
                self.conv.messages.len() + usize::from(self.conv.streaming.is_some())
            ))
            .children(
                self.status_entries
                    .iter()
                    .map(|(_, text)| div().child(text.clone())),
            )
            .when(self.status.pending > 0, |this| {
                this.child(format!("{} queued", self.status.pending))
            })
            .child(div().flex_1())
            .child(format!(
                "in {} · out {}",
                model::format_tokens(self.stats.tokens_in),
                model::format_tokens(self.stats.tokens_out)
            ))
            .child(
                self.status
                    .model
                    .as_ref()
                    .map(|m| m.provider.clone())
                    .unwrap_or_default()
                    .to_string(),
            )
            .child(
                Button::new("open-settings")
                    .ghost()
                    .xsmall()
                    .icon(IconName::SlidersHorizontal)
                    .tooltip("Session settings")
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.action(UiAction::Settings, window, cx)
                    })),
            )
    }
}
