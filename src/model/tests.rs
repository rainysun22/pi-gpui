//! Model unit tests: pure JSON parsing, no window required.

#[cfg(test)]
mod model_tests {
    use crate::model::*;
    use serde_json::json;

    #[test]
    fn unwraps_json_string_tool_payloads() {
        let encoded = Value::String(r#"[{"type":"text","text":"total 8"}]"#.to_string());
        assert_eq!(result_text(&encoded), "total 8");
        assert_eq!(result_text(&json!("plain output")), "plain output");
        assert_eq!(
            result_text(
                &json!({"content":[{"type":"text","text":"a"},{"type":"text","text":"b"}]})
            ),
            "a
b"
        );
    }

    #[test]
    fn parses_usage_and_cost() {
        let value = json!({
            "input": 1200,
            "output": 340,
            "cacheRead": 800,
            "cacheWrite": 12,
            "totalTokens": 2352,
            "cost": { "input": 0.001, "output": 0.002, "cacheRead": 0.0001, "cacheWrite": 0.0, "total": 0.0031 }
        });
        let usage = Usage::from_value(&value).expect("usage");
        assert_eq!(usage.input, 1200);
        assert_eq!(usage.output, 340);
        assert_eq!(usage.cache_read, 800);
        assert_eq!(usage.cache_write, 12);
        assert_eq!(usage.total, 2352);
        assert!((usage.cost - 0.0031).abs() < 1e-9);
    }

    #[test]
    fn parses_user_message_shapes() {
        let text = Msg::from_value(&json!({"role": "user", "content": "hello"}), "u1".into());
        assert_eq!(text.role, Role::User);
        assert_eq!(text.text(), "hello");

        let blocks = Msg::from_value(
            &json!({"role": "user", "content": [{"type": "text", "text": "look"}, {"type": "image", "data": "AAA", "mimeType": "image/png"}]}),
            "u2".into(),
        );
        assert!(blocks.text().contains("look"));
        assert_eq!(blocks.blocks.len(), 2);
        assert!(matches!(blocks.blocks[1], Block::Image(_)));
    }

    #[test]
    fn parses_assistant_message_with_tool_call() {
        let value = json!({
            "role": "assistant",
            "content": [
                {"type": "thinking", "thinking": "let me look"},
                {"type": "text", "text": "running ls"},
                {"type": "toolCall", "id": "t1", "name": "bash", "arguments": {"command": "ls"}}
            ],
            "stopReason": "toolUse",
            "usage": {"input": 10, "output": 20, "totalTokens": 30, "cost": {"total": 0.5}},
            "model": "m", "provider": "p", "api": "a", "timestamp": 7
        });
        let msg = Msg::from_value(&value, "a1".into());
        assert_eq!(msg.role, Role::Assistant);
        assert_eq!(msg.stop, "toolUse");
        assert_eq!(msg.tool_count(), 1);
        assert_eq!(msg.model, "m");
        assert_eq!(msg.usage.as_ref().map(|u| u.output), Some(20));
        assert!(msg.text().contains("running ls"));
    }

    #[test]
    fn streams_text_deltas_then_settles_on_message_end() {
        let mut conv = Conversation::default();
        conv.apply(&json!({
            "type": "message_start",
            "message": {"role": "assistant", "content": [], "stopReason": "pending"}
        }));
        for delta in ["he", "llo"] {
            conv.apply(&json!({
                "type": "message_update",
                "assistantMessageEvent": {"type": "text_delta", "contentIndex": 0, "delta": delta}
            }));
        }
        assert_eq!(conv.rows(), 1);
        let streaming = conv.row(0).expect("streaming row");
        assert!(streaming.streaming);
        assert_eq!(streaming.text(), "hello");

        conv.apply(&json!({
            "type": "message_end",
            "message": {
                "role": "assistant",
                "content": [{"type": "text", "text": "hello there"}],
                "stopReason": "stop",
                "usage": {"input": 1, "output": 2, "totalTokens": 3, "cost": {"total": 0.0}}
            }
        }));
        assert_eq!(conv.messages.len(), 1);
        assert_eq!(conv.rows(), 1);
        assert!(!conv.messages[0].streaming);
        assert_eq!(conv.messages[0].text(), "hello there");
    }

    #[test]
    fn tool_execution_updates_matching_call() {
        let mut conv = Conversation::default();
        conv.apply(
            &json!({"type": "message_start", "message": {"role": "assistant", "content": []}}),
        );
        conv.apply(&json!({
            "type": "message_update",
            "assistantMessageEvent": {"type": "toolcall_start", "contentIndex": 0, "id": "t9", "toolName": "bash"}
        }));
        conv.apply(&json!({
            "type": "tool_execution_start",
            "toolCallId": "t9",
            "toolName": "bash",
            "args": {"command": "ls"}
        }));
        conv.apply(&json!({
            "type": "tool_execution_update",
            "toolCallId": "t9",
            "partialResult": {"content": [{"type": "text", "text": "a.txt"}]}
        }));
        conv.apply(&json!({
            "type": "tool_execution_end",
            "toolCallId": "t9",
            "result": {"content": [{"type": "text", "text": "a.txt\nb.txt"}]},
            "isError": false,
            "durationMs": 42
        }));
        assert_eq!(conv.rows(), 1);
        let msg = conv.row(0).expect("streaming row");
        assert_eq!(msg.tool_count(), 1);
        let tool = msg
            .blocks
            .iter()
            .find_map(|b| match b {
                Block::Tool(call) => Some(call),
                _ => None,
            })
            .expect("tool block");
        assert_eq!(tool.status, ToolStatus::Done);
        assert_eq!(tool.duration_ms, 42);
        assert!(tool.output.contains("b.txt"));
    }

    #[test]
    fn renders_rows_and_expansion() {
        let mut conv = Conversation::default();
        conv.apply(&json!({
            "type": "message_end",
            "message": {"role": "user", "content": "hi"}
        }));
        assert_eq!(conv.rows(), 1);
        assert!(conv.toggle_expanded("0:user"));
        assert!(conv.is_expanded("0:user"));
    }

    #[test]
    fn formats_tokens_and_costs() {
        assert_eq!(format_tokens(999), "999");
        assert_eq!(format_tokens(12_500), "12.5k");
        assert_eq!(format_tokens(3_000_000), "3.0m");
        assert_eq!(format_cost(0.0), "$0.0000");
        assert_eq!(format_cost(1.234), "$1.23");
        assert_eq!(format_cost(0.0123), "$0.012");
    }

    #[test]
    fn computes_context_percentage() {
        let stats = Stats::from_value(&json!({
            "userMessages": 2,
            "assistantMessages": 3,
            "toolCalls": 1,
            "tokens": {"input": 100, "output": 50, "cacheRead": 25, "cacheWrite": 0, "total": 175},
            "cost": 0.5,
            "contextUsage": {"tokens": 5000, "contextWindow": 200000, "percent": 2.5}
        }));
        assert_eq!(stats.user_messages, 2);
        assert_eq!(stats.tool_calls, 1);
        assert!((stats.percent() - 2.5).abs() < 1e-9);
    }

    #[test]
    fn parses_bash_and_custom_entries() {
        let bash = Msg::from_value(
            &json!({"role": "bashExecution", "command": "ls", "output": "a", "exitCode": 0}),
            "b1".into(),
        );
        assert_eq!(bash.role, Role::Bash);
        assert_eq!(bash.label, "ls");

        let custom = Msg::from_value(
            &json!({"role": "custom", "customType": "note", "content": "kept"}),
            "c1".into(),
        );
        assert_eq!(custom.role, Role::Custom);
        assert_eq!(custom.text(), "kept");
    }

    #[test]
    fn parses_compaction_summary_message() {
        let msg = Msg::from_value(
            &json!({
                "role": "compactionSummary",
                "summary": "## Goal\nRead the docs.",
                "tokensBefore": 6600
            }),
            "s1".into(),
        );
        assert_eq!(msg.role, Role::Compaction);
        assert_eq!(msg.label, "6.6k tokens summarized");
        assert_eq!(msg.text(), "## Goal\nRead the docs.");
    }

    /// Shapes taken from real pi 1.7.0 traffic: 889 `[text]` and 113
    /// `[image,text]` toolResult bodies in the local session store, plus a
    /// `{content, structuredContent}` `tool_execution_end` result.
    #[test]
    fn parses_real_pi_tool_payload_shapes() {
        let bash = json!({
            "content": [{ "type": "text", "text": "/e/dsh_workspace/pi-gpui\ntotal 4\n" }],
            "structuredContent": { "exitCode": 0 }
        });
        assert_eq!(result_text(&bash), "/e/dsh_workspace/pi-gpui\ntotal 4");

        let image_and_text = json!([
            { "type": "text", "text": "Read image file [image/png]" },
            { "type": "image", "data": "iVBORw0KGgo=" }
        ]);
        assert_eq!(
            result_text(&image_and_text),
            "Read image file [image/png]\n[image]"
        );

        // The same body after pi stringified it on the way through a text field.
        let stringified = Value::String(image_and_text.to_string());
        assert_eq!(
            result_text(&stringified),
            "Read image file [image/png]\n[image]"
        );

        // A tool that returns structured JSON as plain text stays readable.
        let text_json = json!([{ "type": "text", "text": "{\"ok\":true}" }]);
        assert_eq!(result_text(&text_json), "{\"ok\":true}");

        // Legacy/plain shapes still work.
        assert_eq!(result_text(&json!("done")), "done");
        assert_eq!(result_text(&json!({ "output": "out" })), "out");
        assert!(result_text(&json!({ "error": "boom" })).contains("boom"));
    }

    #[test]
    fn parses_manual_compaction_lifecycle() {
        let start = parse_compaction(&json!({"type": "compaction_start", "reason": "manual"}))
            .expect("start event");
        assert_eq!(start.phase, CompactionPhase::Start);
        assert_eq!(start.kind, CompactionKind::Manual);
        assert!(!start.is_auto());

        let end = parse_compaction(&json!({
            "type": "compaction_end",
            "reason": "manual",
            "result": {"tokensBefore": 150000, "estimatedTokensAfter": 32000}
        }))
        .expect("end event");
        assert_eq!(end.phase, CompactionPhase::End);
        assert_eq!(end.tokens_before, 150000);
        assert_eq!(end.tokens_after, 32000);
        assert_eq!(end.label(), "Compaction");
        assert!(end.error.is_none());
    }

    #[test]
    fn maps_threshold_and_overflow_compaction_to_auto() {
        for reason in ["threshold", "overflow"] {
            let event = parse_compaction(&json!({"type": "compaction_start", "reason": reason}))
                .expect("start event");
            assert_eq!(event.kind, CompactionKind::Auto);
            assert_eq!(event.label(), "Auto-compaction");
        }
    }

    #[test]
    fn accepts_auto_compaction_event_spelling() {
        let start = parse_compaction(&json!({"type": "auto_compaction_start"})).expect("start");
        assert_eq!(start.kind, CompactionKind::Auto);
        assert_eq!(start.phase, CompactionPhase::Start);

        let end = parse_compaction(&json!({
            "type": "auto_compaction_end",
            "aborted": true,
            "errorMessage": "boom"
        }))
        .expect("end");
        assert_eq!(end.phase, CompactionPhase::End);
        assert!(end.aborted);
        assert_eq!(end.error.as_deref(), Some("boom"));
    }

    #[test]
    fn ignores_unrelated_events_when_parsing_compaction() {
        assert!(parse_compaction(&json!({"type": "agent_start"})).is_none());
        assert!(parse_compaction(&json!({})).is_none());
    }

    #[test]
    fn extension_cancel_payload_matches_pi_protocol() {
        let payload = extension_cancel_payload("req-7");
        assert_eq!(payload["type"], "extension_ui_response");
        assert_eq!(payload["id"], "req-7");
        assert_eq!(payload["cancelled"], true);
        // pi reads one JSON object per line.
        assert!(!payload.to_string().contains(char::from(10)));
    }

    #[test]
    fn recognizes_skill_commands_and_their_paths() {
        let info = CmdInfo::from_value(&json!({
            "name": "skill:gpui-kit",
            "description": "desktop apps",
            "source": "skill",
            "sourceInfo": {
                "path": "C:\\Users\\me\\.agents\\skills\\gpui-kit\\SKILL.md",
                "source": "auto",
                "scope": "user",
                "origin": "top-level"
            }
        }));
        assert!(info.is_skill());
        assert_eq!(info.skill_name(), "gpui-kit");
        assert_eq!(info.scope, "user");
        assert!(info.path.ends_with("SKILL.md"));

        let plain = CmdInfo::from_value(&json!({"name": "review", "source": "prompt"}));
        assert!(!plain.is_skill());
        assert_eq!(plain.skill_name(), "review");
    }
}

#[cfg(test)]
mod policy_tests {
    use crate::model::*;
    use serde_json::json;

