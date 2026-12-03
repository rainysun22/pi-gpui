//! Transcript pieces: messages, thinking blocks, tool cards, compaction
//! summaries and the empty state.

use super::util::*;
use super::*;

impl PiApp {
    // ------------------------------------------------------------ render

    pub(super) fn render_message(
        &self,
        ix: usize,
        _window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        if ix >= self.conv.rows() {
            return self.welcome(&theme).into_any_element();
        }
        let Some(msg) = self.conv.row(ix) else {
            return div().into_any_element();
        };
        if msg.role == Role::Compaction {
            return self.compaction_view(msg, &theme, cx);
        }
        let user = msg.role == Role::User;
        let mut body = v_flex().w_full().gap_2().min_w_0();
        for (bi, block) in msg.blocks.iter().enumerate() {
            let key = format!("{}-{}", msg.id, bi);
            match block {
                Block::Text(text) => {
                    let view = TextView::markdown(format!("md-{key}"), text.clone())
                        .selectable(true)
                        .text_sm();
                    let _ = user;
                    body = body.child(view);
                }
                Block::Thinking(text) => {
                    body = body.child(self.thinking_view(&key, text, &theme, cx));
                }
                Block::Tool(call) => {
                    body = body.child(self.tool_view(&key, call, &theme, cx));
                }
                Block::ToolResult {
                    name,
                    text,
                    is_error,
                    ..
                } => {
                    body = body.child(self.tool_result_view(name, text, *is_error, &theme));
                }
                Block::Image(mime) => {
                    body = body.child(
                        div()
                            .rounded_md()
                            .border_1()
                            .border_color(theme.border)
                            .px_3()
                            .py_2()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(format!("[image attached · {mime}]")),
                    );
                }
            }
        }

        let mut meta = h_flex().gap_2().items_center().text_xs();
        meta = meta.child(
            h_flex()
                .gap_1()
                .items_center()
                .text_color(if user {
                    theme.muted_foreground
                } else {
                    theme.primary
                })
                .child(
                    Icon::new(match msg.role {
                        Role::User => IconName::User,
                        Role::Assistant => IconName::Bot,
                        Role::Bash => IconName::Terminal,
                        Role::System => IconName::Info,
                        _ => IconName::MessageSquare,
                    })
                    .xsmall(),
                )
                .child(msg.role.label()),
        );
        if msg.role == Role::Bash && !msg.label.is_empty() {
            meta = meta.child(
                div()
                    .font_family(theme.mono_font_family.clone())
                    .text_color(theme.muted_foreground)
                    .child(format!("$ {}", truncate(&msg.label, 80))),
            );
        }
        if !msg.model.is_empty() {
            meta = meta.child(
                div()
                    .text_color(theme.muted_foreground)
                    .child(truncate(&msg.model, 40)),
            );
        }
        if let Some(usage) = &msg.usage {
            meta = meta.child(
                div()
                    .text_color(theme.muted_foreground)
                    .child(usage.summary()),
            );
        }
        if msg.streaming {
            meta = meta.child(
                div()
                    .text_color(theme.primary)
                    .child(if self.status.compacting {
                        "compacting…"
                    } else {
                        "streaming…"
                    }),
            );
        }
        if let Some(error) = &msg.error {
            meta = meta.child(div().text_color(theme.danger).child(truncate(error, 80)));
        }
        if msg.stop == "error" {
            meta = meta.child(div().text_color(theme.danger).child("error"));
        }

        let copy_id = msg.id.clone();
        let copy_text = msg.text();
        meta = meta.child(
            Button::new(format!("copy-{}", copy_id))
                .ghost()
                .xsmall()
                .icon(IconName::Copy)
                .tooltip("Copy message")
                .on_click(move |_, _, cx| {
                    cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(copy_text.clone()));
                }),
        );

