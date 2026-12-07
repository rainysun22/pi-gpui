//! Layout regions: header, sidebar, transcript, composer and inspector.

use super::actions::MenuPick;
use super::util::*;
use super::*;

impl PiApp {
    pub(super) fn header(&self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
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
                    .tooltip("Sessions")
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
                    .child(div().text_sm().child(session_name.clone())),
            )
            .child(div().flex_1())
            .child(self.context_chip(&theme))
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

    /// The workspace header: the title, the new-workspace button and the view
    /// settings. Nothing else lives here, and the grouping rule is a menu item
    /// rather than a line of text.
    fn workspace_header(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let grouping = self.ws.grouping;
        let sort = self.ws.sort;
        let archive = self.ws.archive;
        let muted = theme.muted_foreground;
        let weak = self.me.clone();

        h_flex()
            .px_2()
            .py_1()
            .gap_1()
            .items_center()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_xs()
                    .text_color(muted)
                    .child("WORKSPACES"),
            )
            .child(
                Button::new("new-workspace")
                    .ghost()
                    .xsmall()
                    .icon(IconName::Plus)
                    .tooltip("New workspace…")
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.open_workspace_dialog(window, cx)
                    })),
            )
            .child(
                Button::new("view-settings")
                    .ghost()
                    .xsmall()
                    .icon(IconName::Settings2)
                    .tooltip("Group, sort and archived sessions")
                    .dropdown_menu(move |menu, _, _| {
                        let mut menu = menu;
                        for (value, label) in [
                            (model::Grouping::Workspace, "Group by workspace"),
                            (model::Grouping::Flat, "Flat list"),
                        ] {
                            let weak = weak.clone();
                            menu = menu.item(
                                PopupMenuItem::new(label)
                                    .checked(grouping == value)
                                    .on_click(move |_, _, cx| {
                                        if let Some(this) = weak.upgrade() {
                                            this.update(cx, |app, cx| app.set_grouping(value, cx));
                                        }
                                    }),
                            );
                        }
                        menu = menu.separator();
                        for (value, label) in [
                            (model::Sort::Recent, "Sort by last update"),
                            (model::Sort::Manual, "Manual order (drag)"),
                        ] {
                            let weak = weak.clone();
                            menu = menu.item(
                                PopupMenuItem::new(label).checked(sort == value).on_click(
                                    move |_, _, cx| {
                                        if let Some(this) = weak.upgrade() {
                                            this.update(cx, |app, cx| app.set_sort(value, cx));
                                        }
                                    },
                                ),
                            );
                        }
                        menu = menu.separator();
                        let reload = weak.clone();
                        menu = menu.item(PopupMenuItem::new("Reload session store").on_click(
                            move |_, window, cx| {
                                if let Some(this) = reload.upgrade() {
                                    this.update(cx, |app, cx| {
                                        app.action(UiAction::Refresh, window, cx)
                                    });
                                }
                            },
                        ));
                        menu = menu.separator();
                        for value in [
                            model::ArchiveFilter::Active,
                            model::ArchiveFilter::All,
                            model::ArchiveFilter::Archived,
                        ] {
                            let weak = weak.clone();
                            menu = menu.item(
                                PopupMenuItem::new(value.label())
                                    .checked(archive == value)
                                    .on_click(move |_, _, cx| {
                                        if let Some(this) = weak.upgrade() {
                                            this.update(cx, |app, cx| {
                                                app.set_archive_filter(value, cx)
                                            });
                                        }
                                    }),
                            );
                        }
                        menu
                    }),
            )
    }

    /// The magnifier stays put: clicking it a second time closes the box. The
    /// query itself is kept, so reopening continues where the reader left off.
    fn search_row(&self, cx: &mut Context<Self>) -> Div {
        let open = self.search_open;
        h_flex()
            .px_1()
            .gap_1()
            .items_center()
            .child(
                Button::new("search-toggle")
                    .ghost()
                    .xsmall()
                    .icon(IconName::Search)
                    .tooltip(if open {
                        "Close search"
                    } else {
                        "Search sessions and workspaces"
                    })
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.toggle_search(window, cx)
                    })),
            )
            .when(open, |this| {
                this.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(Input::new(&self.session_filter)),
                )
            })
    }

    /// Workspaces and the sessions inside them. The groups come from pi's own
    /// session headers (`crate::session_index`); folding, order and the archive
    /// filter are this client's view state.
    fn workspace_rows(&self, theme: &Theme, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let groups = self.workspace_groups(cx);
        let keys: Vec<String> = groups.iter().map(|group| group.key.clone()).collect();
        let current = self.status.session_file.clone();
        let searching = !self.search_query(cx).trim().is_empty();
        let mut rows: Vec<AnyElement> = Vec::new();

        for (position, group) in groups.iter().enumerate() {
            let collapsed = !group.flat && !searching && self.ws.is_collapsed(&group.key);
            if !group.flat {
                rows.push(
                    self.workspace_row(
                        theme,
                        group,
                        position > 0,
                        position + 1 < keys.len(),
                        collapsed,
                        cx,
                    )
                    .into_any_element(),
                );
            }
            if collapsed {
                continue;
            }
            for index in &group.sessions {
                let session = &self.sessions[*index];
                let archived = self.ws.is_archived(session);
                rows.push(
                    self.session_row(theme, session, &current, archived)
                        .into_any_element(),
                );
            }
            if group.sessions.is_empty() && !group.flat {
                rows.push(
                    h_flex()
                        .px_2()
                        .py_1()
                        .gap_1()
                        .items_center()
                        .child(
                            div()
                                .flex_1()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child("No sessions here yet."),
                        )
                        .child(
                            Button::new(format!("empty-new-{}", group.key))
                                .ghost()
                                .xsmall()
                                .label("Start one")
                                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                    this.action(UiAction::NewSession, window, cx)
                                })),
                        )
                        .into_any_element(),
                );
            }
        }

        if rows.is_empty() {
            let reason = if self.index_files == 0 {
                match &self.pi_config {
                    Some(config) => format!("No session files in {}.", config.sessions.display()),
                    None => "Reading pi's session store…".to_string(),
                }
            } else if searching {
                "Nothing matches this search.".to_string()
            } else {
                "No sessions in this view — check the archive filter.".to_string()
            };
            rows.push(
                div()
                    .px_2()
                    .py_1()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(reason)
                    .into_any_element(),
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
                    ))
                    .into_any_element(),
            );
        }
        rows
    }

    /// One workspace: fold arrow, folder glyph, name, count and its own menu.
    fn workspace_row(
        &self,
        theme: &Theme,
        group: &model::Group,
        can_up: bool,
        can_down: bool,
        collapsed: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let key = group.key.clone();
        let label = group.label.clone();
        let count = group.sessions.len();
        let archived = group
            .sessions
            .iter()
            .filter(|index| self.ws.is_archived(&self.sessions[**index]))
            .count();
        let key_for_toggle = key.clone();
        let key_for_toggle_menu = key.clone();
        let key_for_rename = key.clone();
        let key_up = key.clone();
        let key_down = key.clone();
        let weak_rename = self.me.clone();
        let weak_collapse = self.me.clone();
        let weak_up = self.me.clone();
        let weak_down = self.me.clone();
        let muted = theme.muted_foreground;

        h_flex()
            .id(ElementId::Name(format!("workspace-{key}").into()))
            .gap_1()
            .px_1()
            .py_0p5()
            .items_center()
            .child(
                Button::new(format!("ws-fold-{key}"))
                    .ghost()
                    .xsmall()
                    .icon(if collapsed {
                        IconName::ChevronRight
                    } else {
                        IconName::ChevronDown
                    })
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.toggle_collapsed(&key_for_toggle, cx)
                    })),
            )
            .child(
                Icon::new(if collapsed {
                    IconName::FolderClosed
                } else {
                    IconName::FolderOpen
                })
                .size_3()
                .text_color(muted),
            )
            .child(div().flex_1().min_w_0().truncate().text_sm().child(label))
            .when(archived > 0, |this| {
                this.child(
                    div()
                        .text_xs()
                        .text_color(muted)
                        .child(format!("{archived} archived")),
                )
            })
            .child(div().text_xs().text_color(muted).child(format!("{count}")))
            .child(
                Button::new(format!("ws-more-{key}"))
                    .ghost()
                    .xsmall()
                    .icon(IconName::Ellipsis)
                    .dropdown_menu(move |menu, _, _| {
                        let rename = weak_rename.clone();
                        let collapse = weak_collapse.clone();
                        let up = weak_up.clone();
                        let down = weak_down.clone();
                        let key_rename = key_for_rename.clone();
                        let key_collapse = key_for_toggle_menu.clone();
                        let key_up = key_up.clone();
                        let key_down = key_down.clone();
                        menu.item(PopupMenuItem::new("Rename workspace…").on_click(
                            move |_, window, cx| {
                                if let Some(this) = rename.upgrade() {
                                    let key = key_rename.clone();
                                    this.update(cx, |app, cx| {
                                        app.ws_rename_key = Some(key);
                                        app.open_workspace_rename_dialog(window, cx);
                                    });
                                }
                            },
                        ))
                        .item(
                            PopupMenuItem::new(if collapsed { "Expand" } else { "Collapse" })
                                .on_click(move |_, _, cx| {
                                    if let Some(this) = collapse.upgrade() {
                                        let key = key_collapse.clone();
                                        this.update(cx, |app, cx| app.toggle_collapsed(&key, cx));
                                    }
                                }),
                        )
                        .separator()
                        .item(PopupMenuItem::new("Move up").disabled(!can_up).on_click(
                            move |_, _, cx| {
                                if let Some(this) = up.upgrade() {
                                    let key = key_up.clone();
                                    this.update(cx, |app, cx| app.move_workspace(&key, -1, cx));
                                }
                            },
                        ))
                        .item(
                            PopupMenuItem::new("Move down")
                                .disabled(!can_down)
                                .on_click(move |_, _, cx| {
                                    if let Some(this) = down.upgrade() {
                                        let key = key_down.clone();
                                        this.update(cx, |app, cx| app.move_workspace(&key, 1, cx));
                                    }
                                }),
                        )
                    }),
            )
    }

    /// One session: title, meta, current marker, and the actions pi can carry
    /// out on it. In manual order the row can be dragged within its workspace.
    fn session_row(
        &self,
        theme: &Theme,
        session: &crate::session_index::IndexedSession,
        current: &str,
        archived: bool,
    ) -> impl IntoElement {
        let path = session.path.display().to_string();
        let label = session.label();
        let id = session.id.clone();
        let meta = format!(
            "{} · {} msg",
            crate::session_index::ago(session.modified, crate::session_index::now_ms()),
            session.messages
        );
        let is_current = !current.is_empty() && current == path;
        let cwd = session
            .cwd
            .clone()
            .unwrap_or_else(|| "cwd unknown".to_string());
        let manual = self.ws.sort == model::Sort::Manual;
        let hover = theme.muted.opacity(0.7);
        let muted = theme.muted_foreground;
        let active_bg = theme.muted;
        let accent = theme.accent;

        let open_path = path.clone();
        let weak = self.me.clone();
        let more_path = path.clone();
        let rename_path = path.clone();
        let rename_label = label.clone();
        let archive_path = path.clone();
        let copy_id = id.clone();
        let drop_target = path.clone();
        let weak_rename = self.me.clone();
        let weak_archive = self.me.clone();
        let weak_copy = self.me.clone();
        let weak_drop = self.me.clone();

        h_flex()
            .id(ElementId::Name(format!("session-{path}").into()))
            .w_full()
            .gap_1()
            .items_center()
            .px_1()
            .py_0p5()
            .rounded(theme.radius)
            .cursor_pointer()
            .when(is_current, |this| this.bg(active_bg))
            .hover(move |this| this.bg(hover))
            .child(
                // Only the text opens the session: the menu button next to it
                // must keep its own clicks.
                v_flex()
                    .id(ElementId::Name(format!("session-open-{path}").into()))
                    .flex_1()
                    .min_w_0()
                    .gap_0()
                    .cursor_pointer()
                    .on_click(move |_, _, cx| {
                        if let Some(this) = weak.upgrade() {
                            let path = open_path.clone();
                            this.update(cx, |app, cx| app.open_session_path(&path, cx));
                        }
                    })
                    .child(
                        h_flex()
                            .gap_1()
                            .items_center()
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_sm()
                                    .when(archived, |this| this.text_color(muted))
                                    .child(label),
                            )
                            .when(is_current, |this| {
                                this.child(div().size(px(4.)).rounded_full().bg(accent))
                            })
                            .when(archived, |this| {
                                this.child(div().text_xs().text_color(muted).child("archived"))
                            }),
                    )
                    .child(div().truncate().text_xs().text_color(muted).child(meta)),
            )
            .child(
                Button::new(format!("session-more-{path}"))
                    .ghost()
                    .xsmall()
                    .icon(IconName::Ellipsis)
                    .dropdown_menu(move |menu, _, _| {
                        let rename = weak_rename.clone();
                        let archive = weak_archive.clone();
                        let copy = weak_copy.clone();
                        let path = more_path.clone();
                        let rpath = rename_path.clone();
                        let rlabel = rename_label.clone();
                        let apath = archive_path.clone();
                        let cid = copy_id.clone();
                        menu.item(
                            PopupMenuItem::new("Rename…").on_click(move |_, window, cx| {
                                if let Some(this) = rename.upgrade() {
                                    let path = rpath.clone();
                                    let label = rlabel.clone();
                                    this.update(cx, |app, cx| {
                                        app.rename_session_at(&path, &label, window, cx)
                                    });
                                }
                            }),
                        )
                        .item(
                            PopupMenuItem::new(if archived { "Unarchive" } else { "Archive" })
                                .on_click(move |_, _, cx| {
                                    if let Some(this) = archive.upgrade() {
                                        let path = apath.clone();
                                        this.update(cx, |app, cx| {
                                            app.archive_session(&path, !archived, cx)
                                        });
                                    }
                                }),
                        )
                        .item(
                            PopupMenuItem::new("Copy session ID")
                                .disabled(cid.is_empty())
                                .on_click(move |_, _, cx| {
                                    if let Some(this) = copy.upgrade() {
                                        let id = cid.clone();
                                        this.update(cx, |app, cx| app.copy_session_id(&id, cx));
                                    }
                                }),
                        )
                        .separator()
                        .item(PopupMenuItem::new(cwd.clone()).disabled(true))
                        .item(PopupMenuItem::label(truncate(&path, 60)))
                    }),
            )
            .when(manual, |this| {
                this.on_drag(drop_target.clone(), move |label: &String, _, _, cx| {
                    cx.new(|_| DraggedSession {
                        label: label.clone(),
                    })
                })
                .on_drop::<String>(move |moved, _, cx| {
                    if let Some(this) = weak_drop.upgrade() {
                        let target = drop_target.clone();
                        this.update(cx, |app, cx| app.drop_session(moved, &target, cx));
                    }
                })
            })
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
            .child(self.workspace_header(&theme, cx))
            .child(self.search_row(cx))
            .child(self.workdir_line(&theme, cx))
            .child(
                v_flex()
                    .id("workspace-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(v_flex().gap_0p5().children(self.workspace_rows(&theme, cx))),
            )
            .child(
                Button::new("open-settings")
                    .ghost()
                    .xsmall()
                    .w_full()
                    .icon(IconName::Settings)
                    .label("Settings")
                    .tooltip("Models, pi's files and this app's preferences")
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.action(UiAction::Settings, window, cx)
                    })),
            )
    }

    /// The two faces of the session, the way the reference presents them. Both
    /// read the same RPC data; picking one never touches pi.
    pub(super) fn view_tabs(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let selected = match self.view {
            View::Conversation => 0,
            View::Trajectory => 1,
        };
        let tabs = TabBar::new("view-tabs")
            .selected_index(selected)
            .on_click(cx.listener(|this, index: &usize, _, cx| {
                this.view = if *index == 1 {
                    View::Trajectory
                } else {
                    View::Conversation
                };
                cx.notify();
            }))
            .child(Tab::new().label("对话"))
            .child(Tab::new().label("轨迹"));

        h_flex()
            .w_full()
            .flex_shrink_0()
            .px_2()
            .pt_2()
            .gap_2()
            .items_center()
            .border_b_1()
            .border_color(theme.border)
            .child(tabs)
            .child(div().flex_1())
            .child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(match self.view {
                        View::Conversation => format!("{} message(s)", self.conv.rows()),
                        View::Trajectory => {
                            let count = self.entries.len();
                            format!("{count} entr{}", if count == 1 { "y" } else { "ies" })
                        }
                    }),
            )
    }

    /// The session log as a trajectory: a lane band positioned by each entry's
    /// own timestamp, the branch pi reports, and every entry in session order.
    /// Everything comes from `get_entries`/`get_tree` plus `entry_appended`, so
    /// it fills in while the agent runs.
    pub(super) fn trajectory(&self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        let query = self.tree_filter.read(cx).value().to_lowercase();

        let lane_color = |lane: model::Lane| match lane {
            model::Lane::Input => theme.accent,
            model::Lane::Model => theme.success,
            model::Lane::Tool => theme.warning,
            model::Lane::Other => theme.muted_foreground,
        };

        let views = h_flex()
            .gap_1()
            .children(TreeView::ALL.iter().map(|candidate| {
                let picked = *candidate;
                Button::new(format!("trajectory-view-{}", picked.label()))
                    .xsmall()
                    .ghost()
                    .selected(picked == self.tree_view)
                    .label(picked.label())
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.tree_view = picked;
                        cx.notify();
                    }))
            }));

        // 96 columns keep the band cheap to paint while still showing gaps.
        let grid = model::track_slots(&self.entries, 96);
        let first_clock = self
            .entries
            .iter()
            .find(|entry| !entry.clock.is_empty())
            .map(|entry| entry.clock.clone())
            .unwrap_or_default();
        let last_clock = self
            .entries
            .iter()
            .rev()
            .find(|entry| !entry.clock.is_empty())
            .map(|entry| entry.clock.clone())
            .unwrap_or_default();

        let mut lanes: Vec<Div> = Vec::new();
        for (lane_ix, lane) in [
            model::Lane::Input,
            model::Lane::Model,
            model::Lane::Tool,
            model::Lane::Other,
        ]
        .into_iter()
        .enumerate()
        {
            let color = lane_color(lane);
            let cells: Vec<Div> = grid
                .iter()
                .map(|slot| {
                    div()
                        .flex_1()
                        .h(px(9.))
                        .rounded(px(1.))
                        .when(slot[lane_ix], |this| this.bg(color))
                })
                .collect();
            let count = self
                .entries
                .iter()
                .filter(|entry| entry.lane() == lane)
                .count();
            lanes.push(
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
                    .child(h_flex().flex_1().min_w_0().gap_0p5().children(cells))
                    .child(
                        div()
                            .w(px(56.))
                            .flex_shrink_0()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(count.to_string()),
                    ),
            );
        }

        let rows: Vec<model::EntryRow> = self
            .entries
            .iter()
            .filter(|row| self.tree_view.wants(row))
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
                            .w(px(56.))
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
                            .w(px(104.))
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
                            .child(truncate(&entry.preview, 150)),
                    ),
            );
        }
        if list.is_empty() {
            list.push(
                div()
                    .p_2()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(if self.entries.is_empty() {
                        "pi has not reported any session entries yet."
                    } else {
                        "No entries match this view and filter."
                    }),
            );
        }

        let mut branches: Vec<Div> = Vec::new();
        for entry in &self.tree {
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
                            .child(truncate(&entry.label, 34)),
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

        v_flex()
            .w_full()
            .h_full()
            .min_h_0()
            .child(
                h_flex()
                    .px_2()
                    .py_1()
                    .gap_2()
                    .items_center()
                    .justify_between()
                    .child(views)
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(div().w(px(220.)).child(Input::new(&self.tree_filter)))
                            .child(
                                Button::new("trajectory-load")
                                    .ghost()
                                    .xsmall()
                                    .label("Load entries")
                                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                        this.action(UiAction::LoadEntries, window, cx)
                                    })),
                            ),
                    ),
            )
            .child(
                div()
                    .mx_2()
                    .p_2()
                    .rounded(theme.radius)
                    .bg(theme.muted)
                    .child(
                        v_flex().gap_1().children(lanes).child(
                            h_flex()
                                .gap_2()
                                .child(div().w(px(52.)).flex_shrink_0())
                                .child(
                                    h_flex()
                                        .flex_1()
                                        .justify_between()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .child(first_clock)
                                        .child(last_clock),
                                ),
                        ),
                    ),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .gap_3()
                    .px_2()
                    .py_2()
                    .child(
                        v_flex()
                            .gap_1()
                            .w(px(220.))
                            .h_full()
                            .min_h_0()
                            .flex_shrink_0()
                            .child(section(&theme, "BRANCH"))
                            .child(
                                div()
                                    .id("trajectory-branch")
                                    .flex_1()
                                    .min_h_0()
                                    .overflow_y_scroll()
                                    .child(v_flex().gap_0().children(branches)),
                            ),
                    )
                    .child(
                        v_flex()
                            .gap_1()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .min_h_0()
                            .child(section(&theme, "ENTRIES"))
                            .child(
                                div()
                                    .id("trajectory-entries")
                                    .flex_1()
                                    .min_h_0()
                                    .overflow_y_scroll()
                                    .child(v_flex().gap_0().children(list)),
                            ),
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

    /// The menu pi's own editor draws above the prompt: `/` commands while a
    /// name is typed, `@` paths while a mention is typed, and a hint while the
    /// prompt is empty. Rows either run one client action or write text back.
    /// The menu that sits above the prompt, where the TUI keeps its own.
    ///
    /// It is derived from the text alone: a `/` name gives pi's commands plus
    /// the client built-ins, an `@` path gives the project's files. The arrows
    /// walk the whole list and the window follows the highlight.
    fn prompt_menu(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        const ROWS: usize = 8;
        let text = self.composer.read(cx).value().to_string();
        let items = self.menu_items(&text);
        let mut rows: Vec<AnyElement> = Vec::new();
        let mut counter: Option<String> = None;

        if items.is_empty() {
            if let Some(query) = model::query(&text) {
                rows.push(
                    self.menu_note(theme, format!("No command matches /{query}"))
                        .into_any_element(),
                );
            } else if let Some((_, query)) = model::mention_query(&text) {
                rows.push(
                    self.menu_note(theme, format!("No file matches @{query}"))
                        .into_any_element(),
                );
            }
        } else {
            let total = items.len();
            let index = self.menu_index.min(total - 1);
            let start = if total > ROWS {
                (index + 1).saturating_sub(ROWS)
            } else {
                0
            };
            for (offset, pick) in items.iter().enumerate().skip(start).take(ROWS) {
                let (name, detail, source) = match pick {
                    MenuPick::Command(entry) => {
                        (format!("/{}", entry.name), entry.detail(), entry.source)
                    }
                    MenuPick::File(path) => (format!("@{path}"), String::new(), "file"),
                };
                let pick = pick.clone();
                rows.push(
                    self.menu_row(theme, offset == index, name, detail, source)
                        .id(ElementId::Name(format!("menu-row-{offset}").into()))
                        .hover(|this| this.bg(theme.muted))
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            this.menu_index = offset;
                            this.accept_menu(pick.clone(), window, cx)
                        }))
                        .into_any_element(),
                );
            }
            if total > 1 {
                counter = Some(format!("{}/{} · ↑↓ move · Enter to run", index + 1, total));
            }
        }

        let mut menu = v_flex().gap_0p5().px_1();
        if !rows.is_empty() {
            menu = menu.children(rows);
        }
        if let Some(counter) = counter {
            menu = menu.child(self.menu_note(theme, counter));
        }
        menu
    }

    fn menu_row(
        &self,
        theme: &Theme,
        selected: bool,
        name: String,
        detail: String,
        source: &str,
    ) -> Div {
        let detail_color = if selected {
            theme.accent_foreground
        } else {
            theme.muted_foreground
        };
        h_flex()
            .w_full()
            .gap_2()
            .items_center()
            .px_2()
            .py_0p5()
            .rounded(theme.radius)
            .when(selected, |this| this.bg(theme.accent))
            .child(
                div()
                    .w(px(190.))
                    .flex_shrink_0()
                    .truncate()
                    .font_family(theme.mono_font_family.clone())
                    .text_sm()
                    .child(name),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_xs()
                    .text_color(detail_color)
                    .child(detail),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .text_xs()
                    .text_color(detail_color)
                    .child(source.to_string()),
            )
    }

    fn menu_note(&self, theme: &Theme, text: String) -> Div {
        div()
            .px_2()
            .py_1()
            .text_xs()
            .text_color(theme.muted_foreground)
            .child(text)
    }

    pub(super) fn composer_view(
        &self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = cx.theme().clone();
        let streaming = self.status.streaming;
        // The model and the thinking level belong next to the prompt: that is
        // where pi's TUI switches them from, and the composer is the only place
        // that has the context of what is about to be sent.
        let model_label = self
            .status
            .model
            .as_ref()
            .map(|model| truncate(&model.name, 26))
            .unwrap_or_else(|| "no model".to_string());
        let thinking_label = if self.status.thinking_level.is_empty() {
            "thinking off".to_string()
        } else {
            format!("thinking {}", self.status.thinking_level)
        };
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

        let prompt_empty = self.composer.read(cx).value().is_empty();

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
            .child(self.prompt_menu(&theme, cx))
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
                        Button::new("composer-model")
                            .ghost()
                            .xsmall()
                            .icon(IconName::Bot)
                            .label(model_label)
                            .tooltip("Switch model")
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.open_model_dialog(window, cx)
                            })),
                    )
                    .child(
                        Button::new("composer-thinking")
                            .ghost()
                            .xsmall()
                            .icon(IconName::Brain)
                            .label(thinking_label)
                            .tooltip("Thinking level")
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.open_thinking_dialog(window, cx)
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
            .when(prompt_empty, |this| {
                this.child(self.suggest_row(&theme, cx))
            })
            .child(box_view)
            .children(self.widget_rows("belowEditor", &theme))
    }

    /// Chips for an empty prompt. Each one is backed by a value pi reported, so
    /// nothing here is a guess: no model, no chip about models.
    fn suggest_row(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let items = self.suggest_items(cx);
        h_flex()
            .gap_1()
            .flex_wrap()
            .px_1()
            .children(items.into_iter().enumerate().map(|(ix, item)| {
                let (icon, color) = match item.kind {
                    model::SuggestKind::Action => (IconName::Wrench, theme.muted_foreground),
                    model::SuggestKind::Context => (IconName::Layers, theme.info),
                    model::SuggestKind::Session => {
                        (IconName::MessageSquare, theme.muted_foreground)
                    }
                    model::SuggestKind::Caution => (IconName::TriangleAlert, theme.warning),
                };
                Button::new(format!("suggest-{ix}"))
                    .ghost()
                    .xsmall()
                    .icon(icon)
                    .label(item.label.clone())
                    .tooltip(item.tooltip.clone())
                    .text_color(color)
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.run_suggestion(ix, window, cx)
                    }))
            }))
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
            InspectorTab::Bash => 1,
        };
        let tabs = TabBar::new("inspector-tabs")
            .selected_index(selected)
            .on_click(cx.listener(|this, index: &usize, window, cx| {
                let action = match index {
                    1 => UiAction::TabBash,
                    _ => UiAction::TabSession,
                };
                this.action(action, window, cx);
            }))
            .child(Tab::new().label("Session"))
            .child(Tab::new().label("Bash"));

        v_flex()
            .w(px(316.))
            .h_full()
            .flex_shrink_0()
            .border_l_1()
            .border_color(theme.border)
            .bg(theme.sidebar)
            .child(
                h_flex()
                    .px_2()
                    .pt_2()
                    .gap_1()
                    .items_center()
                    .justify_between()
                    .child(tabs),
            )
            .child({
                let body: AnyElement = match self.inspector_tab {
                    InspectorTab::Session => self.inspector_session(&theme, cx).into_any_element(),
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
            .child(self.cwd.to_string())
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
    }
}

/// The chip that follows the pointer while a session is dragged.
pub(super) struct DraggedSession {
    label: String,
}

impl Render for DraggedSession {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        div()
            .px_2()
            .py_1()
            .rounded_md()
            .bg(theme.accent)
            .text_color(theme.accent_foreground)
            .text_xs()
            .child(self.label.clone())
    }
}
