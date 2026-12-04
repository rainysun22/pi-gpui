/**
 * pi-gpui bridge.
 *
 * The JSON-RPC protocol exposes no session listing, no settings, no project
 * trust and no MCP summary, and the desktop client must not read pi's files to
 * fill those gaps. This extension runs *inside* pi (the client loads it with
 * `-e`), reads them through the official Extensions API and returns one JSON
 * notification per request. The client parses that payload and renders it.
 *
 * Nothing here mutates anything: the commands are read-only answers.
 */
import {
	SessionManager,
	type ExtensionAPI,
	type ExtensionContext,
} from "@earendil-works/pi-coding-agent";

/** Prefix that tells the client "this notification is data, not a message". */
export const MARKER = "pi-gpui:json:";

/** Keep one payload well under a megabyte even for large session stores. */
const MAX_SESSIONS = 80;

function emit(ctx: ExtensionContext, payload: Record<string, unknown>): void {
	ctx.ui.notify(MARKER + JSON.stringify(payload), "info");
}

function settingsOf(pi: ExtensionAPI): Record<string, unknown> | null {
	try {
		return (pi.getSettings() ?? null) as Record<string, unknown> | null;
	} catch {
		return null;
	}
}

export default function (pi: ExtensionAPI) {
	pi.registerCommand("pi-gpui:sessions", {
		description: "pi-gpui: report the session store (read-only)",
		handler: async (_args, ctx) => {
			try {
				const dir = ctx.sessionManager.getSessionDir();
				const all = await SessionManager.listAll(dir);
				const sessions = all
					.sort((a, b) => b.modified.getTime() - a.modified.getTime())
					.slice(0, MAX_SESSIONS)
					.map((session) => ({
						path: session.path,
						id: session.id,
						cwd: session.cwd,
						name: session.name ?? "",
						parent: session.parentSessionPath ?? "",
						modified: session.modified.getTime(),
						messages: session.messageCount,
						title: session.firstMessage ?? "",
					}));
				emit(ctx, {
					kind: "sessions",
					cwd: ctx.sessionManager.getCwd(),
					sessions,
				});
			} catch (error) {
				emit(ctx, { kind: "sessions", error: String(error) });
			}
		},
	});

	pi.registerCommand("pi-gpui:env", {
		description: "pi-gpui: report settings, trust and MCP state (read-only)",
		handler: async (_args, ctx) => {
			const settings = settingsOf(pi);
			let trusted: boolean | null = null;
			try {
				trusted = ctx.isProjectTrusted();
			} catch {
				trusted = null;
			}
			let mcp: Array<Record<string, unknown>> = [];
			try {
				mcp = (pi.getMcpServers() ?? []).map((server) => ({
					name: server.name,
					scope: "extension",
					transport: String(
						(server.config as Record<string, unknown>)?.transport ?? "",
					),
				}));
			} catch {
				mcp = [];
			}
			emit(ctx, {
				kind: "env",
				cwd: ctx.sessionManager.getCwd(),
				trusted,
				packages: Array.isArray(settings?.packages) ? settings.packages : [],
				settings,
				mcp,
			});
		},
	});
}