        if user {
            h_flex()
                .w_full()
                .justify_end()
                .child(
                    v_flex()
                        .max_w(px(760.))
                        .min_w_0()
                        .gap_1()
                        .items_end()
                        .child(meta)
                        .child(
                            div()
                                .bg(theme.secondary)
                                .rounded(theme.radius_lg)
                                .px_4()
                                .py_2()
                                .child(body),
                        ),
                )
                .into_any_element()
        } else {
            v_flex()
                .w_full()
                .gap_1()
                .child(meta)
                .child(body)
                .into_any_element()
        }
    }

    pub(super) fn compaction_view(&self, msg: &model::Msg, theme: &Theme, _cx: &App) -> AnyElement {
        let key = format!("compact:{}", msg.id);
        let toggle_key = key.clone();
        let expanded = self.conv.is_expanded(&key);
        let me = self.me.clone();
        let text = msg
            .blocks
            .iter()
            .find_map(|block| match block {
                Block::Text(text) => Some(text.clone()),
                _ => None,
            })
            .unwrap_or_default();
        let headline = text
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty() && !line.starts_with('#'))
            .unwrap_or("Previous turns were summarized to free context.");
        let mut header = h_flex().gap_2().items_center().px_3().py_2();
        header = header
            .child(
                Icon::new(IconName::Layers)
                    .xsmall()
                    .text_color(theme.warning),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_xs()
                    .text_color(theme.foreground)
                    .truncate()
                    .child(if expanded {
                        "Session compacted".to_string()
                    } else {
                        format!("Session compacted · {}", truncate(headline, 90))
                    }),
            );
        if !msg.label.is_empty() {
            header = header.child(
                div()
                    .flex_shrink_0()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(msg.label.clone()),
            );
        }
        header = header.child(
            Button::new(format!("compact-toggle-{}", msg.id))
                .ghost()
                .xsmall()
                .icon(if expanded {
                    IconName::ChevronDown
                } else {
                    IconName::ChevronRight
                })
                .tooltip(if expanded {
                    "Hide summary"
                } else {
                    "Show summary"
                })
                .on_click(move |_, _, cx| {
                    let key = toggle_key.clone();
                    let _ = me.update(cx, |app, cx| {
                        app.conv.toggle_expanded(&key);
                        cx.notify();
                    });
                }),
        );
        let mut card = v_flex()
            .w_full()
            .min_w_0()
            .rounded_md()
            .border_1()
            .border_color(theme.warning.opacity(0.45))
            .bg(theme.warning.opacity(0.07))
            .child(header);
        if expanded {
            card = card.child(
                div().px_3().pb_3().child(
                    TextView::markdown(format!("md-{key}"), text)
                        .selectable(true)
                        .text_xs(),
                ),
            );
        }
        card.into_any_element()
    }

    pub(super) fn thinking_view(
        &self,
        key: &str,
        text: &str,
        theme: &Theme,
        cx: &App,
    ) -> AnyElement {
        let expanded = self.conv.is_expanded(&format!("thinking:{key}"));
        let me = self.me.clone();
        let key_owned = format!("thinking:{key}");
        let preview = truncate(text.lines().next().unwrap_or_default(), 90);
        let mut card = v_flex()
            .rounded_md()
            .border_1()
            .border_color(theme.border)
            .bg(theme.muted.opacity(0.3));
        card = card.child(
            Button::new(format!("thinking-toggle-{key}"))
                .ghost()
                .xsmall()
                .w_full()
                .icon(if expanded {
                    IconName::ChevronDown
                } else {
                    IconName::ChevronRight
                })
                .label(if expanded {
                    "Thinking".to_string()
                } else {
                    format!("Thinking · {preview}")
                })
                .on_click(move |_, _, cx| {
                    let key = key_owned.clone();
                    let _ = me.update(cx, |app, cx| {
                        app.conv.toggle_expanded(&key);
                        cx.notify();
                    });
                }),
        );
        if expanded {
            card = card.child(
                div().px_3().pb_3().child(
                    TextView::markdown(format!("md-{key}"), text.to_string())
                        .selectable(true)
                        .text_xs(),
                ),
            );
        } else {
            let _ = cx;
        }
        card.into_any_element()
    }

    pub(super) fn tool_view(
        &self,
        key: &str,
        call: &model::ToolCall,
        theme: &Theme,
        cx: &App,
    ) -> AnyElement {
        let expanded = self.conv.is_expanded(&format!("tool:{key}"));
        let me = self.me.clone();
        let key_owned = format!("tool:{key}");
        let status_color = match call.status {
            ToolStatus::Running => theme.warning,
            ToolStatus::Done => theme.success,
            ToolStatus::Error => theme.danger,
        };
        let mut card = v_flex()
            .rounded_md()
            .border_1()
            .border_color(if call.status == ToolStatus::Error {
                theme.danger.opacity(0.5)
            } else {
                theme.border
            })
            .bg(theme.popover.opacity(0.55))
            .overflow_hidden();
        card = card.child(
            h_flex()
                .px_2()
                .py_1()
                .gap_2()
                .items_center()
                .child(
                    div()
                        .text_color(theme.muted_foreground)
                        .child(Icon::new(tool_icon(&call.name)).xsmall()),
                )
                .child(
                    div()
                        .text_xs()
                        .font_medium()
                        .child(if call.name.is_empty() {
                            "tool".to_string()
                        } else {
                            call.name.clone()
                        }),
                )
                .child(
                    div()
                        .px_2()
                        .rounded_full()
                        .bg(status_color.opacity(0.14))
                        .text_color(status_color)
                        .text_xs()
                        .child(call.status.label()),
                )
                .child(div().flex_1())
                .when(call.duration_ms > 0, |this| {
                    this.child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(format!("{}ms", call.duration_ms)),
                    )
                })
                .child(
                    Button::new(format!("tool-toggle-{key}"))
                        .ghost()
                        .xsmall()
                        .icon(if expanded {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        })
                        .on_click(move |_, _, cx| {
                            let key = key_owned.clone();
                            let _ = me.update(cx, |app, cx| {
                                app.conv.toggle_expanded(&key);
                                cx.notify();
                            });
                        }),
                ),
        );
        let args = truncate(&call.args, if expanded { 8000 } else { 220 });
        if !args.trim().is_empty() {
            card = card.child(
                div()
                    .border_t_1()
                    .border_color(theme.border.opacity(0.6))
                    .px_3()
                    .py_2()
                    .font_family(theme.mono_font_family.clone())
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(args),
            );
        }
        if !call.output.trim().is_empty() {
            let output = truncate(&call.output, if expanded { 60_000 } else { 700 });
            card = card.child(
                div()
                    .border_t_1()
                    .border_color(theme.border.opacity(0.6))
                    .px_3()
                    .py_2()
                    .when(call.is_error, |this| this.text_color(theme.danger))
                    .font_family(theme.mono_font_family.clone())
                    .text_xs()
                    .child(output),
            );
        }
        let _ = cx;
        card.into_any_element()
    }

    pub(super) fn tool_result_view(
        &self,
        name: &str,
        text: &str,
        is_error: bool,
        theme: &Theme,
    ) -> AnyElement {
        v_flex()
            .rounded_md()
            .border_1()
            .border_color(theme.border)
            .px_3()
            .py_2()
            .gap_1()
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(
                        Icon::new(if is_error {
                            IconName::CircleX
                        } else {
                            IconName::Check
                        })
                        .xsmall(),
                    )
                    .child(format!("result · {name}")),
            )
            .child(
                div()
                    .font_family(theme.mono_font_family.clone())
                    .text_xs()
                    .when(is_error, |this| this.text_color(theme.danger))
                    .child(truncate(text, 400)),
            )
            .into_any_element()
    }

    pub(super) fn welcome(&self, theme: &Theme) -> Div {
        v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .gap_3()
            .p_8()
            .child(Icon::new(IconName::Bot).large().text_color(theme.primary))
            .child(div().text_xl().font_semibold().child("pi"))
            .child(
                div()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child(format!("Working in {}", self.cwd)),
            )
            .child(
                h_flex()
                    .gap_2()
                    .mt_2()
                    .child(
                        Button::new("starter-explain")
                            .outline()
                            .small()
                            .label("Explain this codebase")
                            .on_click({
                                let me = self.me.clone();
                                move |_, window, cx| {
                                    let _ = me.update(cx, |app, cx| {
                                        app.insert_prompt(
                                            "Explain this codebase's architecture.",
                                            window,
                                            cx,
                                        );
                                    });
                                }
                            }),
                    )
                    .child(
                        Button::new("starter-next")
                            .outline()
                            .small()
                            .label("What should we build next?")
                            .on_click({
                                let me = self.me.clone();
                                move |_, window, cx| {
                                    let _ = me.update(cx, |app, cx| {
                                        app.insert_prompt(
                                            "Review the workspace and suggest the next step.",
                                            window,
                                            cx,
                                        );
                                    });
                                }
                            }),
                    ),
            )
    }
}