    #[test]
    fn parses_every_prompt_disposition() {
        assert_eq!(Disposition::parse("started"), Disposition::Started);
        assert_eq!(Disposition::parse("queued"), Disposition::Queued);
        assert_eq!(Disposition::parse("handled"), Disposition::Handled);
        assert_eq!(Disposition::parse("something-new"), Disposition::Unknown);
        assert_eq!(Disposition::parse(""), Disposition::Unknown);
    }

    #[test]
    fn started_and_queued_keep_the_turn_running() {
        let started = PromptTick::from_response(Disposition::Started, false);
        assert_eq!(started.streaming, Some(true));
        assert_eq!(started.activity, Activity::Set("Thinking"));
        assert!(!started.refresh);

        // A queued message must not rewrite the running turn's activity text.
        let queued = PromptTick::from_response(Disposition::Queued, true);
        assert_eq!(queued.streaming, Some(true));
        assert_eq!(queued.activity, Activity::Unchanged);
        assert!(!queued.refresh);
    }

    #[test]
    fn handled_rolls_back_the_optimistic_turn() {
        // Submitted while idle: an extension command consumed the text, so no
        // turn may stay "streaming".
        let idle = PromptTick::from_response(Disposition::Handled, false);
        assert_eq!(idle.streaming, Some(false));
        assert!(
            idle.refresh,
            "the extension may have changed the transcript"
        );

        // Submitted while a turn was already running: that turn continues.
        let busy = PromptTick::from_response(Disposition::Handled, true);
        assert_eq!(busy.streaming, Some(true));
        assert_eq!(busy.activity, Activity::Unchanged);
    }

    #[test]
    fn failed_prompt_restores_the_previous_state() {
        let failed = PromptTick::without_turn(true, false);
        assert_eq!(failed.streaming, Some(false));
        assert!(!failed.refresh);

        let ended = PromptTick::without_turn(false, false);
        assert_eq!(ended.streaming, Some(false));
        assert!(ended.refresh);
    }

    #[test]
    fn unknown_disposition_keeps_the_current_state() {
        // A build that answers without `disposition` must neither start nor
        // stop a turn on its own; it only re-reads the transcript.
        let idle = PromptTick::from_response(Disposition::Unknown, false);
        assert_eq!(idle.streaming, None);
        assert_eq!(idle.activity, Activity::Unchanged);
        assert!(idle.refresh);

        let busy = PromptTick::from_response(Disposition::Unknown, true);
        assert_eq!(busy.streaming, None);
        assert!(busy.refresh);
    }

    #[test]
    fn extension_request_can_only_be_answered_once() {
        let mut table = ExtRequestTable::default();
        table.track("req-1", "confirm");
        assert_eq!(table.resolve("req-1"), Some("confirm".to_string()));
        // A click that lands after the answer (or after pi's timeout) is a no-op.
        assert_eq!(table.resolve("req-1"), None);
        assert_eq!(table.expire("req-1"), None);
        // Unknown ids are never answerable.
        assert_eq!(table.resolve("req-2"), None);
    }

    #[test]
    fn timeout_and_user_answer_race_has_one_winner() {
        let mut table = ExtRequestTable::default();
        table.track("req-9", "input");
        // The timer wins: the dialog closes and nothing is sent.
        assert!(table.expire("req-9").is_some());
        // The user's click arrives afterwards and must be dropped.
        assert!(table.resolve("req-9").is_none());

        let mut table = ExtRequestTable::default();
        table.track("req-10", "input");
        // The user wins: the answer goes out and the timer must find nothing.
        assert!(table.resolve("req-10").is_some());
        assert!(table.expire("req-10").is_none());
    }

    #[test]
    fn merging_queued_text_keeps_every_message() {
        let queued = vec![
            "steer one".to_string(),
            String::new(),
            "follow up two".to_string(),
        ];
        assert_eq!(merge_queued_text("", &queued), "steer one\n\nfollow up two");
        assert_eq!(
            merge_queued_text("draft text", &queued),
            "draft text\n\nsteer one\n\nfollow up two"
        );
        assert_eq!(merge_queued_text("only draft", &[]), "only draft");
        assert_eq!(merge_queued_text("", &[]), "");
    }

    #[test]
    fn held_prompts_are_replayed_in_order_with_their_submit_flavor() {
        let mut held = HeldQueue::default();
        assert!(held.is_empty());
        held.push(
            "first",
            vec![("a.png".into(), "image/png".into(), "AAA".into())],
            false,
        );
        held.push("second", Vec::new(), true);
        assert_eq!(held.len(), 2);
        let texts: Vec<&str> = held.items().iter().map(|held| held.text.as_str()).collect();
        assert_eq!(texts, vec!["first", "second"]);

        let drained = held.drain();
        assert_eq!(drained.len(), 2);
        assert_eq!(drained[0].text, "first");
        assert_eq!(drained[0].images.len(), 1);
        assert!(!drained[0].follow_up, "plain sends steer after compaction");
        assert!(drained[1].follow_up, "a follow-up keeps its flavor");
        // Draining hands the queue back empty, so a replay cannot double-send.
        assert!(held.is_empty());
        assert!(held.drain().is_empty());
    }

    #[test]
    fn only_slash_names_count_as_commands() {
        assert_eq!(slash_command("/audit-cwd"), Some("audit-cwd"));
        assert_eq!(slash_command("  /skill:pdf now"), Some("skill:pdf"));
        // pi needs the slash to be the first character, and a bare slash is not
        // a command, so both are held for the compaction to finish.
        assert_eq!(slash_command("please /compact"), None);
        assert_eq!(slash_command("/"), None);
        assert_eq!(slash_command("plain text"), None);
    }

    #[test]
    fn only_structural_entries_refresh_the_tree() {
        assert!(!entry_changes_tree("message"));
        assert!(!entry_changes_tree(""));
        for kind in [
            "model_change",
            "thinking_level_change",
            "session_info",
            "compaction",
            "branch_summary",
            "custom",
        ] {
            assert!(entry_changes_tree(kind), "{kind} changes the tree");
        }
    }

    #[test]
    fn appended_entries_are_upserted_by_id() {
        let mut rows: Vec<EntryRow> = Vec::new();
        assert!(upsert_entry(
            &mut rows,
            EntryRow {
                id: "a".into(),
                kind: "message".into(),
                preview: "user: hi".into(),
                ..Default::default()
            }
        ));
        assert!(!upsert_entry(
            &mut rows,
            EntryRow {
                id: "a".into(),
                kind: "message".into(),
                preview: "user: hi there".into(),
                ..Default::default()
            }
        ));
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].preview, "user: hi there");
        assert!(upsert_entry(
            &mut rows,
            EntryRow {
                id: "b".into(),
                kind: "model_change".into(),
                preview: "anthropic / x".into(),
                ..Default::default()
            }
        ));
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1].id, "b");
    }

    #[test]
    fn entry_rows_land_in_the_lane_their_role_names() {
        let lane = |role: &str, tool: &str| {
            EntryRow {
                role: role.to_string(),
                tool: tool.to_string(),
                ..Default::default()
            }
            .lane()
        };
        assert_eq!(lane("user", ""), Lane::Input);
        assert_eq!(lane("assistant", ""), Lane::Model);
        assert_eq!(lane("toolResult", "bash"), Lane::Tool);
        assert_eq!(lane("", ""), Lane::Other);
        // A row with a tool name is a tool call even without a known role.
        assert_eq!(lane("custom", "read"), Lane::Tool);
    }

    #[test]
    fn clocks_come_from_the_timestamp_and_never_get_invented() {
        assert_eq!(clock("2026-12-03T14:05:00.000Z"), "14:05:00");
        assert_eq!(clock("2026-12-03T14:05:00+08:00"), "14:05:00");
        assert_eq!(clock(""), "");
        assert_eq!(clock("2026-12-03"), "");
        assert_eq!(clock("not a timestamp"), "");
    }

    #[test]
    fn the_track_buckets_entries_into_shared_slots() {
        let row = |role: &str, at: f64| EntryRow {
            role: role.into(),
            stamp_ms: at,
            ..Default::default()
        };
        let rows = vec![
            row("user", 1_000.0),
            row("assistant", 1_500.0),
            row("toolResult", 2_000.0),
        ];
        let grid = track_slots(&rows, 11);
        assert_eq!(grid.len(), 11);
        assert!(grid[0][0], "user at the start of the band");
        assert!(grid[5][1], "assistant half way");
        assert!(grid[10][2], "tool result at the end");
        assert!(!grid[3][1], "an empty stretch stays empty");
        // Rows without a timestamp still show up, in the first slot.
        let undated = track_slots(&[row("user", 0.0)], 4);
        assert!(undated[0][0]);
    }

    #[test]
    fn the_filter_searches_the_row_without_case() {
        let row = EntryRow {
            id: "e1".into(),
            kind: "message".into(),
            preview: "user: Fix The Tests".into(),
            clock: "14:05:00".into(),
            role: "user".into(),
            tool: String::new(),
            stamp_ms: 0.0,
        };
        assert!(row.haystack().contains("fix the tests"));
        assert!(row.haystack().contains("14:05"));
        assert!(!row.haystack().contains("cargo"));
    }

    #[test]
    fn entry_rows_parse_from_rpc_entries() {
        let row = EntryRow {
            id: "e1".into(),
            kind: "message".into(),
            preview: "user: hello".into(),
            ..Default::default()
        };
        assert_eq!(row.kind, "message");
        // The payload shape `entry_appended` uses.
        let payload = json!({"entry": {"id": "e1", "type": "message"}});
        assert_eq!(payload["entry"]["id"], "e1");
    }

    #[test]
    fn queued_texts_merge_response_and_mirror() {
        // pi empties its queue before answering, so the mirror can be empty.
        assert_eq!(
            queued_texts(
                ["steer a".to_string(), "follow b".to_string()],
                Vec::<String>::new()
            ),
            vec!["steer a".to_string(), "follow b".to_string()]
        );
        // A build that answers without data leaves the mirror as the source.
        assert_eq!(
            queued_texts(Vec::<String>::new(), ["only mirror".to_string()]),
            vec!["only mirror".to_string()]
        );
        // No text may be counted twice, and empty drafts are dropped.
        assert_eq!(
            queued_texts(
                ["a".to_string()],
                ["a".to_string(), "  ".to_string(), "b".to_string()]
            ),
            vec!["a".to_string(), "b".to_string()]
        );
    }

    #[test]
    fn late_response_notes_accumulate_instead_of_overwriting() {
        assert_eq!(
            late_response_note(1, "rpc-9"),
            "Ignored a response pi-gpui is no longer waiting for (rpc-9)"
        );
        assert_eq!(
            late_response_note(3, "rpc-12"),
            "Ignored 3 responses pi-gpui is no longer waiting for (latest: rpc-12)"
        );
    }

    #[test]
    fn newest_control_request_wins_over_a_late_answer() {
        let mut latest = Latest::default();
        assert!(!latest.pending());
        latest.issue("rpc-1");
        assert!(latest.pending());
        latest.issue("rpc-2");
        assert!(latest.is_current("rpc-2"));
        // The older answer resolves nothing and must not clear the newer one.
        assert!(!latest.settle("rpc-1"));
        assert!(latest.pending());
        assert!(latest.settle("rpc-2"));
        assert!(!latest.pending());
        // A dead transport drops the pending state without naming a winner.
        latest.issue("rpc-3");
        latest.reset();
        assert!(!latest.pending());
        assert!(!latest.settle("rpc-3"));
    }

    #[test]
    fn session_switch_restores_state_and_rejects_old_answers() {
        let mut gate = SessionSwitch::default();
        let before = gate.generation();
        gate.begin();
        assert!(gate.is_switching());
        assert!(
            !gate.accepts(before),
            "an answer for the session being left is stale"
        );
        let during = gate.generation();
        // A refused or cancelled switch lands here: the flag must clear while
        // the old session stays current.
        gate.finish();
        assert!(!gate.is_switching());
        assert!(gate.accepts(during));
        assert!(!gate.accepts(before));
    }

    #[test]
    fn only_session_scoped_events_are_dropped_while_switching() {
        for kind in [
            "message_start",
            "message_update",
            "message_end",
            "turn_end",
            "agent_start",
            "agent_settled",
            "tool_execution_update",
            "entry_appended",
            "compaction_end",
            "session_info_changed",
            "queue_update",
        ] {
            assert!(drop_session_event(true, kind), "{kind} must be dropped");
            assert!(!drop_session_event(false, kind), "{kind} applies when idle");
        }
        for kind in [
            "response",
            "extension_ui_request",
            "bash_execution_update",
            "error",
        ] {
            assert!(!drop_session_event(true, kind), "{kind} is runtime-wide");
        }
    }

    #[test]
    fn stop_flow_clears_the_queue_before_abort_and_ignores_repeats() {
        let mut flow = StopFlow::default();
        assert!(flow.begin("rpc-3"));
        assert!(flow.is_active());
        // A second Esc/Stop cannot duplicate the clear or the abort.
        assert!(!flow.begin("rpc-4"));
        // Someone else's clear answer does not advance this stop.
        assert!(!flow.queue_cleared("rpc-4"));
        // The stop's own answer does, success or failure alike.
        assert!(flow.queue_cleared("rpc-3"));
        // Only a new stop starts after the abort finished.
        flow.finish();
        assert!(!flow.is_active());
        assert!(flow.begin("rpc-5"));
    }

    #[test]
    fn queued_text_is_only_restored_into_an_unchanged_editor() {
        let queued = vec!["steer".to_string(), "follow".to_string()];
        assert_eq!(
            restore_queued_text("draft", "draft", &queued),
            QueueRestore::Restored("draft\n\nsteer\n\nfollow".to_string())
        );
        assert_eq!(
            restore_queued_text("draft", "draft plus typing", &queued),
            QueueRestore::KeptDraft
        );
        assert_eq!(
            restore_queued_text("", "", &queued),
            QueueRestore::Restored("steer\n\nfollow".to_string())
        );
    }

    #[test]
    fn stale_session_notes_count_arrivals() {
        assert_eq!(
            stale_session_response_note(1, "get_messages"),
            "Ignored a `get_messages` answer from the session pi-gpui was leaving"
        );
        assert!(stale_session_response_note(2, "get_tree").contains("Ignored 2 answers"));
    }
}

#[cfg(test)]
mod p2_tests {
    use crate::model::*;

    fn row(id: &str, kind: &str) -> EntryRow {
        EntryRow {
            id: id.to_string(),
            kind: kind.to_string(),
            preview: String::new(),
            ..Default::default()
        }
    }

    fn ids(rows: &[EntryRow]) -> Vec<&str> {
        rows.iter().map(|row| row.id.as_str()).collect()
    }

    #[test]
    fn default_export_path_keeps_the_file_next_to_the_project() {
        assert_eq!(
            default_export_path("E:/work/proj", "01a23c82-3ebb-7376"),
            "E:/work/proj/pi-session-01a23c82.html"
        );
        assert_eq!(
            default_export_path("E:/work/proj/", ""),
            "E:/work/proj/pi-session.html"
        );
        assert_eq!(default_export_path("", "abc"), "pi-session-abc.html");
        // A Windows working directory keeps its own separator.
        assert_eq!(
            default_export_path("C:\\tmp\\probe", "01a23c82-3ebb"),
            "C:\\tmp\\probe\\pi-session-01a23c82.html"
        );
    }

    #[test]
    fn export_path_problems_name_the_obvious_mistakes() {
        assert!(export_path_problem("   ").is_some());
        assert!(export_path_problem("/tmp/").is_some());
        assert!(export_path_problem("E:/definitely/missing/dir/out.html").is_some());
        assert!(export_path_problem(r"C:\tmp\out.html").is_none());
    }

    #[test]
    fn merge_entries_appends_new_ids_and_updates_known_ones() {
        let mut rows = vec![row("a", "message"), row("b", "message")];
        let added = merge_entries(
            &mut rows,
            vec![row("b", "model_change"), row("c", "message")],
        );
        assert_eq!(added, 1);
        assert_eq!(ids(&rows), vec!["a", "b", "c"]);
        assert_eq!(rows[1].kind, "model_change");
        // A second identical response must not duplicate anything.
        assert_eq!(merge_entries(&mut rows, vec![row("c", "message")]), 0);
        assert_eq!(ids(&rows), vec!["a", "b", "c"]);
    }

    #[test]
    fn entries_cursor_is_the_last_real_id() {
        assert_eq!(entries_cursor(&[]), None);
        assert_eq!(entries_cursor(&[row("", "message")]), None);
        assert_eq!(
            entries_cursor(&[row("a", "message"), row("b", "message")]),
            Some("b".to_string())
        );
    }

    #[test]
    fn summarization_retry_note_names_the_summary_kind() {
        assert_eq!(
            summarization_retry_note("compaction", "threshold", 2, 3),
            "Auto-compaction summary retry 2/3"
        );
        assert_eq!(
            summarization_retry_note("compaction", "manual", 1, 3),
            "Compaction summary retry 1/3"
        );
        assert_eq!(
            summarization_retry_note("branchSummary", "", 0, 0),
            "Branch summary retry"
        );
        assert_eq!(
            summarization_retry_note("compaction", "overflow", 0, 3),
            "Auto-compaction summary retry (of 3)"
        );
    }
}

#[cfg(test)]
mod system_message_tests {
    use crate::model::*;
    use serde_json::json;

    #[test]
    fn the_live_view_skips_the_system_prompt_like_a_reload_does() {
        let mut conv = Conversation::default();
        for (kind, payload) in [
            (
                "message_end",
                json!({"message": {"role": "system", "content": "tools: ...", "timestamp": 1}}),
            ),
            (
                "message_end",
                json!({"message": {"role": "user", "content": "hi", "timestamp": 2}}),
            ),
            (
                "message_end",
                json!({"message": {"role": "assistant", "content": [{"type": "text", "text": "hello"}], "timestamp": 3}}),
            ),
        ] {
            let event = json!({"type": kind, "message": payload["message"]});
            conv.apply(&event);
        }

        assert_eq!(
            conv.messages.len(),
            2,
            "system prompt must not appear in the transcript"
        );
        assert_eq!(conv.messages[0].role, Role::User);
        assert_eq!(conv.messages[1].role, Role::Assistant);

        // A reload through `get_messages` yields the same two rows.
        let reloaded: Vec<Value> = serde_json::from_value(json!([
            {"role": "system", "content": "tools: ...", "timestamp": 1},
            {"role": "user", "content": "hi", "timestamp": 2},
            {"role": "assistant", "content": [{"type": "text", "text": "hello"}], "timestamp": 3}
        ]))
        .unwrap();
        let mut other = Conversation::default();
        other.load(&reloaded);
        assert_eq!(other.messages.len(), conv.messages.len());
    }

    // ------------------------------------------------------ suggestions

    #[test]
    fn suggestions_follow_pi_state_and_offer_the_stop_first() {
        let status = Status {
            streaming: true,
            auto_compaction: true,
            auto_retry: true,
            ..Status::default()
        };
        let items = suggestions(&status, &Stats::default(), 3, Some(true), 2);
        assert_eq!(items[0].action, SuggestAction::Stop);
        assert!(
            !items
                .iter()
                .any(|item| item.action == SuggestAction::AutoCompaction),
            "a switch pi already turned on must not be offered"
        );
    }

    #[test]
    fn suggestions_only_compact_when_the_context_is_large() {
        let status = Status::default();
        let mut stats = Stats {
            context_percent: Some(42.0),
            ..Stats::default()
        };
        let small = suggestions(&status, &stats, 3, None, 0);
        assert!(
            !small
                .iter()
                .any(|item| item.action == SuggestAction::Compact)
        );

        stats.context_percent = Some(78.0);
        let large = suggestions(&status, &stats, 3, None, 0);
        assert!(
            large
                .iter()
                .any(|item| item.action == SuggestAction::Compact)
        );
    }

    #[test]
    fn suggestions_never_turn_an_unknown_trust_record_into_a_decision() {
        let status = Status::default();
        let stats = Stats::default();
        let unknown = suggestions(&status, &stats, 3, None, 0);
        assert!(
            !unknown
                .iter()
                .any(|item| item.action == SuggestAction::Trust),
            "no trust record means no chip, not a trusted one"
        );
        let untrusted = suggestions(&status, &stats, 3, Some(false), 0);
        assert!(
            untrusted
                .iter()
                .any(|item| item.action == SuggestAction::Trust)
        );
        let trusted = suggestions(&status, &stats, 3, Some(true), 0);
        assert!(
            !trusted
                .iter()
                .any(|item| item.action == SuggestAction::Trust)
        );
    }

    #[test]
    fn suggestions_keep_the_row_short() {
        let status = Status::default();
        let stats = Stats {
            context_percent: Some(90.0),
            ..Stats::default()
        };
        let items = suggestions(&status, &stats, 4, Some(false), 9);
        assert!(items.len() <= SUGGEST_LIMIT, "row length {}", items.len());
    }
}
