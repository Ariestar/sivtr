import * as rt from "nsh:rt";
import { append, bindProp, clone, component, cond, each, element, font, insert, prop, ref, setup, template, text } from "nsh:rt";
import { Canvas, Storage, computed, effect, keymap, linkedSignal, mount, platform, resource, setColorScheme, signal, token, untracked, windowSize } from "nsh";
import { Menu, Window } from "nsh/desktop";
import { Backend } from "sivtr-native";
import { Button, Command, Dialog, Dialog as Dialog$1, Link, Popover, ResizablePanel, ResizablePanelGroup, Select, Tab, Tabs, Tooltip } from "nsh/base";

//#region \0nsh-app
(0, rt.target)?.("0.11.0");
setup("{\"fontFamily\":{\"sans\":\"system-ui, sans-serif\",\"mono\":\"IBM Plex Mono\"},\"shadow\":{\"overlay\":\"0 8px 24px rgba(0, 0, 0, 0.24)\"}}", "{\n  \"cssVars\": {\n    \"theme\": {\n      \"font-sans\": \"system-ui, sans-serif\",\n      \"font-mono\": \"IBM Plex Mono, ui-monospace, SFMono-Regular, monospace\",\n      \"radius\": \"6px\",\n      \"radius-sm\": \"4px\",\n      \"radius-md\": \"6px\",\n      \"radius-lg\": \"10px\"\n    },\n    \"light\": {\n      \"background\": \"#FFFFFF\",\n      \"foreground\": \"#111111\",\n      \"card\": \"#FFFFFF\",\n      \"card-foreground\": \"#111111\",\n      \"popover\": \"#FFFFFF\",\n      \"popover-foreground\": \"#111111\",\n      \"primary\": \"#111111\",\n      \"primary-foreground\": \"#FFFFFF\",\n      \"secondary\": \"#F4F4F2\",\n      \"secondary-foreground\": \"#111111\",\n      \"muted\": \"#6E6E6A\",\n      \"muted-foreground\": \"#6E6E6A\",\n      \"accent\": \"#111111\",\n      \"accent-foreground\": \"#FFFFFF\",\n      \"destructive\": \"#B42318\",\n      \"destructive-foreground\": \"#FFFFFF\",\n      \"border\": \"#E2E2DF\",\n      \"input\": \"#DCDCD8\",\n      \"ring\": \"#111111\",\n      \"paper\": \"#FFFFFF\",\n      \"surface\": \"#F5F5F3\",\n      \"rail\": \"#111111\",\n      \"ink\": \"#111111\",\n      \"accent-ink\": \"#FFFFFF\",\n      \"verified\": \"#2F6B4F\",\n      \"warn\": \"#9A6700\",\n      \"danger\": \"#B42318\",\n      \"rule\": \"#E2E2DF\",\n      \"rail-focus\": \"#FFFFFF\",\n      \"selection\": \"#11111114\",\n      \"sidebar\": \"#F3F3F1\",\n      \"sidebar-foreground\": \"#111111\",\n      \"sidebar-primary\": \"#111111\",\n      \"sidebar-primary-foreground\": \"#FFFFFF\",\n      \"sidebar-accent\": \"#E8E8E5\",\n      \"sidebar-accent-foreground\": \"#111111\",\n      \"sidebar-border\": \"#E0E0DC\",\n      \"sidebar-ring\": \"#111111\"\n    },\n    \"dark\": {\n      \"background\": \"#161615\",\n      \"foreground\": \"#F2F2F0\",\n      \"card\": \"#1C1C1B\",\n      \"card-foreground\": \"#F2F2F0\",\n      \"popover\": \"#232321\",\n      \"popover-foreground\": \"#F2F2F0\",\n      \"primary\": \"#F2F2F0\",\n      \"primary-foreground\": \"#161615\",\n      \"secondary\": \"#242422\",\n      \"secondary-foreground\": \"#F2F2F0\",\n      \"muted\": \"#A1A19C\",\n      \"muted-foreground\": \"#A1A19C\",\n      \"accent\": \"#F2F2F0\",\n      \"accent-foreground\": \"#161615\",\n      \"destructive\": \"#F28B82\",\n      \"destructive-foreground\": \"#161615\",\n      \"border\": \"#33332F\",\n      \"input\": \"#3A3A36\",\n      \"ring\": \"#F2F2F0\",\n      \"paper\": \"#161615\",\n      \"surface\": \"#242422\",\n      \"rail\": \"#000000\",\n      \"ink\": \"#F2F2F0\",\n      \"accent-ink\": \"#161615\",\n      \"verified\": \"#7BB89B\",\n      \"warn\": \"#E0A84A\",\n      \"danger\": \"#F28B82\",\n      \"rule\": \"#302F2C\",\n      \"rail-focus\": \"#FFFFFF\",\n      \"selection\": \"#FFFFFF1C\",\n      \"sidebar\": \"#1B1B1A\",\n      \"sidebar-foreground\": \"#F2F2F0\",\n      \"sidebar-primary\": \"#F2F2F0\",\n      \"sidebar-primary-foreground\": \"#161615\",\n      \"sidebar-accent\": \"#2A2A28\",\n      \"sidebar-accent-foreground\": \"#F2F2F0\",\n      \"sidebar-border\": \"#2E2E2C\",\n      \"sidebar-ring\": \"#F2F2F0\"\n    }\n  }\n}\n", null, null, "{\"id\":\"dev.sivtr.console\",\"name\":\"sivtr\",\"version\":\"0.1.0\",\"build\":1,\"development\":true}");

//#endregion
//#region assets/fonts/ibm-plex-mono-latin-400-normal.woff2
var ibm_plex_mono_latin_400_normal_default = font("asset:/assets/fonts/ibm-plex-mono-latin-400-normal.woff2", "IBM Plex Mono");

//#endregion
//#region assets/fonts/ibm-plex-mono-latin-600-normal.woff2
var ibm_plex_mono_latin_600_normal_default = font("asset:/assets/fonts/ibm-plex-mono-latin-600-normal.woff2", "IBM Plex Mono SemiBold");

//#endregion
//#region src/api/http.ts
/** JSON response helper matching the old route handlers' status/body shape. */
function jsonResponse(data, status = 200) {
	return new Response(JSON.stringify(data), {
		status,
		headers: { "content-type": "application/json; charset=utf-8" }
	});
}

//#endregion
//#region src/lib/utils.ts
function classNames(inputs) {
	const result = [];
	for (const input of inputs) {
		if (!input) continue;
		if (typeof input === "string" || typeof input === "number") result.push(String(input));
		else if (Array.isArray(input)) result.push(...classNames(input));
		else if (typeof input === "object") {
			for (const key of Object.keys(input)) if (input[key]) result.push(key);
		}
	}
	return result;
}
/**
* Joins class names. NSH resolves Tailwind classes natively and later classes
* win, so no conflict-merging pass is needed (and no npm packages are used).
*/
function cn(...inputs) {
	return classNames(inputs).join(" ");
}
let transport = null;
/** Installed once by `src/api/index.ts`; keeps `fetchJson` free of import cycles. */
function setApiTransport(next) {
	transport = next;
}
async function fetchJson(input, init) {
	if (!transport) throw new Error("Local sivtr API transport is not installed");
	const response = await transport(input, init);
	if (!response.ok) {
		let detail = "";
		try {
			const body = await response.json();
			if (typeof body.error === "string") detail = `: ${body.error}`;
		} catch {}
		throw new Error(`Request failed (${response.status})${detail}`);
	}
	return response.json();
}
const compactNumber$1 = new Intl.NumberFormat("en", {
	notation: "compact",
	maximumFractionDigits: 1
});
function formatBytes(bytes) {
	const units = [
		"B",
		"KB",
		"MB",
		"GB"
	];
	let value = bytes;
	let unit = 0;
	while (value >= 1024 && unit < units.length - 1) {
		value /= 1024;
		unit += 1;
	}
	return `${value.toFixed(unit === 0 ? 0 : 1)} ${units[unit]}`;
}

//#endregion
//#region src/api/api-request.ts
var RequestBodyTooLargeError = class extends Error {
	limit;
	constructor(limit) {
		super(`Request body exceeds the ${limit} byte limit`);
		this.limit = limit;
		this.name = "RequestBodyTooLargeError";
	}
};
const UTF8 = new TextEncoder();
async function readJsonObject(request, options = {}) {
	try {
		let text;
		if (options.maxBytes !== void 0) {
			const declared = request.headers.get("content-length");
			if (declared !== null && Number(declared) > options.maxBytes) throw new RequestBodyTooLargeError(options.maxBytes);
			text = await request.text();
			if (UTF8.encode(text).byteLength > options.maxBytes) throw new RequestBodyTooLargeError(options.maxBytes);
		} else text = await request.text();
		if (!text.trim()) return null;
		const value = JSON.parse(text);
		return value !== null && typeof value === "object" && !Array.isArray(value) ? value : null;
	} catch (error) {
		if (error instanceof RequestBodyTooLargeError) throw error;
		return null;
	}
}
/**
* Rejects mutations that are not same-origin JSON, mirroring the former console API
* routes. The local dispatcher supplies a loopback Host and matching Origin
* for in-process calls, so these checks stay meaningful.
*/
function mutationRejection(request, options = {}) {
	if (request.headers.get("content-type")?.split(";")[0].trim().toLowerCase() !== "application/json") return jsonResponse({ error: "Expected application/json" }, 415);
	const origin = request.headers.get("origin");
	if (!origin) {
		if (options.requireOrigin) return jsonResponse({ error: "Missing Origin header" }, 403);
		return null;
	}
	let sameOrigin = false;
	try {
		sameOrigin = new URL(origin).host === request.headers.get("host");
	} catch {}
	if (!sameOrigin) return jsonResponse({ error: "Cross-origin request rejected" }, 403);
	return null;
}

//#endregion
//#region src/lib/daemon.ts
async function parseResponse(request) {
	const encoded = await Backend.request(JSON.stringify(request));
	try {
		return JSON.parse(encoded);
	} catch {
		throw new Error("sivtr daemon returned invalid JSON");
	}
}
/**
* Sends one local daemon request through the native bridge. The Rust side
* resolves SIVTR_HOME, ensures the daemon is running on protocol 10, and
* unwraps the daemon's response envelope before returning its inner JSON.
*/
function daemonRequest(request) {
	return parseResponse(request);
}
/**
* Sends one Thread model operation over the daemon's Thread request envelope.
*/
function threadRequest(request) {
	return daemonRequest({ Thread: { request } });
}

//#endregion
//#region src/api/thread-route.ts
/**
* Thread model endpoint for the native desktop console. Every request is
* validated and rebuilt from allowlisted fields; cloud URL/key overrides,
* arbitrary file paths and unknown fields are never forwarded. Runs are
* node-local metadata only; ACP execution requires an explicit streaming
* continuation start with node target, absolute cwd, consent and an argv
* command (`thread_continue_stream_start`), and is polled via
* `thread_stream_poll`.
*/
const THREAD_OPS = [
	"agent_catalog",
	"attention_snapshot",
	"attention_policy",
	"attention_answer",
	"attention_task",
	"attention_task_activity",
	"attention_preview",
	"attention_changes",
	"terminal_start",
	"terminal_input",
	"terminal_read",
	"terminal_stop",
	"thread_list",
	"thread_show",
	"thread_versions",
	"thread_resolve",
	"thread_search",
	"thread_create",
	"thread_import",
	"thread_append",
	"thread_fork",
	"thread_merge",
	"thread_cherry_pick",
	"thread_compose",
	"thread_split",
	"thread_restore",
	"thread_label",
	"thread_update",
	"thread_archive",
	"thread_delete",
	"thread_share",
	"thread_sync",
	"thread_continue_plan",
	"thread_continue_stream_start",
	"thread_continue_stream_cancel",
	"thread_stream_poll"
];
const FIELDS = {
	agent_catalog: [],
	thread_list: [
		"query",
		"workspaces",
		"active",
		"offset",
		"limit",
		"archived",
		"include_archived",
		"include_deleted"
	],
	thread_show: [
		"ref",
		"thread",
		"version",
		"turn_id",
		"turn_offset",
		"turn_limit",
		"offset",
		"limit",
		"include_items"
	],
	thread_versions: ["thread", "ref"],
	thread_resolve: ["ref"],
	thread_search: [
		"query",
		"provider",
		"thread",
		"source_kind",
		"offset",
		"limit"
	],
	thread_create: [
		"source",
		"title",
		"text",
		"response",
		"labels",
		"tags",
		"policy",
		"cwd"
	],
	thread_import: ["source", "title"],
	thread_append: [
		"thread",
		"ref",
		"expected",
		"text",
		"response",
		"message",
		"provider",
		"session_id"
	],
	thread_fork: [
		"thread",
		"ref",
		"version",
		"title",
		"labels",
		"tags",
		"policy"
	],
	thread_merge: [
		"thread",
		"base",
		"expected",
		"message",
		"sources"
	],
	thread_cherry_pick: [
		"thread",
		"base",
		"expected",
		"message",
		"sources"
	],
	thread_compose: [
		"sources",
		"title",
		"message",
		"labels",
		"tags",
		"policy"
	],
	thread_split: [
		"thread",
		"ref",
		"version",
		"turns",
		"title",
		"message",
		"labels"
	],
	thread_restore: [
		"thread",
		"ref",
		"version",
		"expected"
	],
	thread_label: [
		"thread",
		"ref",
		"version",
		"label",
		"remove"
	],
	thread_update: [
		"thread",
		"ref",
		"title",
		"labels",
		"tags",
		"policy",
		"pinned"
	],
	thread_archive: [
		"thread",
		"ref",
		"archived"
	],
	thread_delete: [
		"thread",
		"ref",
		"deleted"
	],
	thread_share: [
		"thread",
		"ref",
		"version",
		"include_attachments",
		"expires",
		"confirm",
		"preview",
		"mode",
		"recipient",
		"id"
	],
	thread_sync: ["direction"],
	thread_continue_plan: [
		"mcp_servers",
		"references",
		"reference_digest",
		"participant",
		"fresh",
		"thread",
		"ref",
		"version",
		"node",
		"cwd",
		"consent",
		"provider",
		"turns",
		"prompt",
		"command"
	],
	thread_continue_stream_start: [
		"mcp_servers",
		"references",
		"reference_digest",
		"participant",
		"fresh",
		"thread",
		"ref",
		"version",
		"node",
		"cwd",
		"consent",
		"provider",
		"turns",
		"prompt",
		"command",
		"until"
	],
	thread_continue_stream_cancel: ["job_id"],
	thread_stream_poll: ["job_id", "cursor"],
	attention_snapshot: ["thread"],
	attention_policy: ["thread", "policy"],
	attention_answer: ["request", "option"],
	attention_task_activity: ["id"],
	attention_preview: ["references"],
	attention_changes: ["thread", "run_id"],
	attention_task: [
		"id",
		"thread",
		"title",
		"done",
		"unlink"
	],
	terminal_start: [
		"thread",
		"cwd",
		"command",
		"consent"
	],
	terminal_input: [
		"id",
		"text",
		"consent"
	],
	terminal_read: ["id"],
	terminal_stop: ["id"]
};
const MAX_BODY = 1e6;
const MAX_STRING = 4096;
const MAX_TEXT = 2e5;
const SHA256 = /^[0-9a-f]{64}$/;
const CONTROL$1 = /[\u0000-\u001f\u007f]/;
const ABSOLUTE_PATH = /^(?:[/\\]|[A-Za-z]:[/\\]|~[/\\])/;
var ThreadRequestError = class extends Error {};
function fail(message) {
	throw new ThreadRequestError(message);
}
function isObject(value) {
	return value !== null && typeof value === "object" && !Array.isArray(value);
}
function isThreadOp(value) {
	return typeof value === "string" && THREAD_OPS.includes(value);
}
function boundedString(value, field, max = MAX_STRING) {
	if (typeof value !== "string") fail(`${field} must be a string`);
	const trimmed = value.trim();
	if (!trimmed) fail(`${field} must not be empty`);
	if (trimmed.length > max) fail(`${field} is too long`);
	if (CONTROL$1.test(trimmed)) fail(`${field} contains control characters`);
	return trimmed;
}
function optionalBounded(value, field, max = MAX_STRING) {
	if (value === void 0 || value === null) return void 0;
	return boundedString(value, field, max);
}
function optionalText(value, field) {
	if (value === void 0 || value === null) return void 0;
	if (typeof value !== "string") fail(`${field} must be a string`);
	if (value.length > MAX_TEXT) fail(`${field} is too long`);
	if (CONTROL$1.test(value.replace(/[\n\r\t]/g, ""))) fail(`${field} contains control characters`);
	return value;
}
function optionalBoolean(value, field) {
	if (value === void 0 || value === null) return void 0;
	if (typeof value !== "boolean") fail(`${field} must be a boolean`);
	return value;
}
function optionalInteger(value, field, min, max) {
	if (value === void 0 || value === null) return void 0;
	if (typeof value !== "number" || !Number.isSafeInteger(value) || value < min || value > max) fail(`${field} must be an integer between ${min} and ${max}`);
	return value;
}
function commandArguments(value) {
	if (!Array.isArray(value) || !value.length || value.length > 128) fail("command must be a non-empty argv array");
	return value.map((arg, index) => {
		if (typeof arg !== "string" || arg.length > 512 || CONTROL$1.test(arg) || !index && !arg.trim()) fail(`command[${index}] is invalid`);
		return arg;
	});
}
function stringArray(value, field, maxItems = 200, maxLength = 512) {
	if (value === void 0 || value === null) return void 0;
	if (!Array.isArray(value) || value.length > maxItems) fail(`${field} must be an array of at most ${maxItems} strings`);
	return value.map((item, index) => {
		if (typeof item === "number" && Number.isSafeInteger(item) && item > 0) return String(item);
		if (typeof item !== "string") fail(`${field}[${index}] must be a string`);
		const trimmed = item.trim();
		if (!trimmed || trimmed.length > maxLength || CONTROL$1.test(trimmed)) fail(`${field}[${index}] is invalid`);
		return trimmed;
	});
}
function enumField(value, field, allowed) {
	if (value === void 0 || value === null) return void 0;
	if (typeof value !== "string" || !allowed.includes(value)) fail(`${field} must be one of ${allowed.join(", ")}`);
	return value;
}
function validateSourceEntry(value, index) {
	if (!isObject(value)) fail(`sources[${index}] must be an object`);
	const allowed = /* @__PURE__ */ new Set([
		"thread",
		"ref",
		"version",
		"turns",
		"indices",
		"at",
		"from"
	]);
	const out = {};
	for (const key of Object.keys(value)) if (!allowed.has(key)) fail(`sources[${index}] has unknown field \`${key}\``);
	const thread = optionalBounded(value.thread, `sources[${index}].thread`, 256) ?? optionalBounded(value.from, `sources[${index}].from`, 256);
	if (thread) out.thread = thread;
	const ref = optionalBounded(value.ref, `sources[${index}].ref`, 512);
	if (ref) out.ref = ref;
	const version = optionalBounded(value.version, `sources[${index}].version`, 256);
	if (version) out.version = version;
	const turns = stringArray(value.turns, `sources[${index}].turns`, 512, 256);
	if (turns) out.turns = turns;
	if (value.indices !== void 0) {
		if (!Array.isArray(value.indices) || value.indices.length > 512) fail(`sources[${index}].indices must be an array`);
		out.indices = value.indices.map((item, offset) => {
			const position = optionalInteger(item, `sources[${index}].indices[${offset}]`, 1, 1e6);
			if (position === void 0) fail(`sources[${index}].indices[${offset}] is required`);
			return position;
		});
	}
	const at = optionalInteger(value.at, `sources[${index}].at`, 1, 1e6);
	if (at !== void 0) out.at = at;
	if (Object.keys(out).length === 0) fail(`sources[${index}] requires thread, version, or ref`);
	return out;
}
function sanitizeRequest(op, body) {
	const allowed = new Set(FIELDS[op]);
	for (const key of Object.keys(body)) {
		if (key === "op") continue;
		if (!allowed.has(key)) fail(`unknown field \`${key}\` for ${op}`);
	}
	const out = { op };
	const putString = (key, max = MAX_STRING) => {
		const value = optionalBounded(body[key], key, max);
		if (value !== void 0) out[key] = value;
	};
	const putText = (key) => {
		const value = optionalText(body[key], key);
		if (value !== void 0) out[key] = value;
	};
	const putBool = (key) => {
		const value = optionalBoolean(body[key], key);
		if (value !== void 0) out[key] = value;
	};
	const putInt = (key, min, max) => {
		const value = optionalInteger(body[key], key, min, max);
		if (value !== void 0) out[key] = value;
	};
	const putArray = (key, maxItems = 200, maxLength = 512) => {
		const value = stringArray(body[key], key, maxItems, maxLength);
		if (value !== void 0) out[key] = value;
	};
	switch (op) {
		case "agent_catalog": break;
		case "attention_snapshot":
			putString("thread", 256);
			break;
		case "attention_policy":
			out.thread = boundedString(body.thread, "thread", 256);
			out.policy = enumField(body.policy, "policy", [
				"quiet",
				"background",
				"watch"
			]);
			if (!out.policy) fail("missing policy");
			break;
		case "attention_answer":
			out.request = boundedString(body.request, "request", 256);
			out.option = boundedString(body.option, "option", 512);
			break;
		case "attention_task_activity":
			out.id = boundedString(body.id, "id", 128);
			break;
		case "attention_changes":
			out.thread = boundedString(body.thread, "thread", 256);
			out.run_id = boundedString(body.run_id, "run_id", 256);
			break;
		case "attention_preview":
			putArray("references", 32, 1024);
			if (!Array.isArray(out.references) || !out.references.length) fail("Select a Turn to preview");
			break;
		case "attention_task":
			putString("id", 128);
			putString("title", 512);
			putString("thread", 256);
			putBool("done");
			putBool("unlink");
			if (!out.id && !out.title) fail("task requires id or title");
			break;
		case "terminal_start":
			out.thread = boundedString(body.thread, "thread", 256);
			out.cwd = boundedString(body.cwd, "cwd", 1024);
			if (!ABSOLUTE_PATH.test(String(out.cwd))) fail("cwd must be an absolute path");
			if (body.consent !== true) fail("terminal requires explicit consent");
			out.consent = true;
			out.command = commandArguments(body.command);
			break;
		case "terminal_input":
			out.id = boundedString(body.id, "id", 128);
			if (body.consent !== true) fail("terminal input requires explicit consent");
			out.consent = true;
			putText("text");
			if (!out.text) fail("terminal input requires text");
			break;
		case "terminal_read":
		case "terminal_stop":
			out.id = boundedString(body.id, "id", 128);
			break;
		case "thread_list":
			putString("query", 512);
			if (body.workspaces !== void 0) {
				if (!Array.isArray(body.workspaces) || body.workspaces.length > 256) fail("workspaces must be an array of at most 256 workspace keys");
				out.workspaces = body.workspaces.map((item, index) => {
					if (typeof item !== "string" || item.length > 1024 || CONTROL$1.test(item)) fail(`workspaces[${index}] is invalid`);
					return item.trim();
				});
			}
			putBool("active");
			putBool("archived");
			putInt("offset", 0, 1e6);
			putInt("limit", 1, 200);
			putBool("include_archived");
			putBool("include_deleted");
			break;
		case "thread_show":
			putString("ref", 512);
			putString("thread", 256);
			putString("version", 256);
			putString("turn_id", 256);
			putInt("turn_offset", 0, 1e6);
			putInt("turn_limit", 1, 500);
			putInt("offset", 0, 1e6);
			putInt("limit", 1, 500);
			putBool("include_items");
			if (!out.ref && !out.thread) fail("thread_show requires thread or ref");
			break;
		case "thread_versions":
		case "thread_resolve":
			putString("thread", 256);
			putString("ref", 512);
			if (!out.thread && !out.ref) fail(`${op} requires thread or ref`);
			break;
		case "thread_search":
			putString("query", 512);
			putString("provider", 128);
			putString("thread", 256);
			putString("source_kind", 64);
			putInt("offset", 0, 1e6);
			putInt("limit", 1, 200);
			break;
		case "thread_create":
			putString("source", 512);
			putString("title", 512);
			putText("text");
			putText("response");
			putArray("labels", 100, 128);
			putArray("tags", 100, 128);
			out.policy = enumField(body.policy, "policy", ["cloud-backed", "local-only"]);
			if (out.policy === void 0) delete out.policy;
			putString("cwd", 1024);
			if (!out.source && !out.title && !out.text && !out.response) fail("thread_create requires source, title, or text");
			break;
		case "thread_import":
			out.source = boundedString(body.source, "source", 512);
			putString("title", 512);
			break;
		case "thread_append":
			putString("thread", 256);
			putString("ref", 512);
			if (!out.thread && !out.ref) fail("thread_append requires thread or ref");
			putString("expected", 128);
			putText("text");
			putText("response");
			putString("message", 512);
			putString("provider", 128);
			putString("session_id", 256);
			if (!out.text && !out.response) fail("thread_append requires text or response");
			break;
		case "thread_fork":
			putString("thread", 256);
			putString("ref", 512);
			if (!out.thread && !out.ref) fail("thread_fork requires thread or ref");
			putString("version", 256);
			putString("title", 512);
			putArray("labels", 100, 128);
			putArray("tags", 100, 128);
			out.policy = enumField(body.policy, "policy", ["cloud-backed", "local-only"]);
			if (out.policy === void 0) delete out.policy;
			break;
		case "thread_merge":
		case "thread_cherry_pick":
			putString("thread", 256);
			putString("base", 256);
			if (!out.thread && !out.base) fail(`${op} requires thread`);
			putString("expected", 128);
			putString("message", 512);
			if (!Array.isArray(body.sources) || body.sources.length === 0 || body.sources.length > 128) fail("sources must be a non-empty array of at most 128 entries");
			out.sources = body.sources.map(validateSourceEntry);
			break;
		case "thread_compose":
			if (!Array.isArray(body.sources) || body.sources.length === 0 || body.sources.length > 128) fail("sources must be a non-empty array of at most 128 entries");
			out.sources = body.sources.map(validateSourceEntry);
			putString("title", 512);
			putString("message", 512);
			putArray("labels", 100, 128);
			putArray("tags", 100, 128);
			out.policy = enumField(body.policy, "policy", ["cloud-backed", "local-only"]);
			if (out.policy === void 0) delete out.policy;
			break;
		case "thread_split":
			putString("thread", 256);
			putString("ref", 512);
			if (!out.thread && !out.ref) fail("thread_split requires thread or ref");
			putString("version", 256);
			putArray("turns", 512, 256);
			if (!out.turns) fail("thread_split requires turns");
			putString("title", 512);
			putString("message", 512);
			putArray("labels", 100, 128);
			break;
		case "thread_restore":
			putString("thread", 256);
			putString("ref", 512);
			if (!out.thread && !out.ref) fail("thread_restore requires thread or ref");
			out.version = boundedString(body.version, "version", 256);
			putString("expected", 128);
			break;
		case "thread_label":
			putString("thread", 256);
			putString("ref", 512);
			putString("version", 256);
			if (!out.thread && !out.ref && !out.version) fail("thread_label requires thread or version");
			out.label = boundedString(body.label, "label", 256);
			putBool("remove");
			break;
		case "thread_update":
			putString("thread", 256);
			putString("ref", 512);
			if (!out.thread && !out.ref) fail("thread_update requires thread or ref");
			putString("title", 512);
			putArray("labels", 100, 128);
			putArray("tags", 100, 128);
			if (body.policy !== void 0) out.policy = enumField(body.policy, "policy", ["cloud-backed", "local-only"]);
			putBool("pinned");
			break;
		case "thread_archive":
			putString("thread", 256);
			putString("ref", 512);
			if (!out.thread && !out.ref) fail("thread_archive requires thread or ref");
			putBool("archived");
			break;
		case "thread_delete":
			putString("thread", 256);
			putString("ref", 512);
			if (!out.thread && !out.ref) fail("thread_delete requires thread or ref");
			putBool("deleted");
			break;
		case "thread_share":
			putString("thread", 256);
			putString("ref", 512);
			if (!out.thread && !out.ref) fail("thread_share requires thread or ref");
			putString("version", 256);
			putBool("include_attachments");
			putString("expires", 64);
			putBool("confirm");
			putString("preview", 64);
			if (out.preview !== void 0 && !SHA256.test(String(out.preview))) fail("preview must be a 64-character lowercase hex digest");
			if (body.mode !== void 0) out.mode = enumField(body.mode, "mode", ["hosted", "device"]);
			putString("recipient", 128);
			putString("id", 128);
			if (out.confirm === true && !out.preview) fail("confirm requires the preview digest");
			if (out.mode === "device" && !out.recipient) fail("device share requires recipient");
			break;
		case "thread_sync":
			out.direction = enumField(body.direction, "direction", [
				"push",
				"pull",
				"both",
				"sync",
				"status"
			]) ?? "both";
			break;
		case "thread_continue_plan":
		case "thread_continue_stream_start":
			putString("participant", 128);
			putBool("fresh");
			putString("thread", 256);
			putString("ref", 512);
			if (!out.thread && !out.ref) fail(`${op} requires thread or ref`);
			putString("version", 256);
			out.node = boundedString(body.node, "node", 128);
			out.cwd = boundedString(body.cwd, "cwd", 1024);
			if (!ABSOLUTE_PATH.test(String(out.cwd))) fail("cwd must be an absolute path");
			if (body.consent !== true) fail("consent: true is required for ACP execution");
			out.consent = true;
			putString("provider", 128);
			putArray("turns", 512, 256);
			putText("prompt");
			out.command = commandArguments(body.command);
			if (body.mcp_servers !== void 0) {
				if (!Array.isArray(body.mcp_servers) || body.mcp_servers.length > 16) fail("Invalid MCP server list");
				const names = /* @__PURE__ */ new Set();
				out.mcp_servers = body.mcp_servers.map((item) => {
					if (!isObject(item) || Object.keys(item).some((key) => ![
						"name",
						"command",
						"args"
					].includes(key))) fail("Expected local stdio MCP server");
					const name = boundedString(item.name, "name", 64);
					if (names.has(name)) fail("Duplicate MCP server");
					names.add(name);
					if (!Array.isArray(item.args) || item.args.length > 128 || item.args.some((arg) => typeof arg !== "string" || arg.length > 4096 || CONTROL$1.test(arg))) fail("Invalid MCP arguments");
					return {
						name,
						command: boundedString(item.command, "command", 1024),
						args: item.args
					};
				});
			}
			if (body.references !== void 0 || body.reference_digest !== void 0) {
				putArray("references", 32, 1024);
				out.reference_digest = boundedString(body.reference_digest, "reference_digest", 64);
				if (!Array.isArray(out.references) || !out.references.length || !SHA256.test(String(out.reference_digest)) || !out.fresh || out.turns || !out.thread || out.ref) fail("References require a reviewed preview and an independent session");
			}
			if (op === "thread_continue_stream_start") putString("until", 64);
			break;
		case "thread_stream_poll":
			out.job_id = boundedString(body.job_id, "job_id", 128);
			putInt("cursor", 0, 1e7);
			break;
		case "thread_continue_stream_cancel": out.job_id = boundedString(body.job_id, "job_id", 128);
	}
	return out;
}
async function handleThreadPost(request, requester = threadRequest) {
	const rejection = mutationRejection(request);
	if (rejection) return rejection;
	let body;
	try {
		body = await readJsonObject(request, { maxBytes: MAX_BODY });
	} catch (error) {
		if (error instanceof RequestBodyTooLargeError) return jsonResponse({ error: error.message }, 413);
		throw error;
	}
	if (!body) return jsonResponse({ error: "Expected a JSON object body" }, 400);
	const opValue = body.op;
	if (!isThreadOp(opValue)) return jsonResponse({ error: "A supported thread `op` is required" }, 400);
	let payload;
	try {
		payload = sanitizeRequest(opValue, body);
	} catch (error) {
		if (error instanceof ThreadRequestError) return jsonResponse({ error: error.message }, 400);
		throw error;
	}
	try {
		const result = await requester(payload);
		return jsonResponse(result);
	} catch (error) {
		const message = error instanceof Error ? error.message : String(error);
		const code = /^([a-z_]+):\s/.exec(message)?.[1] ?? "";
		if (code === "head_conflict" || code === "run_conflict" || code === "lease_conflict") return jsonResponse({
			error: message,
			code
		}, 409);
		if (code === "not_found") return jsonResponse({
			error: message,
			code
		}, 404);
		if (code === "forbidden_scope" || code === "read_only") return jsonResponse({
			error: message,
			code
		}, 403);
		if (code.startsWith("invalid_") || code === "execution_rejected" || code === "run_missing") return jsonResponse({
			error: message,
			code
		}, 400);
		return jsonResponse({
			error: message,
			code
		}, 500);
	}
}

//#endregion
//#region src/api/index.ts
/**
* In-process dispatcher for the validated desktop Thread endpoint.
*/
function isRequestLike(value) {
	return typeof value === "object" && value !== null && "url" in value && "headers" in value && "method" in value;
}
function resolveUrl(input) {
	if (typeof input === "string") return new URL(input, "http://localhost");
	if (input instanceof URL) return input;
	return new URL(input.url, "http://localhost");
}
async function toRequest(input, init) {
	const url = resolveUrl(input);
	const headers = new Headers();
	let method = (init?.method ?? "GET").toUpperCase();
	let body = init?.body;
	if (isRequestLike(input)) {
		method = (init?.method ?? input.method ?? "GET").toUpperCase();
		new Headers(input.headers).forEach((value, key) => headers.set(key, value));
		if (body === void 0 && method !== "GET" && method !== "HEAD" && !input.bodyUsed) body = await input.text();
	}
	if (init?.headers) new Headers(init.headers).forEach((value, key) => headers.set(key, value));
	const host = url.hostname || "localhost";
	if (!headers.has("host")) headers.set("host", host);
	if (!headers.has("origin")) headers.set("origin", `http://${host}`);
	const finalMethod = method.toUpperCase();
	return new Request(url.toString(), {
		method: finalMethod,
		headers,
		body: finalMethod === "GET" || finalMethod === "HEAD" ? void 0 : body
	});
}
async function apiFetch(input, init) {
	const request = await toRequest(input, init);
	const url = new URL(request.url);
	const method = request.method.toUpperCase();
	if (url.pathname === "/api/thread" && method === "POST") return handleThreadPost(request);
	return jsonResponse({ error: "Not found" }, 404);
}
setApiTransport(apiFetch);

//#endregion
//#region src/lib/thread.ts
/** Thread model client types and request helpers for the NSH desktop console. */
function threadCall(request, requestFn = threadApiRequest) {
	return requestFn(request);
}
function threadApiRequest(request) {
	return fetchJson("/api/thread", {
		method: "POST",
		headers: { "content-type": "application/json" },
		body: JSON.stringify(request)
	});
}
function listThreads(input) {
	return threadApiRequest({
		op: "thread_list",
		query: input.query,
		workspaces: input.workspaces,
		active: input.active,
		archived: input.archived,
		offset: input.offset ?? 0,
		limit: input.limit ?? 25,
		include_archived: input.include_archived ?? false,
		include_deleted: input.include_deleted ?? false
	});
}
function showThread(input) {
	return threadApiRequest({
		op: "thread_show",
		thread: input.thread,
		ref: input.ref,
		version: input.version,
		turn_id: input.turn_id,
		turn_offset: input.turn_offset ?? 0,
		turn_limit: input.turn_limit ?? 25,
		include_items: input.include_items ?? true
	});
}
function getThreadVersions(thread) {
	return threadApiRequest({
		op: "thread_versions",
		thread
	});
}
/** Discover installed local coding agents and their non-interactive sign-in state. */
function getAgentCatalog() {
	return threadApiRequest({ op: "agent_catalog" });
}
function syncStateLabel(state) {
	switch (state) {
		case "synced": return "Synced";
		case "pending": return "Pending";
		case "local-only": return "Local only";
		case "diverged": return "Diverged";
		default: return "Pending";
	}
}

//#endregion
//#region src/lib/attention.ts
const loadDesk = (thread) => threadCall({
	op: "attention_snapshot",
	thread
});
const answer = (request, option) => threadCall({
	op: "attention_answer",
	request,
	option
});
const setPolicy = (thread, policy) => threadCall({
	op: "attention_policy",
	thread,
	policy
});
const editTask = (input) => threadCall({
	op: "attention_task",
	...input
});

//#endregion
//#region src/app/router.ts
const DEFAULT_ROUTE = { name: "home" };
const route = signal(DEFAULT_ROUTE);
const history = [];
function routeKey(value) {
	if (value.name === "threads") return `threads:${value.archived ? "archive" : "all"}:${value.threadId ?? ""}:${value.tab ?? "workline"}`;
	return value.name;
}
function navigate(next) {
	const current = route();
	if (routeKey(current) === routeKey(next)) return;
	history.push(current);
	if (history.length > 50) history.shift();
	route.set(next);
}
function replaceRoute(next) {
	route.set(next);
}
function goBack(fallback = DEFAULT_ROUTE) {
	const previous = history.pop();
	route.set(previous ?? fallback);
}
function routeTitle(current) {
	switch (current.name) {
		case "home": return "Work";
		case "terminal": return "Terminal history";
		case "inbox": return "Inbox";
		case "tasks": return "Tasks";
		case "threads": return current.archived ? "Archive" : "History";
		case "replica": return "Replica";
		case "settings": return "Settings";
	}
}
function activeNav(current) {
	if (current.name === "threads") return current.archived ? "archive" : "threads";
	return current.name;
}
function navTarget(key) {
	switch (key) {
		case "home": return { name: "home" };
		case "inbox": return { name: "inbox" };
		case "tasks": return { name: "tasks" };
		case "terminal": return { name: "terminal" };
		case "threads": return { name: "threads" };
		case "archive": return {
			name: "threads",
			archived: true
		};
		case "replica": return { name: "replica" };
		case "settings": return { name: "settings" };
	}
}
function currentThreadId() {
	const current = route();
	return current.name === "threads" ? current.threadId : void 0;
}

//#endregion
//#region src/app/selection-state.ts
const selectedTurns = signal([]);
const referenceHandoff = signal(null);
function clearReferenceHandoff() {
	referenceHandoff.set(null);
}
/** Mark the current selection as pinned references handed to `threadId`. */
function handoffSelectionTo(threadId) {
	const target = threadId.trim();
	const keys = selectedTurns().map((item) => item.key);
	if (!target || keys.length === 0) return false;
	referenceHandoff.set({
		threadId: target,
		keys
	});
	return true;
}
/** True when `items` are the exact selection handed off as references to `threadId`. */
function isReferenceHandoff(threadId, items = selectedTurns()) {
	const handoff = referenceHandoff();
	if (!handoff || !threadId || handoff.threadId !== threadId) return false;
	if (handoff.keys.length !== items.length) return false;
	const keys = new Set(items.map((item) => item.key));
	return handoff.keys.every((key) => keys.has(key));
}
function selectionKey(threadId, versionId, turnId) {
	return `${threadId}@${versionId}:${turnId}`;
}
function isTurnSelected(key) {
	return selectedTurns().some((item) => item.key === key);
}
function selectTurn(item) {
	let changed = false;
	selectedTurns.update((current) => {
		const index = current.findIndex((candidate) => candidate.key === item.key);
		if (index === -1) {
			changed = true;
			return [...current, item];
		}
		if (current[index] === item) return current;
		changed = true;
		const next = [...current];
		next[index] = item;
		return next;
	});
	if (changed) clearReferenceHandoff();
}
function deselectTurn(key) {
	let changed = false;
	selectedTurns.update((current) => {
		const next = current.filter((item) => item.key !== key);
		if (next.length === current.length) return current;
		changed = true;
		return next;
	});
	if (changed) clearReferenceHandoff();
}
function toggleTurnSelection(item) {
	if (isTurnSelected(item.key)) deselectTurn(item.key);
	else selectTurn(item);
}
function selectTurns(items) {
	if (items.length === 0) return;
	let changed = false;
	selectedTurns.update((current) => {
		const next = [...current];
		const seen = new Set(current.map((item) => item.key));
		for (const item of items) {
			if (seen.has(item.key)) continue;
			seen.add(item.key);
			changed = true;
			next.push(item);
		}
		return changed ? next : current;
	});
	if (changed) clearReferenceHandoff();
}
function deselectTurns(keys) {
	const remove = new Set(keys);
	if (remove.size === 0) return;
	let changed = false;
	selectedTurns.update((current) => {
		const next = current.filter((item) => !remove.has(item.key));
		if (next.length === current.length) return current;
		changed = true;
		return next;
	});
	if (changed) clearReferenceHandoff();
}
function clearSelection() {
	selectedTurns.set([]);
	clearReferenceHandoff();
}
function selectionSources() {
	const groups = /* @__PURE__ */ new Map();
	for (const item of selectedTurns()) {
		const groupKey = `${item.threadId}:${item.versionId}`;
		let group = groups.get(groupKey);
		if (!group) {
			group = {
				thread: item.threadId,
				...item.versionId ? { version: item.versionId } : {},
				turns: []
			};
			groups.set(groupKey, group);
		}
		if (!group.turns.includes(item.turnId)) group.turns.push(item.turnId);
	}
	return [...groups.values()];
}

//#endregion
//#region src/console/common.ts
function errorTextOr(error, fallback) {
	if (error instanceof Error && error.message) return error.message;
	if (typeof error === "string" && error.trim()) return error;
	return fallback;
}
function formatDateTime(value) {
	if (!value) return "—";
	const date = new Date(value);
	if (Number.isNaN(date.getTime())) return "—";
	return date.toLocaleString("en-GB", {
		month: "short",
		day: "2-digit",
		hour: "2-digit",
		minute: "2-digit"
	});
}
function plural(count, singular, pluralForm = `${singular}s`) {
	return `${count} ${count === 1 ? singular : pluralForm}`;
}
const compactNumber = new Intl.NumberFormat("en", {
	notation: "compact",
	maximumFractionDigits: 1
});

//#endregion
//#region src/console/thread-model.ts
function shortHash(value, length = 8) {
	if (!value) return "—";
	return value.length > length ? value.slice(0, length) : value;
}
function turnNumber(turn, pageIndex, pageOffset = 0) {
	if (typeof turn.number === "number" && Number.isFinite(turn.number)) return turn.number;
	if (typeof turn.position === "number" && Number.isFinite(turn.position)) return turn.position;
	return pageOffset + pageIndex + 1;
}
function turnNumberLabel(turn, pageIndex, pageOffset = 0) {
	return `#${turnNumber(turn, pageIndex, pageOffset)}`;
}
function turnPreview(turn, limit = 140) {
	for (const segment of turnSegments(turn)) {
		const compact = (segment.kind === "message" ? segment.text : segment.kind === "action" ? segment.input || segment.output || segment.target : segment.name).replace(/\s+/g, " ").trim();
		if (!compact) continue;
		return compact.length > limit ? `${compact.slice(0, limit - 1)}…` : compact;
	}
	return shortHash(turn.turn_id, 8);
}
function splitCommandLine(input) {
	const result = [];
	let current = "";
	let quote = null;
	let started = false;
	const chars = [...input];
	for (let index = 0; index < chars.length; index += 1) {
		const char = chars[index];
		if (quote === "'") {
			if (char === "'") quote = null;
			else current += char;
			continue;
		}
		if (char === "\\") {
			const next = chars[index + 1];
			if (quote ? next === "\"" || next === "\\" : next !== void 0 && (/\s/.test(next) || next === "\"" || next === "'" || next === "\\")) {
				current += next;
				index += 1;
			} else current += char;
			started = true;
			continue;
		}
		if (quote === "\"") {
			if (char === "\"") quote = null;
			else current += char;
			continue;
		}
		if (char === "\"" || char === "'") {
			quote = char;
			started = true;
			continue;
		}
		if (/\s/.test(char)) {
			if (started) {
				result.push(current);
				current = "";
				started = false;
			}
			continue;
		}
		current += char;
		started = true;
	}
	if (started) result.push(current);
	return result;
}
function acpUpdateText(update) {
	if (!update || typeof update !== "object") return "";
	const record = update;
	const params = record.params && typeof record.params === "object" ? record.params : record;
	const candidate = params.update && typeof params.update === "object" ? params.update : params;
	const kind = typeof candidate.sessionUpdate === "string" ? candidate.sessionUpdate : "";
	if (kind && !kind.includes("chunk") && !kind.includes("message") && !kind.includes("thought")) return "";
	const content = candidate.content ?? candidate;
	if (typeof content === "string") return content;
	if (content && typeof content === "object") {
		const object = content;
		if (typeof object.text === "string") return object.text;
		if (typeof object.content === "string") return object.content;
	}
	return "";
}
function extractText(value) {
	if (value === null || value === void 0) return "";
	if (typeof value === "string") return value;
	if (typeof value === "number" || typeof value === "boolean") return String(value);
	if (Array.isArray(value)) return value.map(extractText).filter(Boolean).join("\n");
	if (typeof value === "object") {
		const record = value;
		if (typeof record.content === "string") return record.content;
		if (record.content !== void 0) return extractText(record.content);
		if (typeof record.text === "string") return record.text;
		if (typeof record.Text === "string") return record.Text;
		if (record.Text && typeof record.Text === "object") {
			const inner = record.Text;
			if (typeof inner.content === "string") return inner.content;
			return extractText(inner);
		}
		try {
			return JSON.stringify(value);
		} catch {
			return String(value);
		}
	}
	return String(value);
}
function targetLabel(target) {
	if (typeof target === "string") return target;
	if (!target || typeof target !== "object") return "action";
	const record = target;
	if ("Shell" in record) return "shell";
	if (record.Tool && typeof record.Tool === "object") {
		const name = record.Tool.name;
		if (typeof name === "string" && name) return `tool: ${name}`;
	}
	if (record.Mcp && typeof record.Mcp === "object") {
		const mcp = record.Mcp;
		return `mcp: ${String(mcp.server ?? "")}/${String(mcp.tool ?? "")}`;
	}
	if (record.Agent && typeof record.Agent === "object") {
		const name = record.Agent.name;
		if (typeof name === "string" && name) return `agent: ${name}`;
	}
	if (typeof record.name === "string") return `tool: ${record.name}`;
	return "action";
}
function recordSegments(value, keyPrefix) {
	const segments = [];
	(Array.isArray(value.parts) ? value.parts : []).forEach((partValue, index) => {
		if (!partValue || typeof partValue !== "object") return;
		const part = partValue;
		const kind = typeof part.kind === "string" ? part.kind : "";
		if (kind === "message") {
			const role = typeof part.role === "string" ? part.role : "message";
			const text = extractText(part.content);
			if (text || role) segments.push({
				key: `${keyPrefix}-part-${index}`,
				kind: "message",
				role,
				label: typeof part.label === "string" ? part.label : void 0,
				text
			});
			return;
		}
		if (kind === "action") {
			const output = part.output !== void 0 ? extractText(part.output) : "";
			segments.push({
				key: `${keyPrefix}-part-${index}`,
				kind: "action",
				actor: typeof part.actor === "string" ? part.actor : void 0,
				target: targetLabel(part.target),
				input: part.input !== void 0 ? extractText(part.input) : void 0,
				output: output || void 0,
				status: typeof part.status === "string" ? part.status : void 0
			});
			return;
		}
		const text = extractText(part);
		if (text) segments.push({
			key: `${keyPrefix}-part-${index}`,
			kind: "message",
			role: "system",
			text
		});
	});
	if (segments.length === 0) {
		const text = extractText(value);
		if (text) segments.push({
			key: `${keyPrefix}-raw`,
			kind: "message",
			role: "system",
			text
		});
	}
	return segments;
}
function eventSegments(value, keyPrefix) {
	const kind = typeof value.kind === "string" ? value.kind : "";
	if (kind === "message") return [{
		key: `${keyPrefix}-msg`,
		kind: "message",
		role: typeof value.role === "string" ? value.role : "message",
		text: typeof value.text === "string" ? value.text : extractText(value.text)
	}];
	if (kind === "tool_call") return [{
		key: `${keyPrefix}-tool`,
		kind: "action",
		actor: "agent",
		target: `tool: ${typeof value.name === "string" ? value.name : "tool"}`,
		input: value.input !== void 0 ? extractText(value.input) : void 0,
		status: typeof value.status === "string" ? value.status : void 0
	}];
	if (kind === "tool_update") {
		const output = value.output !== void 0 ? extractText(value.output) : "";
		return [{
			key: `${keyPrefix}-tool-update`,
			kind: "action",
			actor: "agent",
			target: `tool: ${typeof value.call_id === "string" ? value.call_id : "update"}`,
			output: output || void 0,
			status: typeof value.status === "string" ? value.status : void 0
		}];
	}
	if (kind === "attachment") return [{
		key: `${keyPrefix}-attachment`,
		kind: "attachment",
		name: typeof value.name === "string" && value.name ? value.name : "attachment",
		mediaType: typeof value.media_type === "string" ? value.media_type : "application/octet-stream",
		hash: typeof value.hash === "string" ? value.hash : "",
		bytes: typeof value.bytes === "number" ? value.bytes : void 0
	}];
	const text = extractText(value);
	return text ? [{
		key: `${keyPrefix}-${kind || "event"}`,
		kind: "message",
		role: "system",
		label: kind || void 0,
		text
	}] : [];
}
function turnSegments(turn) {
	const segments = [];
	(turn.items ?? []).forEach((item, index) => {
		const value = item.value;
		if (!value || typeof value !== "object") {
			const text = extractText(value);
			if (text) segments.push({
				key: `${turn.turn_id}-${index}`,
				kind: "message",
				role: "system",
				text
			});
			return;
		}
		const record = value;
		if (item.kind === "record" || Array.isArray(record.parts)) segments.push(...recordSegments(record, `${turn.turn_id}-${index}`));
		else segments.push(...eventSegments(record, `${turn.turn_id}-${index}`));
	});
	if (segments.length === 0 && turn.body.length > 0) segments.push({
		key: `${turn.turn_id}-placeholder`,
		kind: "message",
		role: "system",
		text: `${turn.body.length} body item(s)`
	});
	return segments;
}
function versionParentsText(parents) {
	if (parents.length === 0) return "root version";
	if (parents.length === 1) return `parent ${shortHash(parents[0])}`;
	return `${parents.length} parents · ${parents.map((parent) => shortHash(parent, 6)).join(" + ")}`;
}
function versionRelationLabel(relation) {
	switch (relation) {
		case "initial": return "Initial";
		case "import": return "Imported";
		case "append": return "Append";
		case "merge": return "Merge";
		case "compose": return "Compose";
		case "edit": return "Edit";
		case "exclude": return "Exclude";
		case "reorder": return "Reorder";
		case "restore": return "Restore";
		case "split": return "Split";
		case "fork": return "Fork";
		default: return relation || "Version";
	}
}
/**
* Lay out a newest-first Version list as a git-style lane graph. Parent edges
* point downward; merges open a second lane and reconnect at the parent row.
*/
function buildVersionGraph(versions) {
	const active = [];
	const rows = [];
	for (const version of versions) {
		const before = [...active];
		let lane = before.indexOf(version.id);
		if (lane === -1) {
			const free = before.findIndex((id) => id === null);
			if (free >= 0) lane = free;
			else {
				lane = before.length;
				active.push(null);
			}
		}
		while (active.length <= lane) active.push(null);
		active[lane] = null;
		const outgoing = [];
		const edges = [];
		for (const parent of version.parents ?? []) {
			if (!parent || parent === version.id) continue;
			let parentLane = active.findIndex((id) => id === parent);
			if (parentLane === -1) {
				if (outgoing.length === 0 && active[lane] === null) parentLane = lane;
				else {
					const free = active.findIndex((id) => id === null);
					if (free >= 0) parentLane = free;
					else {
						parentLane = active.length;
						active.push(null);
					}
				}
				active[parentLane] = parent;
			}
			outgoing.push(parentLane);
			if (parentLane !== lane) edges.push({
				from: lane,
				to: parentLane
			});
		}
		const after = [...active];
		const top = /* @__PURE__ */ new Set();
		const bottom = /* @__PURE__ */ new Set();
		const through = /* @__PURE__ */ new Set();
		if (before[lane] === version.id) top.add(lane);
		for (const parentLane of outgoing) bottom.add(parentLane);
		const maxLanes = Math.max(before.length, after.length);
		for (let index = 0; index < maxLanes; index += 1) {
			if (index === lane) continue;
			const had = before[index] ?? null;
			const has = after[index] ?? null;
			if (had !== null && has !== null) through.add(index);
			else if (had !== null) top.add(index);
			else if (has !== null && !bottom.has(index)) bottom.add(index);
		}
		rows.push({
			version,
			lane,
			through: [...through].sort((left, right) => left - right),
			top: [...top].sort((left, right) => left - right),
			bottom: [...bottom].sort((left, right) => left - right),
			edges
		});
	}
	const laneCount = Math.max(1, ...rows.map((row) => {
		const used = [
			row.lane,
			...row.through,
			...row.top,
			...row.bottom,
			...row.edges.flatMap((edge) => [edge.from, edge.to])
		];
		return Math.max(...used) + 1;
	}));
	return {
		rows: rows.map((row) => ({
			...row,
			laneCount
		})),
		laneCount
	};
}
function segmentFields(segment) {
	if (segment.kind === "message") return {
		kind: "message",
		role: segment.role,
		label: segment.label ?? "",
		text: segment.text,
		actor: "",
		target: "",
		input: "",
		output: "",
		status: "",
		name: "",
		mediaType: "",
		hash: "",
		bytes: ""
	};
	if (segment.kind === "action") return {
		kind: "action",
		role: "",
		label: "",
		text: "",
		actor: segment.actor ?? "",
		target: segment.target,
		input: segment.input ?? "",
		output: segment.output ?? "",
		status: segment.status ?? "",
		name: "",
		mediaType: "",
		hash: "",
		bytes: ""
	};
	return {
		kind: "attachment",
		role: "",
		label: "",
		text: "",
		actor: "",
		target: "",
		input: "",
		output: "",
		status: "",
		name: segment.name,
		mediaType: segment.mediaType,
		hash: segment.hash,
		bytes: segment.bytes === void 0 ? "" : `${segment.bytes} bytes`
	};
}

//#endregion
//#region src/lib/sivtr.ts
function getCloudSetupStatus() {
	return daemonRequest("CloudSetupStatus");
}
function applyCloudSetup(input) {
	return daemonRequest({ CloudSetupApply: {
		remote: input.remote,
		credential_profile: input.credentialProfile?.trim() || null,
		s3_region: input.s3Region?.trim() || null,
		s3_endpoint: input.s3Endpoint?.trim() || null,
		include_attachments: input.includeAttachments,
		generate_key_if_missing: input.generateKeyIfMissing
	} });
}
function testCloudConnection(input) {
	return daemonRequest({ CloudTest: {
		remote: input.remote,
		credential_profile: input.credentialProfile?.trim() || null,
		s3_region: input.s3Region?.trim() || null,
		s3_endpoint: input.s3Endpoint?.trim() || null
	} });
}
function generateCloudLibraryKey() {
	return daemonRequest("CloudKeyGenerate");
}
function importCloudLibraryKey(path) {
	return daemonRequest({ CloudKeyImport: { path } });
}
async function getCloudStatus() {
	const raw = await daemonRequest({ CloudStatus: {
		remote: null,
		key_file: null
	} });
	if (!raw) return null;
	return {
		remote: raw.remote ?? null,
		generation: raw.generation ?? 0,
		threads: raw.threads ?? 0,
		tombstones: raw.tombstones ?? 0,
		deviceId: raw.device_id ?? null
	};
}
function getSystemInfo() {
	return daemonRequest("SystemInfo");
}
function storageStatus() {
	return daemonRequest("StorageStatus");
}
async function storageAction(action) {
	return daemonRequest({ StorageAction: {
		action,
		dry_run: false,
		include_bm25: action === "prune-cache",
		apply: action === "prune-cache"
	} });
}
async function credentialStatus(profile = "default") {
	return daemonRequest({ CredentialsStatus: { profile } });
}
async function saveCloudCredentials(profile, accessKeyId, secretAccessKey, sessionToken) {
	return daemonRequest({ CredentialsSet: {
		profile,
		access_key_id: accessKeyId,
		secret_access_key: secretAccessKey,
		session_token: sessionToken?.trim() || null
	} });
}
async function deleteCloudCredentials(profile = "default") {
	return daemonRequest({ CredentialsDelete: { profile } });
}

//#endregion
//#region assets/icons/activity.svg
var activity_default = {
	url: "asset:/assets/icons/activity.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/arrow-down.svg
var arrow_down_default = {
	url: "asset:/assets/icons/arrow-down.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/arrow-left.svg
var arrow_left_default = {
	url: "asset:/assets/icons/arrow-left.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/arrow-left-right.svg
var arrow_left_right_default = {
	url: "asset:/assets/icons/arrow-left-right.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/arrow-up.svg
var arrow_up_default = {
	url: "asset:/assets/icons/arrow-up.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/arrow-up-right.svg
var arrow_up_right_default = {
	url: "asset:/assets/icons/arrow-up-right.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/ban.svg
var ban_default = {
	url: "asset:/assets/icons/ban.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/book-open.svg
var book_open_default = {
	url: "asset:/assets/icons/book-open.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/bookmark.svg
var bookmark_default = {
	url: "asset:/assets/icons/bookmark.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/bot.svg
var bot_default = {
	url: "asset:/assets/icons/bot.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/calendar-clock.svg
var calendar_clock_default = {
	url: "asset:/assets/icons/calendar-clock.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/check.svg
var check_default = {
	url: "asset:/assets/icons/check.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/chevron-down.svg
var chevron_down_default = {
	url: "asset:/assets/icons/chevron-down.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/chevron-left.svg
var chevron_left_default = {
	url: "asset:/assets/icons/chevron-left.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/chevron-right.svg
var chevron_right_default = {
	url: "asset:/assets/icons/chevron-right.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/circle-check.svg
var circle_check_default = {
	url: "asset:/assets/icons/circle-check.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/clapperboard.svg
var clapperboard_default = {
	url: "asset:/assets/icons/clapperboard.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/clipboard-paste.svg
var clipboard_paste_default = {
	url: "asset:/assets/icons/clipboard-paste.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/cloud.svg
var cloud_default = {
	url: "asset:/assets/icons/cloud.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/cloud-download.svg
var cloud_download_default = {
	url: "asset:/assets/icons/cloud-download.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/cloud-off.svg
var cloud_off_default = {
	url: "asset:/assets/icons/cloud-off.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/copy.svg
var copy_default = {
	url: "asset:/assets/icons/copy.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/cpu.svg
var cpu_default = {
	url: "asset:/assets/icons/cpu.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/database.svg
var database_default = {
	url: "asset:/assets/icons/database.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/download.svg
var download_default = {
	url: "asset:/assets/icons/download.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/eye.svg
var eye_default = {
	url: "asset:/assets/icons/eye.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/eye-off.svg
var eye_off_default = {
	url: "asset:/assets/icons/eye-off.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/file-stack.svg
var file_stack_default = {
	url: "asset:/assets/icons/file-stack.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/focus.svg
var focus_default = {
	url: "asset:/assets/icons/focus.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/folder-git-2.svg
var folder_git_2_default = {
	url: "asset:/assets/icons/folder-git-2.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/git-branch.svg
var git_branch_default = {
	url: "asset:/assets/icons/git-branch.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/git-compare.svg
var git_compare_default = {
	url: "asset:/assets/icons/git-compare.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/git-fork.svg
var git_fork_default = {
	url: "asset:/assets/icons/git-fork.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/git-merge.svg
var git_merge_default = {
	url: "asset:/assets/icons/git-merge.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/grip-vertical.svg
var grip_vertical_default = {
	url: "asset:/assets/icons/grip-vertical.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/hard-drive.svg
var hard_drive_default = {
	url: "asset:/assets/icons/hard-drive.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/hard-drive-download.svg
var hard_drive_download_default = {
	url: "asset:/assets/icons/hard-drive-download.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/history.svg
var history_default = {
	url: "asset:/assets/icons/history.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/image.svg
var image_default = {
	url: "asset:/assets/icons/image.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/info.svg
var info_default = {
	url: "asset:/assets/icons/info.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/key-round.svg
var key_round_default = {
	url: "asset:/assets/icons/key-round.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/keyboard.svg
var keyboard_default = {
	url: "asset:/assets/icons/keyboard.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/layers.svg
var layers_default = {
	url: "asset:/assets/icons/layers.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/layout-dashboard.svg
var layout_dashboard_default = {
	url: "asset:/assets/icons/layout-dashboard.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/library-big.svg
var library_big_default = {
	url: "asset:/assets/icons/library-big.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/link-2.svg
var link_2_default = {
	url: "asset:/assets/icons/link-2.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/list-tree.svg
var list_tree_default = {
	url: "asset:/assets/icons/list-tree.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/loader-circle.svg
var loader_circle_default = {
	url: "asset:/assets/icons/loader-circle.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/lock.svg
var lock_default = {
	url: "asset:/assets/icons/lock.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/lock-keyhole.svg
var lock_keyhole_default = {
	url: "asset:/assets/icons/lock-keyhole.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/message-square.svg
var message_square_default = {
	url: "asset:/assets/icons/message-square.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/monitor.svg
var monitor_default = {
	url: "asset:/assets/icons/monitor.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/moon.svg
var moon_default = {
	url: "asset:/assets/icons/moon.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/panel-left-close.svg
var panel_left_close_default = {
	url: "asset:/assets/icons/panel-left-close.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/panel-left-open.svg
var panel_left_open_default = {
	url: "asset:/assets/icons/panel-left-open.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/paperclip.svg
var paperclip_default = {
	url: "asset:/assets/icons/paperclip.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/pin.svg
var pin_default = {
	url: "asset:/assets/icons/pin.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/play.svg
var play_default = {
	url: "asset:/assets/icons/play.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/plus.svg
var plus_default = {
	url: "asset:/assets/icons/plus.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/redo-2.svg
var redo_2_default = {
	url: "asset:/assets/icons/redo-2.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/refresh-cw.svg
var refresh_cw_default = {
	url: "asset:/assets/icons/refresh-cw.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/save.svg
var save_default = {
	url: "asset:/assets/icons/save.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/scissors.svg
var scissors_default = {
	url: "asset:/assets/icons/scissors.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/search.svg
var search_default = {
	url: "asset:/assets/icons/search.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/settings.svg
var settings_default = {
	url: "asset:/assets/icons/settings.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/settings-2.svg
var settings_2_default = {
	url: "asset:/assets/icons/settings-2.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/share-2.svg
var share_2_default = {
	url: "asset:/assets/icons/share-2.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/shield.svg
var shield_default = {
	url: "asset:/assets/icons/shield.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/shield-alert.svg
var shield_alert_default = {
	url: "asset:/assets/icons/shield-alert.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/shield-check.svg
var shield_check_default = {
	url: "asset:/assets/icons/shield-check.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/star.svg
var star_default = {
	url: "asset:/assets/icons/star.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/sun.svg
var sun_default = {
	url: "asset:/assets/icons/sun.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/terminal.svg
var terminal_default = {
	url: "asset:/assets/icons/terminal.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/timer.svg
var timer_default = {
	url: "asset:/assets/icons/timer.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/trash-2.svg
var trash_2_default = {
	url: "asset:/assets/icons/trash-2.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/triangle-alert.svg
var triangle_alert_default = {
	url: "asset:/assets/icons/triangle-alert.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/undo-2.svg
var undo_2_default = {
	url: "asset:/assets/icons/undo-2.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/unlink.svg
var unlink_default = {
	url: "asset:/assets/icons/unlink.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/upload.svg
var upload_default = {
	url: "asset:/assets/icons/upload.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region assets/icons/x.svg
var x_default = {
	url: "asset:/assets/icons/x.svg",
	size: {
		width: 24,
		height: 24
	}
};

//#endregion
//#region src/ui/icon.tsx
/** Lucide icons used by the console, bundled as local 24x24 stroke SVGs. */
const ICONS = {
	"Activity": activity_default,
	"ArrowDown": arrow_down_default,
	"ArrowLeft": arrow_left_default,
	"ArrowLeftRight": arrow_left_right_default,
	"ArrowUp": arrow_up_default,
	"ArrowUpRight": arrow_up_right_default,
	"Ban": ban_default,
	"BookOpen": book_open_default,
	"Bookmark": bookmark_default,
	"Bot": bot_default,
	"CalendarClock": calendar_clock_default,
	"Check": check_default,
	"ChevronDown": chevron_down_default,
	"ChevronLeft": chevron_left_default,
	"ChevronRight": chevron_right_default,
	"CheckCircle2": circle_check_default,
	"Clapperboard": clapperboard_default,
	"ClipboardPaste": clipboard_paste_default,
	"Cloud": cloud_default,
	"CloudDownload": cloud_download_default,
	"CloudOff": cloud_off_default,
	"Copy": copy_default,
	"Cpu": cpu_default,
	"Database": database_default,
	"Download": download_default,
	"Eye": eye_default,
	"EyeOff": eye_off_default,
	"FileStack": file_stack_default,
	"Focus": focus_default,
	"FolderGit2": folder_git_2_default,
	"GitBranch": git_branch_default,
	"GitCompare": git_compare_default,
	"GitFork": git_fork_default,
	"GitMerge": git_merge_default,
	"GripVertical": grip_vertical_default,
	"HardDrive": hard_drive_default,
	"HardDriveDownload": hard_drive_download_default,
	"History": history_default,
	"Image": image_default,
	"Info": info_default,
	"KeyRound": key_round_default,
	"Keyboard": keyboard_default,
	"Layers": layers_default,
	"Layers3": layers_default,
	"LayoutDashboard": layout_dashboard_default,
	"LibraryBig": library_big_default,
	"Link2": link_2_default,
	"ListTree": list_tree_default,
	"Loader2": loader_circle_default,
	"LoaderCircle": loader_circle_default,
	"Lock": lock_default,
	"LockKeyhole": lock_keyhole_default,
	"MessageSquare": message_square_default,
	"Monitor": monitor_default,
	"Moon": moon_default,
	"PanelLeftClose": panel_left_close_default,
	"PanelLeftOpen": panel_left_open_default,
	"Paperclip": paperclip_default,
	"Pin": pin_default,
	"Play": play_default,
	"Plus": plus_default,
	"Redo2": redo_2_default,
	"RefreshCw": refresh_cw_default,
	"Save": save_default,
	"Scissors": scissors_default,
	"Search": search_default,
	"Settings": settings_default,
	"Settings2": settings_2_default,
	"Share2": share_2_default,
	"Shield": shield_default,
	"ShieldAlert": shield_alert_default,
	"ShieldCheck": shield_check_default,
	"Star": star_default,
	"Sun": sun_default,
	"Terminal": terminal_default,
	"Timer": timer_default,
	"Trash2": trash_2_default,
	"AlertTriangle": triangle_alert_default,
	"TriangleAlert": triangle_alert_default,
	"Undo2": undo_2_default,
	"Unlink": unlink_default,
	"Upload": upload_default,
	"X": x_default
};
/** Renders a tinted Lucide icon. NSH has no currentColor; tintColor recolors it. */
function Icon(props) {
	return (() => {
		const __nsh_hv0 = element("image");
		bindProp(__nsh_hv0, "src", () => ICONS[props.name]);
		bindProp(__nsh_hv0, "class", () => props.class);
		bindProp(__nsh_hv0, "accessibilityLabel", () => props.accessibilityLabel);
		bindProp(__nsh_hv0, "style", () => ({
			width: props.size ?? 14,
			height: props.size ?? 14,
			objectFit: "contain",
			tintColor: props.color ?? token(props.tone ?? "muted")
		}));
		return __nsh_hv0;
	})();
}

//#endregion
//#region src/ui/toast.tsx
const toasts = signal([]);
let nextToastId = 1;
function dismissToast(id) {
	toasts.update((list) => list.filter((item) => item.id !== id));
}
function pushToast(message, tone) {
	const id = nextToastId;
	nextToastId += 1;
	toasts.update((list) => [...list.slice(-4), {
		id,
		message,
		tone
	}]);
	setTimeout(() => dismissToast(id), tone === "error" ? 6e3 : 4e3);
}
/** Global toast helpers used by console actions. */
const toast = {
	success(message) {
		pushToast(message, "success");
	},
	error(message) {
		pushToast(message, "error");
	},
	info(message) {
		pushToast(message, "info");
	},
	dismiss(id) {
		dismissToast(id);
	}
};
function toneMeta(tone) {
	switch (tone) {
		case "success": return {
			icon: "CheckCircle2",
			tone: "verified",
			border: "border-verified/40"
		};
		case "error": return {
			icon: "TriangleAlert",
			tone: "danger",
			border: "border-danger/40"
		};
		default: return {
			icon: "Info",
			tone: "muted",
			border: "border-rule"
		};
	}
}
/** Renders active toasts above the shell; place once at the end of the app root. */
function ToastHost() {
	return (() => {
		const __nsh_hv0 = element("view");
		prop(__nsh_hv0, "class", "gap-2");
		prop(__nsh_hv0, "accessibilityLiveRegion", "polite");
		prop(__nsh_hv0, "style", {
			position: "absolute",
			right: 16,
			bottom: 68,
			zIndex: 50,
			maxWidth: 360
		});
		insert(__nsh_hv0, each(() => toasts(), (item) => (() => {
			const __nsh_hv1 = element("view");
			bindProp(__nsh_hv1, "class", () => cn("flex-row items-start gap-2 rounded-lg border bg-popover px-3 py-2.5 shadow-overlay", toneMeta(item().tone).border));
			bindProp(__nsh_hv1, "accessibilityLabel", () => `${item().tone}: ${item().message}`);
			prop(__nsh_hv1, "onPress", () => dismissToast(item().id));
			const __nsh_hv2 = element("text");
			prop(__nsh_hv2, "class", "min-w-0 flex-1 shrink text-[13px] leading-5 text-ink");
			insert(__nsh_hv2, () => item().message);
			append(__nsh_hv1, __nsh_hv2);
			insert(__nsh_hv1, component(Icon, {
				get name() {
					return toneMeta(item().tone).icon;
				},
				size: 14,
				get tone() {
					return toneMeta(item().tone).tone;
				},
				class: "mt-0.5"
			}), __nsh_hv2);
			return __nsh_hv1;
		})(), (item) => item.id));
		return __nsh_hv0;
	})();
}

//#endregion
//#region src/app/thread-state.ts
/** Shared thread list refresh, cloud state and replica/sync state. */
const cloudStatus = signal(void 0);
const cloudReady = computed(() => cloudStatus() !== null && cloudStatus() !== void 0);
const cloudLoaded = computed(() => cloudStatus() !== void 0);
const threadRefreshVersion = signal(0);
const threadSearchFocusRequest = signal(0);
const newThreadRequested = signal(0);
const continueDialogRequested = signal(0);
const threadShareRequested = signal(0);
/** Unified Thread pool filters shared by the sidebar and Thread list header. */
const workspaceSelection = signal(null);
const workspaceFacets = signal([]);
const threadPoolTotal = signal(0);
/** Active and recently finished streaming continuations, keyed by job id. */
const streamJobs = signal({});
const streamGenerations = /* @__PURE__ */ new Map();
let threadStreamSeq = 0;
/** Latest stream per Thread id, for list indicators. */
const threadStreams = computed(() => {
	const latest = {};
	for (const job of Object.values(streamJobs())) {
		const current = latest[job.threadId];
		if (!current) {
			latest[job.threadId] = job;
			continue;
		}
		const jobRunning = job.status === "running";
		if (jobRunning !== (current.status === "running")) {
			if (jobRunning) latest[job.threadId] = job;
		} else if (job.seq >= current.seq) latest[job.threadId] = job;
	}
	return latest;
});
function nextStreamGeneration(jobId) {
	threadStreamSeq += 1;
	streamGenerations.set(jobId, threadStreamSeq);
	return threadStreamSeq;
}
function currentStreamGeneration(jobId) {
	return streamGenerations.get(jobId) ?? 0;
}
function setStreamJob(jobId, update) {
	streamJobs.update((jobs) => {
		const current = jobs[jobId];
		if (!current) return jobs;
		const next = update(current);
		if (next === current) return jobs;
		return {
			...jobs,
			[jobId]: next
		};
	});
}
function startThreadStream(threadId, jobId, mode, options = {}) {
	const generation = nextStreamGeneration(jobId);
	threadStreamSeq += 1;
	streamJobs.update((jobs) => ({
		...jobs,
		[jobId]: {
			threadId,
			jobId,
			mode,
			participant: options.participant?.trim() || "main",
			status: "running",
			text: "",
			error: "",
			result: null,
			cancelRequested: false,
			background: Boolean(options.background),
			seq: threadStreamSeq
		}
	}));
	pollThreadStream(jobId, 0, generation);
}
/**
* Cancel one streaming job. The poll loop settles the job as cancelled/error
* and updates the activity snapshot; no toast or focus change is raised.
*/
async function cancelThreadStream(jobId) {
	const current = streamJobs()[jobId];
	if (current && current.status !== "running") return;
	if (current) setStreamJob(jobId, (job) => ({
		...job,
		cancelRequested: true
	}));
	try {
		await threadCall({
			op: "thread_continue_stream_cancel",
			job_id: jobId
		});
	} catch (error) {
		if (!current) throw error;
		const message = errorTextOr(error, "Could not cancel stream").replace(/^Request failed \(\d+\):?\s*/, "");
		setStreamJob(jobId, (job) => job.status === "running" ? {
			...job,
			error: message,
			cancelRequested: false
		} : job);
	}
}
/** Hiding an activity never sends a cancellation to a running agent. */
function dismissStreamJob(jobId) {
	if (streamJobs()[jobId]?.status === "running") return;
	streamGenerations.delete(jobId);
	streamJobs.update((jobs) => {
		const next = { ...jobs };
		delete next[jobId];
		return next;
	});
}
async function pollThreadStream(jobId, cursor, generation) {
	if (generation !== currentStreamGeneration(jobId)) return;
	if (!streamJobs()[jobId]) return;
	try {
		const page = await threadCall({
			op: "thread_stream_poll",
			job_id: jobId,
			cursor
		});
		if (generation !== currentStreamGeneration(jobId)) return;
		const current = streamJobs()[jobId];
		if (!current) return;
		const updates = Array.isArray(page.updates) ? page.updates : [];
		let text = current.text;
		for (const update of updates) {
			const chunk = acpUpdateText(update);
			if (chunk) text += chunk;
		}
		const next = typeof page.next_cursor === "number" ? page.next_cursor : cursor + updates.length;
		if (page.status === "done") {
			const result = page.result && typeof page.result === "object" ? page.result : null;
			setStreamJob(jobId, (job) => ({
				...job,
				status: "done",
				text,
				error: result?.activity_warning ?? "",
				result
			}));
			requestThreadRefresh();
			return;
		}
		if (page.status === "error") {
			const raw = page.error ?? "ACP streaming failed";
			const cancelled = "cancelled" in page && page.cancelled === true;
			setStreamJob(jobId, (job) => ({
				...job,
				status: cancelled ? "cancelled" : "error",
				text,
				error: cancelled ? "" : raw
			}));
			requestThreadRefresh();
			return;
		}
		setStreamJob(jobId, (job) => ({
			...job,
			text
		}));
		setTimeout(() => {
			pollThreadStream(jobId, next, generation);
		}, 150);
	} catch (error) {
		if (generation !== currentStreamGeneration(jobId)) return;
		const current = streamJobs()[jobId];
		if (!current) return;
		const message = errorTextOr(error, "ACP streaming failed").replace(/^Request failed \(\d+\):?\s*/, "");
		const cancelled = current.cancelRequested;
		setStreamJob(jobId, (job) => ({
			...job,
			status: cancelled ? "cancelled" : "error",
			error: cancelled ? "" : message
		}));
		requestThreadRefresh();
	}
}
function emptyRoomDraft() {
	return {
		mode: "agent",
		prompt: "",
		participant: "main",
		node: "local",
		cwd: "",
		provider: "",
		command: "",
		fresh: false,
		consent: false,
		terminalCommand: "",
		mcpServers: []
	};
}
const roomDrafts = signal({});
function updateRoomDraft(threadId, patch) {
	roomDrafts.update((current) => {
		const previous = {
			...emptyRoomDraft(),
			...current[threadId] ?? {}
		};
		const modeChanged = patch.mode !== void 0 && patch.mode !== previous.mode;
		return {
			...current,
			[threadId]: {
				...previous,
				...patch,
				...modeChanged ? { consent: false } : {}
			}
		};
	});
}
const CONTROL_CHARS = /[\u0000-\u001f\u007f]/;
const SAFE_ARG = /^[A-Za-z0-9_@%+=:,./-]+$/;
/** Quote argv tokens so `splitCommandLine` restores the exact argument list. */
function joinCommandLine(argv) {
	return argv.map((arg) => arg.length > 0 && SAFE_ARG.test(arg) ? arg : `"${arg.replace(/\\/g, "\\\\").replace(/"/g, "\\\"")}"`).join(" ");
}
function mcpRowsFromServers(servers) {
	return servers.map((server) => ({
		name: server.name,
		command: server.command,
		args: joinCommandLine(server.args)
	}));
}
/** Convert draft rows into the strict `mcp_servers` request field. */
function readMcpServers(rows) {
	const servers = [];
	const names = /* @__PURE__ */ new Set();
	for (let index = 0; index < rows.length; index += 1) {
		const row = rows[index];
		const name = row.name.trim();
		const command = row.command.trim();
		const args = splitCommandLine(row.args);
		if (!name && !command && !row.args.trim()) continue;
		if (!name || !command) return {
			servers: [],
			error: `MCP server ${index + 1} needs a name and command`
		};
		if (name.length > 64 || CONTROL_CHARS.test(name)) return {
			servers: [],
			error: `MCP server ${index + 1} name is invalid`
		};
		if (names.has(name)) return {
			servers: [],
			error: `Duplicate MCP server name: ${name}`
		};
		names.add(name);
		if (command.length > 1024 || CONTROL_CHARS.test(command)) return {
			servers: [],
			error: `MCP server ${index + 1} command is invalid`
		};
		if (args.length > 128 || args.some((arg) => arg.length > 4096 || CONTROL_CHARS.test(arg))) return {
			servers: [],
			error: `MCP server ${index + 1} args are invalid`
		};
		servers.push({
			name,
			command,
			args
		});
	}
	if (servers.length > 16) return {
		servers: [],
		error: "Too many MCP servers (max 16)"
	};
	return {
		servers,
		error: ""
	};
}
/** Address one selected Turn as `thread/<threadId>@<versionId>/<turnId>`. */
function turnReferenceAddress(item) {
	const thread = item.threadId.trim();
	const version = item.versionId.trim();
	const turn = item.turnId.trim();
	if (!thread || !version || !turn) return null;
	if ([
		thread,
		version,
		turn
	].some((part) => CONTROL_CHARS.test(part))) return null;
	return `thread/${thread}@${version}/${turn}`;
}
function normalizeExecutionProfileInput(input) {
	const name = input.name.trim();
	if (!name) return {
		ok: false,
		error: "Enter a profile name"
	};
	if (name.length > 128 || CONTROL_CHARS.test(name)) return {
		ok: false,
		error: "Profile name must be 1–128 characters without control characters"
	};
	const provider = input.provider.trim();
	if (provider.length > 128 || CONTROL_CHARS.test(provider)) return {
		ok: false,
		error: "Profile provider must be at most 128 characters without control characters"
	};
	if (input.argv.length === 0 || input.argv.length > 128) return {
		ok: false,
		error: "Enter the ACP agent command (argv) before saving a profile"
	};
	const argv = [];
	for (const raw of input.argv) {
		if (raw.length > 512 || CONTROL_CHARS.test(raw)) return {
			ok: false,
			error: "Profile argv contains invalid arguments"
		};
		argv.push(raw);
	}
	if (input.mcpServers.length > 16) return {
		ok: false,
		error: "Profile has too many MCP servers (max 16)"
	};
	const mcpServers = [];
	const serverNames = /* @__PURE__ */ new Set();
	for (const server of input.mcpServers) {
		const serverName = server.name.trim();
		const serverCommand = server.command.trim();
		if (!serverName || !serverCommand) return {
			ok: false,
			error: "Each MCP stdio server needs a name and command"
		};
		if (serverName.length > 64 || CONTROL_CHARS.test(serverName) || serverCommand.length > 1024 || CONTROL_CHARS.test(serverCommand)) return {
			ok: false,
			error: "Profile MCP server name or command is invalid"
		};
		if (serverNames.has(serverName)) return {
			ok: false,
			error: `Duplicate MCP server name: ${serverName}`
		};
		serverNames.add(serverName);
		if (server.args.length > 128 || server.args.some((arg) => arg.length > 4096 || CONTROL_CHARS.test(arg))) return {
			ok: false,
			error: "Profile MCP server args are invalid"
		};
		mcpServers.push({
			name: serverName,
			command: serverCommand,
			args: [...server.args]
		});
	}
	return {
		ok: true,
		value: {
			name,
			provider,
			argv,
			mcpServers
		}
	};
}
function parseProfile(value) {
	if (!value || typeof value !== "object" || Array.isArray(value)) return null;
	const record = value;
	const id = typeof record.id === "string" ? record.id.trim() : "";
	if (!id || id.length > 128 || CONTROL_CHARS.test(id)) return null;
	const name = typeof record.name === "string" ? record.name.trim() : "";
	if (!name || name.length > 128 || CONTROL_CHARS.test(name)) return null;
	const provider = typeof record.provider === "string" ? record.provider.trim() : "";
	if (provider.length > 128 || CONTROL_CHARS.test(provider)) return null;
	if (!Array.isArray(record.argv) || record.argv.length === 0 || record.argv.length > 128) return null;
	const argv = [];
	for (const item of record.argv) {
		if (typeof item !== "string") return null;
		if (item.length > 512 || CONTROL_CHARS.test(item)) return null;
		argv.push(item);
	}
	const rawServers = record.mcpServers;
	if (rawServers !== void 0 && !Array.isArray(rawServers)) return null;
	const servers = [];
	const serverNames = /* @__PURE__ */ new Set();
	for (const entry of Array.isArray(rawServers) ? rawServers : []) {
		if (!entry || typeof entry !== "object" || Array.isArray(entry)) return null;
		const server = entry;
		const serverName = typeof server.name === "string" ? server.name.trim() : "";
		const serverCommand = typeof server.command === "string" ? server.command.trim() : "";
		if (!serverName || !serverCommand || serverName.length > 64 || serverCommand.length > 1024 || CONTROL_CHARS.test(serverName) || CONTROL_CHARS.test(serverCommand) || serverNames.has(serverName)) return null;
		serverNames.add(serverName);
		if (!Array.isArray(server.args) || server.args.length > 128) return null;
		const args = [];
		for (const item of server.args) {
			if (typeof item !== "string") return null;
			if (item.length > 4096 || CONTROL_CHARS.test(item)) return null;
			args.push(item);
		}
		servers.push({
			name: serverName,
			command: serverCommand,
			args
		});
	}
	if (servers.length > 16) return null;
	return {
		id,
		name,
		provider,
		argv,
		mcpServers: servers
	};
}
/** Parse locally stored profiles, dropping entries that do not match the shape. */
function parseExecutionProfiles(raw) {
	if (!raw) return [];
	let parsed;
	try {
		parsed = JSON.parse(raw);
	} catch (error) {
		console.warn("Ignoring unreadable saved execution profiles", error);
		return [];
	}
	if (!Array.isArray(parsed)) {
		console.warn("Ignoring saved execution profiles that are not a list");
		return [];
	}
	const profiles = [];
	const seen = /* @__PURE__ */ new Set();
	for (const item of parsed) {
		const profile = parseProfile(item);
		if (!profile || seen.has(profile.id)) continue;
		seen.add(profile.id);
		profiles.push(profile);
	}
	return profiles;
}
function upsertExecutionProfile(profiles, input, id = `profile-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 8)}`) {
	const normalized = normalizeExecutionProfileInput(input);
	if (!normalized.ok) return normalized;
	const existing = profiles.find((profile) => profile.name.toLocaleLowerCase() === normalized.value.name.toLocaleLowerCase());
	const profile = existing ? {
		id: existing.id,
		...normalized.value
	} : {
		id,
		...normalized.value
	};
	return {
		ok: true,
		profile,
		profiles: existing ? profiles.map((item) => item.id === existing.id ? profile : item) : [...profiles, profile]
	};
}
function removeExecutionProfile(profiles, id) {
	const next = profiles.filter((profile) => profile.id !== id);
	return next.length === profiles.length ? profiles : next;
}
const EXECUTION_PROFILES_STORAGE_KEY = "sivtr.desktop.execution-profiles";
const executionProfiles = signal([]);
let executionProfilesLoad = null;
function ensureExecutionProfilesLoaded() {
	if (!executionProfilesLoad) executionProfilesLoad = (async () => {
		try {
			const raw = await Storage.getItem(EXECUTION_PROFILES_STORAGE_KEY);
			executionProfiles.set(parseExecutionProfiles(raw));
		} catch (error) {
			console.warn("Could not load saved execution profiles", error);
			executionProfilesLoad = null;
		}
	})();
	return executionProfilesLoad;
}
async function persistExecutionProfiles(profiles) {
	try {
		await Storage.setItem(EXECUTION_PROFILES_STORAGE_KEY, JSON.stringify(profiles));
		executionProfiles.set(profiles);
		return { ok: true };
	} catch (error) {
		return {
			ok: false,
			error: errorTextOr(error, "Could not save execution profiles")
		};
	}
}
async function saveExecutionProfile(input) {
	await ensureExecutionProfilesLoaded();
	const result = upsertExecutionProfile(executionProfiles(), input);
	if (!result.ok) return result;
	const persisted = await persistExecutionProfiles(result.profiles);
	if (!persisted.ok) return persisted;
	return {
		ok: true,
		profile: result.profile
	};
}
async function deleteExecutionProfile(id) {
	await ensureExecutionProfilesLoaded();
	const current = executionProfiles();
	const next = removeExecutionProfile(current, id);
	if (next === current) return { ok: true };
	return persistExecutionProfiles(next);
}
/** Apply a saved profile to a draft without carrying any consent grant. */
function draftPatchFromProfile(profile) {
	return {
		provider: profile.provider,
		command: joinCommandLine(profile.argv),
		mcpServers: mcpRowsFromServers(profile.mcpServers)
	};
}
/** Build the strict plan/start field set accepted by the Thread API. */
function continueRequestFields(input) {
	const references = Array.isArray(input.references) ? [...input.references] : [];
	const fields = {
		thread: input.threadId,
		node: input.node,
		cwd: input.cwd,
		command: [...input.command],
		consent: true,
		participant: input.participant,
		fresh: input.fresh || references.length > 0 || Boolean(input.seeds?.length)
	};
	if (input.version) fields.version = input.version;
	if (input.provider) fields.provider = input.provider;
	if (input.mcpServers && input.mcpServers.length > 0) fields.mcp_servers = input.mcpServers.map((server) => ({
		name: server.name,
		command: server.command,
		args: [...server.args]
	}));
	if (references.length > 0) {
		fields.references = references;
		fields.reference_digest = input.referenceDigest ?? "";
	} else if (input.seeds && input.seeds.length > 0) fields.turns = [...input.seeds];
	return fields;
}
/** Per-Thread main timeline scroll offset (kept out of signals: no rerenders). */
const roomScrollTops = /* @__PURE__ */ new Map();
function rememberRoomScroll(threadId, offsetY) {
	if (!threadId || !Number.isFinite(offsetY)) return;
	roomScrollTops.set(threadId, Math.max(0, offsetY));
}
function roomScrollTop(threadId) {
	return roomScrollTops.get(threadId) ?? 0;
}
const syncBusy = signal(false);
const syncSummary = signal("Local");
const syncError = signal(null);
const syncResult = signal(null);
function requestThreadRefresh() {
	threadRefreshVersion.update((value) => value + 1);
}
function effectiveThreadSyncLabel(state, policy) {
	if (policy === "local-only") return "local-only";
	if (!cloudLoaded()) return "checking cloud…";
	return cloudReady() ? syncStateLabel(state) : "local";
}
async function refreshCloudStatus() {
	try {
		const status = await getCloudStatus();
		cloudStatus.set(status);
		if (!syncResult() && !syncError() && !syncBusy()) syncSummary.set(status ? "Cloud configured" : "Local");
	} catch {
		cloudStatus.set(null);
		if (!syncResult() && !syncError() && !syncBusy()) syncSummary.set("Local");
	}
}
async function refreshWorkspaceFacets() {
	try {
		const page = await listThreads({
			offset: 0,
			limit: 1
		});
		workspaceFacets.set(page.workspaces ?? []);
		threadPoolTotal.set(page.total ?? 0);
	} catch {}
}
function focusThreadSearch() {
	const current = route();
	if (current.name !== "threads" || current.threadId) navigate({ name: "threads" });
	threadSearchFocusRequest.update((value) => value + 1);
}
function requestNewThread() {
	const current = route();
	if (current.name !== "threads" || current.threadId || current.archived) navigate({ name: "threads" });
	newThreadRequested.update((value) => value + 1);
}
function requestContinueThread() {
	const current = route();
	if (current.name !== "threads" || !current.threadId) {
		toast.info("Open a Thread first");
		return;
	}
	continueDialogRequested.update((value) => value + 1);
}
function requestThreadShare() {
	threadShareRequested.update((value) => value + 1);
}
async function syncNow(direction = "both") {
	if (syncBusy()) return null;
	if (cloudStatus() === null) {
		const message = "Cloud sync is not configured. Add a remote in Settings first.";
		syncError.set(message);
		syncSummary.set("Local");
		toast.error(message);
		return null;
	}
	syncBusy.set(true);
	syncError.set(null);
	try {
		const result = await threadCall({
			op: "thread_sync",
			direction
		});
		syncResult.set(result);
		const pull = result.pull;
		const push = result.push;
		const added = pull?.added ?? result.added ?? 0;
		const forwarded = pull?.fast_forwarded ?? result.fast_forwarded ?? 0;
		const forked = pull?.forked ?? result.forked ?? 0;
		const generation = push?.generation ?? result.generation ?? 0;
		syncSummary.set(result.error ? "Replica error" : `Synced${generation ? ` · gen ${generation}` : ""}`);
		toast.success(`Synced Thread graph · ${added} added, ${forwarded} updated, ${forked} forked`);
		await refreshCloudStatus();
		requestThreadRefresh();
		return result;
	} catch (error) {
		const message = errorTextOr(error, "Sync failed");
		syncError.set(message);
		syncSummary.set("Replica unavailable");
		toast.error(message);
		return null;
	} finally {
		syncBusy.set(false);
	}
}

//#endregion
//#region src/app/attention-state.ts
const roomPages = /* @__PURE__ */ new Map();
const roomVersions = /* @__PURE__ */ new Map();
const roomPositionKey = (thread, version) => `${thread}:${version ?? "head"}`;
let viewAdapter = {
	capture: () => void 0,
	restore: () => {},
	reset: () => {}
};
function registerViewAdapter(adapter) {
	viewAdapter = adapter;
}
const desk = signal({
	activities: [],
	requests: [],
	policies: {},
	tasks: []
});
const deskError = signal("");
const focusMode = signal(false);
const inspectId = signal("");
const returnStack = signal([]);
let generation = 0;
let lastSnapshot = "";
/** Don't rerender the workspace (or move its scroll anchor) on an unchanged poll. */
async function refreshDesk() {
	const thread = untracked(currentThreadId);
	const ticket = ++generation;
	try {
		const next = await loadDesk(thread);
		if (ticket !== generation || thread !== currentThreadId()) return;
		const snapshot = JSON.stringify(next);
		if (snapshot !== lastSnapshot) {
			desk.set(next);
			lastSnapshot = snapshot;
		}
		deskError.set("");
	} catch (error) {
		if (ticket === generation) deskError.set(error instanceof Error ? error.message : String(error));
	}
}
function interrupt(next, activity = "") {
	const current = route();
	if (current.name === "inbox" && next.name === "inbox") return;
	if (next.name === "threads" && current.name === "threads" && next.threadId === current.threadId && activity === inspectId()) return;
	const scroll = current.name === "threads" && current.threadId ? roomScrollTop(current.threadId) : void 0;
	const thread = current.name === "threads" ? current.threadId : void 0;
	const version = thread ? roomVersions.get(thread) : void 0;
	const page = thread ? roomPages.get(roomPositionKey(thread, version)) ?? 1 : void 0;
	returnStack.update((stack) => [...stack.slice(-31), {
		route: current,
		activity: inspectId(),
		focus: focusMode(),
		selection: selectedTurns(),
		handoff: referenceHandoff(),
		scroll,
		version,
		page,
		view: viewAdapter.capture()
	}]);
	viewAdapter.reset();
	referenceHandoff.set(null);
	selectedTurns.set([]);
	focusMode.set(false);
	inspectId.set(activity);
	replaceRoute(next);
}
function returnToFocus() {
	const stack = returnStack();
	const saved = stack[stack.length - 1];
	if (!saved) {
		navigate({ name: "home" });
		return;
	}
	returnStack.set(stack.slice(0, -1));
	if (saved.scroll !== void 0 && saved.route.name === "threads" && saved.route.threadId) {
		const threadId = saved.route.threadId;
		if (saved.version) roomVersions.set(threadId, saved.version);
		else roomVersions.delete(threadId);
		roomPages.set(roomPositionKey(threadId, saved.version), saved.page ?? 1);
		rememberRoomScroll(threadId, saved.scroll);
	}
	replaceRoute(saved.route);
	viewAdapter.restore(saved.view);
	inspectId.set(saved.activity);
	focusMode.set(saved.focus);
	referenceHandoff.set(saved.handoff);
	selectedTurns.set(saved.selection);
}

//#endregion
//#region src/app/shell-state.ts
/** Shared shell preferences: sidebar visibility, command palette and appearance. */
const sidebarOpen = signal(true);
const sidebarWidth = signal(224);
const paletteOpen = signal(false);
const appearance = signal("system");
function toggleSidebar() {
	sidebarOpen.update((open) => !open);
}
function openPalette() {
	paletteOpen.set(true);
}
function closePalette() {
	paletteOpen.set(false);
}
function setAppearance(mode) {
	appearance.set(mode);
	setColorScheme(mode);
}

//#endregion
//#region src/app/commands.ts
function openSettings() {
	if (route().name !== "settings") navigate({ name: "settings" });
}
function runAppCommand(id) {
	switch (id) {
		case "goto-inbox":
			interrupt({ name: "inbox" });
			return;
		case "goto-terminal":
			navigate({ name: "terminal" });
			return;
		case "goto-tasks":
			navigate({ name: "tasks" });
			return;
		case "return-focus":
			if (returnStack().length) returnToFocus();
			return;
		case "goto-home":
			navigate({ name: "home" });
			return;
		case "goto-threads":
			navigate({ name: "threads" });
			return;
		case "goto-archive":
			navigate({
				name: "threads",
				archived: true
			});
			return;
		case "goto-replica":
			navigate({ name: "replica" });
			return;
		case "goto-settings":
			openSettings();
			return;
		case "focus-search":
			focusThreadSearch();
			return;
		case "toggle-sidebar":
			toggleSidebar();
			return;
		case "open-command-palette":
			openPalette();
			return;
		case "new-thread":
			if (route().name !== "threads") navigate({ name: "threads" });
			requestNewThread();
			return;
		case "continue-thread":
			requestContinueThread();
			return;
		case "sync-now":
			syncNow("both");
			return;
		case "appearance-system":
			setAppearance("system");
			return;
		case "appearance-light":
			setAppearance("light");
			return;
		case "appearance-dark":
			setAppearance("dark");
			return;
	}
}
/** Commands shown in the native command palette, in section order. */
function paletteCommands() {
	const current = route();
	const hasThread = current.name === "threads" && Boolean(current.threadId);
	return [
		{
			id: "goto-inbox",
			label: "Review Inbox",
			group: "Go",
			shortcut: "mod+shift+i"
		},
		{
			id: "goto-terminal",
			label: "Search terminal history",
			group: "Go",
			keywords: [
				"commands",
				"output",
				"shell"
			]
		},
		{
			id: "goto-tasks",
			label: "Go to Tasks",
			group: "Go"
		},
		{
			id: "return-focus",
			label: "Return to focus",
			group: "Go",
			shortcut: "mod+shift+backspace",
			disabled: !returnStack().length
		},
		{
			id: "goto-home",
			label: "Go to Work",
			group: "Go",
			shortcut: "mod+1",
			keywords: [
				"home",
				"foreground",
				"now"
			]
		},
		{
			id: "goto-threads",
			label: "Go to History",
			group: "Go",
			shortcut: "mod+2",
			keywords: [
				"threads",
				"archive",
				"search"
			]
		},
		{
			id: "goto-archive",
			label: "Go to Archive",
			group: "Go",
			keywords: ["archived"]
		},
		{
			id: "goto-replica",
			label: "Go to Replica",
			group: "Go",
			shortcut: "mod+3",
			keywords: ["cloud", "sync"]
		},
		{
			id: "goto-settings",
			label: "Go to Settings",
			group: "Go",
			shortcut: "mod+,",
			keywords: ["preferences", "config"]
		},
		{
			id: "focus-search",
			label: "Search History",
			group: "Work",
			shortcut: "mod+f",
			keywords: [
				"find",
				"filter",
				"query",
				"threads"
			]
		},
		{
			id: "new-thread",
			label: "New Work",
			group: "Work",
			shortcut: "mod+n",
			keywords: [
				"create",
				"thread",
				"compose"
			]
		},
		{
			id: "continue-thread",
			label: "Continue Thread",
			group: "Threads",
			disabled: !hasThread,
			keywords: [
				"resume",
				"replay",
				"run",
				"acp"
			]
		},
		{
			id: "toggle-sidebar",
			label: "Toggle Sidebar",
			group: "View",
			shortcut: "mod+b",
			keywords: ["sidebar", "navigation"]
		},
		{
			id: "sync-now",
			label: "Sync Now",
			group: "Replica",
			shortcut: "mod+shift+s",
			disabled: syncBusy(),
			keywords: [
				"node",
				"replica",
				"upload",
				"download"
			]
		},
		{
			id: "appearance-system",
			label: "System Appearance",
			group: "Appearance",
			checked: appearance() === "system"
		},
		{
			id: "appearance-light",
			label: "Light Appearance",
			group: "Appearance",
			checked: appearance() === "light"
		},
		{
			id: "appearance-dark",
			label: "Dark Appearance",
			group: "Appearance",
			checked: appearance() === "dark"
		}
	];
}
/** Execute a palette selection and close the palette. */
function choosePaletteCommand(id) {
	closePalette();
	const command = paletteCommands().find((item) => item.id === id);
	if (!command || command.disabled) return;
	runAppCommand(command.id);
}
const APP_SHORTCUTS = {
	"mod+shift+i": () => interrupt({ name: "inbox" }),
	"mod+shift+backspace": () => {
		if (returnStack().length) returnToFocus();
	},
	"mod+k": () => openPalette(),
	"mod+f": () => runAppCommand("focus-search"),
	"mod+b": () => runAppCommand("toggle-sidebar"),
	"mod+,": () => runAppCommand("goto-settings"),
	"mod+n": () => runAppCommand("new-thread"),
	"mod+shift+s": () => runAppCommand("sync-now"),
	"mod+1": () => runAppCommand("goto-home"),
	"mod+2": () => runAppCommand("goto-threads"),
	"mod+3": () => runAppCommand("goto-replica")
};
/** Native application menu; reactive values are read by the menu effect. */
function applicationMenuItems() {
	const currentAppearance = appearance();
	const isMac = platform.os === "macos";
	const hasThread = currentThreadId() !== void 0;
	currentThreadId();
	const appMenu = {
		label: "sivtr",
		submenu: [
			{ role: "about" },
			{ type: "separator" },
			{
				label: "Settings…",
				shortcut: "mod+,",
				onSelect: () => runAppCommand("goto-settings")
			},
			{ type: "separator" },
			{ role: "hide" },
			{ role: "hideOthers" },
			{ role: "showAll" },
			{ type: "separator" },
			{ role: "quit" }
		]
	};
	const fileMenu = {
		label: "File",
		submenu: [
			{
				label: "New Thread",
				shortcut: "mod+n",
				onSelect: () => runAppCommand("new-thread")
			},
			{
				label: "Command Palette…",
				shortcut: "mod+k",
				onSelect: () => runAppCommand("open-command-palette")
			},
			{
				label: "Search Threads…",
				shortcut: "mod+f",
				onSelect: () => runAppCommand("focus-search")
			},
			{ type: "separator" },
			{
				label: "Sync Now",
				shortcut: "mod+shift+s",
				disabled: syncBusy(),
				onSelect: () => runAppCommand("sync-now")
			},
			{ type: "separator" },
			...isMac ? [] : [
				{
					label: "Settings…",
					shortcut: "mod+,",
					onSelect: () => runAppCommand("goto-settings")
				},
				{ type: "separator" },
				{ role: "quit" }
			]
		]
	};
	const editMenu = {
		label: "Edit",
		submenu: [
			{ role: "undo" },
			{ role: "redo" },
			{ type: "separator" },
			{ role: "cut" },
			{ role: "copy" },
			{ role: "paste" },
			{ role: "selectAll" }
		]
	};
	const viewMenu = {
		label: "View",
		submenu: [
			{
				label: "Toggle Sidebar",
				shortcut: "mod+b",
				checked: sidebarOpen(),
				onSelect: () => runAppCommand("toggle-sidebar")
			},
			{ type: "separator" },
			{
				label: "Now",
				shortcut: "mod+1",
				onSelect: () => runAppCommand("goto-home")
			},
			{
				label: "All Threads",
				shortcut: "mod+2",
				onSelect: () => runAppCommand("goto-threads")
			},
			{
				label: "Archive",
				onSelect: () => runAppCommand("goto-archive")
			},
			{
				label: "Replica",
				shortcut: "mod+3",
				onSelect: () => runAppCommand("goto-replica")
			},
			{ type: "separator" },
			{
				label: "Appearance",
				submenu: [
					{
						label: "System",
						checked: currentAppearance === "system",
						onSelect: () => setAppearance("system")
					},
					{
						label: "Light",
						checked: currentAppearance === "light",
						onSelect: () => setAppearance("light")
					},
					{
						label: "Dark",
						checked: currentAppearance === "dark",
						onSelect: () => setAppearance("dark")
					}
				]
			}
		]
	};
	const threadMenu = {
		label: "Thread",
		submenu: [
			{
				label: "New Thread",
				shortcut: "mod+n",
				onSelect: () => runAppCommand("new-thread")
			},
			{
				label: "Continue Thread…",
				disabled: !hasThread,
				onSelect: () => runAppCommand("continue-thread")
			},
			{ type: "separator" },
			{
				label: "Search Threads",
				shortcut: "mod+f",
				onSelect: () => runAppCommand("focus-search")
			}
		]
	};
	const windowMenu = {
		label: "Window",
		submenu: [
			{ role: "minimize" },
			{ role: "zoom" },
			{ role: "toggleFullScreen" },
			{ type: "separator" },
			{ role: "close" }
		]
	};
	return isMac ? [
		appMenu,
		fileMenu,
		editMenu,
		viewMenu,
		threadMenu,
		windowMenu
	] : [
		fileMenu,
		editMenu,
		viewMenu,
		threadMenu,
		windowMenu
	];
}

//#endregion
//#region src/app/command-palette.tsx
const __nsh_ht0$16 = template([
	"text",
	{ class: "py-6 text-center text-[13px] text-muted" },
	"No commands match."
]);
const COMMAND_ICONS = {
	"goto-home": "LayoutDashboard",
	"goto-threads": "ListTree",
	"goto-archive": "History",
	"goto-replica": "Cloud",
	"goto-settings": "Settings",
	"focus-search": "Search",
	"toggle-sidebar": "PanelLeftClose",
	"new-thread": "Plus",
	"continue-thread": "Play",
	"sync-now": "RefreshCw",
	"appearance-system": "Monitor",
	"appearance-light": "Sun",
	"appearance-dark": "Moon"
};
function paletteItems() {
	return paletteCommands().map((command) => ({
		id: command.id,
		label: command.label,
		group: command.group,
		keywords: command.keywords,
		shortcut: command.shortcut,
		disabled: command.disabled,
		checked: command.checked
	}));
}
/** Native command palette over `nsh/base` Command inside an NSH Dialog. */
function CommandPalette() {
	return component(Dialog, {
		get open() {
			return paletteOpen();
		},
		onOpenChange: (event) => {
			if (!event.open) closePalette();
		},
		accessibilityLabel: "Command Palette",
		role: "dialog",
		backdropClass: "bg-ink/20",
		style: {
			width: 560,
			maxWidth: "92%"
		},
		class: "overflow-hidden rounded-xl border border-rule bg-popover p-0 shadow-overlay",
		get children() {
			return component(Command, {
				get items() {
					return paletteItems();
				},
				autoFocus: true,
				placeholder: "Type a command…",
				accessibilityLabel: "Command Palette",
				searchAccessibilityLabel: "Search commands",
				class: "w-full",
				searchBarClass: "flex-row items-center gap-2 border-b border-rule px-3",
				searchClass: "h-11 flex-1 bg-transparent text-[14px] text-ink placeholder:text-muted",
				listClass: "max-h-[360px] p-1",
				groupClass: "px-2 pb-1 pt-2 text-[11px] font-medium text-muted",
				separatorClass: "mx-1 my-1 h-px bg-rule",
				itemClass: "group h-9 flex-row items-center rounded-md px-2 focus:bg-selection disabled:opacity-40",
				get searchPrefix() {
					return component(Icon, {
						name: "Search",
						size: 14,
						tone: "muted"
					});
				},
				get empty() {
					return clone(__nsh_ht0$16);
				},
				onCancel: () => closePalette(),
				onSelect: (event) => choosePaletteCommand(event.id),
				renderItem: (entry) => (() => {
					const __nsh_hv0 = element("view");
					bindProp(__nsh_hv0, "testID", () => `palette-item-${entry.id}`);
					prop(__nsh_hv0, "class", "min-w-0 flex-1 flex-row items-center gap-2.5");
					const __nsh_hv1 = element("text");
					prop(__nsh_hv1, "class", "min-w-0 flex-1 shrink truncate text-[13px] text-ink");
					insert(__nsh_hv1, () => entry.label);
					const __nsh_hv2 = element("text");
					prop(__nsh_hv2, "class", "shrink-0 text-[11px] text-muted");
					insert(__nsh_hv2, () => entry.shortcutLabel ?? "");
					append(__nsh_hv0, __nsh_hv1);
					append(__nsh_hv0, __nsh_hv2);
					insert(__nsh_hv0, component(Icon, {
						get name() {
							return COMMAND_ICONS[entry.id] ?? "Search";
						},
						size: 14,
						tone: "muted"
					}), __nsh_hv1);
					insert(__nsh_hv0, cond(() => entry.checked, () => component(Icon, {
						name: "Check",
						size: 12,
						tone: "ink"
					})), __nsh_hv2);
					return __nsh_hv0;
				})()
			});
		}
	});
}

//#endregion
//#region src/ui/button.tsx
function variantClass$1(variant) {
	switch (variant ?? "primary") {
		case "outline": return "border border-rule bg-card text-ink hover:bg-surface";
		case "ghost": return "bg-transparent text-ink hover:bg-surface";
		case "danger-outline": return "border border-danger/40 bg-card text-danger hover:bg-danger/10";
		case "default":
		case "primary": return "bg-accent text-accent-ink hover:bg-accent/90";
	}
}
/** Native press target styled with the console's button vocabulary. */
function Button$1(props) {
	return component(Button, {
		get disabled() {
			return props.disabled;
		},
		get busy() {
			return props.busy;
		},
		get onPress() {
			return props.onPress;
		},
		get accessibilityLabel() {
			return props.accessibilityLabel;
		},
		get testID() {
			return props.testID;
		},
		get class() {
			return cn("h-8 shrink-0 flex flex-row items-center justify-center gap-1.5 whitespace-nowrap rounded-md px-3 text-[13px] font-medium transition-colors focus-visible:ring-2 focus-visible:ring-ring active:opacity-90 disabled:opacity-50", props.size === "sm" && "h-7 px-2.5", props.size === "icon" && "w-8 px-0", variantClass$1(props.variant), props.class);
		},
		get children() {
			return props.children;
		}
	});
}
function IconButton(props) {
	return component(Button, {
		get disabled() {
			return props.disabled;
		},
		get onPress() {
			return props.onPress;
		},
		get accessibilityLabel() {
			return props.label;
		},
		get testID() {
			return props.testID;
		},
		get tooltip() {
			return component(Tooltip, {
				placement: "bottom",
				class: "rounded-md border border-rule bg-popover px-2 py-1 shadow-overlay",
				get children() {
					return (() => {
						const __nsh_hv0 = element("text");
						prop(__nsh_hv0, "class", "text-[11px] text-ink");
						insert(__nsh_hv0, () => props.label);
						return __nsh_hv0;
					})();
				}
			});
		},
		get class() {
			return cn("h-8 w-8 shrink-0 flex flex-row items-center justify-center rounded-md transition-colors focus-visible:ring-2 focus-visible:ring-ring active:opacity-90 disabled:opacity-50", variantClass$1(props.variant ?? "ghost"), props.class);
		},
		get children() {
			return component(Icon, {
				get name() {
					return props.icon;
				},
				get size() {
					return props.iconSize ?? 15;
				},
				get color() {
					return props.iconColor;
				},
				get tone() {
					return props.variant === "primary" || props.variant === "default" ? "accent-ink" : "ink";
				}
			});
		}
	});
}
/** Pressable text link styled like a quiet console action. */
function TextLink(props) {
	return component(Button, {
		get onPress() {
			return props.onPress;
		},
		get class() {
			return cn("shrink-0 flex-row items-center gap-1 rounded-sm px-1 py-0.5 active:opacity-60", props.class);
		},
		get children() {
			return (() => {
				const __nsh_hv1 = element("text");
				prop(__nsh_hv1, "class", "text-[13px] text-muted hover:text-ink");
				insert(__nsh_hv1, () => props.label);
				return __nsh_hv1;
			})();
		}
	});
}

//#endregion
//#region src/ui/dialog.tsx
/** Native dialog surface over the NSH Dialog layer. */
function Modal(props) {
	return component(Dialog$1, {
		get open() {
			return props.open;
		},
		onOpenChange: (event) => props.onOpenChange(event.open),
		get accessibilityLabel() {
			return props.title;
		},
		get accessibilityDescription() {
			return props.description;
		},
		get role() {
			return props.role ?? "dialog";
		},
		backdropClass: "bg-ink/20",
		style: {
			width: 520,
			maxWidth: "92%"
		},
		get class() {
			return cn("rounded-xl border border-rule bg-card p-5 shadow-overlay", props.class);
		},
		get children() {
			return (() => {
				const __nsh_hv0 = element("view");
				prop(__nsh_hv0, "class", "gap-4");
				const __nsh_hv1 = element("view");
				prop(__nsh_hv1, "class", "gap-1");
				const __nsh_hv2 = element("text");
				prop(__nsh_hv2, "class", "text-base font-semibold text-ink");
				insert(__nsh_hv2, () => props.title);
				append(__nsh_hv1, __nsh_hv2);
				insert(__nsh_hv1, ((__nsh_hw) => cond(__nsh_hw, () => {
					let __nsh_hl;
					return ((description) => (() => {
						const __nsh_hv3 = element("text");
						prop(__nsh_hv3, "class", "text-[13px] leading-5 text-muted");
						insert(__nsh_hv3, () => description());
						return __nsh_hv3;
					})())(() => {
						const __nsh_hx = __nsh_hw();
						return __nsh_hx ? __nsh_hl = __nsh_hx : __nsh_hl;
					});
				}))(() => props.description));
				append(__nsh_hv0, __nsh_hv1);
				insert(__nsh_hv0, [() => props.children, ((__nsh_hw) => cond(__nsh_hw, () => {
					let __nsh_hl;
					return ((footer) => (() => {
						const __nsh_hv4 = element("view");
						prop(__nsh_hv4, "class", "flex-row justify-end gap-2");
						insert(__nsh_hv4, () => footer());
						return __nsh_hv4;
					})())(() => {
						const __nsh_hx = __nsh_hw();
						return __nsh_hx ? __nsh_hl = __nsh_hx : __nsh_hl;
					});
				}))(() => props.footer)]);
				return __nsh_hv0;
			})();
		}
	});
}
function ConfirmDialog(props) {
	return component(Modal, {
		get open() {
			return props.open;
		},
		get title() {
			return props.title;
		},
		get description() {
			return props.description;
		},
		role: "alertdialog",
		onOpenChange: (next) => {
			if (!next && props.pending) return;
			props.onOpenChange(next);
		},
		get footer() {
			return (() => {
				const __nsh_hv5 = element("view");
				prop(__nsh_hv5, "class", "flex-row gap-2");
				insert(__nsh_hv5, [component(Button$1, {
					variant: "outline",
					get disabled() {
						return props.pending;
					},
					onPress: () => props.onOpenChange(false),
					get children() {
						return (() => {
							const __nsh_hv6 = element("text");
							prop(__nsh_hv6, "class", "text-[13px] font-medium");
							insert(__nsh_hv6, () => props.cancelLabel ?? "Cancel");
							return __nsh_hv6;
						})();
					}
				}), component(Button$1, {
					get variant() {
						return props.destructive ? "danger-outline" : "primary";
					},
					get disabled() {
						return props.pending;
					},
					get busy() {
						return props.pending;
					},
					get testID() {
						return props.confirmTestID;
					},
					get onPress() {
						return props.onConfirm;
					},
					get children() {
						return (() => {
							const __nsh_hv7 = element("text");
							prop(__nsh_hv7, "class", "text-[13px] font-medium");
							insert(__nsh_hv7, () => props.pending ? props.pendingLabel ?? "Working…" : props.confirmLabel);
							return __nsh_hv7;
						})();
					}
				})]);
				return __nsh_hv5;
			})();
		},
		get children() {
			return props.children;
		}
	});
}

//#endregion
//#region src/ui/input.tsx
/** Controlled 32px text field wrapping the native Input with native styling. */
function TextInput(props) {
	return (() => {
		const __nsh_hv0 = element("input");
		((__nsh_ho, __nsh_hk) => ref(__nsh_ho[__nsh_hk], __nsh_hv0) || (__nsh_ho[__nsh_hk] = __nsh_hv0))(props, "ref");
		bindProp(__nsh_hv0, "value", () => props.value);
		prop(__nsh_hv0, "onChange", (event) => props.onChange(event.value));
		bindProp(__nsh_hv0, "onSubmit", () => props.onSubmit ? (event) => props.onSubmit?.(event.text) : void 0);
		bindProp(__nsh_hv0, "placeholder", () => props.placeholder);
		bindProp(__nsh_hv0, "disabled", () => props.disabled);
		bindProp(__nsh_hv0, "readonly", () => props.readonly);
		bindProp(__nsh_hv0, "multiline", () => props.multiline);
		bindProp(__nsh_hv0, "autoFocus", () => props.autoFocus);
		bindProp(__nsh_hv0, "maxLength", () => props.maxLength);
		bindProp(__nsh_hv0, "testID", () => props.testID);
		bindProp(__nsh_hv0, "accessibilityLabel", () => props.accessibilityLabel);
		bindProp(__nsh_hv0, "autoCapitalize", () => props.autoCapitalize ?? "none");
		bindProp(__nsh_hv0, "autoCorrect", () => props.autoCorrect ?? false);
		bindProp(__nsh_hv0, "class", () => cn("w-full min-w-0 rounded-md border border-rule bg-card px-2.5 text-[13px] text-ink placeholder:text-muted caret-accent focus:border-accent disabled:opacity-50", props.multiline ? "min-h-[88px] py-2" : "h-8", props.class));
		return __nsh_hv0;
	})();
}

//#endregion
//#region src/ui/scroll.tsx
/** Horizontal or vertical inline scroller for dense strips and code panes. */
function ScrollArea(props) {
	return (() => {
		const __nsh_hv1 = element("scroll");
		((__nsh_ho, __nsh_hk) => ref(__nsh_ho[__nsh_hk], __nsh_hv1) || (__nsh_ho[__nsh_hk] = __nsh_hv1))(props, "ref");
		bindProp(__nsh_hv1, "horizontal", () => props.horizontal);
		bindProp(__nsh_hv1, "testID", () => props.testID);
		bindProp(__nsh_hv1, "class", () => props.class);
		bindProp(__nsh_hv1, "contentClass", () => props.contentClass);
		bindProp(__nsh_hv1, "contentOffset", () => props.contentOffset);
		bindProp(__nsh_hv1, "onScroll", () => props.onScroll);
		bindProp(__nsh_hv1, "scrollEventThrottle", () => props.scrollEventThrottle);
		insert(__nsh_hv1, () => props.children);
		return __nsh_hv1;
	})();
}

//#endregion
//#region src/app/selection-bar.tsx
const __nsh_ht0$15 = template([
	"text",
	{ class: "text-[12px] font-medium" },
	"Compose Thread"
]);
const __nsh_ht1$12 = template([
	"text",
	{ class: "text-[12px] font-medium" },
	"Merge into…"
]);
const __nsh_ht2$12 = template([
	"text",
	{ class: "text-[12px] font-medium" },
	"Share Selection"
]);
const __nsh_ht3$12 = template([
	"text",
	{ class: "text-[13px] font-medium" },
	"Cancel"
]);
const __nsh_ht4$12 = template([
	"text",
	{ class: "text-[12px] font-medium text-ink" },
	"Title"
]);
const __nsh_ht5$12 = template([
	"text",
	{ class: "text-[13px] font-medium" },
	"Merge into Thread"
]);
const __nsh_ht6$12 = template([
	"text",
	{ class: "text-[12px] font-medium text-ink" },
	"Target Thread id"
]);
const __nsh_ht7$11 = template([
	"text",
	{ class: "text-[11px] text-muted" },
	"Turns selected from the target Thread itself are skipped."
]);
function shortError$8(error, fallback) {
	return errorTextOr(error, fallback).replace(/^Request failed \(\d+\):?\s*/, "");
}
/** Cross-Thread Turn selection actions shared by the workbench shell. */
function ThreadSelectionBar() {
	const count = computed(() => selectedTurns().length);
	const threadCount = computed(() => new Set(selectedTurns().map((item) => item.threadId)).size);
	const summarised = computed(() => selectedTurns().slice(0, 2).map((item) => item.preview).filter(Boolean).join(" · "));
	const composeMode = signal(null);
	const composeTitle = signal("");
	const mergeOpen = signal(false);
	const mergeTarget = signal("");
	const busy = signal(false);
	function openCompose(mode) {
		if (count() === 0) return;
		composeMode.set(mode);
		composeTitle.set("");
	}
	function openMerge() {
		if (count() === 0) return;
		const current = route();
		mergeTarget.set(current.name === "threads" && current.threadId ? current.threadId : "");
		mergeOpen.set(true);
	}
	async function submitCompose() {
		const mode = composeMode();
		const sources = selectionSources();
		if (!mode || sources.length === 0 || busy()) return;
		busy.set(true);
		try {
			const created = (await threadCall({
				op: "thread_compose",
				title: composeTitle().trim() || (mode === "share" ? "Selection snapshot" : "Composed Thread"),
				message: "composed from selection",
				sources
			})).thread;
			clearSelection();
			composeMode.set(null);
			toast.success(mode === "share" ? "Snapshot Thread created — review Share to publish it" : "Thread created from selected Turns");
			requestThreadRefresh();
			if (created?.id) {
				navigate({
					name: "threads",
					threadId: created.id,
					tab: "workline"
				});
				if (mode === "share") requestThreadShare();
			}
		} catch (error) {
			toast.error(shortError$8(error, "Could not compose selected Turns"));
		} finally {
			busy.set(false);
		}
	}
	async function submitMerge() {
		const target = mergeTarget().trim();
		if (!target) {
			toast.info("Enter the target Thread id");
			return;
		}
		const sources = selectionSources().filter((source) => source.thread !== target);
		if (sources.length === 0) {
			toast.info("Select Turns from a different Thread to merge");
			return;
		}
		if (busy()) return;
		busy.set(true);
		try {
			await threadCall({
				op: "thread_merge",
				thread: target,
				message: "merged selection",
				sources
			});
			clearSelection();
			mergeOpen.set(false);
			toast.success("Merged selected Turns into a new Version");
			requestThreadRefresh();
			navigate({
				name: "threads",
				threadId: target,
				tab: "workline"
			});
		} catch (error) {
			toast.error(shortError$8(error, "Could not merge selected Turns"));
		} finally {
			busy.set(false);
		}
	}
	return (() => {
		const __nsh_hv0 = element("view");
		prop(__nsh_hv0, "class", "shrink-0");
		insert(__nsh_hv0, [
			cond(() => count() > 0, () => (() => {
				const __nsh_hv1 = element("view");
				prop(__nsh_hv1, "testID", "selection-bar");
				prop(__nsh_hv1, "class", "h-11 shrink-0 flex-row items-center gap-2 border-t border-rule bg-surface px-3");
				const __nsh_hv2 = element("text");
				prop(__nsh_hv2, "class", "shrink-0 text-[12px] font-medium text-ink");
				prop(__nsh_hv2, "testID", "selection-count");
				const __nsh_hv3 = text(" Turn(s) · ");
				const __nsh_hv4 = text(" Thread(s)");
				append(__nsh_hv2, __nsh_hv3);
				append(__nsh_hv2, __nsh_hv4);
				insert(__nsh_hv2, () => count(), __nsh_hv3);
				insert(__nsh_hv2, () => threadCount(), __nsh_hv4);
				const __nsh_hv5 = element("text");
				prop(__nsh_hv5, "class", "min-w-0 flex-1 shrink truncate text-[11px] text-muted");
				insert(__nsh_hv5, () => summarised());
				append(__nsh_hv1, __nsh_hv2);
				append(__nsh_hv1, __nsh_hv5);
				insert(__nsh_hv1, component(Icon, {
					name: "Check",
					size: 13,
					tone: "ink"
				}), __nsh_hv2);
				insert(__nsh_hv1, [
					component(Button$1, {
						variant: "outline",
						size: "sm",
						testID: "selection-compose",
						get disabled() {
							return busy();
						},
						onPress: () => openCompose("thread"),
						get children() {
							return clone(__nsh_ht0$15);
						}
					}),
					component(Button$1, {
						variant: "outline",
						size: "sm",
						testID: "selection-merge",
						get disabled() {
							return busy();
						},
						onPress: openMerge,
						get children() {
							return clone(__nsh_ht1$12);
						}
					}),
					component(Button$1, {
						variant: "primary",
						size: "sm",
						testID: "selection-share",
						get disabled() {
							return busy();
						},
						onPress: () => openCompose("share"),
						get children() {
							return clone(__nsh_ht2$12);
						}
					}),
					component(IconButton, {
						icon: "X",
						label: "Clear Turn selection",
						testID: "selection-clear",
						class: "h-7 w-7",
						onPress: clearSelection
					})
				]);
				return __nsh_hv1;
			})()),
			component(Modal, {
				get open() {
					return composeMode() !== null;
				},
				get title() {
					return composeMode() === "share" ? "Snapshot & share selection" : "Compose Thread from selection";
				},
				get description() {
					return composeMode() === "share" ? "Creates an immutable Version snapshot Thread from the selected Turns, then opens Share to review the disclosure." : "Creates a new Thread whose initial multi-parent Version contains the selected Turns in order.";
				},
				onOpenChange: (open) => {
					if (!open && !busy()) composeMode.set(null);
				},
				get footer() {
					return (() => {
						const __nsh_hv6 = element("view");
						prop(__nsh_hv6, "class", "flex-row gap-2");
						insert(__nsh_hv6, [component(Button$1, {
							variant: "outline",
							get disabled() {
								return busy();
							},
							onPress: () => composeMode.set(null),
							get children() {
								return clone(__nsh_ht3$12);
							}
						}), component(Button$1, {
							variant: "primary",
							testID: "selection-compose-confirm",
							get disabled() {
								return busy();
							},
							get busy() {
								return busy();
							},
							onPress: () => {
								submitCompose();
							},
							get children() {
								return (() => {
									const __nsh_hv7 = element("text");
									prop(__nsh_hv7, "class", "text-[13px] font-medium");
									insert(__nsh_hv7, () => composeMode() === "share" ? "Create snapshot & open Share" : "Create Thread");
									return __nsh_hv7;
								})();
							}
						})]);
						return __nsh_hv6;
					})();
				},
				get children() {
					return (() => {
						const __nsh_hv8 = element("view");
						prop(__nsh_hv8, "class", "gap-2.5");
						const __nsh_hv9 = element("view");
						prop(__nsh_hv9, "class", "gap-1");
						const __nsh_hv10 = clone(__nsh_ht4$12);
						append(__nsh_hv9, __nsh_hv10);
						insert(__nsh_hv9, component(TextInput, {
							testID: "selection-compose-title",
							accessibilityLabel: "Composed Thread title",
							get placeholder() {
								return composeMode() === "share" ? "Selection snapshot" : "Composed Thread";
							},
							get value() {
								return composeTitle();
							},
							get onChange() {
								return composeTitle.set;
							}
						}));
						const __nsh_hv11 = element("view");
						prop(__nsh_hv11, "class", "gap-1");
						const __nsh_hv12 = element("text");
						prop(__nsh_hv12, "class", "text-[11px] text-muted");
						const __nsh_hv13 = text(" Turn(s) from ");
						const __nsh_hv14 = text(" Thread(s), in selection order");
						append(__nsh_hv12, __nsh_hv13);
						append(__nsh_hv12, __nsh_hv14);
						insert(__nsh_hv12, () => count(), __nsh_hv13);
						insert(__nsh_hv12, () => threadCount(), __nsh_hv14);
						append(__nsh_hv11, __nsh_hv12);
						insert(__nsh_hv11, component(ScrollArea, {
							class: "max-h-44",
							contentClass: "gap-1",
							get children() {
								return each(() => selectedTurns(), (item) => (() => {
									const __nsh_hv15 = element("view");
									prop(__nsh_hv15, "class", "flex-row items-center gap-2 border-b border-rule/60 py-1");
									const __nsh_hv16 = element("text");
									prop(__nsh_hv16, "class", "min-w-0 shrink truncate text-[11px] text-muted");
									insert(__nsh_hv16, () => item().threadTitle);
									const __nsh_hv17 = element("text");
									prop(__nsh_hv17, "class", "font-mono text-[10px] text-muted");
									const __nsh_hv18 = text("#");
									append(__nsh_hv17, __nsh_hv18);
									insert(__nsh_hv17, () => item().number ?? "?");
									const __nsh_hv19 = element("text");
									prop(__nsh_hv19, "class", "min-w-0 flex-1 shrink truncate text-[11px] text-ink");
									insert(__nsh_hv19, () => item().preview);
									append(__nsh_hv15, __nsh_hv16);
									append(__nsh_hv15, __nsh_hv17);
									append(__nsh_hv15, __nsh_hv19);
									return __nsh_hv15;
								})(), (item) => item.key);
							}
						}));
						append(__nsh_hv8, __nsh_hv9);
						append(__nsh_hv8, __nsh_hv11);
						return __nsh_hv8;
					})();
				}
			}),
			component(Modal, {
				get open() {
					return mergeOpen();
				},
				title: "Merge selection into Thread",
				description: "Creates a new Version on the target Thread from the selected Turns. Prefix-breaking edits start a new agent session.",
				onOpenChange: (open) => {
					if (!open && !busy()) mergeOpen.set(false);
				},
				get footer() {
					return (() => {
						const __nsh_hv20 = element("view");
						prop(__nsh_hv20, "class", "flex-row gap-2");
						insert(__nsh_hv20, [component(Button$1, {
							variant: "outline",
							get disabled() {
								return busy();
							},
							onPress: () => mergeOpen.set(false),
							get children() {
								return clone(__nsh_ht3$12);
							}
						}), component(Button$1, {
							variant: "primary",
							testID: "selection-merge-confirm",
							get disabled() {
								return busy();
							},
							get busy() {
								return busy();
							},
							onPress: () => {
								submitMerge();
							},
							get children() {
								return clone(__nsh_ht5$12);
							}
						})]);
						return __nsh_hv20;
					})();
				},
				get children() {
					return (() => {
						const __nsh_hv21 = element("view");
						prop(__nsh_hv21, "class", "gap-2");
						const __nsh_hv22 = element("view");
						prop(__nsh_hv22, "class", "gap-1");
						const __nsh_hv23 = clone(__nsh_ht6$12);
						append(__nsh_hv22, __nsh_hv23);
						insert(__nsh_hv22, component(TextInput, {
							testID: "selection-merge-target",
							accessibilityLabel: "Merge target Thread",
							placeholder: "Thread id",
							get value() {
								return mergeTarget();
							},
							get onChange() {
								return mergeTarget.set;
							}
						}));
						const __nsh_hv24 = clone(__nsh_ht7$11);
						append(__nsh_hv21, __nsh_hv22);
						append(__nsh_hv21, __nsh_hv24);
						return __nsh_hv21;
					})();
				}
			})
		]);
		return __nsh_hv0;
	})();
}

//#endregion
//#region src/app/toolbar.tsx
function SidebarToggle() {
	const label = () => sidebarOpen() ? "Hide sidebar" : "Show sidebar";
	return component(IconButton, {
		get icon() {
			return sidebarOpen() ? "PanelLeftClose" : "PanelLeftOpen";
		},
		get label() {
			return label();
		},
		variant: "ghost",
		class: "h-7 w-7",
		iconSize: 15,
		onPress: toggleSidebar,
		testID: "sidebar-toggle"
	});
}
/** Toolbar Thread sync chip backed by the Thread graph replica. */
function ThreadSyncChip() {
	return (() => {
		const __nsh_hv0 = element("view");
		prop(__nsh_hv0, "testID", "thread-sync-chip");
		prop(__nsh_hv0, "role", "button");
		bindProp(__nsh_hv0, "accessibilityLabel", () => `Thread sync: ${syncSummary()}`);
		prop(__nsh_hv0, "onPress", () => {
			syncNow("both");
		});
		prop(__nsh_hv0, "class", "h-8 shrink-0 flex-row items-center gap-1.5 rounded-md px-2 hover:bg-surface active:opacity-80");
		const __nsh_hv1 = element("text");
		prop(__nsh_hv1, "class", "text-[12px] font-medium text-muted");
		insert(__nsh_hv1, () => syncBusy() ? "Syncing…" : syncSummary());
		append(__nsh_hv0, __nsh_hv1);
		insert(__nsh_hv0, component(Icon, {
			get name() {
				return syncBusy() ? "LoaderCircle" : "Cloud";
			},
			size: 14,
			tone: "muted",
			get class() {
				return syncBusy() ? "animate-spin" : void 0;
			}
		}), __nsh_hv1);
		return __nsh_hv0;
	})();
}
/** Toolbar for Thread workspace routes. */
function RouteToolbar(props) {
	const wide = () => windowSize().width >= 900;
	return (() => {
		const __nsh_hv2 = element("view");
		prop(__nsh_hv2, "class", "h-12 shrink-0 flex-row items-center gap-2 border-b border-rule bg-background px-3");
		const __nsh_hv3 = element("view");
		prop(__nsh_hv3, "class", "min-w-0 flex-1 shrink flex-row items-baseline gap-2");
		const __nsh_hv4 = element("text");
		prop(__nsh_hv4, "class", "min-w-0 shrink truncate text-[13px] font-semibold text-ink");
		prop(__nsh_hv4, "testID", "route-title");
		insert(__nsh_hv4, () => props.title);
		append(__nsh_hv3, __nsh_hv4);
		insert(__nsh_hv3, ((__nsh_hw) => cond(__nsh_hw, () => {
			let __nsh_hl;
			return ((subtitle) => (() => {
				const __nsh_hv5 = element("text");
				prop(__nsh_hv5, "class", "min-w-0 shrink truncate text-[11px] text-muted");
				insert(__nsh_hv5, () => subtitle());
				return __nsh_hv5;
			})())(() => {
				const __nsh_hx = __nsh_hw();
				return __nsh_hx ? __nsh_hl = __nsh_hx : __nsh_hl;
			});
		}))(() => props.subtitle));
		const __nsh_hv6 = element("view");
		prop(__nsh_hv6, "class", "shrink-0 flex-row items-center gap-1.5");
		insert(__nsh_hv6, () => props.actions);
		append(__nsh_hv2, __nsh_hv3);
		append(__nsh_hv2, __nsh_hv6);
		insert(__nsh_hv2, cond(() => wide(), () => component(SidebarToggle, {})), __nsh_hv3);
		insert(__nsh_hv2, component(ThreadSyncChip, {}));
		return __nsh_hv2;
	})();
}

//#endregion
//#region src/app/attention-controller.ts
const workSurface = signal("conversation");
/** Activity promoted into the central Surface. */
const surfaceActivityId = signal("");
/** Owned terminal opened in the central Surface. Empty means the terminal chooser. */
const surfaceTerminalId = signal("");
/** Radar is peripheral; closing it must never dismiss the current work. */
const railVisible = signal(true);
const peekActivity = computed(() => {
	const id = inspectId();
	return id ? desk().activities.find((activity) => activity.id === id) ?? null : null;
});
const peekOpen = computed(() => inspectId().length > 0);
/** Open a Thread as the one foreground work and give it a fresh local view. */
function focusThread(threadId) {
	const target = threadId.trim();
	if (!target) return;
	workSurface.set("conversation");
	surfaceActivityId.set("");
	surfaceTerminalId.set("");
	inspectId.set("");
	if (currentThreadId() !== target) navigate({
		name: "threads",
		threadId: target
	});
}
/** Focus a central object (or return to Conversation) without discarding the live graph. */
function showSurface(surface) {
	workSurface.set(surface);
	if (surface !== "activity") surfaceActivityId.set("");
	if (surface !== "terminal") surfaceTerminalId.set("");
	inspectId.set("");
}
/** Promote an owned terminal into a central focus view. */
function openTerminal(activityId = "") {
	surfaceTerminalId.set(activityId);
	workSurface.set("terminal");
	surfaceActivityId.set("");
	inspectId.set("");
}
/** Look at an activity beside the work; do not replace the central object. */
function peek(id) {
	if (!id) return;
	inspectId.set(id);
	railVisible.set(true);
}
function closePeek() {
	inspectId.set("");
}
function toggleRadar() {
	railVisible.update((value) => !value);
	if (!railVisible()) inspectId.set("");
}
/** Promote the side view into the central Surface. */
function promotePeek() {
	const activity = peekActivity();
	if (!activity) return;
	if (activity.kind === "terminal") {
		openTerminal(activity.id);
		return;
	}
	surfaceActivityId.set(activity.id);
	workSurface.set("activity");
	surfaceTerminalId.set("");
	inspectId.set("");
}
/** Clear Thread-specific central/peek state when the foreground work changes. */
function resetAttentionView() {
	workSurface.set("conversation");
	surfaceActivityId.set("");
	surfaceTerminalId.set("");
	inspectId.set("");
}
registerViewAdapter({
	capture: () => ({
		workSurface: workSurface(),
		surfaceActivityId: surfaceActivityId(),
		surfaceTerminalId: surfaceTerminalId(),
		railVisible: railVisible()
	}),
	restore: (value) => {
		if (!value || typeof value !== "object") return;
		const view = value;
		if (view.workSurface && [
			"conversation",
			"activity",
			"terminal",
			"changes",
			"graph"
		].includes(view.workSurface)) workSurface.set(view.workSurface);
		surfaceActivityId.set(typeof view.surfaceActivityId === "string" ? view.surfaceActivityId : "");
		surfaceTerminalId.set(typeof view.surfaceTerminalId === "string" ? view.surfaceTerminalId : "");
		railVisible.set(view.railVisible !== false);
	},
	reset: () => resetAttentionView()
});

//#endregion
//#region src/screens/work-sidebar.tsx
const __nsh_ht0$14 = template([
	"text",
	{ class: "min-w-0 flex-1 truncate text-[12px] text-muted" },
	"Search work"
]);
const __nsh_ht1$11 = template([
	"text",
	{ class: "text-[10px] font-medium uppercase tracking-[0.09em] text-muted" },
	"Needs you"
]);
const __nsh_ht2$11 = template([
	"text",
	{ class: "px-2 py-1 text-[11px] text-muted" },
	"Nothing needs you."
]);
const __nsh_ht3$11 = template(["view", { class: "h-1.5 w-1.5 shrink-0 rounded-full bg-warn" }]);
const __nsh_ht4$11 = template([
	"text",
	{ class: "px-2 py-2 text-[11px] text-muted" },
	"No Threads yet."
]);
const __nsh_ht5$11 = template([
	"text",
	{ class: "min-w-0 flex-1 text-[12px] text-muted" },
	"Working"
]);
const __nsh_ht6$11 = template([
	"text",
	{ class: "px-2 py-1 text-[11px] text-muted" },
	"No background work."
]);
const __nsh_ht7$10 = template(["view", { class: "h-1.5 w-1.5 rounded-full bg-verified" }]);
function projectKey(thread) {
	return thread.workspace_key?.trim() || thread.project?.trim() || "none";
}
function projectLabel(thread) {
	return thread.project?.trim() || thread.workspace_key?.trim() || "No project";
}
function SidebarRow(props) {
	return (() => {
		const __nsh_hv0 = element("view");
		bindProp(__nsh_hv0, "testID", () => props.testID);
		prop(__nsh_hv0, "role", "button");
		bindProp(__nsh_hv0, "accessibilityLabel", () => props.label);
		bindProp(__nsh_hv0, "accessibilityState", () => ({ selected: Boolean(props.selected) }));
		bindProp(__nsh_hv0, "onPress", () => props.onPress);
		bindProp(__nsh_hv0, "class", () => cn("h-[30px] shrink-0 flex-row items-center gap-2 rounded-md px-2 active:opacity-80", props.selected ? "bg-selection text-ink" : "text-sidebar-foreground/80 hover:bg-sidebar-accent hover:text-ink"));
		const __nsh_hv2 = element("text");
		bindProp(__nsh_hv2, "class", () => cn("min-w-0 flex-1 truncate text-[13px]", props.selected && "font-medium text-ink"));
		insert(__nsh_hv2, () => props.label);
		append(__nsh_hv0, __nsh_hv2);
		insert(__nsh_hv0, [cond(() => Boolean(props.dot), () => (() => {
			const __nsh_hv1 = element("view");
			bindProp(__nsh_hv1, "class", () => cn("h-1.5 w-1.5 shrink-0 rounded-full", props.dot));
			return __nsh_hv1;
		})()), cond(() => Boolean(props.icon) && !props.dot, () => component(Icon, {
			get name() {
				return props.icon ?? "Activity";
			},
			size: 14,
			get tone() {
				return props.selected ? "ink" : "muted";
			}
		}))], __nsh_hv2);
		insert(__nsh_hv0, [cond(() => props.count !== void 0, () => (() => {
			const __nsh_hv3 = element("text");
			prop(__nsh_hv3, "class", "shrink-0 text-[11px] tabular-nums text-muted");
			insert(__nsh_hv3, () => String(props.count));
			return __nsh_hv3;
		})()), cond(() => Boolean(props.meta), () => (() => {
			const __nsh_hv4 = element("text");
			prop(__nsh_hv4, "class", "shrink-0 text-[11px] text-muted");
			insert(__nsh_hv4, () => props.meta);
			return __nsh_hv4;
		})())]);
		return __nsh_hv0;
	})();
}
/** Persistent Navigator: Needs you, stable project work tree, quiet Working summary. */
function WorkSidebar() {
	const query = signal("");
	const collapsedGroups = signal({});
	const workingOpen = signal(false);
	const listResource = resource(() => `${threadRefreshVersion()}:${query().trim()}`, async () => {
		try {
			return {
				threads: (await listThreads({
					query: query().trim() || void 0,
					offset: 0,
					limit: 200
				})).threads ?? [],
				error: ""
			};
		} catch (error) {
			return {
				threads: [],
				error: error instanceof Error ? error.message : String(error)
			};
		}
	});
	const threads = computed(() => listResource()?.threads ?? []);
	const listError = computed(() => listResource()?.error ?? "");
	const groups = computed(() => {
		const byKey = /* @__PURE__ */ new Map();
		for (const thread of threads()) {
			const key = projectKey(thread);
			let group = byKey.get(key);
			if (!group) {
				group = {
					key,
					label: projectLabel(thread),
					threads: []
				};
				byKey.set(key, group);
			}
			group.threads.push(thread);
		}
		return [...byKey.values()].sort((left, right) => left.label.localeCompare(right.label)).map((group) => ({
			...group,
			threads: [...group.threads].sort((left, right) => Number(Boolean(right.pinned)) - Number(Boolean(left.pinned)) || right.updated_at.localeCompare(left.updated_at))
		}));
	});
	const activeId = computed(() => currentThreadId() ?? "");
	const activeGroupKey = computed(() => projectKey(threads().find((t) => t.id === activeId()) ?? {
		workspace_key: "",
		project: ""
	}));
	const needs = computed(() => desk().requests.filter((request) => desk().policies[request.thread] !== "quiet"));
	const working = computed(() => desk().activities.filter((activity) => !activity.parent && ["running", "waiting"].includes(activity.state)));
	function isCollapsed(key) {
		return collapsedGroups()[key] === true && key !== activeGroupKey();
	}
	function toggleGroup(key) {
		collapsedGroups.update((current) => ({
			...current,
			[key]: !current[key]
		}));
	}
	function openNeeds(activity) {
		interrupt({ name: "inbox" }, activity);
	}
	function openWorking(activityId, threadId) {
		focusThread(threadId);
		peek(activityId);
	}
	const navActive = (key) => {
		const current = route();
		if (key === "inbox") return current.name === "inbox";
		if (key === "threads") return current.name === "threads" && !current.threadId;
		return current.name === key;
	};
	return (() => {
		const __nsh_hv8 = element("view");
		prop(__nsh_hv8, "class", "flex-1 min-h-0 min-w-0 flex-col bg-sidebar border-r border-sidebar-border");
		prop(__nsh_hv8, "accessibilityLabel", "Work navigator");
		prop(__nsh_hv8, "role", "navigation");
		prop(__nsh_hv8, "testID", "app-sidebar");
		const __nsh_hv9 = element("view");
		prop(__nsh_hv9, "class", "h-11 shrink-0 flex-row items-center gap-1 px-2");
		const __nsh_hv10 = element("view");
		prop(__nsh_hv10, "role", "button");
		prop(__nsh_hv10, "accessibilityLabel", "Open command palette");
		prop(__nsh_hv10, "testID", "command-palette-trigger");
		prop(__nsh_hv10, "class", "h-8 min-w-0 flex-1 flex-row items-center gap-2 rounded-md border border-sidebar-border bg-background px-2 hover:bg-sidebar-accent active:opacity-80");
		prop(__nsh_hv10, "onPress", () => openPalette());
		const __nsh_hv11 = clone(__nsh_ht0$14);
		append(__nsh_hv10, __nsh_hv11);
		const __nsh_hv12 = element("view");
		prop(__nsh_hv12, "role", "button");
		prop(__nsh_hv12, "accessibilityLabel", "New work");
		prop(__nsh_hv12, "testID", "new-work");
		prop(__nsh_hv12, "class", "h-8 w-8 shrink-0 items-center justify-center rounded-md hover:bg-sidebar-accent active:opacity-80");
		prop(__nsh_hv12, "onPress", requestNewThread);
		insert(__nsh_hv12, component(Icon, {
			name: "Plus",
			size: 15,
			tone: "ink"
		}));
		append(__nsh_hv9, __nsh_hv10);
		append(__nsh_hv9, __nsh_hv12);
		const __nsh_hv13 = element("view");
		prop(__nsh_hv13, "class", "shrink-0 flex-row items-center gap-1 px-2 pb-1");
		insert(__nsh_hv13, [component(TextInput, {
			get value() {
				return query();
			},
			get onChange() {
				return query.set;
			},
			placeholder: "Filter work…",
			testID: "work-filter",
			class: "h-7 flex-1 text-[12px]",
			accessibilityLabel: "Filter work"
		}), cond(() => query().length > 0, () => (() => {
			const __nsh_hv14 = element("view");
			prop(__nsh_hv14, "testID", "work-filter-clear");
			prop(__nsh_hv14, "role", "button");
			prop(__nsh_hv14, "accessibilityLabel", "Clear work filter");
			prop(__nsh_hv14, "onPress", () => query.set(""));
			prop(__nsh_hv14, "class", "h-7 w-7 items-center justify-center rounded-md hover:bg-sidebar-accent");
			insert(__nsh_hv14, component(Icon, {
				name: "X",
				size: 12,
				tone: "muted"
			}));
			return __nsh_hv14;
		})())]);
		const __nsh_hv31 = element("view");
		prop(__nsh_hv31, "class", "shrink-0 border-t border-sidebar-border");
		const __nsh_hv32 = element("view");
		prop(__nsh_hv32, "testID", "working-toggle");
		prop(__nsh_hv32, "role", "button");
		prop(__nsh_hv32, "accessibilityLabel", "Toggle working");
		bindProp(__nsh_hv32, "accessibilityState", () => ({ expanded: workingOpen() }));
		prop(__nsh_hv32, "onPress", () => workingOpen.update((value) => !value));
		prop(__nsh_hv32, "class", "h-8 flex-row items-center gap-2 px-3 hover:bg-sidebar-accent active:opacity-80");
		const __nsh_hv33 = clone(__nsh_ht5$11);
		const __nsh_hv34 = element("text");
		prop(__nsh_hv34, "class", "text-[11px] tabular-nums text-muted");
		insert(__nsh_hv34, () => working().length);
		append(__nsh_hv32, __nsh_hv33);
		append(__nsh_hv32, __nsh_hv34);
		insert(__nsh_hv32, component(Icon, {
			get name() {
				return workingOpen() ? "ChevronDown" : "ChevronRight";
			},
			size: 11,
			tone: "muted"
		}), __nsh_hv33);
		const __nsh_hv39 = element("view");
		prop(__nsh_hv39, "class", "gap-0.5 px-1.5 py-1.5");
		insert(__nsh_hv39, [
			component(SidebarRow, {
				label: "History",
				testID: "nav-threads",
				icon: "History",
				get selected() {
					return navActive("threads");
				},
				onPress: () => navigate({ name: "threads" })
			}),
			component(SidebarRow, {
				label: "Terminal",
				testID: "nav-terminal",
				icon: "Terminal",
				get selected() {
					return navActive("terminal");
				},
				onPress: () => navigate({ name: "terminal" })
			}),
			component(SidebarRow, {
				label: "Tasks",
				testID: "nav-tasks",
				icon: "CheckCircle2",
				get selected() {
					return navActive("tasks");
				},
				onPress: () => navigate({ name: "tasks" })
			}),
			component(SidebarRow, {
				label: "Home",
				testID: "nav-home",
				icon: "Focus",
				get selected() {
					return navActive("home");
				},
				onPress: () => navigate({ name: "home" })
			}),
			component(SidebarRow, {
				label: "Replica",
				testID: "nav-replica",
				icon: "Cloud",
				get selected() {
					return navActive("replica");
				},
				onPress: () => navigate({ name: "replica" })
			}),
			component(SidebarRow, {
				label: "Settings",
				testID: "nav-settings",
				icon: "Settings",
				get selected() {
					return navActive("settings");
				},
				onPress: () => navigate({ name: "settings" })
			})
		]);
		append(__nsh_hv31, __nsh_hv32);
		append(__nsh_hv31, __nsh_hv39);
		insert(__nsh_hv31, cond(() => workingOpen(), () => (() => {
			const __nsh_hv35 = element("view");
			prop(__nsh_hv35, "testID", "working-list");
			prop(__nsh_hv35, "class", "max-h-[150px] gap-0.5 px-2 pb-1");
			insert(__nsh_hv35, [cond(() => working().length === 0, () => clone(__nsh_ht6$11)), each(() => working().slice(0, 8), (activity) => (() => {
				const __nsh_hv36 = element("view");
				bindProp(__nsh_hv36, "testID", () => `working-activity-${activity().id}`);
				prop(__nsh_hv36, "role", "button");
				bindProp(__nsh_hv36, "accessibilityLabel", () => activity().title);
				prop(__nsh_hv36, "onPress", () => openWorking(activity().id, activity().thread));
				prop(__nsh_hv36, "class", "h-[26px] flex-row items-center gap-2 rounded-md px-2 hover:bg-sidebar-accent active:opacity-80");
				const __nsh_hv37 = clone(__nsh_ht7$10);
				const __nsh_hv38 = element("text");
				prop(__nsh_hv38, "class", "min-w-0 flex-1 truncate text-[11px] text-ink/85");
				insert(__nsh_hv38, () => activity().title);
				append(__nsh_hv36, __nsh_hv37);
				append(__nsh_hv36, __nsh_hv38);
				return __nsh_hv36;
			})(), (activity) => activity.id)]);
			return __nsh_hv35;
		})()), __nsh_hv39);
		append(__nsh_hv8, __nsh_hv9);
		append(__nsh_hv8, __nsh_hv13);
		append(__nsh_hv8, __nsh_hv31);
		insert(__nsh_hv8, component(ScrollArea, {
			class: "min-h-0 flex-1",
			contentClass: "px-2 pb-3 gap-0.5",
			get children() {
				return [
					(() => {
						const __nsh_hv15 = element("view");
						prop(__nsh_hv15, "testID", "needs-section");
						prop(__nsh_hv15, "class", "shrink-0");
						const __nsh_hv16 = element("view");
						prop(__nsh_hv16, "class", "flex-row items-center justify-between px-2 pb-1 pt-2");
						const __nsh_hv17 = clone(__nsh_ht1$11);
						const __nsh_hv18 = element("view");
						prop(__nsh_hv18, "testID", "nav-inbox");
						prop(__nsh_hv18, "role", "button");
						bindProp(__nsh_hv18, "accessibilityLabel", () => `Inbox, ${needs().length} waiting`);
						prop(__nsh_hv18, "onPress", () => interrupt({ name: "inbox" }));
						prop(__nsh_hv18, "class", "flex-row items-center gap-1 rounded px-1.5 py-0.5 hover:bg-sidebar-accent");
						const __nsh_hv19 = element("text");
						prop(__nsh_hv19, "class", "text-[11px] tabular-nums text-muted");
						insert(__nsh_hv19, () => needs().length);
						append(__nsh_hv18, __nsh_hv19);
						append(__nsh_hv16, __nsh_hv17);
						append(__nsh_hv16, __nsh_hv18);
						append(__nsh_hv15, __nsh_hv16);
						insert(__nsh_hv15, [cond(() => needs().length === 0, () => clone(__nsh_ht2$11)), each(() => needs().slice(0, 4), (request) => (() => {
							const __nsh_hv20 = element("view");
							bindProp(__nsh_hv20, "testID", () => `needs-request-${request().id}`);
							prop(__nsh_hv20, "role", "button");
							bindProp(__nsh_hv20, "accessibilityLabel", () => `Needs you: ${request().question}`);
							prop(__nsh_hv20, "onPress", () => openNeeds(request().activity));
							prop(__nsh_hv20, "class", "min-h-[30px] flex-row items-center gap-2 rounded-md px-2 py-1 hover:bg-sidebar-accent active:opacity-80");
							const __nsh_hv21 = clone(__nsh_ht3$11);
							const __nsh_hv22 = element("text");
							prop(__nsh_hv22, "class", "min-w-0 flex-1 truncate text-[12px] text-ink");
							insert(__nsh_hv22, () => request().question);
							append(__nsh_hv20, __nsh_hv21);
							append(__nsh_hv20, __nsh_hv22);
							return __nsh_hv20;
						})(), (request) => request.id)]);
						return __nsh_hv15;
					})(),
					each(() => groups(), (group) => (() => {
						const __nsh_hv23 = element("view");
						bindProp(__nsh_hv23, "testID", () => `project-group-${group().key}`);
						prop(__nsh_hv23, "class", "shrink-0");
						const __nsh_hv24 = element("view");
						bindProp(__nsh_hv24, "testID", () => `project-toggle-${group().key}`);
						prop(__nsh_hv24, "role", "button");
						bindProp(__nsh_hv24, "accessibilityLabel", () => `Toggle project ${group().label}`);
						bindProp(__nsh_hv24, "accessibilityState", () => ({ expanded: !isCollapsed(group().key) }));
						prop(__nsh_hv24, "onPress", () => toggleGroup(group().key));
						prop(__nsh_hv24, "class", "h-8 flex-row items-center gap-1.5 px-2 pt-2 active:opacity-70");
						const __nsh_hv25 = element("text");
						prop(__nsh_hv25, "class", "min-w-0 flex-1 truncate text-[11px] font-medium text-muted");
						insert(__nsh_hv25, () => group().label);
						const __nsh_hv26 = element("text");
						prop(__nsh_hv26, "class", "text-[10px] tabular-nums text-muted");
						insert(__nsh_hv26, () => group().threads.length);
						append(__nsh_hv24, __nsh_hv25);
						append(__nsh_hv24, __nsh_hv26);
						insert(__nsh_hv24, component(Icon, {
							get name() {
								return isCollapsed(group().key) ? "ChevronRight" : "ChevronDown";
							},
							size: 11,
							tone: "muted"
						}), __nsh_hv25);
						append(__nsh_hv23, __nsh_hv24);
						insert(__nsh_hv23, cond(() => !isCollapsed(group().key), () => each(() => group().threads, (thread) => {
							const state = () => desk().activities.some((a) => a.thread === thread().id && ["running", "waiting"].includes(a.state)) ? "running" : desk().requests.some((r) => r.thread === thread().id && desk().policies[r.thread] !== "quiet") ? "waiting" : thread().active_run?.status === "running" ? "running" : "idle";
							return (() => {
								const __nsh_hv27 = element("view");
								bindProp(__nsh_hv27, "testID", () => `work-thread-${thread().id}`);
								prop(__nsh_hv27, "role", "button");
								bindProp(__nsh_hv27, "accessibilityLabel", () => thread().title);
								bindProp(__nsh_hv27, "accessibilityState", () => ({ selected: activeId() === thread().id }));
								prop(__nsh_hv27, "onPress", () => focusThread(thread().id));
								bindProp(__nsh_hv27, "class", () => cn("h-[30px] flex-row items-center gap-2 rounded-md pl-5 pr-2 active:opacity-80", activeId() === thread().id ? "bg-selection text-ink" : "hover:bg-sidebar-accent"));
								const __nsh_hv28 = element("view");
								bindProp(__nsh_hv28, "class", () => cn("h-1.5 w-1.5 shrink-0 rounded-full", state() === "running" ? "bg-verified" : state() === "waiting" ? "bg-warn" : "bg-muted/40"));
								const __nsh_hv29 = element("text");
								bindProp(__nsh_hv29, "class", () => cn("min-w-0 flex-1 truncate text-[12px]", activeId() === thread().id ? "font-medium text-ink" : "text-ink/85"));
								insert(__nsh_hv29, () => thread().title || "Untitled Thread");
								append(__nsh_hv27, __nsh_hv28);
								append(__nsh_hv27, __nsh_hv29);
								return __nsh_hv27;
							})();
						}, (thread) => thread.id)));
						return __nsh_hv23;
					})(), (group) => group.key),
					cond(() => Boolean(listError()), () => (() => {
						const __nsh_hv30 = element("text");
						prop(__nsh_hv30, "class", "px-2 py-2 text-[11px] text-danger");
						insert(__nsh_hv30, () => listError());
						return __nsh_hv30;
					})()),
					cond(() => groups().length === 0 && !listError(), () => clone(__nsh_ht4$11))
				];
			}
		}), __nsh_hv31);
		return __nsh_hv8;
	})();
}

//#endregion
//#region src/screens/work-home.tsx
const __nsh_ht0$13 = template([
	"text",
	{ class: "min-w-0 flex-1 truncate text-[13px] font-semibold text-ink" },
	"Work"
]);
const __nsh_ht1$10 = template([
	"text",
	{ class: "text-[12px]" },
	"New work"
]);
const __nsh_ht2$10 = template([
	"view",
	{ class: "gap-2" },
	[
		"text",
		{ class: "text-[22px] font-semibold leading-8 text-ink" },
		"Pick up where you left off"
	],
	[
		"text",
		{ class: "max-w-[620px] text-[13px] leading-5 text-muted" },
		"One foreground at a time. Background agents and checks stay out of the way until you choose to look."
	]
]);
const __nsh_ht3$10 = template([
	"text",
	{ class: "text-[11px] font-medium uppercase tracking-[0.09em] text-muted" },
	"Needs you"
]);
const __nsh_ht4$10 = template(["view", { class: "h-1.5 w-1.5 rounded-full bg-warn" }]);
const __nsh_ht5$10 = template([
	"text",
	{ class: "text-[11px] font-medium uppercase tracking-[0.09em] text-muted" },
	"In progress"
]);
const __nsh_ht6$10 = template([
	"view",
	{
		testID: "home-shelf-empty",
		class: "rounded-lg border border-rule bg-surface px-4 py-5"
	},
	[
		"text",
		{ class: "text-[12px] text-muted" },
		"No active work. Start a Thread or pick one from the navigator."
	]
]);
const __nsh_ht7$9 = template([
	"text",
	{ class: "text-[11px] font-medium uppercase tracking-[0.09em] text-muted" },
	"Quietly working"
]);
const __nsh_ht8$8 = template([
	"text",
	{ class: "text-[11px] font-medium uppercase tracking-[0.09em] text-muted" },
	"Recent work"
]);
const __nsh_ht9$8 = template([
	"text",
	{ class: "text-[11px] text-muted" },
	"History"
]);
const __nsh_ht10$8 = template([
	"text",
	{ class: "px-3 py-4 text-[12px] text-muted" },
	"Your recent Threads will appear here."
]);
function ThreadCard(props) {
	const thread = () => props.thread;
	return (() => {
		const __nsh_hv0 = element("view");
		bindProp(__nsh_hv0, "testID", () => props.testID);
		prop(__nsh_hv0, "role", "button");
		bindProp(__nsh_hv0, "accessibilityLabel", () => thread().title);
		prop(__nsh_hv0, "onPress", () => focusThread(thread().id));
		bindProp(__nsh_hv0, "class", () => cn("min-w-0 flex-row items-center gap-3 rounded-lg border border-rule bg-card px-3 py-2.5 hover:bg-surface active:opacity-85", props.recent && "rounded-none border-x-0 border-t-0 border-b-rule px-1.5 bg-transparent"));
		const __nsh_hv1 = element("view");
		prop(__nsh_hv1, "class", "min-w-0 flex-1 gap-0.5");
		const __nsh_hv2 = element("text");
		prop(__nsh_hv2, "class", "truncate text-[13px] font-medium text-ink");
		insert(__nsh_hv2, () => thread().title || "Untitled Thread");
		const __nsh_hv3 = element("text");
		prop(__nsh_hv3, "class", "truncate text-[11px] text-muted");
		insert(__nsh_hv3, [() => thread().project?.trim() || thread().workspace_key?.trim() || "No project", () => thread().active_run?.status === "running" ? " · working" : ""]);
		append(__nsh_hv1, __nsh_hv2);
		append(__nsh_hv1, __nsh_hv3);
		append(__nsh_hv0, __nsh_hv1);
		insert(__nsh_hv0, component(Icon, {
			get name() {
				return thread().active_run?.status === "running" ? "LoaderCircle" : "ChevronRight";
			},
			size: 13,
			tone: "muted"
		}));
		return __nsh_hv0;
	})();
}
/** Focused chooser shown at /home; work structure lives in the persistent Navigator. */
function WorkHome() {
	const activeResource = resource(() => threadRefreshVersion(), async () => {
		try {
			return (await listThreads({
				active: true,
				offset: 0,
				limit: 6
			})).threads ?? [];
		} catch {
			return [];
		}
	});
	const recentResource = resource(() => threadRefreshVersion(), async () => {
		try {
			return (await listThreads({
				active: false,
				offset: 0,
				limit: 8
			})).threads ?? [];
		} catch {
			return [];
		}
	});
	const active = computed(() => activeResource() ?? []);
	const recent = computed(() => recentResource() ?? []);
	const needs = computed(() => desk().requests.filter((request) => desk().policies[request.thread] !== "quiet"));
	const working = computed(() => desk().activities.filter((activity) => !activity.parent && ["running", "waiting"].includes(activity.state)));
	return (() => {
		const __nsh_hv4 = element("view");
		prop(__nsh_hv4, "class", "flex-1 min-h-0 min-w-0 flex-col bg-background");
		prop(__nsh_hv4, "testID", "home-screen");
		const __nsh_hv5 = element("view");
		prop(__nsh_hv5, "class", "h-12 shrink-0 flex-row items-center gap-3 border-b border-rule px-5");
		const __nsh_hv6 = clone(__nsh_ht0$13);
		append(__nsh_hv5, __nsh_hv6);
		insert(__nsh_hv5, component(SidebarToggle, {}), __nsh_hv6);
		insert(__nsh_hv5, [component(Button$1, {
			variant: "outline",
			size: "sm",
			testID: "home-inbox",
			onPress: () => interrupt({ name: "inbox" }),
			get children() {
				return (() => {
					const __nsh_hv7 = element("text");
					prop(__nsh_hv7, "class", "text-[12px]");
					const __nsh_hv8 = text("Inbox");
					append(__nsh_hv7, __nsh_hv8);
					insert(__nsh_hv7, () => needs().length > 0 ? ` · ${needs().length}` : "");
					return __nsh_hv7;
				})();
			}
		}), component(Button$1, {
			variant: "primary",
			size: "sm",
			testID: "home-new-thread",
			onPress: requestNewThread,
			get children() {
				return [component(Icon, {
					name: "Plus",
					size: 12,
					tone: "accent-ink"
				}), clone(__nsh_ht1$10)];
			}
		})]);
		append(__nsh_hv4, __nsh_hv5);
		insert(__nsh_hv4, component(ScrollArea, {
			class: "min-h-0 flex-1",
			contentClass: "gap-7 px-6 py-6",
			testID: "home-scroll",
			get children() {
				return [
					clone(__nsh_ht2$10),
					cond(() => needs().length > 0, () => (() => {
						const __nsh_hv9 = element("view");
						prop(__nsh_hv9, "testID", "home-needs");
						prop(__nsh_hv9, "class", "gap-1.5");
						const __nsh_hv10 = clone(__nsh_ht3$10);
						const __nsh_hv11 = element("view");
						prop(__nsh_hv11, "class", "rounded-lg border border-rule bg-card");
						insert(__nsh_hv11, each(() => needs().slice(0, 5), (request) => (() => {
							const __nsh_hv12 = element("view");
							bindProp(__nsh_hv12, "testID", () => `home-needs-${request().id}`);
							prop(__nsh_hv12, "role", "button");
							bindProp(__nsh_hv12, "accessibilityLabel", () => request().question);
							prop(__nsh_hv12, "onPress", () => interrupt({ name: "inbox" }, request().activity));
							prop(__nsh_hv12, "class", "min-h-[42px] flex-row items-center gap-2.5 border-b border-rule px-3 py-2 last:border-b-0 hover:bg-surface");
							const __nsh_hv13 = clone(__nsh_ht4$10);
							const __nsh_hv14 = element("text");
							prop(__nsh_hv14, "class", "min-w-0 flex-1 truncate text-[12px] text-ink");
							insert(__nsh_hv14, () => request().question);
							append(__nsh_hv12, __nsh_hv13);
							append(__nsh_hv12, __nsh_hv14);
							insert(__nsh_hv12, component(Icon, {
								name: "ChevronRight",
								size: 12,
								tone: "muted"
							}));
							return __nsh_hv12;
						})(), (request) => request.id));
						append(__nsh_hv9, __nsh_hv10);
						append(__nsh_hv9, __nsh_hv11);
						return __nsh_hv9;
					})()),
					(() => {
						const __nsh_hv15 = element("view");
						prop(__nsh_hv15, "class", "gap-2.5");
						const __nsh_hv16 = clone(__nsh_ht5$10);
						const __nsh_hv17 = element("view");
						prop(__nsh_hv17, "testID", "home-shelf");
						prop(__nsh_hv17, "class", "grid grid-cols-1 gap-2 lg:grid-cols-2");
						insert(__nsh_hv17, each(() => active(), (thread) => component(ThreadCard, {
							get thread() {
								return thread();
							},
							get testID() {
								return `home-thread-${thread().id}`;
							}
						}), (thread) => thread.id));
						append(__nsh_hv15, __nsh_hv16);
						append(__nsh_hv15, __nsh_hv17);
						insert(__nsh_hv15, cond(() => active().length === 0, () => clone(__nsh_ht6$10)), __nsh_hv17);
						return __nsh_hv15;
					})(),
					cond(() => working().length > 0, () => (() => {
						const __nsh_hv18 = element("view");
						prop(__nsh_hv18, "testID", "home-working");
						prop(__nsh_hv18, "class", "gap-1.5");
						const __nsh_hv19 = clone(__nsh_ht7$9);
						const __nsh_hv20 = element("view");
						prop(__nsh_hv20, "class", "rounded-lg border border-rule bg-surface px-3 py-2");
						insert(__nsh_hv20, each(() => working().slice(0, 6), (activity) => (() => {
							const __nsh_hv21 = element("text");
							prop(__nsh_hv21, "class", "py-0.5 text-[12px] text-muted");
							insert(__nsh_hv21, [() => activity().title, () => activity().participant ? ` · ${activity().participant}` : ""]);
							return __nsh_hv21;
						})(), (activity) => activity.id));
						append(__nsh_hv18, __nsh_hv19);
						append(__nsh_hv18, __nsh_hv20);
						return __nsh_hv18;
					})()),
					(() => {
						const __nsh_hv22 = element("view");
						prop(__nsh_hv22, "class", "gap-2");
						const __nsh_hv23 = element("view");
						prop(__nsh_hv23, "class", "flex-row items-center justify-between");
						const __nsh_hv24 = clone(__nsh_ht8$8);
						const __nsh_hv25 = element("view");
						prop(__nsh_hv25, "role", "button");
						prop(__nsh_hv25, "accessibilityLabel", "Open history");
						prop(__nsh_hv25, "onPress", () => navigate({ name: "threads" }));
						const __nsh_hv26 = clone(__nsh_ht9$8);
						append(__nsh_hv25, __nsh_hv26);
						append(__nsh_hv23, __nsh_hv24);
						append(__nsh_hv23, __nsh_hv25);
						const __nsh_hv27 = element("view");
						prop(__nsh_hv27, "testID", "home-recent");
						prop(__nsh_hv27, "class", "rounded-lg border border-rule bg-card");
						insert(__nsh_hv27, [cond(() => recent().length === 0, () => clone(__nsh_ht10$8)), each(() => recent(), (thread) => component(ThreadCard, {
							get thread() {
								return thread();
							},
							get testID() {
								return `home-recent-${thread().id}`;
							},
							recent: true
						}), (thread) => thread.id)]);
						append(__nsh_hv22, __nsh_hv23);
						append(__nsh_hv22, __nsh_hv27);
						return __nsh_hv22;
					})()
				];
			}
		}));
		return __nsh_hv4;
	})();
}

//#endregion
//#region src/ui/badge.tsx
function variantClass(variant) {
	switch (variant) {
		case "verified": return "border-verified/30 bg-verified/10 text-verified";
		case "warning": return "border-warn/30 bg-warn/10 text-warn";
		case "danger": return "border-danger/30 bg-danger/10 text-danger";
		default: return "border-rule bg-surface text-muted";
	}
}
function Badge(props) {
	return (() => {
		const __nsh_hv0 = element("view");
		bindProp(__nsh_hv0, "class", () => cn("shrink-0 flex-row items-center gap-1 rounded-full border px-2 py-0.5", variantClass(props.variant), props.class));
		insert(__nsh_hv0, () => props.label !== void 0 ? (() => {
			const __nsh_hv1 = element("text");
			prop(__nsh_hv1, "class", "text-[11px] font-medium leading-4");
			insert(__nsh_hv1, () => props.label);
			return __nsh_hv1;
		})() : props.children);
		return __nsh_hv0;
	})();
}

//#endregion
//#region src/screens/attention.tsx
const __nsh_ht0$12 = template([
	"text",
	{ class: "text-[12px] font-medium" },
	"Return to focus"
]);
const __nsh_ht1$9 = template([
	"text",
	{ class: "text-[12px]" },
	"Inspect activity"
]);
const __nsh_ht2$9 = template([
	"text",
	{ class: "text-[11px]" },
	"Inspect"
]);
const __nsh_ht3$9 = template(["view", { class: "flex-1" }]);
const __nsh_ht4$9 = template([
	"text",
	{ class: "text-[12px]" },
	"Refresh"
]);
const __nsh_ht5$9 = template([
	"text",
	{ class: "text-[14px] text-muted" },
	"Nothing needs your attention."
]);
const __nsh_ht6$9 = template([
	"text",
	{ class: "text-[13px]" },
	"Add task"
]);
const __nsh_ht7$8 = template([
	"text",
	{ class: "text-[14px] text-muted" },
	"No tasks yet. Group Threads around a goal to keep it moving."
]);
const __nsh_ht8$7 = template([
	"text",
	{ class: "text-[12px]" },
	"Unlink"
]);
const __nsh_ht9$7 = template([
	"text",
	{ class: "text-[12px]" },
	"Clear"
]);
const __nsh_ht10$7 = template([
	"text",
	{ class: "text-[11px] text-muted" },
	"No Threads match."
]);
const __nsh_ht11$7 = template([
	"text",
	{ class: "text-[11px] font-medium text-muted" },
	"Activity"
]);
const __nsh_ht12$7 = template([
	"text",
	{ class: "text-[12px]" },
	"Retry"
]);
const __nsh_ht13$6 = template([
	"text",
	{ class: "text-[12px] text-muted" },
	"Loading activity…"
]);
const __nsh_ht14$5 = template([
	"text",
	{ class: "text-[11px] font-medium text-muted" },
	"Start work"
]);
const __nsh_ht15$4 = template([
	"text",
	{ class: "text-[12px] font-medium" },
	"New Thread"
]);
const __nsh_ht16$4 = template([
	"text",
	{ class: "text-[10px] leading-4 text-muted" },
	"Creates a Thread linked to this task and opens its composer ready to send."
]);
function shortError$7(error, fallback) {
	return errorTextOr(error, fallback).replace(/^Request failed \(\d+\):?\s*/, "");
}
function activityIcon(kind) {
	switch (kind) {
		case "agent": return "Bot";
		case "subagent": return "GitFork";
		case "terminal": return "Terminal";
		case "tool": return "Cpu";
		case "check": return "CheckCircle2";
		default: return "Activity";
	}
}
function activityStateVariant(state) {
	switch (state) {
		case "failed": return "danger";
		case "waiting":
		case "cancelled": return "warning";
		case "running":
		case "completed": return "verified";
		default: return "default";
	}
}
function sortedActivities$1(activities) {
	return [...activities].sort((left, right) => (left.seq ?? 0) - (right.seq ?? 0));
}
function ReturnButton() {
	return cond(() => returnStack().length > 0, () => component(Button$1, {
		testID: "attention-return",
		variant: "ghost",
		size: "sm",
		onPress: returnToFocus,
		get children() {
			return [component(Icon, {
				name: "Undo2",
				size: 13,
				tone: "muted"
			}), clone(__nsh_ht0$12)];
		}
	}));
}
function RequestRow(props) {
	const busy = signal(false);
	const expanded = signal(false);
	const permission = () => props.item.kind === "permission";
	async function choose(option) {
		if (busy()) return;
		busy.set(true);
		try {
			await answer(props.item.id, option);
		} catch (e) {
			toast.error(e instanceof Error ? e.message : String(e));
		} finally {
			busy.set(false);
			await refreshDesk();
		}
	}
	return (() => {
		const __nsh_hv0 = element("view");
		bindProp(__nsh_hv0, "testID", () => `request-${props.item.id}`);
		prop(__nsh_hv0, "class", "gap-2 border-b border-rule py-4");
		const __nsh_hv1 = element("view");
		prop(__nsh_hv1, "class", "flex-row gap-2 items-center");
		const __nsh_hv2 = element("text");
		prop(__nsh_hv2, "class", "min-w-0 flex-1 truncate text-[12px] text-muted");
		insert(__nsh_hv2, () => props.title);
		const __nsh_hv3 = element("text");
		prop(__nsh_hv3, "class", "text-[11px] text-muted");
		insert(__nsh_hv3, () => props.item.kind);
		append(__nsh_hv1, __nsh_hv2);
		append(__nsh_hv1, __nsh_hv3);
		insert(__nsh_hv1, component(Icon, {
			get name() {
				return permission() ? "Shield" : "Activity";
			},
			tone: "warn",
			size: 15
		}), __nsh_hv2);
		const __nsh_hv4 = element("text");
		prop(__nsh_hv4, "class", "text-[15px] font-semibold text-ink");
		insert(__nsh_hv4, () => props.item.question);
		const __nsh_hv6 = element("view");
		prop(__nsh_hv6, "class", "flex-row flex-wrap items-center gap-2");
		insert(__nsh_hv6, [
			cond(() => !!props.item.detail, () => component(Button$1, {
				get testID() {
					return `request-details-${props.item.id}`;
				},
				size: "sm",
				variant: "outline",
				onPress: () => expanded.set(!expanded()),
				get children() {
					return (() => {
						const __nsh_hv7 = element("text");
						prop(__nsh_hv7, "class", "text-[12px]");
						insert(__nsh_hv7, () => expanded() ? "Hide details" : "Review details");
						return __nsh_hv7;
					})();
				}
			})),
			component(Button$1, {
				size: "sm",
				variant: "ghost",
				get testID() {
					return `request-open-${props.item.id}`;
				},
				onPress: () => interrupt({
					name: "threads",
					threadId: props.item.thread
				}, props.item.activity),
				get children() {
					return clone(__nsh_ht1$9);
				}
			}),
			each(() => props.item.options, (option) => component(Button$1, {
				size: "sm",
				get testID() {
					return `answer-${props.item.id}-${option().id}`;
				},
				get disabled() {
					return busy() || option().kind.startsWith("allow") && !expanded();
				},
				get variant() {
					return option().kind.startsWith("allow") ? "outline" : "ghost";
				},
				onPress: () => {
					choose(option().id);
				},
				get children() {
					return (() => {
						const __nsh_hv8 = element("text");
						prop(__nsh_hv8, "class", "text-[12px] font-medium");
						insert(__nsh_hv8, () => permission() ? option().kind.replaceAll("_", " ") : option().name);
						return __nsh_hv8;
					})();
				}
			}), (option) => option.id)
		]);
		append(__nsh_hv0, __nsh_hv1);
		append(__nsh_hv0, __nsh_hv4);
		append(__nsh_hv0, __nsh_hv6);
		insert(__nsh_hv0, cond(() => expanded() && !!props.item.detail, () => (() => {
			const __nsh_hv5 = element("text");
			prop(__nsh_hv5, "class", "bg-surface p-3 font-mono text-[12px] leading-5 text-ink");
			insert(__nsh_hv5, () => props.item.detail);
			return __nsh_hv5;
		})()), __nsh_hv6);
		return __nsh_hv0;
	})();
}
function TaskActivityRow(props) {
	const activity = () => props.activity;
	const detail = () => activity().detail?.trim() ?? "";
	const running = () => activity().state === "running";
	const jobStatus = () => {
		const job = activity().job;
		if (!job) return "";
		return streamJobs()[job]?.status ?? activity().state;
	};
	return (() => {
		const __nsh_hv9 = element("view");
		bindProp(__nsh_hv9, "testID", () => `task-activity-${activity().id}`);
		prop(__nsh_hv9, "role", "button");
		bindProp(__nsh_hv9, "accessibilityLabel", () => `Inspect ${activity().title || activity().id}`);
		bindProp(__nsh_hv9, "onPress", () => props.onInspect);
		prop(__nsh_hv9, "class", "gap-1.5 border-t border-rule py-2 active:opacity-85");
		const __nsh_hv10 = element("view");
		prop(__nsh_hv10, "class", "flex-row items-center gap-2");
		const __nsh_hv11 = element("text");
		prop(__nsh_hv11, "class", "min-w-0 flex-1 shrink truncate text-[12px] font-medium text-ink");
		insert(__nsh_hv11, () => activity().title || activity().id);
		append(__nsh_hv10, __nsh_hv11);
		insert(__nsh_hv10, component(Icon, {
			get name() {
				return running() ? "LoaderCircle" : activityIcon(activity().kind);
			},
			size: 13,
			get tone() {
				return running() ? "verified" : "muted";
			},
			get class() {
				return running() ? "animate-spin" : void 0;
			}
		}), __nsh_hv11);
		insert(__nsh_hv10, component(Badge, {
			get variant() {
				return activityStateVariant(activity().state);
			},
			get label() {
				return activity().state;
			}
		}));
		const __nsh_hv12 = element("view");
		prop(__nsh_hv12, "class", "flex-row flex-wrap items-center gap-2");
		const __nsh_hv13 = element("text");
		prop(__nsh_hv13, "class", "min-w-0 shrink truncate text-[10px] text-muted");
		insert(__nsh_hv13, () => props.threadTitle);
		const __nsh_hv15 = element("text");
		prop(__nsh_hv15, "class", "font-mono text-[10px] text-muted");
		const __nsh_hv16 = text("#");
		append(__nsh_hv15, __nsh_hv16);
		insert(__nsh_hv15, () => activity().seq);
		append(__nsh_hv12, __nsh_hv13);
		append(__nsh_hv12, __nsh_hv15);
		insert(__nsh_hv12, component(Badge, {
			variant: "default",
			get label() {
				return activity().kind;
			}
		}), __nsh_hv13);
		insert(__nsh_hv12, cond(() => Boolean(activity().participant), () => (() => {
			const __nsh_hv14 = element("text");
			prop(__nsh_hv14, "class", "font-mono text-[10px] text-muted");
			insert(__nsh_hv14, () => activity().participant);
			return __nsh_hv14;
		})()), __nsh_hv15);
		insert(__nsh_hv12, [cond(() => Boolean(activity().job), () => (() => {
			const __nsh_hv17 = element("text");
			prop(__nsh_hv17, "class", "font-mono text-[10px] text-muted");
			const __nsh_hv18 = text("Job ");
			append(__nsh_hv17, __nsh_hv18);
			insert(__nsh_hv17, [() => shortHash(activity().job ?? "", 10), () => jobStatus() ? ` · ${jobStatus()}` : ""]);
			return __nsh_hv17;
		})()), cond(() => Boolean(activity().version), () => (() => {
			const __nsh_hv19 = element("text");
			prop(__nsh_hv19, "class", "font-mono text-[10px] text-muted");
			const __nsh_hv20 = text("Result Version ");
			append(__nsh_hv19, __nsh_hv20);
			insert(__nsh_hv19, () => shortHash(activity().version ?? "", 10));
			return __nsh_hv19;
		})())]);
		const __nsh_hv23 = element("view");
		prop(__nsh_hv23, "class", "flex-row items-center");
		insert(__nsh_hv23, component(Button$1, {
			size: "sm",
			variant: "ghost",
			get testID() {
				return `task-inspect-${activity().id}`;
			},
			get onPress() {
				return props.onInspect;
			},
			get children() {
				return clone(__nsh_ht2$9);
			}
		}));
		append(__nsh_hv9, __nsh_hv10);
		append(__nsh_hv9, __nsh_hv12);
		append(__nsh_hv9, __nsh_hv23);
		insert(__nsh_hv9, cond(() => detail().length > 0, () => (() => {
			const __nsh_hv21 = element("view");
			prop(__nsh_hv21, "class", "rounded-md border border-rule bg-surface px-2.5 py-1.5");
			const __nsh_hv22 = element("text");
			bindProp(__nsh_hv22, "testID", () => `task-activity-detail-${activity().id}`);
			prop(__nsh_hv22, "class", "font-mono text-[10px] leading-4 text-ink");
			insert(__nsh_hv22, () => detail());
			append(__nsh_hv21, __nsh_hv22);
			return __nsh_hv21;
		})()), __nsh_hv23);
		return __nsh_hv9;
	})();
}
/** Selected task and its activity survive screen unmounts so Inspect Return resumes the same task. */
const selectedTaskId = signal("");
const titles = signal({});
const activityList = signal([]);
const activityTaskId = signal("");
const activityError = signal("");
const activityLoading = signal(false);
const activityRefresh = signal(0);
let activityTicket = 0;
const pendingTitles = /* @__PURE__ */ new Set();
function AttentionScreen() {
	const inbox = () => route().name === "inbox";
	const title = signal("");
	const linkFor = signal("");
	const linkQuery = signal("");
	const newThreadPrompt = signal("");
	const newThreadError = signal("");
	const pending = signal({});
	function mergeThreadTitles(entries) {
		const next = { ...untracked(() => titles()) };
		let changed = false;
		for (const entry of entries) {
			const id = entry.id ?? "";
			const name = (entry.title ?? "").trim();
			if (!id || !name || next[id] === name) continue;
			next[id] = name;
			changed = true;
		}
		if (changed) titles.set(next);
	}
	function rememberThreadTitle(id, title) {
		mergeThreadTitles([{
			id,
			title
		}]);
	}
	function threadTitle(id) {
		const known = titles()[id];
		return known && known.trim() ? known : id;
	}
	const page = resource(() => `${threadRefreshVersion()}:${linkQuery()}`, async () => {
		const result = await listThreads({
			query: linkQuery().trim() || void 0,
			offset: 0,
			limit: 50
		});
		mergeThreadTitles(result.threads ?? []);
		return result;
	});
	const threads = computed(() => page()?.threads ?? []);
	const neededThreadIds = computed(() => {
		const ids = /* @__PURE__ */ new Set();
		for (const request of desk().requests) if (request.thread) ids.add(request.thread);
		for (const task of desk().tasks) for (const id of task.threads) if (id) ids.add(id);
		for (const activity of activityList()) if (activity.thread) ids.add(activity.thread);
		return [...ids];
	});
	effect(() => {
		const ids = neededThreadIds();
		untracked(() => {
			const known = titles();
			for (const id of ids) {
				if (!id || known[id] || pendingTitles.has(id)) continue;
				pendingTitles.add(id);
				showThread({
					thread: id,
					include_items: false,
					turn_limit: 1
				}).then((result) => {
					rememberThreadTitle(id, result?.thread?.title ?? "");
				}).catch((error) => {
					console.warn("Could not resolve Thread title", id, error);
				}).finally(() => {
					pendingTitles.delete(id);
				});
			}
		});
	});
	function isPending(key) {
		return Boolean(pending()[key]);
	}
	async function withPending(key, action, fallback) {
		if (isPending(key)) return;
		pending.update((current) => ({
			...current,
			[key]: true
		}));
		try {
			await action();
		} catch (error) {
			toast.error(shortError$7(error, fallback));
		} finally {
			pending.update((current) => {
				const next = { ...current };
				delete next[key];
				return next;
			});
		}
	}
	const activitySource = computed(() => {
		const id = selectedTaskId();
		if (!id) return "";
		const linked = desk().tasks.find((item) => item.id === id)?.threads ?? [];
		const snapshot = desk().activities.filter((item) => linked.includes(item.thread)).map((item) => {
			const revision = item.revision ?? "";
			return `${item.id}:${item.kind}:${item.state}:${item.seq}:${item.title}:${item.detail?.length ?? 0}:${item.job ?? ""}:${item.version ?? ""}:${revision}`;
		}).join("|");
		return `${id}\u001f${linked.join(",")}\u001f${threadRefreshVersion()}\u001f${activityRefresh()}\u001f${snapshot}`;
	});
	async function loadTaskActivities(id) {
		const ticket = ++activityTicket;
		if (untracked(() => activityTaskId()) !== id) {
			activityTaskId.set(id);
			activityList.set([]);
			activityError.set("");
		}
		activityLoading.set(true);
		activityError.set("");
		try {
			const response = await threadCall({
				op: "attention_task_activity",
				id
			});
			if (ticket !== activityTicket || untracked(() => selectedTaskId()) !== id) return;
			const list = Array.isArray(response?.activities) ? response.activities : [];
			activityTaskId.set(id);
			activityList.set(list);
			activityError.set("");
		} catch (error) {
			if (ticket !== activityTicket || untracked(() => selectedTaskId()) !== id) return;
			activityTaskId.set(id);
			activityError.set(shortError$7(error, "Could not load task activity"));
		} finally {
			if (ticket === activityTicket && untracked(() => selectedTaskId()) === id) activityLoading.set(false);
		}
	}
	effect(() => {
		const id = selectedTaskId();
		const source = activitySource();
		if (!id || !source) {
			activityTicket += 1;
			untracked(() => {
				activityLoading.set(false);
				activityError.set("");
				activityList.set([]);
				activityTaskId.set("");
			});
			return;
		}
		untracked(() => loadTaskActivities(id));
	});
	const taskActivities = computed(() => {
		if (!activityTaskId() || activityTaskId() !== selectedTaskId()) return [];
		return sortedActivities$1(activityList());
	});
	const runningActivities = computed(() => taskActivities().filter((item) => item.state === "running" || item.state === "waiting"));
	function toggleTask(id) {
		if (selectedTaskId() === id) {
			selectedTaskId.set("");
			linkFor.set("");
			linkQuery.set("");
			newThreadPrompt.set("");
			newThreadError.set("");
			return;
		}
		activityTicket += 1;
		selectedTaskId.set(id);
		activityTaskId.set(id);
		activityList.set([]);
		activityError.set("");
		activityLoading.set(true);
		linkFor.set("");
		linkQuery.set("");
		newThreadPrompt.set("");
		newThreadError.set("");
	}
	function taskRunning(task) {
		return desk().activities.filter((item) => task.threads.includes(item.thread) && (item.state === "running" || item.state === "waiting")).length;
	}
	function linkOptions(task) {
		return threads().filter((item) => !task.threads.includes(item.id)).slice(0, 10);
	}
	function openLink(taskId) {
		if (linkFor() === taskId) {
			linkFor.set("");
			linkQuery.set("");
			return;
		}
		linkFor.set(taskId);
		linkQuery.set("");
	}
	async function change(fields, key) {
		await withPending(key, async () => {
			const draftTitle = title();
			const draftQuery = linkQuery();
			await editTask(fields);
			if (!fields.id && title() === draftTitle) title.set("");
			if (fields.thread && fields.unlink !== true && linkFor() === fields.id) {
				linkFor.set("");
				if (linkQuery() === draftQuery) linkQuery.set("");
			}
			await refreshDesk();
		}, "Could not update task");
	}
	function createTask() {
		const text = title().trim();
		if (!text) return;
		change({ title: text }, "create");
	}
	function inspectActivity(activity) {
		const threadId = activity.thread;
		if (!threadId) return;
		interrupt({
			name: "threads",
			threadId
		}, activity.id);
	}
	async function createThreadForTask(taskId) {
		await withPending(`new:${taskId}`, async () => {
			newThreadError.set("");
			const draftPrompt = newThreadPrompt();
			const prompt = draftPrompt.trim();
			const titleText = desk().tasks.find((item) => item.id === taskId)?.title?.trim() || prompt || "Untitled Thread";
			const created = (await threadCall({
				op: "thread_create",
				title: titleText,
				text: titleText
			})).thread;
			if (!created?.id) throw new Error("Thread creation returned no Thread");
			updateRoomDraft(created.id, { prompt: prompt || titleText });
			requestThreadRefresh();
			await editTask({
				id: taskId,
				thread: created.id
			});
			rememberThreadTitle(created.id, created.title || titleText);
			if (selectedTaskId() === taskId && newThreadPrompt() === draftPrompt) newThreadPrompt.set("");
			await refreshDesk();
			if (route().name !== "tasks" || selectedTaskId() !== taskId) return;
			interrupt({
				name: "threads",
				threadId: created.id
			});
			const focusComposer = () => {
				const current = route();
				if (current.name === "threads" && current.threadId === created.id) requestContinueThread();
			};
			queueMicrotask(focusComposer);
			setTimeout(focusComposer, 0);
		}, "Could not create Thread");
	}
	function refreshTasks() {
		activityRefresh.update((value) => value + 1);
		page.refetch();
		refreshDesk();
	}
	return (() => {
		const __nsh_hv24 = element("view");
		prop(__nsh_hv24, "class", "flex-1 min-h-0 flex-col bg-background");
		prop(__nsh_hv24, "testID", "attention-screen");
		insert(__nsh_hv24, [component(RouteToolbar, {
			get title() {
				return inbox() ? "Inbox" : "Tasks";
			},
			get subtitle() {
				return inbox() ? "Decisions and follow-ups" : "Local to this device";
			}
		}), component(ScrollArea, {
			class: "min-h-0 flex-1",
			contentClass: "px-5 py-3 gap-2",
			get children() {
				return [
					(() => {
						const __nsh_hv25 = element("view");
						prop(__nsh_hv25, "class", "flex-row items-center");
						const __nsh_hv26 = clone(__nsh_ht3$9);
						append(__nsh_hv25, __nsh_hv26);
						insert(__nsh_hv25, component(ReturnButton, {}), __nsh_hv26);
						insert(__nsh_hv25, component(Button$1, {
							variant: "ghost",
							size: "sm",
							testID: "tasks-refresh",
							onPress: refreshTasks,
							get children() {
								return clone(__nsh_ht4$9);
							}
						}));
						return __nsh_hv25;
					})(),
					cond(() => !!deskError(), () => (() => {
						const __nsh_hv27 = element("text");
						prop(__nsh_hv27, "class", "text-danger text-[13px]");
						insert(__nsh_hv27, () => deskError());
						return __nsh_hv27;
					})()),
					cond(() => inbox(), () => [cond(() => !deskError() && desk().requests.length === 0, () => (() => {
						const __nsh_hv28 = element("view");
						prop(__nsh_hv28, "class", "py-10 items-center gap-2");
						prop(__nsh_hv28, "testID", "inbox-empty");
						const __nsh_hv29 = clone(__nsh_ht5$9);
						append(__nsh_hv28, __nsh_hv29);
						insert(__nsh_hv28, component(Icon, {
							name: "CheckCircle2",
							tone: "muted",
							size: 22
						}), __nsh_hv29);
						return __nsh_hv28;
					})()), each(() => desk().requests, (item) => component(RequestRow, {
						get item() {
							return item();
						},
						get title() {
							return threadTitle(item().thread);
						}
					}), (item) => item.id)]),
					cond(() => !inbox(), () => [
						(() => {
							const __nsh_hv30 = element("view");
							prop(__nsh_hv30, "class", "flex-row gap-2 items-center pb-2");
							insert(__nsh_hv30, [component(TextInput, {
								class: "flex-1",
								placeholder: "What needs doing?",
								testID: "task-title",
								get value() {
									return title();
								},
								get onChange() {
									return title.set;
								},
								onSubmit: () => {
									createTask();
								}
							}), component(Button$1, {
								testID: "task-create",
								get disabled() {
									return isPending("create") || !title().trim();
								},
								get busy() {
									return isPending("create");
								},
								onPress: createTask,
								get children() {
									return clone(__nsh_ht6$9);
								}
							})]);
							return __nsh_hv30;
						})(),
						cond(() => desk().tasks.length === 0, () => (() => {
							const __nsh_hv31 = element("view");
							prop(__nsh_hv31, "class", "py-10 items-center gap-2");
							prop(__nsh_hv31, "testID", "tasks-empty");
							const __nsh_hv32 = clone(__nsh_ht7$8);
							append(__nsh_hv31, __nsh_hv32);
							insert(__nsh_hv31, component(Icon, {
								name: "CheckCircle2",
								tone: "muted",
								size: 22
							}), __nsh_hv32);
							return __nsh_hv31;
						})()),
						each(() => desk().tasks, (task) => (() => {
							const __nsh_hv33 = element("view");
							bindProp(__nsh_hv33, "testID", () => `task-${task().id}`);
							prop(__nsh_hv33, "class", "gap-2 py-3 border-t border-rule");
							const __nsh_hv34 = element("view");
							prop(__nsh_hv34, "class", "flex-row gap-2 items-center");
							const __nsh_hv35 = element("view");
							bindProp(__nsh_hv35, "testID", () => `task-open-${task().id}`);
							prop(__nsh_hv35, "role", "button");
							bindProp(__nsh_hv35, "accessibilityLabel", () => selectedTaskId() === task().id ? `Close task ${task().title}` : `Open task ${task().title}`);
							bindProp(__nsh_hv35, "accessibilityState", () => ({ expanded: selectedTaskId() === task().id }));
							prop(__nsh_hv35, "onPress", () => toggleTask(task().id));
							prop(__nsh_hv35, "class", "min-w-0 flex-1 flex-row items-center gap-1.5 active:opacity-80");
							const __nsh_hv36 = element("text");
							bindProp(__nsh_hv36, "class", () => task().done ? "min-w-0 shrink truncate text-muted flex-1 text-[14px]" : "min-w-0 shrink truncate text-ink font-medium flex-1 text-[14px]");
							insert(__nsh_hv36, () => task().title);
							append(__nsh_hv35, __nsh_hv36);
							insert(__nsh_hv35, component(Icon, {
								get name() {
									return selectedTaskId() === task().id ? "ChevronDown" : "ChevronRight";
								},
								size: 13,
								tone: "muted"
							}), __nsh_hv36);
							insert(__nsh_hv35, cond(() => taskRunning(task()) > 0, () => [component(Icon, {
								name: "LoaderCircle",
								size: 12,
								tone: "verified",
								class: "animate-spin",
								accessibilityLabel: "Running activity"
							}), (() => {
								const __nsh_hv37 = element("text");
								prop(__nsh_hv37, "class", "text-[10px] text-muted");
								insert(__nsh_hv37, () => `${taskRunning(task())} running`);
								return __nsh_hv37;
							})()]));
							append(__nsh_hv34, __nsh_hv35);
							insert(__nsh_hv34, component(Button$1, {
								variant: "ghost",
								size: "sm",
								get accessibilityLabel() {
									return task().done ? "Reopen task" : "Finish task";
								},
								get testID() {
									return `task-toggle-${task().id}`;
								},
								get disabled() {
									return isPending(`toggle:${task().id}`);
								},
								onPress: () => {
									change({
										id: task().id,
										done: !task().done
									}, `toggle:${task().id}`);
								},
								get children() {
									return component(Icon, {
										get name() {
											return task().done ? "CheckCircle2" : "CalendarClock";
										},
										size: 16,
										get tone() {
											return task().done ? "verified" : "muted";
										}
									});
								}
							}), __nsh_hv35);
							insert(__nsh_hv34, component(Button$1, {
								size: "sm",
								variant: "ghost",
								get testID() {
									return `task-add-${task().id}`;
								},
								onPress: () => openLink(task().id),
								get children() {
									return (() => {
										const __nsh_hv38 = element("text");
										prop(__nsh_hv38, "class", "text-[12px]");
										insert(__nsh_hv38, () => linkFor() === task().id ? "Cancel" : "Link thread");
										return __nsh_hv38;
									})();
								}
							}));
							append(__nsh_hv33, __nsh_hv34);
							insert(__nsh_hv33, [
								each(() => task().threads, (id) => (() => {
									const __nsh_hv39 = element("view");
									prop(__nsh_hv39, "class", "flex-row items-center gap-2 pl-8");
									const __nsh_hv40 = element("view");
									bindProp(__nsh_hv40, "testID", () => `task-thread-${task().id}-${id()}`);
									prop(__nsh_hv40, "role", "button");
									bindProp(__nsh_hv40, "accessibilityLabel", () => threadTitle(id()));
									prop(__nsh_hv40, "onPress", () => navigate({
										name: "threads",
										threadId: id()
									}));
									prop(__nsh_hv40, "class", "min-w-0 flex-1 flex-row items-center gap-1.5 active:opacity-80");
									const __nsh_hv41 = element("text");
									prop(__nsh_hv41, "class", "min-w-0 flex-1 shrink truncate text-[13px] text-ink");
									insert(__nsh_hv41, () => threadTitle(id()));
									append(__nsh_hv40, __nsh_hv41);
									insert(__nsh_hv40, component(Icon, {
										name: "Layers",
										size: 12,
										tone: "muted"
									}), __nsh_hv41);
									append(__nsh_hv39, __nsh_hv40);
									insert(__nsh_hv39, component(Button$1, {
										size: "sm",
										variant: "ghost",
										get testID() {
											return `task-unlink-${task().id}-${id()}`;
										},
										get disabled() {
											return isPending(`unlink:${task().id}:${id()}`);
										},
										onPress: () => {
											change({
												id: task().id,
												thread: id(),
												unlink: true
											}, `unlink:${task().id}:${id()}`);
										},
										get children() {
											return clone(__nsh_ht8$7);
										}
									}));
									return __nsh_hv39;
								})(), (id) => id),
								cond(() => linkFor() === task().id, () => (() => {
									const __nsh_hv42 = element("view");
									bindProp(__nsh_hv42, "testID", () => `task-link-panel-${task().id}`);
									prop(__nsh_hv42, "class", "gap-2 pl-8 pr-1");
									const __nsh_hv43 = element("view");
									prop(__nsh_hv43, "class", "flex-row items-center gap-2");
									insert(__nsh_hv43, [component(TextInput, {
										class: "flex-1",
										get value() {
											return linkQuery();
										},
										get onChange() {
											return linkQuery.set;
										},
										placeholder: "Find a thread",
										accessibilityLabel: "Find a thread",
										get testID() {
											return `task-link-search-${task().id}`;
										}
									}), cond(() => linkQuery().length > 0, () => component(Button$1, {
										size: "sm",
										variant: "ghost",
										get testID() {
											return `task-link-clear-${task().id}`;
										},
										onPress: () => linkQuery.set(""),
										get children() {
											return clone(__nsh_ht9$7);
										}
									}))]);
									append(__nsh_hv42, __nsh_hv43);
									insert(__nsh_hv42, [each(() => linkOptions(task()), (item) => component(Button$1, {
										size: "sm",
										variant: "ghost",
										get testID() {
											return `task-link-${task().id}-${item().id}`;
										},
										get disabled() {
											return isPending(`link:${task().id}`);
										},
										onPress: () => {
											change({
												id: task().id,
												thread: item().id
											}, `link:${task().id}`);
										},
										get children() {
											return (() => {
												const __nsh_hv44 = element("text");
												prop(__nsh_hv44, "class", "min-w-0 truncate text-[12px]");
												insert(__nsh_hv44, () => item().title || "Untitled Thread");
												return __nsh_hv44;
											})();
										}
									}), (item) => item.id), cond(() => linkOptions(task()).length === 0, () => clone(__nsh_ht10$7))]);
									return __nsh_hv42;
								})()),
								cond(() => selectedTaskId() === task().id, () => (() => {
									const __nsh_hv45 = element("view");
									bindProp(__nsh_hv45, "testID", () => `task-detail-${task().id}`);
									prop(__nsh_hv45, "class", "gap-3 pl-8 pr-1 pt-1");
									const __nsh_hv46 = element("view");
									prop(__nsh_hv46, "class", "gap-1.5");
									const __nsh_hv47 = element("view");
									prop(__nsh_hv47, "class", "flex-row flex-wrap items-center gap-2");
									const __nsh_hv48 = clone(__nsh_ht11$7);
									const __nsh_hv49 = element("text");
									bindProp(__nsh_hv49, "testID", () => `task-activity-summary-${task().id}`);
									prop(__nsh_hv49, "class", "text-[11px] text-muted");
									insert(__nsh_hv49, () => activityLoading() && taskActivities().length === 0 ? "Loading…" : `${taskActivities().length} recorded · ${runningActivities().length} running`);
									append(__nsh_hv47, __nsh_hv48);
									append(__nsh_hv47, __nsh_hv49);
									const __nsh_hv55 = element("view");
									prop(__nsh_hv55, "class", "gap-0");
									insert(__nsh_hv55, each(() => taskActivities(), (activity) => component(TaskActivityRow, {
										get activity() {
											return activity();
										},
										get threadTitle() {
											return threadTitle(activity().thread);
										},
										onInspect: () => inspectActivity(activity())
									}), (activity) => `${activity.thread}:${activity.id}`));
									append(__nsh_hv46, __nsh_hv47);
									append(__nsh_hv46, __nsh_hv55);
									insert(__nsh_hv46, [
										cond(() => activityError().length > 0, () => (() => {
											const __nsh_hv50 = element("view");
											prop(__nsh_hv50, "class", "flex-row items-center gap-2");
											const __nsh_hv51 = element("text");
											bindProp(__nsh_hv51, "testID", () => `task-activity-error-${task().id}`);
											prop(__nsh_hv51, "class", "min-w-0 flex-1 text-[12px] text-danger");
											insert(__nsh_hv51, () => activityError());
											append(__nsh_hv50, __nsh_hv51);
											insert(__nsh_hv50, component(Button$1, {
												size: "sm",
												variant: "ghost",
												get testID() {
													return `task-activity-retry-${task().id}`;
												},
												onPress: () => {
													activityRefresh.update((value) => value + 1);
												},
												get children() {
													return clone(__nsh_ht12$7);
												}
											}));
											return __nsh_hv50;
										})()),
										cond(() => activityLoading() && activityTaskId() === task().id, () => (() => {
											const __nsh_hv52 = element("view");
											bindProp(__nsh_hv52, "testID", () => `task-activity-loading-${task().id}`);
											prop(__nsh_hv52, "class", "flex-row items-center gap-2");
											const __nsh_hv53 = clone(__nsh_ht13$6);
											append(__nsh_hv52, __nsh_hv53);
											insert(__nsh_hv52, component(Icon, {
												name: "LoaderCircle",
												size: 13,
												class: "animate-spin",
												tone: "muted"
											}), __nsh_hv53);
											return __nsh_hv52;
										})()),
										cond(() => !activityLoading() && activityError().length === 0 && activityTaskId() === task().id && taskActivities().length === 0, () => (() => {
											const __nsh_hv54 = element("text");
											bindProp(__nsh_hv54, "testID", () => `task-activity-empty-${task().id}`);
											prop(__nsh_hv54, "class", "text-[12px] text-muted");
											insert(__nsh_hv54, () => task().threads.length === 0 ? "Link a Thread or start one below to advance this task." : "No activity recorded for the linked Threads yet.");
											return __nsh_hv54;
										})())
									], __nsh_hv55);
									const __nsh_hv56 = element("view");
									bindProp(__nsh_hv56, "testID", () => `task-new-thread-panel-${task().id}`);
									prop(__nsh_hv56, "class", "gap-2 border-t border-rule pt-2");
									const __nsh_hv57 = clone(__nsh_ht14$5);
									const __nsh_hv58 = element("view");
									prop(__nsh_hv58, "class", "flex-row items-center gap-2");
									insert(__nsh_hv58, [component(TextInput, {
										class: "flex-1",
										get value() {
											return newThreadPrompt();
										},
										get onChange() {
											return newThreadPrompt.set;
										},
										placeholder: "Describe the work for a new Thread",
										accessibilityLabel: "New Thread prompt",
										get testID() {
											return `task-new-thread-prompt-${task().id}`;
										},
										onSubmit: () => {
											createThreadForTask(task().id);
										}
									}), component(Button$1, {
										size: "sm",
										variant: "outline",
										get testID() {
											return `task-new-thread-${task().id}`;
										},
										get disabled() {
											return isPending(`new:${task().id}`);
										},
										get busy() {
											return isPending(`new:${task().id}`);
										},
										onPress: () => {
											createThreadForTask(task().id);
										},
										get children() {
											return [component(Icon, {
												name: "Plus",
												size: 12,
												tone: "ink"
											}), clone(__nsh_ht15$4)];
										}
									})]);
									const __nsh_hv59 = clone(__nsh_ht16$4);
									append(__nsh_hv56, __nsh_hv57);
									append(__nsh_hv56, __nsh_hv58);
									append(__nsh_hv56, __nsh_hv59);
									insert(__nsh_hv56, cond(() => newThreadError().length > 0, () => (() => {
										const __nsh_hv60 = element("text");
										bindProp(__nsh_hv60, "testID", () => `task-new-thread-error-${task().id}`);
										prop(__nsh_hv60, "class", "text-[11px] text-danger");
										insert(__nsh_hv60, () => newThreadError());
										return __nsh_hv60;
									})()));
									append(__nsh_hv45, __nsh_hv46);
									append(__nsh_hv45, __nsh_hv56);
									return __nsh_hv45;
								})())
							]);
							return __nsh_hv33;
						})(), (task) => task.id)
					])
				];
			}
		})]);
		return __nsh_hv24;
	})();
}

//#endregion
//#region src/console/terminal-history-model.ts
/** Pure model for the native Terminal history screen. */
const TERMINAL_HISTORY_PAGE_SIZE = 20;
const TERMINAL_HISTORY_MAX_PAGE_SIZE = 200;
const MAX_PART = 256;
const CONTROL = /[\u0000-\u001f\u007f]/;
function integer(value, fallback, min, max) {
	const parsed = typeof value === "number" ? value : NaN;
	if (!Number.isFinite(parsed)) return fallback;
	return Math.min(Math.max(Math.trunc(parsed), min), max);
}
function recordValue(value) {
	return typeof value === "object" && value !== null && !Array.isArray(value) ? value : null;
}
function textValue(value) {
	return typeof value === "string" ? value.trim() : "";
}
function compact(value, limit) {
	const collapsed = value.replace(/\s+/g, " ").trim();
	if (collapsed.length <= limit) return collapsed;
	return `${collapsed.slice(0, limit - 1)}…`;
}
function display(value, limit) {
	const text = textValue(value).replace(CONTROL, " ");
	return text ? compact(text, limit) : "";
}
function partValue(value) {
	const text = textValue(value);
	if (!text || text.length > MAX_PART || CONTROL.test(text)) return "";
	return text;
}
function parseProvenance(raw) {
	const source = raw ?? {};
	const kind = textValue(source.source_kind);
	if (kind && kind !== "terminal") return null;
	return {
		sourceKind: "terminal",
		provider: display(source.provider, 64),
		sourceId: display(source.source_id, 120),
		captureSource: display(source.capture_source, 160),
		startedAt: textValue(source.started_at),
		endedAt: textValue(source.ended_at)
	};
}
/** Request captured PTY history only; `source_kind` is never caller-controlled. */
function terminalHistorySearchRequest(input) {
	const query = (input.query ?? "").trim().slice(0, 512);
	const request = {
		op: "thread_search",
		source_kind: "terminal",
		offset: integer(input.offset ?? 0, 0, 0, 1e6),
		limit: integer(input.limit ?? 20, 20, 1, 200)
	};
	if (query) request.query = query;
	return request;
}
/**
* Parse a `thread_search` response into pinned terminal Turn hits. Hits
* without a real Thread, Version and Turn id are dropped instead of inventing
* an identity, and duplicate Turn identities are collapsed.
*/
function parseTerminalHistoryResponse(raw) {
	const source = recordValue(raw);
	const rawHits = source && Array.isArray(source.hits) ? source.hits : [];
	const hits = [];
	const seen = /* @__PURE__ */ new Set();
	for (const candidate of rawHits) {
		const object = recordValue(candidate);
		if (!object) continue;
		const threadId = partValue(object.thread_id);
		const versionId = partValue(object.version_id);
		const turnId = partValue(object.turn_id);
		if (!threadId || !versionId || !turnId) continue;
		const reference = turnReferenceAddress({
			threadId,
			versionId,
			turnId
		});
		if (!reference) continue;
		const provenance = parseProvenance(recordValue(object.provenance));
		if (!provenance) continue;
		const key = selectionKey(threadId, versionId, turnId);
		if (seen.has(key)) continue;
		seen.add(key);
		const threadTitle = display(object.thread_title, 160) || threadId;
		const rawSnippet = display(object.snippet, 260);
		const command = display(object.title, 200) || rawSnippet || threadTitle;
		const snippet = rawSnippet === command ? "" : rawSnippet;
		hits.push({
			key,
			reference,
			threadId,
			threadTitle,
			versionId,
			turnId,
			position: integer(object.position, 0, 0, 1e6),
			command,
			snippet: snippet === command ? "" : snippet,
			provenance
		});
	}
	const offset = integer(source?.offset, 0, 0, 1e6);
	const limit = integer(source?.limit, 20, 1, 200);
	const serverTotal = integer(source?.total, hits.length, 0, 1e9);
	return {
		query: display(source?.query, 512),
		total: Math.max(serverTotal, offset + hits.length),
		offset,
		limit,
		hits,
		hasMore: serverTotal > offset + hits.length
	};
}
/** Map one hit to the shared cross-Thread Turn selection identity. */
function terminalHistorySelection(hit) {
	return {
		key: hit.key,
		threadId: hit.threadId,
		threadTitle: hit.threadTitle,
		versionId: hit.versionId,
		turnId: hit.turnId,
		number: hit.position > 0 ? hit.position : void 0,
		preview: hit.command || hit.snippet || `Turn ${hit.turnId}`
	};
}
function terminalHistorySourceLabel(hit) {
	const parts = [];
	const provider = hit.provenance.provider;
	if (provider && provider !== "terminal") parts.push(provider);
	if (hit.provenance.sourceId) parts.push(hit.provenance.sourceId);
	if (parts.length === 0 && hit.provenance.captureSource) parts.push(hit.provenance.captureSource);
	return parts.join(" · ");
}
function terminalHistoryCapturedAt(hit) {
	return hit.provenance.startedAt || hit.provenance.endedAt;
}

//#endregion
//#region src/ui/empty-state.tsx
const __nsh_ht0$11 = template([
	"text",
	{ class: "text-[13px] font-medium text-ink" },
	"Retry"
]);
function EmptyState(props) {
	return (() => {
		const __nsh_hv0 = element("view");
		bindProp(__nsh_hv0, "class", () => cn("items-center justify-center gap-2 px-6 py-10", props.class));
		const __nsh_hv2 = element("view");
		prop(__nsh_hv2, "class", "max-w-sm items-center gap-1");
		const __nsh_hv3 = element("text");
		prop(__nsh_hv3, "class", "text-center text-[13px] font-medium text-ink");
		insert(__nsh_hv3, () => props.title);
		append(__nsh_hv2, __nsh_hv3);
		insert(__nsh_hv2, () => props.description ? (() => {
			const __nsh_hv4 = element("text");
			prop(__nsh_hv4, "class", "text-center text-[13px] leading-5 text-muted");
			insert(__nsh_hv4, () => props.description);
			return __nsh_hv4;
		})() : void 0);
		append(__nsh_hv0, __nsh_hv2);
		insert(__nsh_hv0, () => props.icon ? (() => {
			const __nsh_hv1 = element("view");
			prop(__nsh_hv1, "class", "h-9 w-9 items-center justify-center rounded-full bg-surface");
			insert(__nsh_hv1, component(Icon, {
				get name() {
					return props.icon;
				},
				size: 16,
				tone: "muted"
			}));
			return __nsh_hv1;
		})() : void 0, __nsh_hv2);
		insert(__nsh_hv0, () => props.action ? (() => {
			const __nsh_hv5 = element("view");
			prop(__nsh_hv5, "class", "mt-2");
			insert(__nsh_hv5, () => props.action);
			return __nsh_hv5;
		})() : void 0);
		return __nsh_hv0;
	})();
}
function Skeleton(props) {
	return (() => {
		const __nsh_hv8 = element("view");
		bindProp(__nsh_hv8, "class", () => cn("animate-pulse rounded-md bg-ink/10", props.class));
		bindProp(__nsh_hv8, "style", () => ({
			width: props.width,
			height: props.height
		}));
		return __nsh_hv8;
	})();
}
function ErrorState(props) {
	return (() => {
		const __nsh_hv9 = element("view");
		prop(__nsh_hv9, "class", "items-center justify-center gap-2 px-6 py-10");
		const __nsh_hv10 = element("view");
		prop(__nsh_hv10, "class", "h-9 w-9 items-center justify-center rounded-full bg-danger/10");
		insert(__nsh_hv10, component(Icon, {
			name: "TriangleAlert",
			size: 16,
			tone: "danger"
		}));
		const __nsh_hv11 = element("text");
		prop(__nsh_hv11, "class", "text-center text-[13px] font-medium text-ink");
		insert(__nsh_hv11, () => props.title ?? "Could not load this view");
		const __nsh_hv12 = element("text");
		prop(__nsh_hv12, "class", "max-w-md text-center text-[13px] leading-5 text-muted");
		insert(__nsh_hv12, () => props.message);
		append(__nsh_hv9, __nsh_hv10);
		append(__nsh_hv9, __nsh_hv11);
		append(__nsh_hv9, __nsh_hv12);
		insert(__nsh_hv9, () => props.onRetry ? (() => {
			const __nsh_hv13 = element("view");
			prop(__nsh_hv13, "class", "mt-2 h-7 flex-row items-center rounded-md border border-rule bg-card px-2.5 hover:bg-surface active:opacity-80");
			prop(__nsh_hv13, "accessibilityLabel", "Retry");
			bindProp(__nsh_hv13, "onPress", () => props.onRetry);
			const __nsh_hv14 = clone(__nsh_ht0$11);
			append(__nsh_hv13, __nsh_hv14);
			return __nsh_hv13;
		})() : void 0);
		return __nsh_hv9;
	})();
}

//#endregion
//#region src/screens/terminal-history.tsx
const __nsh_ht0$10 = template([
	"text",
	{ class: "text-[11px] font-medium" },
	"Open Thread"
]);
const __nsh_ht1$8 = template([
	"text",
	{ class: "text-[11px] font-medium" },
	"Send…"
]);
const __nsh_ht2$8 = template([
	"text",
	{ class: "text-[12px] font-medium" },
	"Search"
]);
const __nsh_ht3$8 = template([
	"text",
	{ class: "text-[11px] text-muted" },
	"Captured PTY history · select a command to quote its pinned Turn reference"
]);
const __nsh_ht4$8 = template(["view", { class: "flex-1" }]);
const __nsh_ht5$8 = template([
	"text",
	{ class: "text-[11px] font-medium" },
	"Send to current Thread"
]);
const __nsh_ht6$8 = template([
	"text",
	{ class: "text-[11px] font-medium" },
	"Another Thread…"
]);
const __nsh_ht7$7 = template([
	"text",
	{ class: "text-[11px] font-medium" },
	"Clear"
]);
const __nsh_ht8$6 = template([
	"text",
	{ class: "text-[11px] leading-4 text-muted" },
	"Pinned references only — nothing executes automatically. The destination Thread still previews and confirms before sending."
]);
const __nsh_ht9$6 = template([
	"text",
	{ class: "text-[11px] leading-4 text-warn" },
	"Selection spans multiple Threads; choose Another Thread."
]);
const __nsh_ht10$6 = template([
	"text",
	{ class: "text-[11px] font-medium" },
	"Retry"
]);
const __nsh_ht11$6 = template([
	"text",
	{ class: "text-[12px] font-medium" },
	"Clear search"
]);
const __nsh_ht12$6 = template([
	"text",
	{ class: "text-[13px] font-medium" },
	"Cancel"
]);
const __nsh_ht13$5 = template([
	"text",
	{ class: "text-[12px] font-medium text-ink" },
	"Current Thread"
]);
const __nsh_ht14$4 = template([
	"text",
	{ class: "text-[12px] font-medium text-ink" },
	"Another Thread"
]);
function shortError$6(error, fallback) {
	return errorTextOr(error, fallback).replace(/^Request failed \(\d+\):?\s*/, "");
}
function TerminalHitRow(props) {
	const hit = () => props.hit;
	const selected = () => isTurnSelected(hit().key);
	const source = () => terminalHistorySourceLabel(hit());
	const capturedAt = () => formatDateTime(terminalHistoryCapturedAt(hit()));
	return (() => {
		const __nsh_hv0 = element("view");
		bindProp(__nsh_hv0, "testID", () => `terminal-hit-${hit().turnId}`);
		bindProp(__nsh_hv0, "class", () => cn("gap-2 border-b border-rule px-4 py-3 last:border-b-0", selected() && "bg-selection/40"));
		const __nsh_hv1 = element("view");
		prop(__nsh_hv1, "class", "flex-row items-start gap-2.5");
		const __nsh_hv2 = element("view");
		bindProp(__nsh_hv2, "testID", () => `terminal-select-${hit().turnId}`);
		prop(__nsh_hv2, "role", "checkbox");
		bindProp(__nsh_hv2, "accessibilityLabel", () => selected() ? `Deselect command ${hit().command}` : `Select command ${hit().command}`);
		bindProp(__nsh_hv2, "accessibilityState", () => ({ checked: selected() }));
		prop(__nsh_hv2, "onPress", () => props.onToggle(hit()));
		bindProp(__nsh_hv2, "class", () => cn("mt-0.5 h-4 w-4 shrink-0 flex-row items-center justify-center rounded-sm border active:opacity-70", selected() ? "border-accent bg-accent" : "border-rule bg-card"));
		insert(__nsh_hv2, cond(() => selected(), () => component(Icon, {
			name: "Check",
			size: 11,
			tone: "accent-ink"
		})));
		const __nsh_hv3 = element("view");
		prop(__nsh_hv3, "class", "min-w-0 flex-1 gap-1.5");
		const __nsh_hv4 = element("view");
		prop(__nsh_hv4, "class", "flex-row items-center gap-2");
		const __nsh_hv5 = element("text");
		bindProp(__nsh_hv5, "testID", () => `terminal-command-${hit().turnId}`);
		prop(__nsh_hv5, "class", "min-w-0 flex-1 shrink truncate font-mono text-[12px] font-medium text-ink");
		insert(__nsh_hv5, () => hit().command);
		append(__nsh_hv4, __nsh_hv5);
		insert(__nsh_hv4, component(Icon, {
			name: "Terminal",
			size: 13,
			tone: "muted"
		}), __nsh_hv5);
		insert(__nsh_hv4, cond(() => hit().position > 0, () => (() => {
			const __nsh_hv6 = element("text");
			bindProp(__nsh_hv6, "testID", () => `terminal-position-${hit().turnId}`);
			prop(__nsh_hv6, "class", "shrink-0 font-mono text-[10px] text-muted");
			const __nsh_hv7 = text("#");
			append(__nsh_hv6, __nsh_hv7);
			insert(__nsh_hv6, () => hit().position);
			return __nsh_hv6;
		})()));
		const __nsh_hv10 = element("view");
		prop(__nsh_hv10, "class", "flex-row flex-wrap items-center gap-2");
		const __nsh_hv11 = element("text");
		bindProp(__nsh_hv11, "testID", () => `terminal-thread-${hit().turnId}`);
		prop(__nsh_hv11, "class", "min-w-0 shrink truncate text-[11px] text-muted");
		insert(__nsh_hv11, () => hit().threadTitle);
		append(__nsh_hv10, __nsh_hv11);
		insert(__nsh_hv10, component(Badge, {
			variant: "default",
			label: "terminal"
		}), __nsh_hv11);
		insert(__nsh_hv10, [cond(() => source().length > 0, () => (() => {
			const __nsh_hv12 = element("text");
			prop(__nsh_hv12, "class", "min-w-0 shrink truncate text-[11px] text-muted");
			insert(__nsh_hv12, () => source());
			return __nsh_hv12;
		})()), cond(() => capturedAt() !== "—", () => (() => {
			const __nsh_hv13 = element("text");
			prop(__nsh_hv13, "class", "shrink-0 text-[10px] tabular-nums text-muted");
			insert(__nsh_hv13, () => capturedAt());
			return __nsh_hv13;
		})())]);
		const __nsh_hv14 = element("view");
		prop(__nsh_hv14, "class", "flex-row flex-wrap items-center gap-2");
		const __nsh_hv15 = element("text");
		bindProp(__nsh_hv15, "testID", () => `terminal-ref-${hit().turnId}`);
		prop(__nsh_hv15, "class", "min-w-0 flex-1 shrink truncate font-mono text-[10px] text-muted");
		insert(__nsh_hv15, () => hit().reference);
		append(__nsh_hv14, __nsh_hv15);
		insert(__nsh_hv14, [component(Button$1, {
			variant: "ghost",
			size: "sm",
			get testID() {
				return `terminal-open-${hit().turnId}`;
			},
			get accessibilityLabel() {
				return `Open Thread ${hit().threadTitle}`;
			},
			onPress: () => props.onOpen(hit()),
			get children() {
				return [component(Icon, {
					name: "ArrowUpRight",
					size: 12,
					tone: "muted"
				}), clone(__nsh_ht0$10)];
			}
		}), component(Button$1, {
			variant: "outline",
			size: "sm",
			get testID() {
				return `terminal-send-${hit().turnId}`;
			},
			get accessibilityLabel() {
				return `Send command ${hit().command} to a Thread`;
			},
			onPress: () => props.onSend(hit()),
			get children() {
				return [component(Icon, {
					name: "Link2",
					size: 12,
					tone: "ink"
				}), clone(__nsh_ht1$8)];
			}
		})]);
		append(__nsh_hv3, __nsh_hv4);
		append(__nsh_hv3, __nsh_hv10);
		append(__nsh_hv3, __nsh_hv14);
		insert(__nsh_hv3, cond(() => hit().snippet.length > 0, () => (() => {
			const __nsh_hv8 = element("view");
			prop(__nsh_hv8, "class", "rounded-md border border-rule bg-surface px-2.5 py-1.5");
			const __nsh_hv9 = element("text");
			bindProp(__nsh_hv9, "testID", () => `terminal-snippet-${hit().turnId}`);
			prop(__nsh_hv9, "class", "font-mono text-[11px] leading-4 text-muted");
			insert(__nsh_hv9, () => hit().snippet);
			append(__nsh_hv8, __nsh_hv9);
			return __nsh_hv8;
		})()), __nsh_hv10);
		append(__nsh_hv1, __nsh_hv2);
		append(__nsh_hv1, __nsh_hv3);
		append(__nsh_hv0, __nsh_hv1);
		return __nsh_hv0;
	})();
}
function TerminalHistoryScreen() {
	const draftQuery = signal("");
	const query = signal("");
	const pageIndex = signal(1);
	const sendOpen = signal(false);
	const threadFilter = signal("");
	const searchSource = computed(() => `${query()}\u001f${pageIndex()}\u001f${threadRefreshVersion()}`);
	const pageResource = resource(searchSource, async () => {
		const offset = (pageIndex() - 1) * 20;
		const payload = await threadCall(terminalHistorySearchRequest({
			query: query(),
			offset,
			limit: 20
		}));
		return parseTerminalHistoryResponse(payload);
	});
	const page = computed(() => pageResource());
	const hits = computed(() => page()?.hits ?? []);
	const total = computed(() => page()?.total ?? 0);
	const pageOffset = computed(() => page()?.offset ?? (pageIndex() - 1) * 20);
	const totalPages = computed(() => Math.max(1, Math.ceil(total() / 20)));
	const displayedPage = computed(() => Math.floor(pageOffset() / 20) + 1);
	const pageStart = computed(() => hits().length === 0 ? 0 : pageOffset() + 1);
	const pageEnd = computed(() => pageOffset() + hits().length);
	const loading = computed(() => page() === void 0 && pageResource.error() === void 0);
	const failed = computed(() => pageResource.error() !== void 0 && page() === void 0);
	const staleError = computed(() => pageResource.error() !== void 0 && page() !== void 0);
	const busy = computed(() => pageResource.loading());
	const selection = computed(() => selectedTurns());
	const selectionCount = computed(() => selection().length);
	const selectionSummary = computed(() => selection().slice(0, 2).map((item) => item.preview).filter(Boolean).join(" · "));
	const selectionThreads = computed(() => {
		const map = /* @__PURE__ */ new Map();
		for (const item of selection()) {
			if (!item.threadId || map.has(item.threadId)) continue;
			map.set(item.threadId, item.threadTitle || item.threadId);
		}
		return [...map.entries()].map(([threadId, threadTitle]) => ({
			threadId,
			threadTitle
		}));
	});
	const currentThreadTarget = computed(() => {
		const threads = selectionThreads();
		return threads.length === 1 ? threads[0] ?? void 0 : void 0;
	});
	const pageAllSelected = computed(() => hits().length > 0 && hits().every((hit) => isTurnSelected(hit.key)));
	const threadsSource = computed(() => sendOpen() ? `${threadFilter()}\u001f${threadRefreshVersion()}` : void 0);
	const threadsResource = resource(threadsSource, async () => {
		const filter = threadFilter().trim();
		return ((await listThreads({
			query: filter || void 0,
			offset: 0,
			limit: 50
		})).threads ?? []).filter((thread) => !thread.deleted);
	});
	const candidateThreads = computed(() => {
		const current = currentThreadTarget()?.threadId ?? "";
		return (threadsResource() ?? []).filter((thread) => thread.id && thread.id !== current);
	});
	const subtitle = computed(() => {
		if (loading()) return "Loading captured history…";
		const activeQuery = query();
		if (activeQuery) return `${plural(total(), "match", "matches")} for “${activeQuery}”`;
		return `${plural(total(), "captured command")} · newest first`;
	});
	effect(() => {
		const pages = totalPages();
		if (page() !== void 0 && pageIndex() > pages) pageIndex.set(pages);
	});
	function refresh() {
		requestThreadRefresh();
	}
	function submitSearch() {
		const next = draftQuery().trim();
		const unchanged = next === query() && pageIndex() === 1;
		query.set(next);
		pageIndex.set(1);
		if (unchanged) pageResource.refetch();
	}
	function clearSearch() {
		draftQuery.set("");
		const unchanged = query() === "" && pageIndex() === 1;
		query.set("");
		pageIndex.set(1);
		if (unchanged) pageResource.refetch();
	}
	function goToPage(next) {
		const target = Math.min(Math.max(1, next), totalPages());
		if (target !== pageIndex()) pageIndex.set(target);
	}
	function toggleHit(hit) {
		toggleTurnSelection(terminalHistorySelection(hit));
	}
	function ensureSelected(hit) {
		if (!isTurnSelected(hit.key)) selectTurn(terminalHistorySelection(hit));
	}
	function togglePageSelection() {
		const items = hits();
		if (items.length === 0) return;
		if (pageAllSelected()) deselectTurns(items.map((hit) => hit.key));
		else selectTurns(items.map(terminalHistorySelection));
	}
	function openThread(threadId) {
		const id = threadId.trim();
		if (!id) return;
		sendOpen.set(false);
		navigate({
			name: "threads",
			threadId: id,
			tab: "workline"
		});
	}
	function handoffTo(threadId) {
		if (selectionCount() === 0) return;
		const target = threadId.trim();
		if (!target) return;
		if (!handoffSelectionTo(target)) return;
		openThread(target);
		toast.info("Pinned Turn references handed to the Thread composer — nothing runs automatically.");
	}
	function openSendDialog(hit) {
		if (hit) ensureSelected(hit);
		if (selectionCount() === 0) return;
		threadFilter.set("");
		sendOpen.set(true);
	}
	return (() => {
		const __nsh_hv16 = element("view");
		prop(__nsh_hv16, "class", "flex-1 min-h-0 min-w-0 flex-col bg-background");
		prop(__nsh_hv16, "testID", "terminal-history-screen");
		const __nsh_hv17 = element("view");
		prop(__nsh_hv17, "class", "shrink-0 gap-2 border-b border-rule bg-background px-4 py-3");
		const __nsh_hv18 = element("view");
		prop(__nsh_hv18, "class", "flex-row items-center gap-2");
		const __nsh_hv19 = element("view");
		prop(__nsh_hv19, "class", "relative min-w-0 flex-1");
		const __nsh_hv20 = element("view");
		prop(__nsh_hv20, "class", "pointer-events-none absolute left-2.5 top-0 h-8 flex-row items-center");
		insert(__nsh_hv20, component(Icon, {
			name: "Search",
			size: 14,
			tone: "muted"
		}));
		append(__nsh_hv19, __nsh_hv20);
		insert(__nsh_hv19, component(TextInput, {
			get value() {
				return draftQuery();
			},
			get onChange() {
				return draftQuery.set;
			},
			onSubmit: () => submitSearch(),
			placeholder: "Search captured commands and output",
			accessibilityLabel: "Search terminal history",
			testID: "terminal-history-search",
			class: "pl-8 pr-8"
		}), __nsh_hv20);
		insert(__nsh_hv19, cond(() => draftQuery().length > 0 || query().length > 0, () => (() => {
			const __nsh_hv21 = element("view");
			prop(__nsh_hv21, "class", "absolute right-1 top-0 h-8 flex-row items-center");
			insert(__nsh_hv21, component(IconButton, {
				icon: "X",
				label: "Clear search",
				testID: "terminal-history-search-clear",
				variant: "ghost",
				class: "h-7 w-7",
				onPress: clearSearch
			}));
			return __nsh_hv21;
		})()));
		append(__nsh_hv18, __nsh_hv19);
		insert(__nsh_hv18, component(Button$1, {
			variant: "outline",
			size: "sm",
			testID: "terminal-history-search-submit",
			onPress: submitSearch,
			get children() {
				return clone(__nsh_ht2$8);
			}
		}));
		const __nsh_hv22 = element("view");
		prop(__nsh_hv22, "class", "flex-row flex-wrap items-center gap-2");
		const __nsh_hv23 = clone(__nsh_ht3$8);
		const __nsh_hv24 = clone(__nsh_ht4$8);
		append(__nsh_hv22, __nsh_hv23);
		append(__nsh_hv22, __nsh_hv24);
		insert(__nsh_hv22, component(Icon, {
			name: "Terminal",
			size: 12,
			tone: "muted"
		}), __nsh_hv23);
		insert(__nsh_hv22, component(Button$1, {
			variant: "ghost",
			size: "sm",
			testID: "terminal-history-select-page",
			get disabled() {
				return hits().length === 0;
			},
			onPress: togglePageSelection,
			get children() {
				return (() => {
					const __nsh_hv25 = element("text");
					prop(__nsh_hv25, "class", "text-[11px] font-medium");
					insert(__nsh_hv25, () => pageAllSelected() ? "Clear page" : "Select page");
					return __nsh_hv25;
				})();
			}
		}));
		append(__nsh_hv17, __nsh_hv18);
		append(__nsh_hv17, __nsh_hv22);
		insert(__nsh_hv17, cond(() => selectionCount() > 0, () => (() => {
			const __nsh_hv26 = element("view");
			prop(__nsh_hv26, "testID", "terminal-history-selection");
			prop(__nsh_hv26, "class", "gap-2 rounded-md border border-rule bg-surface px-3 py-2");
			const __nsh_hv27 = element("view");
			prop(__nsh_hv27, "class", "flex-row flex-wrap items-center gap-2");
			const __nsh_hv28 = element("text");
			prop(__nsh_hv28, "testID", "terminal-history-selection-count");
			prop(__nsh_hv28, "class", "text-[12px] font-medium text-ink");
			const __nsh_hv29 = text(" selected");
			append(__nsh_hv28, __nsh_hv29);
			insert(__nsh_hv28, () => plural(selectionCount(), "Turn reference"), __nsh_hv29);
			const __nsh_hv30 = element("text");
			prop(__nsh_hv30, "class", "min-w-0 flex-1 shrink truncate text-[11px] text-muted");
			insert(__nsh_hv30, () => selectionSummary());
			append(__nsh_hv27, __nsh_hv28);
			append(__nsh_hv27, __nsh_hv30);
			insert(__nsh_hv27, component(Icon, {
				name: "Link2",
				size: 12,
				tone: "muted"
			}), __nsh_hv28);
			insert(__nsh_hv27, [
				component(Button$1, {
					variant: "primary",
					size: "sm",
					testID: "terminal-send-current",
					get disabled() {
						return !currentThreadTarget();
					},
					get accessibilityLabel() {
						return currentThreadTarget() ? `Send selection to current Thread ${currentThreadTarget()?.threadTitle ?? ""}` : "Send selection to current Thread";
					},
					onPress: () => handoffTo(currentThreadTarget()?.threadId ?? ""),
					get children() {
						return clone(__nsh_ht5$8);
					}
				}),
				component(Button$1, {
					variant: "outline",
					size: "sm",
					testID: "terminal-send-another",
					onPress: () => openSendDialog(),
					get children() {
						return clone(__nsh_ht6$8);
					}
				}),
				component(Button$1, {
					variant: "ghost",
					size: "sm",
					testID: "terminal-clear-selection",
					onPress: clearSelection,
					get children() {
						return clone(__nsh_ht7$7);
					}
				})
			]);
			const __nsh_hv31 = clone(__nsh_ht8$6);
			append(__nsh_hv26, __nsh_hv27);
			append(__nsh_hv26, __nsh_hv31);
			insert(__nsh_hv26, cond(() => !currentThreadTarget(), () => clone(__nsh_ht9$6)));
			return __nsh_hv26;
		})()));
		append(__nsh_hv16, __nsh_hv17);
		insert(__nsh_hv16, component(RouteToolbar, {
			title: "Terminal history",
			get subtitle() {
				return subtitle();
			},
			get actions() {
				return component(IconButton, {
					icon: "RefreshCw",
					label: "Refresh terminal history",
					testID: "terminal-history-refresh",
					class: "h-7 w-7",
					onPress: refresh
				});
			}
		}), __nsh_hv17);
		insert(__nsh_hv16, [component(ScrollArea, {
			class: "min-h-0 flex-1",
			contentClass: "gap-0",
			testID: "terminal-history-scroll",
			get children() {
				return [
					cond(() => loading(), () => (() => {
						const __nsh_hv32 = element("view");
						prop(__nsh_hv32, "testID", "terminal-history-loading");
						prop(__nsh_hv32, "class", "gap-2 p-4");
						insert(__nsh_hv32, [
							component(Skeleton, { class: "h-16 w-full" }),
							component(Skeleton, { class: "h-16 w-full" }),
							component(Skeleton, { class: "h-16 w-full" })
						]);
						return __nsh_hv32;
					})()),
					cond(() => failed(), () => component(ErrorState, {
						title: "Could not load terminal history",
						get message() {
							return shortError$6(pageResource.error(), "Could not load terminal history");
						},
						onRetry: refresh
					})),
					cond(() => staleError(), () => (() => {
						const __nsh_hv33 = element("view");
						prop(__nsh_hv33, "testID", "terminal-history-error");
						prop(__nsh_hv33, "class", "mx-4 mt-3 flex-row items-center gap-2 rounded-md border border-danger/30 bg-danger/10 px-3 py-2");
						const __nsh_hv34 = element("text");
						prop(__nsh_hv34, "class", "min-w-0 flex-1 shrink text-[12px] text-ink");
						insert(__nsh_hv34, () => shortError$6(pageResource.error(), "Could not refresh terminal history"));
						append(__nsh_hv33, __nsh_hv34);
						insert(__nsh_hv33, component(Icon, {
							name: "TriangleAlert",
							size: 13,
							tone: "danger"
						}), __nsh_hv34);
						insert(__nsh_hv33, component(Button$1, {
							variant: "outline",
							size: "sm",
							testID: "terminal-history-retry",
							onPress: refresh,
							get children() {
								return clone(__nsh_ht10$6);
							}
						}));
						return __nsh_hv33;
					})()),
					cond(() => page() !== void 0, () => [
						(() => {
							const __nsh_hv35 = element("view");
							prop(__nsh_hv35, "testID", "terminal-history-list");
							prop(__nsh_hv35, "role", "listbox");
							prop(__nsh_hv35, "accessibilityLabel", "Captured terminal history");
							insert(__nsh_hv35, each(() => hits(), (hit) => component(TerminalHitRow, {
								get hit() {
									return hit();
								},
								onToggle: toggleHit,
								onOpen: (target) => openThread(target.threadId),
								onSend: (target) => openSendDialog(target)
							}), (hit) => hit.reference));
							return __nsh_hv35;
						})(),
						cond(() => hits().length === 0, () => (() => {
							const __nsh_hv36 = element("view");
							prop(__nsh_hv36, "testID", "terminal-history-empty");
							insert(__nsh_hv36, component(EmptyState, {
								icon: "Terminal",
								get title() {
									return query() ? "No captured commands match" : "No terminal history yet";
								},
								get description() {
									return query() ? "Try a different search, or clear the query to browse newest commands." : "Captured PTY commands appear here once shell capture is installed and synced.";
								},
								get action() {
									return query() ? component(Button$1, {
										variant: "outline",
										size: "sm",
										testID: "terminal-history-empty-clear",
										onPress: clearSearch,
										get children() {
											return clone(__nsh_ht11$6);
										}
									}) : void 0;
								}
							}));
							return __nsh_hv36;
						})()),
						cond(() => hits().length > 0, () => (() => {
							const __nsh_hv37 = element("view");
							prop(__nsh_hv37, "class", "flex-row flex-wrap items-center justify-between gap-3 border-t border-rule px-4 py-2.5");
							const __nsh_hv38 = element("text");
							prop(__nsh_hv38, "testID", "terminal-history-range");
							prop(__nsh_hv38, "class", "text-[11px] tabular-nums text-muted");
							const __nsh_hv39 = text("Showing ");
							const __nsh_hv40 = text("–");
							const __nsh_hv41 = text(" of ");
							append(__nsh_hv38, __nsh_hv39);
							append(__nsh_hv38, __nsh_hv40);
							append(__nsh_hv38, __nsh_hv41);
							insert(__nsh_hv38, () => pageStart(), __nsh_hv40);
							insert(__nsh_hv38, () => pageEnd(), __nsh_hv41);
							insert(__nsh_hv38, [() => total(), () => query() ? ` for “${query()}”` : ""]);
							const __nsh_hv42 = element("view");
							prop(__nsh_hv42, "class", "flex-row items-center gap-1.5");
							const __nsh_hv43 = element("text");
							prop(__nsh_hv43, "testID", "terminal-history-page-info");
							prop(__nsh_hv43, "class", "text-[11px] tabular-nums text-muted");
							const __nsh_hv44 = text("Page ");
							const __nsh_hv45 = text(" of ");
							append(__nsh_hv43, __nsh_hv44);
							append(__nsh_hv43, __nsh_hv45);
							insert(__nsh_hv43, () => Math.min(displayedPage(), totalPages()), __nsh_hv45);
							insert(__nsh_hv43, () => totalPages());
							append(__nsh_hv42, __nsh_hv43);
							insert(__nsh_hv42, component(IconButton, {
								icon: "ChevronLeft",
								label: "Previous commands page",
								testID: "terminal-history-page-prev",
								class: "h-7 w-7",
								get disabled() {
									return busy() || displayedPage() <= 1;
								},
								onPress: () => goToPage(displayedPage() - 1)
							}), __nsh_hv43);
							insert(__nsh_hv42, component(IconButton, {
								icon: "ChevronRight",
								label: "Next commands page",
								testID: "terminal-history-page-next",
								class: "h-7 w-7",
								get disabled() {
									return busy() || displayedPage() >= totalPages();
								},
								onPress: () => goToPage(displayedPage() + 1)
							}));
							append(__nsh_hv37, __nsh_hv38);
							append(__nsh_hv37, __nsh_hv42);
							return __nsh_hv37;
						})())
					])
				];
			}
		}), component(Modal, {
			get open() {
				return sendOpen();
			},
			title: "Send Turn references to Thread",
			description: "Choose a destination Thread. The selected commands stay pinned by Thread, Version and Turn; nothing runs automatically — preview and confirm in the Thread composer.",
			onOpenChange: (open) => {
				if (!open) sendOpen.set(false);
			},
			get footer() {
				return component(Button$1, {
					variant: "outline",
					testID: "terminal-send-cancel",
					onPress: () => sendOpen.set(false),
					get children() {
						return clone(__nsh_ht12$6);
					}
				});
			},
			get children() {
				return (() => {
					const __nsh_hv46 = element("view");
					prop(__nsh_hv46, "class", "gap-3");
					const __nsh_hv47 = element("view");
					prop(__nsh_hv47, "testID", "terminal-send-selected");
					prop(__nsh_hv47, "class", "gap-1.5 rounded-md border border-rule bg-surface px-3 py-2");
					const __nsh_hv48 = element("text");
					prop(__nsh_hv48, "testID", "terminal-send-selected-count");
					prop(__nsh_hv48, "class", "text-[12px] font-medium text-ink");
					insert(__nsh_hv48, () => plural(selectionCount(), "pinned Turn reference"));
					append(__nsh_hv47, __nsh_hv48);
					insert(__nsh_hv47, component(ScrollArea, {
						class: "max-h-28",
						contentClass: "gap-1",
						get children() {
							return each(() => selection(), (item) => (() => {
								const __nsh_hv49 = element("view");
								prop(__nsh_hv49, "class", "gap-0.5 py-0.5");
								const __nsh_hv50 = element("text");
								prop(__nsh_hv50, "class", "min-w-0 truncate text-[11px] text-ink");
								insert(__nsh_hv50, () => item().preview);
								const __nsh_hv51 = element("text");
								prop(__nsh_hv51, "class", "min-w-0 truncate font-mono text-[10px] text-muted");
								insert(__nsh_hv51, () => turnReferenceAddress(item()) ?? item().key);
								append(__nsh_hv49, __nsh_hv50);
								append(__nsh_hv49, __nsh_hv51);
								return __nsh_hv49;
							})(), (item) => item.key);
						}
					}));
					const __nsh_hv58 = element("view");
					prop(__nsh_hv58, "class", "gap-1.5");
					const __nsh_hv59 = clone(__nsh_ht14$4);
					append(__nsh_hv58, __nsh_hv59);
					insert(__nsh_hv58, [
						component(TextInput, {
							get value() {
								return threadFilter();
							},
							get onChange() {
								return threadFilter.set;
							},
							placeholder: "Search Threads",
							accessibilityLabel: "Search destination Threads",
							testID: "terminal-send-thread-search"
						}),
						cond(() => threadsResource.loading() && threadsResource() === void 0, () => (() => {
							const __nsh_hv60 = element("view");
							prop(__nsh_hv60, "testID", "terminal-targets-loading");
							prop(__nsh_hv60, "class", "gap-1.5 py-1");
							insert(__nsh_hv60, [component(Skeleton, { class: "h-9 w-full" }), component(Skeleton, { class: "h-9 w-full" })]);
							return __nsh_hv60;
						})()),
						cond(() => threadsResource.error() !== void 0 && threadsResource() === void 0, () => (() => {
							const __nsh_hv61 = element("text");
							prop(__nsh_hv61, "testID", "terminal-targets-error");
							prop(__nsh_hv61, "class", "text-[12px] text-danger");
							insert(__nsh_hv61, () => shortError$6(threadsResource.error(), "Could not load Threads"));
							return __nsh_hv61;
						})()),
						cond(() => threadsResource() !== void 0, () => [component(ScrollArea, {
							class: "max-h-52 rounded-md border border-rule",
							contentClass: "gap-0",
							get children() {
								return each(() => candidateThreads(), (thread) => (() => {
									const __nsh_hv62 = element("view");
									bindProp(__nsh_hv62, "testID", () => `terminal-target-${thread().id}`);
									prop(__nsh_hv62, "role", "button");
									bindProp(__nsh_hv62, "accessibilityLabel", () => `Send selection to ${thread().title || thread().id}`);
									prop(__nsh_hv62, "onPress", () => handoffTo(thread().id));
									prop(__nsh_hv62, "class", "flex-row items-center gap-2 border-b border-rule/60 px-3 py-2 last:border-b-0 hover:bg-surface active:opacity-85");
									const __nsh_hv63 = element("view");
									prop(__nsh_hv63, "class", "min-w-0 flex-1 gap-0.5");
									const __nsh_hv64 = element("text");
									prop(__nsh_hv64, "class", "min-w-0 truncate text-[12px] font-medium text-ink");
									insert(__nsh_hv64, () => thread().title || "Untitled Thread");
									const __nsh_hv65 = element("text");
									prop(__nsh_hv65, "class", "min-w-0 truncate font-mono text-[10px] text-muted");
									const __nsh_hv66 = text(" ·");
									append(__nsh_hv65, __nsh_hv66);
									insert(__nsh_hv65, () => shortHash(thread().id, 10), __nsh_hv66);
									insert(__nsh_hv65, [" ", () => plural(thread().turn_count ?? 0, "Turn")]);
									append(__nsh_hv63, __nsh_hv64);
									append(__nsh_hv63, __nsh_hv65);
									append(__nsh_hv62, __nsh_hv63);
									insert(__nsh_hv62, component(Icon, {
										name: "Bot",
										size: 13,
										tone: "muted"
									}), __nsh_hv63);
									insert(__nsh_hv62, component(Icon, {
										name: "ChevronRight",
										size: 12,
										tone: "muted"
									}));
									return __nsh_hv62;
								})(), (thread) => thread.id);
							}
						}), cond(() => candidateThreads().length === 0, () => (() => {
							const __nsh_hv67 = element("text");
							prop(__nsh_hv67, "testID", "terminal-targets-empty");
							prop(__nsh_hv67, "class", "py-1 text-[11px] text-muted");
							insert(__nsh_hv67, () => threadFilter().trim() ? "No Threads match this search." : "No other Thread to send to yet.");
							return __nsh_hv67;
						})())])
					]);
					append(__nsh_hv46, __nsh_hv47);
					append(__nsh_hv46, __nsh_hv58);
					insert(__nsh_hv46, cond(() => currentThreadTarget() !== void 0, () => (() => {
						const __nsh_hv52 = element("view");
						prop(__nsh_hv52, "class", "gap-1");
						const __nsh_hv53 = clone(__nsh_ht13$5);
						const __nsh_hv54 = element("view");
						prop(__nsh_hv54, "testID", "terminal-target-current");
						prop(__nsh_hv54, "role", "button");
						bindProp(__nsh_hv54, "accessibilityLabel", () => `Send selection to current Thread ${currentThreadTarget()?.threadTitle ?? ""}`);
						prop(__nsh_hv54, "onPress", () => handoffTo(currentThreadTarget()?.threadId ?? ""));
						prop(__nsh_hv54, "class", "flex-row items-center gap-2 rounded-md border border-rule bg-card px-3 py-2 hover:bg-surface active:opacity-85");
						const __nsh_hv55 = element("view");
						prop(__nsh_hv55, "class", "min-w-0 flex-1 gap-0.5");
						const __nsh_hv56 = element("text");
						prop(__nsh_hv56, "class", "min-w-0 truncate text-[12px] font-medium text-ink");
						insert(__nsh_hv56, () => currentThreadTarget()?.threadTitle ?? "");
						const __nsh_hv57 = element("text");
						prop(__nsh_hv57, "class", "font-mono text-[10px] text-muted");
						insert(__nsh_hv57, () => shortHash(currentThreadTarget()?.threadId ?? "", 10));
						append(__nsh_hv55, __nsh_hv56);
						append(__nsh_hv55, __nsh_hv57);
						append(__nsh_hv54, __nsh_hv55);
						insert(__nsh_hv54, component(Icon, {
							name: "Terminal",
							size: 14,
							tone: "muted"
						}), __nsh_hv55);
						insert(__nsh_hv54, component(Icon, {
							name: "ChevronRight",
							size: 12,
							tone: "muted"
						}));
						append(__nsh_hv52, __nsh_hv53);
						append(__nsh_hv52, __nsh_hv54);
						return __nsh_hv52;
					})()), __nsh_hv58);
					return __nsh_hv46;
				})();
			}
		})]);
		return __nsh_hv16;
	})();
}

//#endregion
//#region src/console/controls.tsx
/** Tooltip bubble matching the native shell; use as a view's `tooltip` prop. */
function tooltipBubble(text, placement = "top") {
	return component(Tooltip, {
		placement,
		class: "rounded-md border border-rule bg-popover px-2 py-1 shadow-overlay",
		get children() {
			return (() => {
				const __nsh_hv0 = element("text");
				prop(__nsh_hv0, "class", "text-[11px] text-ink");
				insert(__nsh_hv0, text);
				return __nsh_hv0;
			})();
		}
	});
}
/** Masked single-line input wrapping the native Input (shared TextInput has no masked prop). */
function MaskedInput(props) {
	return (() => {
		const __nsh_hv1 = element("input");
		bindProp(__nsh_hv1, "value", () => props.value);
		prop(__nsh_hv1, "onChange", (event) => props.onChange(event.value));
		prop(__nsh_hv1, "masked", true);
		bindProp(__nsh_hv1, "placeholder", () => props.placeholder);
		bindProp(__nsh_hv1, "disabled", () => props.disabled);
		prop(__nsh_hv1, "autoCapitalize", "none");
		prop(__nsh_hv1, "autoCorrect", false);
		prop(__nsh_hv1, "autoComplete", "new-password");
		bindProp(__nsh_hv1, "testID", () => props.testID);
		bindProp(__nsh_hv1, "accessibilityLabel", () => props.accessibilityLabel);
		bindProp(__nsh_hv1, "class", () => cn("h-8 w-full min-w-0 rounded-md border border-rule bg-card px-2.5 text-[13px] text-ink placeholder:text-muted caret-accent focus:border-accent disabled:opacity-50", props.class));
		return __nsh_hv1;
	})();
}
/** Pressable checkbox row with accessible checked state. */
function CheckRow(props) {
	return (() => {
		const __nsh_hv2 = element("view");
		bindProp(__nsh_hv2, "testID", () => props.testID);
		prop(__nsh_hv2, "role", "checkbox");
		bindProp(__nsh_hv2, "accessibilityLabel", () => props.label);
		bindProp(__nsh_hv2, "accessibilityState", () => ({
			checked: props.checked,
			disabled: props.disabled
		}));
		bindProp(__nsh_hv2, "disabled", () => props.disabled);
		prop(__nsh_hv2, "onPress", () => {
			if (!props.disabled) props.onChange(!props.checked);
		});
		bindProp(__nsh_hv2, "class", () => cn("flex-row items-center gap-2 active:opacity-80", props.disabled && "opacity-50"));
		const __nsh_hv3 = element("view");
		bindProp(__nsh_hv3, "class", () => cn("h-4 w-4 shrink-0 flex-row items-center justify-center rounded-sm border transition-colors", props.checked ? "border-accent bg-accent" : "border-rule bg-card"));
		insert(__nsh_hv3, cond(() => props.checked, () => component(Icon, {
			name: "Check",
			size: 11,
			tone: "accent-ink"
		})));
		const __nsh_hv4 = element("text");
		prop(__nsh_hv4, "class", "text-[13px] text-ink");
		insert(__nsh_hv4, () => props.text ?? props.label);
		append(__nsh_hv2, __nsh_hv3);
		append(__nsh_hv2, __nsh_hv4);
		return __nsh_hv2;
	})();
}
/** Label + help + control row used by the Settings form. */
function FieldRow(props) {
	return (() => {
		const __nsh_hv5 = element("view");
		prop(__nsh_hv5, "class", "grid grid-cols-1 gap-1.5 border-b border-rule/70 py-3 last:border-b-0 sm:grid-cols-[180px_minmax(0,1fr)] sm:items-start sm:gap-4");
		const __nsh_hv6 = element("view");
		prop(__nsh_hv6, "class", "min-w-0");
		const __nsh_hv7 = element("text");
		prop(__nsh_hv7, "class", "text-[13px] font-medium leading-5 text-ink");
		insert(__nsh_hv7, () => props.label);
		append(__nsh_hv6, __nsh_hv7);
		insert(__nsh_hv6, ((__nsh_hw) => cond(__nsh_hw, () => {
			let __nsh_hl;
			return ((help) => (() => {
				const __nsh_hv8 = element("text");
				prop(__nsh_hv8, "class", "mt-0.5 text-[12px] leading-5 text-muted");
				insert(__nsh_hv8, () => help());
				return __nsh_hv8;
			})())(() => {
				const __nsh_hx = __nsh_hw();
				return __nsh_hx ? __nsh_hl = __nsh_hx : __nsh_hl;
			});
		}))(() => props.help));
		const __nsh_hv9 = element("view");
		prop(__nsh_hv9, "class", "min-w-0 w-full max-w-lg");
		insert(__nsh_hv9, () => props.children);
		append(__nsh_hv5, __nsh_hv6);
		append(__nsh_hv5, __nsh_hv9);
		return __nsh_hv5;
	})();
}
/** Read-only label/value detail row used by Cloud, Settings and Session details. */
function DetailRow(props) {
	return (() => {
		const __nsh_hv10 = element("view");
		bindProp(__nsh_hv10, "class", () => cn("grid grid-cols-[112px_minmax(0,1fr)] items-start gap-3 border-b border-rule/70 py-2.5 last:border-b-0 sm:grid-cols-[180px_minmax(0,1fr)]", props.class));
		const __nsh_hv11 = element("text");
		prop(__nsh_hv11, "class", "text-[12px] leading-5 text-muted");
		insert(__nsh_hv11, () => props.label);
		const __nsh_hv12 = element("text");
		prop(__nsh_hv12, "class", "min-w-0 font-mono text-[11px] leading-5 text-ink");
		insert(__nsh_hv12, () => props.value);
		append(__nsh_hv10, __nsh_hv11);
		append(__nsh_hv10, __nsh_hv12);
		return __nsh_hv10;
	})();
}

//#endregion
//#region src/app/thread-cache.ts
const MAX_SHOW_ENTRIES = 64;
const showCache = /* @__PURE__ */ new Map();
const versionsCache = /* @__PURE__ */ new Map();
function showKey(threadId, version, page) {
	return `${threadId}\u001f${version ?? "head"}\u001f${page}`;
}
function remember(cache, key, value) {
	if (cache.has(key)) cache.delete(key);
	cache.set(key, value);
	while (cache.size > MAX_SHOW_ENTRIES) {
		const oldest = cache.keys().next().value;
		if (oldest === void 0) break;
		cache.delete(oldest);
	}
}
function cachedThreadShow(threadId, version, page) {
	return showCache.get(showKey(threadId, version, page));
}
function cacheThreadShow(threadId, version, page, value) {
	remember(showCache, showKey(threadId, version, page), value);
}
function cachedThreadVersions(threadId) {
	return versionsCache.get(threadId);
}
function cacheThreadVersions(threadId, value) {
	remember(versionsCache, threadId, value);
}

//#endregion
//#region src/console/markdown.ts
const ESCAPABLE = /[\\`*_{}\[\]()#+\-.!|>~$]/;
const FENCE = /^ {0,3}(`{3,}|~{3,})(.*)$/;
const HEADING = /^ {0,3}(#{1,6})(?:[ \t]+(.*)|$)/;
const LIST_MARKER = /^(\s*)([-*+]|\d+[.)])\s+(.*)$/;
const BLOCKQUOTE = /^ {0,3}>/;
const HR = /^ {0,3}((\*\s*){3,}|(-\s*){3,}|(_\s*){3,})$/;
const SETEXT = /^ {0,3}(=+|-+)\s*$/;
function isEscaped(text, index) {
	let slashes = 0;
	for (let i = index - 1; i >= 0 && text[i] === "\\"; i -= 1) slashes += 1;
	return slashes % 2 === 1;
}
function isBlockStart(lines, index) {
	const line = lines[index];
	if (!line.trim()) return true;
	if (FENCE.test(line) || HEADING.test(line) || HR.test(line) || BLOCKQUOTE.test(line)) return true;
	if (LIST_MARKER.test(line)) return true;
	if (line.trim().startsWith("$$") || line.trim().startsWith("\\[")) return true;
	if (line.includes("|") && index + 1 < lines.length && isTableDelimiter(lines[index + 1])) return true;
	return false;
}
function splitTableRow(line) {
	let text = line.trim();
	if (text.startsWith("|")) text = text.slice(1);
	if (text.endsWith("|") && !isEscaped(text, text.length - 1)) text = text.slice(0, -1);
	const cells = [];
	let current = "";
	for (let i = 0; i < text.length; i += 1) {
		const char = text[i];
		if (char === "\\" && i + 1 < text.length) {
			current += char + text[i + 1];
			i += 1;
			continue;
		}
		if (char === "|" && !isEscaped(text, i)) {
			cells.push(current.trim());
			current = "";
			continue;
		}
		current += char;
	}
	cells.push(current.trim());
	return cells;
}
function isTableDelimiter(line) {
	if (!line.includes("|")) return false;
	const cells = splitTableRow(line);
	return cells.length > 0 && cells.every((cell) => /^:?-+:?$/.test(cell.trim()));
}
function tableAlignments(line, count) {
	const cells = splitTableRow(line);
	const out = [];
	for (let i = 0; i < count; i += 1) {
		const cell = (cells[i] ?? "").trim();
		const left = cell.startsWith(":");
		const right = cell.endsWith(":");
		out.push(left && right ? "center" : right ? "right" : left ? "left" : null);
	}
	return out;
}
function parseBlocks(lines) {
	const blocks = [];
	let i = 0;
	while (i < lines.length) {
		const line = lines[i];
		if (!line.trim()) {
			i += 1;
			continue;
		}
		const fence = FENCE.exec(line);
		if (fence) {
			const marker = fence[1];
			const char = marker[0];
			const length = marker.length;
			const lang = fence[2].trim().split(/\s+/)[0] ?? "";
			i += 1;
			const code = [];
			const closePattern = new RegExp(`^ {0,3}${char === "`" ? "`" : "~"}{${length},}\\s*$`);
			while (i < lines.length) {
				if (closePattern.test(lines[i])) {
					i += 1;
					break;
				}
				code.push(lines[i]);
				i += 1;
			}
			blocks.push({
				type: "code",
				lang,
				text: code.join("\n")
			});
			continue;
		}
		const trimmed = line.trim();
		if (trimmed.startsWith("$$")) {
			const rest = trimmed.slice(2);
			if (rest.endsWith("$$") && rest.length >= 2) {
				blocks.push({
					type: "math",
					text: rest.slice(0, -2).trim()
				});
				i += 1;
				continue;
			}
			const math = [];
			if (rest) math.push(rest);
			i += 1;
			while (i < lines.length) {
				const current = lines[i].trim();
				if (current.endsWith("$$")) {
					const before = current.slice(0, -2);
					if (before) math.push(before);
					i += 1;
					break;
				}
				math.push(lines[i]);
				i += 1;
			}
			blocks.push({
				type: "math",
				text: math.join("\n").trim()
			});
			continue;
		}
		if (trimmed.startsWith("\\[")) {
			const rest = trimmed.slice(2);
			if (rest.endsWith("\\]") && rest.length >= 2) {
				blocks.push({
					type: "math",
					text: rest.slice(0, -2).trim()
				});
				i += 1;
				continue;
			}
			const math = [];
			if (rest) math.push(rest);
			i += 1;
			while (i < lines.length) {
				const current = lines[i].trim();
				if (current.endsWith("\\]")) {
					const before = current.slice(0, -2);
					if (before) math.push(before);
					i += 1;
					break;
				}
				math.push(lines[i]);
				i += 1;
			}
			blocks.push({
				type: "math",
				text: math.join("\n").trim()
			});
			continue;
		}
		const heading = HEADING.exec(line);
		if (heading) {
			const text = (heading[2] ?? "").replace(/\s+#+\s*$/, "").trim();
			blocks.push({
				type: "heading",
				level: heading[1].length,
				children: inlineMarkdown(text)
			});
			i += 1;
			continue;
		}
		if (i + 1 < lines.length && SETEXT.test(lines[i + 1]) && !LIST_MARKER.test(line)) {
			const level = lines[i + 1].trim().startsWith("=") ? 1 : 2;
			blocks.push({
				type: "heading",
				level,
				children: inlineMarkdown(line.trim())
			});
			i += 2;
			continue;
		}
		if (HR.test(line)) {
			blocks.push({ type: "hr" });
			i += 1;
			continue;
		}
		if (BLOCKQUOTE.test(line)) {
			const inner = [];
			while (i < lines.length) {
				if (BLOCKQUOTE.test(lines[i])) {
					inner.push(lines[i].replace(/^ {0,3}> ?/, ""));
					i += 1;
					continue;
				}
				if (!lines[i].trim() && i + 1 < lines.length && BLOCKQUOTE.test(lines[i + 1])) {
					inner.push("");
					i += 1;
					continue;
				}
				break;
			}
			blocks.push({
				type: "blockquote",
				children: parseBlocks(inner)
			});
			continue;
		}
		const listMatch = LIST_MARKER.exec(line);
		if (listMatch) {
			const baseIndent = listMatch[1].length;
			const ordered = /\d/.test(listMatch[2]);
			const startMatch = /^(\d+)/.exec(listMatch[2]);
			const start = ordered && startMatch ? Number(startMatch[1]) || 1 : 1;
			const rawItems = [];
			let current = null;
			while (i < lines.length) {
				const currentLine = lines[i];
				if (!currentLine.trim()) {
					let next = i + 1;
					while (next < lines.length && !lines[next].trim()) next += 1;
					if (next < lines.length) {
						const nextMarker = LIST_MARKER.exec(lines[next]);
						const nextIndent = /^(\s*)/.exec(lines[next])?.[1].length ?? 0;
						if (nextIndent > baseIndent || nextMarker && nextIndent === baseIndent && Boolean(/\d/.test(nextMarker[2])) === ordered) {
							if (current) current.push("");
							i += 1;
							continue;
						}
					}
					break;
				}
				const marker = LIST_MARKER.exec(currentLine);
				if (marker) {
					const indent = marker[1].length;
					if (indent === baseIndent) {
						if (Boolean(/\d/.test(marker[2])) !== ordered) break;
						if (current) rawItems.push(current);
						current = [marker[3]];
						i += 1;
						continue;
					}
					if (indent > baseIndent && current) {
						current.push(currentLine.slice(Math.min(baseIndent, currentLine.length)));
						i += 1;
						continue;
					}
				}
				if (current) {
					const indent = /^(\s*)/.exec(currentLine)?.[1].length ?? 0;
					if (indent > baseIndent) {
						current.push(currentLine.slice(Math.min(baseIndent + 2, currentLine.length)));
						i += 1;
						continue;
					}
					if (indent === baseIndent && !marker) {
						current.push(currentLine);
						i += 1;
						continue;
					}
				}
				break;
			}
			if (current) rawItems.push(current);
			const items = rawItems.map((itemLines) => {
				const copy = [...itemLines];
				if (copy.length > 0) copy[0] = copy[0].replace(/^\[( |x|X)\]\s+/, (_match, mark) => mark.toLowerCase() === "x" ? "☑ " : "☐ ");
				return parseBlocks(copy);
			});
			blocks.push({
				type: "list",
				ordered,
				start,
				items
			});
			continue;
		}
		if (line.includes("|") && i + 1 < lines.length && isTableDelimiter(lines[i + 1])) {
			const header = splitTableRow(line);
			const align = tableAlignments(lines[i + 1], header.length);
			i += 2;
			const rows = [];
			while (i < lines.length && lines[i].trim() && lines[i].includes("|")) {
				const cells = splitTableRow(lines[i]);
				while (cells.length < header.length) cells.push("");
				rows.push(cells.slice(0, header.length).map(inlineMarkdown));
				i += 1;
			}
			blocks.push({
				type: "table",
				align,
				header: header.map(inlineMarkdown),
				rows
			});
			continue;
		}
		const paragraph = [line];
		i += 1;
		while (i < lines.length && !isBlockStart(lines, i)) {
			paragraph.push(lines[i]);
			i += 1;
		}
		blocks.push({
			type: "paragraph",
			children: inlineMarkdown(paragraph.join("\n"))
		});
	}
	return blocks;
}
function findDelimiter(text, marker, from) {
	let index = text.indexOf(marker, from);
	while (index !== -1) {
		if (!isEscaped(text, index)) {
			if (marker.length === 1 && (text[index - 1] === marker || text[index + 1] === marker)) {
				index = text.indexOf(marker, index + 1);
				continue;
			}
			return index;
		}
		index = text.indexOf(marker, index + 1);
	}
	return -1;
}
function findMathDollar(text, from) {
	for (let i = from; i < text.length; i += 1) {
		if (text[i] === "\n") return -1;
		if (text[i] === "$" && !isEscaped(text, i)) return i;
	}
	return -1;
}
function safeHref(raw) {
	let href = raw.trim();
	if (href.startsWith("<") && href.endsWith(">")) href = href.slice(1, -1);
	href = href.split(/\s+/)[0] ?? "";
	if (!href) return null;
	if (/^(?:https?:|mailto:|tel:)/i.test(href)) return href;
	if (href.startsWith("/") || href.startsWith("#")) return href;
	return null;
}
function parseLinkAt(text, start) {
	let index = start;
	const image = text[index] === "!" && text[index + 1] === "[";
	if (image) index += 1;
	if (text[index] !== "[") return null;
	index += 1;
	const labelStart = index;
	let depth = 1;
	while (index < text.length) {
		const char = text[index];
		if (char === "\\" && index + 1 < text.length) {
			index += 2;
			continue;
		}
		if (char === "[") depth += 1;
		if (char === "]") {
			depth -= 1;
			if (depth === 0) break;
		}
		index += 1;
	}
	if (index >= text.length || text[index] !== "]") return null;
	const label = text.slice(labelStart, index);
	index += 1;
	if (text[index] !== "(") return null;
	index += 1;
	const destStart = index;
	let parens = 1;
	while (index < text.length) {
		const char = text[index];
		if (char === "\\" && index + 1 < text.length) {
			index += 2;
			continue;
		}
		if (char === "(") parens += 1;
		if (char === ")") {
			parens -= 1;
			if (parens === 0) break;
		}
		index += 1;
	}
	if (index >= text.length || text[index] !== ")") return null;
	const rawDest = text.slice(destStart, index);
	const href = safeHref(rawDest);
	const next = index + 1;
	const children = image ? [{
		type: "text",
		text: label || "image"
	}] : inlineMarkdown(label);
	if (!href) return {
		node: {
			type: "text",
			text: `[${label}](${rawDest})`
		},
		next
	};
	return {
		node: {
			type: "link",
			href,
			children
		},
		next
	};
}
function parseInline(text) {
	const out = [];
	let buffer = "";
	const flush = () => {
		if (buffer) {
			out.push({
				type: "text",
				text: buffer
			});
			buffer = "";
		}
	};
	let i = 0;
	while (i < text.length) {
		const char = text[i];
		if (char === "\\") {
			if (text.startsWith("\\(", i)) {
				const close = text.indexOf("\\)", i + 2);
				if (close !== -1) {
					flush();
					out.push({
						type: "math",
						text: text.slice(i + 2, close)
					});
					i = close + 2;
					continue;
				}
			}
			if (text.startsWith("\\[", i)) {
				const close = text.indexOf("\\]", i + 2);
				if (close !== -1) {
					flush();
					out.push({
						type: "math",
						text: text.slice(i + 2, close),
						display: true
					});
					i = close + 2;
					continue;
				}
			}
			const next = text[i + 1];
			if (next === "\n") {
				flush();
				out.push({ type: "break" });
				i += 2;
				continue;
			}
			if (next && ESCAPABLE.test(next)) {
				buffer += next;
				i += 2;
				continue;
			}
		}
		if (char === "`") {
			let run = 1;
			while (text[i + run] === "`") run += 1;
			const marker = "`".repeat(run);
			const close = text.indexOf(marker, i + run);
			if (close !== -1) {
				flush();
				let code = text.slice(i + run, close).replace(/\n/g, " ");
				if (code.length >= 2 && code.startsWith(" ") && code.endsWith(" ") && code.trim()) code = code.slice(1, -1);
				out.push({
					type: "code",
					text: code
				});
				i = close + run;
				continue;
			}
			buffer += marker;
			i += run;
			continue;
		}
		if (char === "$") {
			if (text.startsWith("$$", i)) {
				const close = text.indexOf("$$", i + 2);
				if (close !== -1 && close > i + 2) {
					flush();
					out.push({
						type: "math",
						text: text.slice(i + 2, close).trim(),
						display: true
					});
					i = close + 2;
					continue;
				}
			} else if (!/\s/.test(text[i + 1] ?? "")) {
				const close = findMathDollar(text, i + 1);
				if (close !== -1 && close > i + 1 && !/\s/.test(text[close - 1])) {
					flush();
					out.push({
						type: "math",
						text: text.slice(i + 1, close)
					});
					i = close + 1;
					continue;
				}
			}
		}
		if (char === "!" && text[i + 1] === "[") {
			const link = parseLinkAt(text, i);
			if (link) {
				flush();
				out.push(link.node);
				i = link.next;
				continue;
			}
		}
		if (char === "[") {
			const link = parseLinkAt(text, i);
			if (link) {
				flush();
				out.push(link.node);
				i = link.next;
				continue;
			}
		}
		if (char === "<") {
			const match = /^<((?:https?:\/\/|mailto:)[^>\s]+)>/.exec(text.slice(i));
			if (match) {
				flush();
				out.push({
					type: "link",
					href: match[1],
					children: [{
						type: "text",
						text: match[1]
					}]
				});
				i += match[0].length;
				continue;
			}
		}
		if (text.startsWith("**", i) || text.startsWith("__", i)) {
			const close = findDelimiter(text, text.slice(i, i + 2), i + 2);
			if (close !== -1 && close > i + 2 && !/\s/.test(text[i + 2])) {
				flush();
				out.push({
					type: "strong",
					children: parseInline(text.slice(i + 2, close))
				});
				i = close + 2;
				continue;
			}
		}
		if (text.startsWith("~~", i)) {
			const close = findDelimiter(text, "~~", i + 2);
			if (close !== -1 && close > i + 2) {
				flush();
				out.push({
					type: "del",
					children: parseInline(text.slice(i + 2, close))
				});
				i = close + 2;
				continue;
			}
		}
		if (char === "*" || char === "_") {
			if (char === "_" && i > 0 && /[A-Za-z0-9]/.test(text[i - 1] ?? "")) {
				buffer += char;
				i += 1;
				continue;
			}
			if (i + 1 < text.length && !/\s/.test(text[i + 1])) {
				const close = findDelimiter(text, char, i + 1);
				if (close !== -1 && close > i + 1 && !/\s/.test(text[close - 1])) {
					flush();
					out.push({
						type: "em",
						children: parseInline(text.slice(i + 1, close))
					});
					i = close + 1;
					continue;
				}
			}
		}
		if (char === "\n") {
			if (buffer.endsWith("  ")) {
				buffer = buffer.slice(0, -2);
				flush();
				out.push({ type: "break" });
				i += 1;
				continue;
			}
			buffer += "\n";
			i += 1;
			continue;
		}
		buffer += char;
		i += 1;
	}
	flush();
	return out;
}
function inlineMarkdown(text) {
	return parseInline(text);
}
function parseMarkdown(source) {
	return parseBlocks(source.replace(/\r\n?/g, "\n").split("\n"));
}
const SYMBOLS = {
	alpha: "α",
	beta: "β",
	gamma: "γ",
	delta: "δ",
	epsilon: "ε",
	varepsilon: "ε",
	zeta: "ζ",
	eta: "η",
	theta: "θ",
	vartheta: "ϑ",
	iota: "ι",
	kappa: "κ",
	lambda: "λ",
	mu: "μ",
	nu: "ν",
	xi: "ξ",
	omicron: "ο",
	pi: "π",
	varpi: "ϖ",
	rho: "ρ",
	varrho: "ϱ",
	sigma: "σ",
	varsigma: "ς",
	tau: "τ",
	upsilon: "υ",
	phi: "φ",
	varphi: "φ",
	chi: "χ",
	psi: "ψ",
	omega: "ω",
	Gamma: "Γ",
	Delta: "Δ",
	Theta: "Θ",
	Lambda: "Λ",
	Xi: "Ξ",
	Pi: "Π",
	Sigma: "Σ",
	Upsilon: "Υ",
	Phi: "Φ",
	Psi: "Ψ",
	Omega: "Ω",
	cdot: "·",
	times: "×",
	div: "÷",
	pm: "±",
	mp: "∓",
	ast: "∗",
	star: "⋆",
	le: "≤",
	leq: "≤",
	ge: "≥",
	geq: "≥",
	neq: "≠",
	ne: "≠",
	approx: "≈",
	equiv: "≡",
	sim: "∼",
	simeq: "≃",
	cong: "≅",
	propto: "∝",
	ll: "≪",
	gg: "≫",
	infty: "∞",
	partial: "∂",
	nabla: "∇",
	sum: "∑",
	prod: "∏",
	int: "∫",
	oint: "∮",
	in: "∈",
	notin: "∉",
	ni: "∋",
	subset: "⊂",
	subseteq: "⊆",
	supset: "⊃",
	supseteq: "⊇",
	cup: "∪",
	cap: "∩",
	setminus: "∖",
	emptyset: "∅",
	varnothing: "∅",
	forall: "∀",
	exists: "∃",
	nexists: "∄",
	land: "∧",
	wedge: "∧",
	lor: "∨",
	vee: "∨",
	neg: "¬",
	lnot: "¬",
	implies: "⟹",
	iff: "⟺",
	to: "→",
	rightarrow: "→",
	leftarrow: "←",
	leftrightarrow: "↔",
	Rightarrow: "⇒",
	Leftarrow: "⇐",
	Leftrightarrow: "⇔",
	mapsto: "↦",
	uparrow: "↑",
	downarrow: "↓",
	ldots: "…",
	cdots: "⋯",
	dots: "…",
	vdots: "⋮",
	ddots: "⋱",
	angle: "∠",
	perp: "⊥",
	parallel: "∥",
	triangle: "△",
	square: "□",
	deg: "°",
	prime: "′",
	circ: "∘",
	hbar: "ℏ",
	ell: "ℓ",
	Re: "ℜ",
	Im: "ℑ",
	aleph: "ℵ",
	langle: "⟨",
	rangle: "⟩",
	lceil: "⌈",
	rceil: "⌉",
	lfloor: "⌊",
	rfloor: "⌋",
	lbrace: "{",
	rbrace: "}",
	vert: "|",
	Vert: "‖",
	mid: "|",
	backslash: "\\",
	therefore: "∴",
	because: "∵"
};
const FUNCTIONS = [
	"sin",
	"cos",
	"tan",
	"cot",
	"sec",
	"csc",
	"arcsin",
	"arccos",
	"arctan",
	"sinh",
	"cosh",
	"tanh",
	"log",
	"ln",
	"lg",
	"lim",
	"max",
	"min",
	"sup",
	"inf",
	"exp",
	"det",
	"gcd",
	"lcm",
	"mod",
	"bmod",
	"arg",
	"deg",
	"dim",
	"ker",
	"Pr",
	"rank",
	"tr"
];
const SUPERSCRIPT = {
	"0": "⁰",
	"1": "¹",
	"2": "²",
	"3": "³",
	"4": "⁴",
	"5": "⁵",
	"6": "⁶",
	"7": "⁷",
	"8": "⁸",
	"9": "⁹",
	"+": "⁺",
	"-": "⁻",
	"=": "⁼",
	"(": "⁽",
	")": "⁾",
	n: "ⁿ",
	i: "ⁱ",
	a: "ᵃ",
	b: "ᵇ",
	c: "ᶜ",
	d: "ᵈ",
	e: "ᵉ",
	f: "ᶠ",
	g: "ᵍ",
	h: "ʰ",
	j: "ʲ",
	k: "ᵏ",
	l: "ˡ",
	m: "ᵐ",
	o: "ᵒ",
	p: "ᵖ",
	r: "ʳ",
	s: "ˢ",
	t: "ᵗ",
	u: "ᵘ",
	v: "ᵛ",
	w: "ʷ",
	x: "ˣ",
	y: "ʸ",
	z: "ᶻ"
};
const SUBSCRIPT = {
	"0": "₀",
	"1": "₁",
	"2": "₂",
	"3": "₃",
	"4": "₄",
	"5": "₅",
	"6": "₆",
	"7": "₇",
	"8": "₈",
	"9": "₉",
	"+": "₊",
	"-": "₋",
	"=": "₌",
	"(": "₍",
	")": "₎",
	a: "ₐ",
	e: "ₑ",
	h: "ₕ",
	i: "ᵢ",
	j: "ⱼ",
	k: "ₖ",
	l: "ₗ",
	m: "ₘ",
	n: "ₙ",
	o: "ₒ",
	p: "ₚ",
	r: "ᵣ",
	s: "ₛ",
	t: "ₜ",
	u: "ᵤ",
	v: "ᵥ",
	x: "ₓ"
};
const BLACKBOARD = {
	A: "𝔸",
	B: "𝔹",
	C: "ℂ",
	D: "𝔻",
	E: "𝔼",
	F: "𝔽",
	G: "𝔾",
	H: "ℍ",
	I: "𝕀",
	J: "𝕁",
	K: "𝕂",
	L: "𝕃",
	M: "𝕄",
	N: "ℕ",
	O: "𝕆",
	P: "ℙ",
	Q: "ℚ",
	R: "ℝ",
	S: "𝕊",
	T: "𝕋",
	U: "𝕌",
	V: "𝕍",
	W: "𝕎",
	X: "𝕏",
	Y: "𝕐",
	Z: "ℤ"
};
function readGroup(tex, index) {
	let i = index;
	while (i < tex.length && /\s/.test(tex[i])) i += 1;
	if (tex[i] === "{") {
		let depth = 1;
		i += 1;
		const start = i;
		while (i < tex.length && depth > 0) {
			if (tex[i] === "\\" && i + 1 < tex.length) {
				i += 2;
				continue;
			}
			if (tex[i] === "{") depth += 1;
			else if (tex[i] === "}") depth -= 1;
			i += 1;
		}
		return {
			content: tex.slice(start, depth === 0 ? i - 1 : i),
			next: i
		};
	}
	if (i >= tex.length) return {
		content: "",
		next: i
	};
	if (tex[i] === "\\") {
		const match = /^\\[A-Za-z]+/.exec(tex.slice(i));
		if (match) return {
			content: match[0],
			next: i + match[0].length
		};
	}
	return {
		content: tex[i],
		next: i + 1
	};
}
function mapScript(content, table) {
	const mapped = [...content].map((char) => table[char] ?? null);
	if (mapped.every((item) => item !== null)) return mapped.join("");
	return "";
}
function parseMatrixEnv(name) {
	if (!/(matrix|array|cases|aligned|align)/.test(name)) return null;
	if (name.startsWith("p") || name === "cases" || name === "aligned" || name === "align") return {
		open: "(",
		close: ")"
	};
	if (name.startsWith("b")) return {
		open: "[",
		close: "]"
	};
	if (name.startsWith("v")) return {
		open: "|",
		close: "|"
	};
	if (name.startsWith("B")) return {
		open: "{",
		close: "}"
	};
	return {
		open: "",
		close: ""
	};
}
function mathToUnicode(tex) {
	let out = "";
	let i = 0;
	while (i < tex.length) {
		const char = tex[i];
		if (char === "\\") {
			const next = tex[i + 1];
			if (next === void 0) break;
			if (next === "\\") {
				out += "\n";
				i += 2;
				continue;
			}
			if (!/[A-Za-z]/.test(next)) {
				if (next === "," || next === ";" || next === ":" || next === " " || next === "!" || next === ">") {
					if (next === "," || next === ";" || next === ":" || next === " " || next === ">") out += " ";
					i += 2;
					continue;
				}
				if (next === "{" || next === "}" || next === "%" || next === "$" || next === "_" || next === "&" || next === "#") {
					out += next;
					i += 2;
					continue;
				}
				out += next;
				i += 2;
				continue;
			}
			const commandMatch = /^\\([A-Za-z]+)/.exec(tex.slice(i));
			const command = commandMatch ? commandMatch[1] : next;
			i += 1 + command.length;
			if (command === "frac" || command === "dfrac" || command === "tfrac") {
				const numerator = readGroup(tex, i);
				const denominator = readGroup(tex, numerator.next);
				i = denominator.next;
				const a = mathToUnicode(numerator.content);
				const b = mathToUnicode(denominator.content);
				out += a.length <= 1 && b.length <= 1 ? `${a}/${b}` : `(${a})/(${b})`;
				continue;
			}
			if (command === "sqrt") {
				let root = "";
				let cursor = i;
				while (cursor < tex.length && /\s/.test(tex[cursor])) cursor += 1;
				if (tex[cursor] === "[") {
					const end = tex.indexOf("]", cursor + 1);
					if (end !== -1) {
						root = mathToUnicode(tex.slice(cursor + 1, end));
						cursor = end + 1;
					}
				}
				const group = readGroup(tex, cursor);
				i = group.next;
				const body = mathToUnicode(group.content);
				out += `${root ? SUPERSCRIPT[root[0]] ?? root : ""}√${body.length <= 1 ? body : `(${body})`}`;
				continue;
			}
			if (command === "text" || command === "textrm" || command === "mathrm" || command === "mathbf" || command === "mathit" || command === "mathbb" || command === "mathcal" || command === "operatorname") {
				const group = readGroup(tex, i);
				i = group.next;
				if (command === "mathbb") out += [...group.content].map((letter) => BLACKBOARD[letter] ?? letter).join("");
				else if (command === "text" || command === "textrm" || command === "operatorname") out += group.content.replace(/\\ /g, " ");
				else out += mathToUnicode(group.content);
				continue;
			}
			if (command === "begin" || command === "end") {
				const env = readGroup(tex, i);
				i = env.next;
				const delimiters = parseMatrixEnv(env.content);
				if (delimiters) out += command === "begin" ? delimiters.open : delimiters.close;
				continue;
			}
			if (command === "left" || command === "right" || command === "big" || command === "Big" || command === "bigg" || command === "Bigg") {
				while (i < tex.length && /\s/.test(tex[i])) i += 1;
				if (tex[i] === ".") i += 1;
				else if (tex[i] === "\\") {
					const nextCommand = /^\\([A-Za-z]+)/.exec(tex.slice(i));
					if (nextCommand) {
						out += SYMBOLS[nextCommand[1]] ?? "";
						i += nextCommand[0].length;
					}
				} else if (i < tex.length) {
					out += tex[i];
					i += 1;
				}
				continue;
			}
			if (command === "quad" || command === "qquad") {
				out += "  ";
				continue;
			}
			if (FUNCTIONS.includes(command)) {
				out += command;
				continue;
			}
			if (SYMBOLS[command] !== void 0) {
				out += SYMBOLS[command];
				continue;
			}
			out += command;
			continue;
		}
		if (char === "^" || char === "_") {
			const group = readGroup(tex, i + 1);
			i = group.next;
			const content = mathToUnicode(group.content);
			const mapped = mapScript(content, char === "^" ? SUPERSCRIPT : SUBSCRIPT);
			if (mapped) out += mapped;
			else if (char === "^") out += content.length <= 1 ? `^${content}` : `^(${content})`;
			else out += content.length <= 1 ? `_${content}` : `_(${content})`;
			continue;
		}
		if (char === "{" || char === "}") {
			i += 1;
			continue;
		}
		if (char === "&") {
			out += "  ";
			i += 1;
			continue;
		}
		if (char === "~") {
			out += " ";
			i += 1;
			continue;
		}
		out += char;
		i += 1;
	}
	return out;
}

//#endregion
//#region src/ui/markdown.tsx
const __nsh_ht0$9 = template(["view", {
	class: "my-1 w-full bg-rule",
	style: { height: 1 }
}]);
function InlineNodes(props) {
	return each(() => props.nodes, (node) => component(InlineNode, { get node() {
		return node();
	} }), (node, index) => `${index}:${node.type}`);
}
function InlineNode(props) {
	switch (props.node.type) {
		case "text": return (() => {
			const __nsh_hv0 = element("text");
			insert(__nsh_hv0, () => props.node.text);
			return __nsh_hv0;
		})();
		case "strong": return (() => {
			const __nsh_hv1 = element("text");
			prop(__nsh_hv1, "class", "font-semibold text-ink");
			insert(__nsh_hv1, component(InlineNodes, { get nodes() {
				return props.node.children;
			} }));
			return __nsh_hv1;
		})();
		case "em": return (() => {
			const __nsh_hv2 = element("text");
			prop(__nsh_hv2, "style", { fontStyle: "italic" });
			insert(__nsh_hv2, component(InlineNodes, { get nodes() {
				return props.node.children;
			} }));
			return __nsh_hv2;
		})();
		case "del": return (() => {
			const __nsh_hv3 = element("text");
			prop(__nsh_hv3, "style", { textDecorationLine: "line-through" });
			insert(__nsh_hv3, component(InlineNodes, { get nodes() {
				return props.node.children;
			} }));
			return __nsh_hv3;
		})();
		case "code": return (() => {
			const __nsh_hv4 = element("text");
			prop(__nsh_hv4, "class", "rounded bg-surface px-1 font-mono text-[12px] text-ink");
			insert(__nsh_hv4, () => props.node.text);
			return __nsh_hv4;
		})();
		case "link": return component(Link, {
			get href() {
				return props.node.href;
			},
			openWith: "system",
			class: "text-ink underline",
			get children() {
				return component(InlineNodes, { get nodes() {
					return props.node.children;
				} });
			}
		});
		case "math": return (() => {
			const __nsh_hv5 = element("text");
			prop(__nsh_hv5, "class", "font-mono text-[12px] text-ink");
			insert(__nsh_hv5, () => mathToUnicode(props.node.text));
			return __nsh_hv5;
		})();
		case "break": return (() => {
			const __nsh_hv6 = element("text");
			insert(__nsh_hv6, "\n");
			return __nsh_hv6;
		})();
	}
}
function Blocks(props) {
	return each(() => props.blocks, (block) => component(BlockView, { get block() {
		return block();
	} }), (block, index) => `${index}:${block.type}`);
}
function headingClass(level) {
	switch (level) {
		case 1: return "text-[18px] font-semibold leading-6 text-ink";
		case 2: return "text-[16px] font-semibold leading-6 text-ink";
		case 3: return "text-[14px] font-semibold leading-5 text-ink";
		default: return "text-[13px] font-semibold leading-5 text-ink";
	}
}
function BlockView(props) {
	switch (props.block.type) {
		case "paragraph": return (() => {
			const __nsh_hv7 = element("text");
			prop(__nsh_hv7, "class", "text-[13px] leading-5 text-ink");
			insert(__nsh_hv7, component(InlineNodes, { get nodes() {
				return props.block.children;
			} }));
			return __nsh_hv7;
		})();
		case "heading": return (() => {
			const __nsh_hv8 = element("text");
			bindProp(__nsh_hv8, "class", () => headingClass(props.block.level));
			insert(__nsh_hv8, component(InlineNodes, { get nodes() {
				return props.block.children;
			} }));
			return __nsh_hv8;
		})();
		case "math": return (() => {
			const __nsh_hv9 = element("view");
			prop(__nsh_hv9, "class", "items-center gap-1 rounded-md border border-rule bg-surface px-3 py-2");
			const __nsh_hv10 = element("text");
			prop(__nsh_hv10, "class", "text-center font-mono text-[13px] leading-6 text-ink");
			insert(__nsh_hv10, () => mathToUnicode(props.block.text));
			append(__nsh_hv9, __nsh_hv10);
			return __nsh_hv9;
		})();
		case "code": return (() => {
			const __nsh_hv11 = element("view");
			prop(__nsh_hv11, "class", "gap-1 rounded-md border border-rule bg-surface px-2.5 py-2");
			const __nsh_hv13 = element("text");
			prop(__nsh_hv13, "class", "font-mono text-[11px] leading-4 text-ink");
			insert(__nsh_hv13, () => props.block.text);
			append(__nsh_hv11, __nsh_hv13);
			insert(__nsh_hv11, cond(() => props.block.lang.length > 0, () => (() => {
				const __nsh_hv12 = element("text");
				prop(__nsh_hv12, "class", "font-mono text-[10px] uppercase tracking-[0.08em] text-muted");
				insert(__nsh_hv12, () => props.block.lang);
				return __nsh_hv12;
			})()), __nsh_hv13);
			return __nsh_hv11;
		})();
		case "blockquote": return (() => {
			const __nsh_hv14 = element("view");
			prop(__nsh_hv14, "class", "gap-1 border-l-2 border-rule pl-3");
			insert(__nsh_hv14, component(Blocks, { get blocks() {
				return props.block.children;
			} }));
			return __nsh_hv14;
		})();
		case "list": return (() => {
			const __nsh_hv15 = element("view");
			prop(__nsh_hv15, "class", "gap-1");
			insert(__nsh_hv15, each(() => props.block.items, (item, index) => (() => {
				const __nsh_hv16 = element("view");
				prop(__nsh_hv16, "class", "flex-row items-start gap-2");
				const __nsh_hv17 = element("text");
				prop(__nsh_hv17, "class", "mt-0.5 w-5 shrink-0 text-right font-mono text-[11px] text-muted");
				insert(__nsh_hv17, () => props.block.type === "list" && props.block.ordered ? `${props.block.start + index()}.` : "•");
				const __nsh_hv18 = element("view");
				prop(__nsh_hv18, "class", "min-w-0 flex-1 gap-1");
				insert(__nsh_hv18, component(Blocks, { get blocks() {
					return item();
				} }));
				append(__nsh_hv16, __nsh_hv17);
				append(__nsh_hv16, __nsh_hv18);
				return __nsh_hv16;
			})(), "index"));
			return __nsh_hv15;
		})();
		case "hr": return clone(__nsh_ht0$9);
		case "table": return (() => {
			const __nsh_hv19 = element("view");
			prop(__nsh_hv19, "class", "rounded-md border border-rule");
			const __nsh_hv20 = element("view");
			prop(__nsh_hv20, "class", "flex-row bg-surface");
			insert(__nsh_hv20, each(() => props.block.header, (cell, index) => {
				const align = () => props.block.type === "table" ? props.block.align[index()] ?? null : null;
				return (() => {
					const __nsh_hv21 = element("view");
					prop(__nsh_hv21, "class", "min-w-0 flex-1 border-r border-rule/60 px-2 py-1.5 last:border-r-0");
					const __nsh_hv22 = element("text");
					prop(__nsh_hv22, "class", "text-[12px] font-semibold leading-4 text-ink");
					bindProp(__nsh_hv22, "style", () => ({ textAlign: align() ?? "left" }));
					insert(__nsh_hv22, component(InlineNodes, { get nodes() {
						return cell();
					} }));
					append(__nsh_hv21, __nsh_hv22);
					return __nsh_hv21;
				})();
			}, "index"));
			append(__nsh_hv19, __nsh_hv20);
			insert(__nsh_hv19, each(() => props.block.rows, (row) => (() => {
				const __nsh_hv23 = element("view");
				prop(__nsh_hv23, "class", "flex-row border-t border-rule");
				insert(__nsh_hv23, each(() => row(), (cell, cellIndex) => {
					const align = () => props.block.type === "table" ? props.block.align[cellIndex()] ?? null : null;
					return (() => {
						const __nsh_hv24 = element("view");
						prop(__nsh_hv24, "class", "min-w-0 flex-1 border-r border-rule/60 px-2 py-1.5 last:border-r-0");
						const __nsh_hv25 = element("text");
						prop(__nsh_hv25, "class", "text-[12px] leading-4 text-ink");
						bindProp(__nsh_hv25, "style", () => ({ textAlign: align() ?? "left" }));
						insert(__nsh_hv25, component(InlineNodes, { get nodes() {
							return cell();
						} }));
						append(__nsh_hv24, __nsh_hv25);
						return __nsh_hv24;
					})();
				}, "index"));
				return __nsh_hv23;
			})(), "index"));
			return __nsh_hv19;
		})();
	}
}
/** Renders Markdown blocks with inline math converted to Unicode. */
function MarkdownView(props) {
	const blocks = computed(() => parseMarkdown(props.text));
	return (() => {
		const __nsh_hv26 = element("view");
		bindProp(__nsh_hv26, "class", () => cn("gap-2", props.class));
		bindProp(__nsh_hv26, "testID", () => props.testID);
		insert(__nsh_hv26, component(Blocks, { get blocks() {
			return blocks();
		} }));
		return __nsh_hv26;
	})();
}

//#endregion
//#region src/ui/tabs.tsx
/** Compact pill-tab control for workbench subviews and filters. */
function Segmented(props) {
	return component(Tabs, {
		orientation: "horizontal",
		get accessibilityLabel() {
			return props.accessibilityLabel;
		},
		indicatorClass: "inset-y-1 rounded-sm bg-card shadow-sm",
		get class() {
			return cn("shrink-0 flex-row rounded-md border border-rule bg-surface p-1", props.class);
		},
		get children() {
			return each(() => props.items, (item) => component(Tab, {
				get selected() {
					return item().value === props.value;
				},
				get disabled() {
					return item().disabled;
				},
				onPress: () => props.onChange(item().value),
				class: "h-7 items-center justify-center rounded-sm px-2.5 text-[13px] font-medium text-muted selected:text-ink disabled:opacity-50",
				get children() {
					return (() => {
						const __nsh_hv1 = element("text");
						prop(__nsh_hv1, "class", "text-[13px] font-medium");
						insert(__nsh_hv1, () => item().label);
						return __nsh_hv1;
					})();
				}
			}), (item) => item.value);
		}
	});
}

//#endregion
//#region src/screens/agent-connect.tsx
const __nsh_ht0$8 = template([
	"text",
	{ class: "text-[12px] font-medium" },
	"Refresh"
]);
const __nsh_ht1$7 = template([
	"text",
	{ class: "text-[12px] font-medium" },
	"Custom ACP command"
]);
const __nsh_ht2$7 = template(["view", { class: "flex-1" }]);
const __nsh_ht3$7 = template([
	"text",
	{ class: "text-[12px] font-medium" },
	"Close"
]);
const __nsh_ht4$7 = template([
	"view",
	{ class: "gap-1.5 py-3" },
	[
		"text",
		{ class: "text-[12px] text-muted" },
		"Checking installed agents…"
	]
]);
const __nsh_ht5$7 = template([
	"text",
	{ class: "text-[12px] leading-5 text-muted" },
	"No supported local agents were discovered. Use Custom ACP command if your agent is installed elsewhere."
]);
const __nsh_ht6$7 = template([
	"text",
	{ class: "text-[10px] leading-4 text-muted" },
	"Your CLI will still ask for sign-in if required."
]);
const __nsh_ht7$6 = template([
	"text",
	{ class: "text-[10px] leading-4 text-muted" },
	"Connecting saves a local execution profile only; it carries no API keys, tokens, or execution consent."
]);
function shortError$5(error, fallback) {
	return errorTextOr(error, fallback).replace(/^Request failed \(\d+\):\s*/, "");
}
function statusLabel(status) {
	switch (status) {
		case "ready": return "Ready";
		case "sign_in": return "Sign in first";
		case "needs_adapter": return "Needs ACP adapter";
		case "not_installed": return "Not installed";
		default: return status;
	}
}
function statusVariant(status) {
	if (status === "ready") return "verified";
	if (status === "sign_in" || status === "needs_adapter") return "warning";
	return "default";
}
function sourceLabel(source) {
	switch (source) {
		case "native": return "Native ACP";
		case "adapter": return "ACP adapter";
		case "bunx": return "via bunx";
		case "npx": return "via npx";
		default: return "";
	}
}
function authLabel(auth) {
	switch (auth) {
		case "signed_in": return "Signed in";
		case "signed_out": return "Signed out";
		default: return "";
	}
}
/**
* T3-style provider onboarding: discover real local coding agents, show
* non-interactive sign-in/adaptor state, and connect one in a single choice.
*/
function AgentConnectModal(props) {
	const agents = signal([]);
	const loading = signal(false);
	const busyId = signal("");
	const error = signal("");
	const reload = signal(0);
	let epoch = 0;
	effect(() => {
		if (!props.open) return;
		reload();
		const current = ++epoch;
		untracked(() => {
			loading.set(true);
			error.set("");
		});
		(async () => {
			try {
				const catalog = await getAgentCatalog();
				if (current !== epoch) return;
				untracked(() => {
					agents.set(Array.isArray(catalog.agents) ? catalog.agents : []);
					loading.set(false);
				});
			} catch (caught) {
				if (current !== epoch) return;
				untracked(() => {
					error.set(shortError$5(caught, "Could not inspect installed agents"));
					loading.set(false);
				});
			}
		})();
		return () => {
			epoch += 1;
		};
	});
	async function connect(agent) {
		if (busyId() || agent.command.length === 0) return;
		busyId.set(agent.id);
		error.set("");
		try {
			await props.onConnect(agent);
		} catch (caught) {
			error.set(shortError$5(caught, `Could not connect ${agent.name}`));
		} finally {
			busyId.set("");
		}
	}
	return component(Modal, {
		get open() {
			return props.open;
		},
		title: "Connect an agent",
		description: "Pick a coding agent installed on this computer. sivtr uses your existing CLI sign-in and never stores credentials.",
		onOpenChange: (open) => {
			if (!open) props.onClose();
		},
		get footer() {
			return (() => {
				const __nsh_hv0 = element("view");
				prop(__nsh_hv0, "class", "flex-row flex-wrap items-center gap-2");
				const __nsh_hv1 = clone(__nsh_ht2$7);
				append(__nsh_hv0, __nsh_hv1);
				insert(__nsh_hv0, [component(Button$1, {
					variant: "ghost",
					size: "sm",
					testID: "agent-catalog-refresh",
					get disabled() {
						return loading();
					},
					get busy() {
						return loading();
					},
					onPress: () => reload.update((value) => value + 1),
					get children() {
						return [component(Icon, {
							name: "RefreshCw",
							size: 11,
							tone: "ink"
						}), clone(__nsh_ht0$8)];
					}
				}), component(Button$1, {
					variant: "ghost",
					size: "sm",
					testID: "agent-connect-advanced",
					get onPress() {
						return props.onAdvanced;
					},
					get children() {
						return [component(Icon, {
							name: "Settings2",
							size: 11,
							tone: "ink"
						}), clone(__nsh_ht1$7)];
					}
				})], __nsh_hv1);
				insert(__nsh_hv0, component(Button$1, {
					variant: "outline",
					size: "sm",
					testID: "agent-connect-close",
					get onPress() {
						return props.onClose;
					},
					get children() {
						return clone(__nsh_ht3$7);
					}
				}));
				return __nsh_hv0;
			})();
		},
		get children() {
			return (() => {
				const __nsh_hv2 = element("view");
				prop(__nsh_hv2, "testID", "agent-connect-modal");
				prop(__nsh_hv2, "class", "gap-2");
				const __nsh_hv18 = clone(__nsh_ht7$6);
				append(__nsh_hv2, __nsh_hv18);
				insert(__nsh_hv2, [
					cond(() => error().length > 0, () => (() => {
						const __nsh_hv3 = element("text");
						prop(__nsh_hv3, "testID", "agent-connect-error");
						prop(__nsh_hv3, "class", "rounded-md border border-danger/30 bg-danger/10 px-2.5 py-1.5 text-[11px] leading-4 text-danger");
						insert(__nsh_hv3, () => error());
						return __nsh_hv3;
					})()),
					cond(() => loading() && agents().length === 0, () => clone(__nsh_ht4$7)),
					cond(() => !loading() && agents().length === 0 && error().length === 0, () => clone(__nsh_ht5$7)),
					component(ScrollArea, {
						class: "max-h-[360px]",
						contentClass: "gap-2 pr-1",
						get children() {
							return (() => {
								const __nsh_hv4 = element("view");
								prop(__nsh_hv4, "class", "gap-2");
								insert(__nsh_hv4, each(() => agents(), (agent) => {
									const connected = () => props.currentProvider === agent().provider && props.currentCommand.trim().length > 0;
									const usable = () => agent().command.length > 0;
									const note = () => authLabel(agent().auth);
									return (() => {
										const __nsh_hv5 = element("view");
										bindProp(__nsh_hv5, "testID", () => `agent-card-${agent().id}`);
										bindProp(__nsh_hv5, "class", () => cn("gap-2 rounded-lg border bg-card px-3 py-2.5", connected() ? "border-verified/40" : "border-rule"));
										const __nsh_hv6 = element("view");
										prop(__nsh_hv6, "class", "min-w-0 flex-row items-start gap-2");
										const __nsh_hv7 = element("view");
										prop(__nsh_hv7, "class", "mt-0.5 h-7 w-7 shrink-0 flex-row items-center justify-center rounded-md border border-rule bg-surface");
										insert(__nsh_hv7, component(Icon, {
											name: "Bot",
											size: 14,
											tone: "ink"
										}));
										const __nsh_hv8 = element("view");
										prop(__nsh_hv8, "class", "min-w-0 flex-1 gap-0.5");
										const __nsh_hv9 = element("view");
										prop(__nsh_hv9, "class", "flex-row flex-wrap items-center gap-1.5");
										const __nsh_hv10 = element("text");
										prop(__nsh_hv10, "class", "text-[13px] font-semibold text-ink");
										insert(__nsh_hv10, () => agent().name);
										append(__nsh_hv9, __nsh_hv10);
										insert(__nsh_hv9, [
											component(Badge, {
												get variant() {
													return statusVariant(agent().status);
												},
												get label() {
													return statusLabel(agent().status);
												}
											}),
											cond(() => note().length > 0, () => component(Badge, {
												get variant() {
													return agent().auth === "signed_in" ? "verified" : "default";
												},
												get label() {
													return note();
												}
											})),
											cond(() => connected(), () => component(Badge, {
												variant: "verified",
												label: "Selected"
											}))
										]);
										const __nsh_hv11 = element("text");
										prop(__nsh_hv11, "class", "text-[11px] leading-4 text-muted");
										insert(__nsh_hv11, () => agent().description);
										const __nsh_hv12 = element("view");
										prop(__nsh_hv12, "class", "flex-row flex-wrap items-center gap-1.5");
										insert(__nsh_hv12, [cond(() => sourceLabel(agent().source).length > 0, () => (() => {
											const __nsh_hv13 = element("text");
											prop(__nsh_hv13, "class", "font-mono text-[10px] text-muted");
											insert(__nsh_hv13, () => sourceLabel(agent().source));
											return __nsh_hv13;
										})()), cond(() => usable(), () => (() => {
											const __nsh_hv14 = element("text");
											bindProp(__nsh_hv14, "testID", () => `agent-command-${agent().id}`);
											prop(__nsh_hv14, "class", "min-w-0 flex-1 truncate font-mono text-[10px] text-muted");
											insert(__nsh_hv14, () => agent().command.join(" "));
											return __nsh_hv14;
										})())]);
										append(__nsh_hv8, __nsh_hv9);
										append(__nsh_hv8, __nsh_hv11);
										append(__nsh_hv8, __nsh_hv12);
										insert(__nsh_hv8, cond(() => (agent().hint ?? "").length > 0, () => (() => {
											const __nsh_hv15 = element("text");
											bindProp(__nsh_hv15, "testID", () => `agent-hint-${agent().id}`);
											prop(__nsh_hv15, "class", "text-[10px] leading-4 text-warn");
											insert(__nsh_hv15, () => agent().hint);
											return __nsh_hv15;
										})()));
										append(__nsh_hv6, __nsh_hv7);
										append(__nsh_hv6, __nsh_hv8);
										const __nsh_hv16 = element("view");
										prop(__nsh_hv16, "class", "flex-row flex-wrap items-center gap-2");
										insert(__nsh_hv16, [component(Button$1, {
											get variant() {
												return connected() ? "outline" : "primary";
											},
											size: "sm",
											get testID() {
												return `connect-agent-${agent().id}`;
											},
											get disabled() {
												return !usable() || busyId().length > 0;
											},
											get busy() {
												return busyId() === agent().id;
											},
											onPress: () => {
												connect(agent());
											},
											get children() {
												return [component(Icon, {
													get name() {
														return agent().status === "sign_in" ? "KeyRound" : "Play";
													},
													size: 11,
													get tone() {
														return connected() || !usable() ? "ink" : "accent-ink";
													}
												}), (() => {
													const __nsh_hv17 = element("text");
													prop(__nsh_hv17, "class", "text-[12px] font-medium");
													insert(__nsh_hv17, () => connected() ? "Reconnect" : agent().status === "sign_in" ? "Use anyway" : "Connect");
													return __nsh_hv17;
												})()];
											}
										}), cond(() => agent().status === "sign_in", () => clone(__nsh_ht6$7))]);
										append(__nsh_hv5, __nsh_hv6);
										append(__nsh_hv5, __nsh_hv16);
										return __nsh_hv5;
									})();
								}, (agent) => agent.id));
								return __nsh_hv4;
							})();
						}
					})
				], __nsh_hv18);
				return __nsh_hv2;
			})();
		}
	});
}

//#endregion
//#region src/screens/room-composer.tsx
const __nsh_ht0$7 = template([
	"text",
	{ class: "text-[11px] font-medium" },
	"Agent"
]);
const __nsh_ht1$6 = template([
	"text",
	{ class: "text-[11px] font-medium" },
	"Terminal"
]);
const __nsh_ht2$6 = template(["view", { class: "flex-1" }]);
const __nsh_ht3$6 = template([
	"text",
	{ class: "text-[11px] font-semibold text-ink" },
	"No agent Run yet"
]);
const __nsh_ht4$6 = template([
	"text",
	{ class: "text-[10px] text-muted" },
	"Continuing starts a new agent session seeded from explicit Turns."
]);
const __nsh_ht5$6 = template([
	"text",
	{ class: "text-[11px] font-semibold text-ink" },
	"Agent Run"
]);
const __nsh_ht6$6 = template([
	"text",
	{ class: "text-[10px] text-muted" },
	"Participant"
]);
const __nsh_ht7$5 = template([
	"text",
	{ class: "text-[10px] text-muted" },
	"Node target"
]);
const __nsh_ht8$5 = template([
	"text",
	{ class: "text-[10px] text-muted" },
	"Provider"
]);
const __nsh_ht9$5 = template([
	"text",
	{ class: "text-[10px] text-muted" },
	"Absolute cwd"
]);
const __nsh_ht10$5 = template([
	"text",
	{ class: "text-[10px] text-muted" },
	"ACP agent command (argv)"
]);
const __nsh_ht11$5 = template([
	"view",
	{ class: "flex-row flex-wrap items-center gap-2" },
	[
		"text",
		{ class: "text-[11px] font-semibold text-ink" },
		"Execution profiles"
	],
	[
		"text",
		{ class: "text-[10px] leading-4 text-muted" },
		"Local to this device. Do not store API keys, tokens or other secrets; one-time consent is never saved."
	]
]);
const __nsh_ht12$5 = template([
	"text",
	{ class: "text-[11px] text-muted" },
	"No saved profiles yet — save the current provider, argv and MCP servers."
]);
const __nsh_ht13$4 = template([
	"text",
	{ class: "text-[10px] text-muted" },
	"Delete"
]);
const __nsh_ht14$3 = template([
	"text",
	{ class: "text-[12px] font-medium" },
	"Save profile"
]);
const __nsh_ht15$3 = template([
	"text",
	{ class: "text-[10px] text-muted" },
	"MCP stdio servers (optional)"
]);
const __nsh_ht16$3 = template([
	"text",
	{ class: "text-[11px] font-medium" },
	"Add server"
]);
const __nsh_ht17$3 = template([
	"text",
	{ class: "text-[10px] text-muted" },
	"MCP name"
]);
const __nsh_ht18$3 = template([
	"text",
	{ class: "text-[10px] text-muted" },
	"MCP command"
]);
const __nsh_ht19$3 = template([
	"text",
	{ class: "text-[10px] text-muted" },
	"MCP args"
]);
const __nsh_ht20$3 = template([
	"text",
	{ class: "text-[10px] leading-4 text-muted" },
	"Review the text below. Sending starts a new session and saves this text in the destination Thread."
]);
const __nsh_ht21$3 = template([
	"text",
	{
		testID: "room-reference-handoff",
		class: "text-[10px] leading-4 text-warn"
	},
	"Pinned from Terminal history — these Turns stay references even in their own Thread; preview and confirm before sending."
]);
const __nsh_ht22$3 = template([
	"text",
	{ class: "text-[10px] text-danger" },
	"Selected Turns need Thread, Version and Turn ids before previewing."
]);
const __nsh_ht23$3 = template([
	"text",
	{ class: "text-[10px] leading-4 text-warn" },
	"Preview and confirm the selected references before Plan or Send."
]);
const __nsh_ht24$3 = template([
	"text",
	{ class: "text-[12px] font-medium" },
	"Plan only"
]);
const __nsh_ht25$3 = template([
	"text",
	{ class: "text-[12px] font-medium" },
	"Send"
]);
const __nsh_ht26$3 = template([
	"text",
	{ class: "text-[10px] text-muted" },
	"Terminal command (argv)"
]);
const __nsh_ht27$3 = template([
	"text",
	{ class: "text-[12px] font-medium" },
	"Start terminal"
]);
const __nsh_ht28$2 = template([
	"text",
	{ class: "text-[10px] leading-4 text-muted" },
	"Terminal sessions start as a root activity owned by this Thread; output, input and stop controls are available from Inspect on that activity."
]);
function shortError$4(error, fallback) {
	return errorTextOr(error, fallback).replace(/^Request failed \(\d+\):?\s*/, "");
}
function controlChars(value) {
	return /[\u0000-\u001f\u007f]/.test(value);
}
/**
* Persistent Thread Room composer. Drafts are retained per Thread in
* app/thread-state; independent stream jobs stay keyed by jobId and never
* steal focus or toast when they finish in the background.
*/
function RoomComposer(props) {
	const draft = computed(() => {
		const stored = roomDrafts()[props.threadId];
		const merged = {
			...emptyRoomDraft(),
			node: props.activeRun?.node_id || "local",
			cwd: props.activeRun?.cwd || props.workspacePath || "",
			provider: props.activeRun?.provider || "",
			...stored ?? {}
		};
		if (!merged.cwd.trim() && props.workspacePath?.trim()) merged.cwd = props.workspacePath;
		return merged;
	});
	const planBusy = signal(false);
	const streamBusy = signal(false);
	const terminalBusy = signal(false);
	const error = signal("");
	const planResult = signal(null);
	const agentModal = signal(false);
	const settingsOpen = signal(false);
	const configure = signal(false);
	const selectedProfileId = signal("");
	const profileName = signal("");
	const profileBusy = signal(false);
	const previewBusy = signal(false);
	const previewState = signal(null);
	let previewEpoch = 0;
	let previewSignatureSeen = "";
	ensureExecutionProfilesLoaded();
	function patch(next) {
		const threadId = props.threadId;
		const executionChanged = [
			"node",
			"mode",
			"command",
			"provider",
			"cwd",
			"participant",
			"terminalCommand",
			"mcpServers"
		].some((key) => key in next);
		if ([
			"provider",
			"command",
			"mcpServers"
		].some((key) => key in next)) selectedProfileId.set("");
		updateRoomDraft(threadId, {
			...draft(),
			...next,
			...executionChanged ? { consent: false } : {}
		});
		if (executionChanged || "fresh" in next) planResult.set(null);
	}
	function setMode(mode) {
		if (draft().mode !== mode) patch({ mode });
	}
	const sameThreadSelection = computed(() => selectedTurns().filter((item) => item.threadId === props.threadId));
	const referenceIntent = computed(() => isReferenceHandoff(props.threadId, selectedTurns()));
	const seedTurnIds = computed(() => {
		const threadId = props.threadId;
		const versionId = props.versionId;
		if (!threadId || !versionId || referenceIntent()) return [];
		const allowed = new Set(props.versionTurnIds);
		if (allowed.size === 0) return [];
		const seen = /* @__PURE__ */ new Set();
		const result = [];
		for (const item of selectedTurns()) {
			if (item.threadId !== threadId || item.versionId !== versionId) continue;
			if (!allowed.has(item.turnId) || seen.has(item.turnId)) continue;
			seen.add(item.turnId);
			result.push(item.turnId);
		}
		return result;
	});
	const referenceTargets = computed(() => {
		const selected = selectedTurns();
		if (referenceIntent()) return selected;
		const threadId = props.threadId;
		return selected.some((item) => item.threadId !== threadId) ? selected : [];
	});
	const referenceAddresses = computed(() => {
		const targets = referenceTargets();
		if (targets.length === 0) return [];
		const addresses = [];
		const seen = /* @__PURE__ */ new Set();
		for (const item of targets) {
			const address = turnReferenceAddress(item);
			if (!address) return null;
			if (seen.has(address)) continue;
			seen.add(address);
			addresses.push(address);
		}
		return addresses;
	});
	const referenceSignature = computed(() => {
		const addresses = referenceAddresses();
		if (addresses === null) return `invalid\n${props.threadId}\n${props.viewingVersion ?? ""}\n${props.versionId}\n${props.headVersion}`;
		if (addresses.length === 0) return "";
		return [
			props.threadId,
			props.viewingVersion ?? "",
			props.versionId,
			props.headVersion,
			...addresses
		].join("\n");
	});
	const visiblePreview = computed(() => {
		const current = previewState();
		const addresses = referenceAddresses();
		if (!current || !addresses || current.signature !== referenceSignature()) return null;
		if (current.references.length !== addresses.length || current.references.some((reference, index) => reference !== addresses[index])) return null;
		return current;
	});
	const configExpanded = computed(() => focusMode() ? configure() : settingsOpen());
	const details = () => configExpanded();
	const profileLabel = (profile) => profile.provider ? `${profile.name} · ${profile.provider}` : profile.name;
	const configSummary = computed(() => {
		const current = draft();
		const provider = current.provider.trim() || props.activeRun?.provider || "Agent";
		const profile = executionProfiles().find((item) => item.id === selectedProfileId());
		const connected = current.command.trim().length > 0;
		const mcpCount = readMcpServers(current.mcpServers).servers.length;
		const where = current.node.trim() && current.node.trim() !== "local" ? current.node.trim() : "Local";
		return `${profile ? profile.name : connected ? provider : "No agent connected"} · ${where}${connected ? "" : " · connect an agent"}${mcpCount > 0 ? ` · ${mcpCount} MCP` : ""}`;
	});
	const selectionBadge = computed(() => {
		const references = referenceAddresses()?.length ?? 0;
		if (references > 0) return `${references} referenced Turn(s) · fresh`;
		if (sameThreadSelection().length > 0) {
			const seeds = seedTurnIds().length;
			return `${seeds > 0 ? seeds : sameThreadSelection().length} selected Turn(s) · fresh`;
		}
		return "";
	});
	const inputRevision = computed(() => {
		const current = draft();
		const addresses = referenceAddresses();
		const preview = visiblePreview();
		return JSON.stringify([
			props.threadId,
			props.viewingVersion ?? null,
			props.versionId,
			props.headVersion,
			props.versionTurnIds,
			referenceIntent(),
			current.mode,
			current.prompt,
			current.participant,
			current.node,
			current.cwd,
			current.provider,
			current.command,
			current.fresh,
			current.terminalCommand,
			current.mcpServers,
			selectedTurns().map((item) => item.key),
			addresses,
			preview ? [
				preview.signature,
				preview.digest,
				preview.confirmed
			] : null,
			seedTurnIds()
		]);
	});
	let promptInput;
	let handledFocusRequest = untracked(() => props.focusRequest);
	effect(() => {
		const signature = referenceSignature();
		if (signature === previewSignatureSeen) return;
		previewSignatureSeen = signature;
		previewEpoch += 1;
		untracked(() => {
			previewBusy.set(false);
			previewState.set(null);
			planResult.set(null);
		});
	});
	let planRevisionSeen = "";
	effect(() => {
		const revision = inputRevision();
		if (revision === planRevisionSeen) return;
		planRevisionSeen = revision;
		untracked(() => {
			planResult.set(null);
		});
	});
	let settingsThread = untracked(() => props.threadId);
	effect(() => {
		const threadId = props.threadId;
		if (threadId === settingsThread) return;
		settingsThread = threadId;
		untracked(() => draft().command.trim().length > 0);
		untracked(() => {
			settingsOpen.set(false);
			configure.set(false);
			selectedProfileId.set("");
			profileName.set("");
		});
	});
	effect(() => {
		const request = props.focusRequest;
		if (request <= 0 || request === handledFocusRequest) return;
		handledFocusRequest = request;
		const threadId = untracked(() => props.threadId);
		queueMicrotask(() => {
			if (untracked(() => draft().mode) !== "agent") updateRoomDraft(threadId, {
				mode: "agent",
				consent: false
			});
			setTimeout(() => {
				promptInput?.focus();
			}, 0);
		});
	});
	function continueFields() {
		const current = draft();
		if (!current.consent) {
			error.set("Execution requires explicit consent");
			return null;
		}
		const command = splitCommandLine(current.command);
		if (command.length === 0) {
			error.set("Enter the ACP agent command (argv)");
			return null;
		}
		const cwd = current.cwd.trim();
		if (!cwd) {
			error.set("Enter an absolute cwd");
			return null;
		}
		const participant = current.participant.trim() || "main";
		if (participant.length > 128 || controlChars(participant)) {
			error.set("Participant must be 1–128 characters without control characters");
			return null;
		}
		const mcp = readMcpServers(current.mcpServers);
		if (mcp.error) {
			error.set(mcp.error);
			return null;
		}
		const addresses = referenceAddresses();
		if (addresses === null) {
			error.set("Selected Turn references need a Thread, Version and Turn id");
			return null;
		}
		if (addresses.length > 32) {
			error.set("Select at most 32 referenced Turns");
			return null;
		}
		const provider = current.provider.trim() || props.activeRun?.provider || void 0;
		const base = {
			threadId: props.threadId,
			version: props.viewingVersion ?? void 0,
			node: current.node.trim() || "local",
			cwd,
			command,
			provider,
			participant,
			mcpServers: mcp.servers
		};
		if (addresses.length > 0) {
			const approved = visiblePreview();
			if (!approved) {
				error.set("Preview the selected Turn references before planning or sending");
				return null;
			}
			if (!approved.confirmed) {
				error.set("Confirm the reference preview before planning or sending");
				return null;
			}
			return continueRequestFields({
				...base,
				fresh: true,
				references: addresses,
				referenceDigest: approved.digest
			});
		}
		const seeds = seedTurnIds();
		if (sameThreadSelection().length !== seeds.length) {
			error.set("Selected turns must belong to the version being sent. Review the selection first.");
			return null;
		}
		const fresh = sameThreadSelection().length > 0 || seeds.length > 0 ? true : current.fresh;
		return continueRequestFields({
			...base,
			fresh,
			seeds
		});
	}
	function toggleSettings() {
		if (focusMode()) configure.set(!configure());
		else settingsOpen.set(!settingsOpen());
	}
	function applyProfile(profile) {
		error.set("");
		patch(draftPatchFromProfile(profile));
		selectedProfileId.set(profile.id);
		settingsOpen.set(false);
		configure.set(false);
	}
	async function saveCurrentProfile() {
		if (profileBusy()) return;
		error.set("");
		const mcp = readMcpServers(draft().mcpServers);
		if (mcp.error) {
			error.set(mcp.error);
			return;
		}
		const provider = draft().provider.trim() || props.activeRun?.provider || "";
		profileBusy.set(true);
		try {
			const result = await saveExecutionProfile({
				name: profileName(),
				provider,
				argv: splitCommandLine(draft().command),
				mcpServers: mcp.servers
			});
			if (!result.ok) {
				error.set(result.error);
				return;
			}
			profileName.set("");
			selectedProfileId.set(result.profile.id);
		} catch (caught) {
			error.set(shortError$4(caught, "Could not save execution profile"));
		} finally {
			profileBusy.set(false);
		}
	}
	async function removeProfile(id) {
		if (!id || profileBusy()) return;
		error.set("");
		profileBusy.set(true);
		try {
			const result = await deleteExecutionProfile(id);
			if (!result.ok) {
				error.set(result.error);
				return;
			}
			if (selectedProfileId() === id) selectedProfileId.set("");
		} catch (caught) {
			error.set(shortError$4(caught, "Could not delete execution profile"));
		} finally {
			profileBusy.set(false);
		}
	}
	async function connectAgent(agent) {
		if (!agent || agent.command.length === 0) throw new Error("This agent has no runnable ACP command");
		const current = draft();
		const mcp = readMcpServers(current.mcpServers);
		const saved = await saveExecutionProfile({
			name: agent.name,
			provider: agent.provider,
			argv: agent.command,
			mcpServers: mcp.error ? [] : mcp.servers
		});
		if (!saved.ok) throw new Error(saved.error);
		patch({
			provider: agent.provider,
			command: joinCommandLine(agent.command),
			...current.cwd.trim() || !props.workspacePath?.trim() ? {} : { cwd: props.workspacePath }
		});
		selectedProfileId.set(saved.profile.id);
		planResult.set(null);
		agentModal.set(false);
		toast.success(`${agent.name} connected`);
	}
	function addMcpServer() {
		patch({ mcpServers: [...draft().mcpServers, {
			name: "",
			command: "",
			args: ""
		}] });
	}
	function updateMcpServer(index, update) {
		patch({ mcpServers: draft().mcpServers.map((row, rowIndex) => rowIndex === index ? {
			...row,
			...update
		} : row) });
	}
	function removeMcpServer(index) {
		patch({ mcpServers: draft().mcpServers.filter((_, rowIndex) => rowIndex !== index) });
	}
	async function previewReferences() {
		if (previewBusy()) return;
		error.set("");
		const addresses = referenceAddresses();
		if (addresses === null) {
			error.set("Selected Turn references need a Thread, Version and Turn id");
			return;
		}
		if (addresses.length === 0) {
			error.set("Select Turns to preview references");
			return;
		}
		if (addresses.length > 32) {
			error.set("Select at most 32 referenced Turns");
			return;
		}
		const signature = referenceSignature();
		const epoch = ++previewEpoch;
		previewBusy.set(true);
		try {
			const result = await threadCall({
				op: "attention_preview",
				references: addresses
			});
			if (epoch !== previewEpoch || signature !== referenceSignature()) return;
			const digest = typeof result?.digest === "string" ? result.digest.trim() : "";
			if (typeof result?.text !== "string" || !digest) throw new Error("Reference preview returned an incomplete response");
			previewState.set({
				signature,
				references: addresses,
				text: result.text,
				digest,
				confirmed: false
			});
			planResult.set(null);
		} catch (caught) {
			if (epoch === previewEpoch && signature === referenceSignature()) {
				previewState.set(null);
				error.set(shortError$4(caught, "Reference preview failed"));
			}
		} finally {
			if (epoch === previewEpoch) previewBusy.set(false);
		}
	}
	function confirmPreview(checked) {
		const current = previewState();
		if (!current || current.signature !== referenceSignature()) return;
		previewState.set({
			...current,
			confirmed: checked
		});
		planResult.set(null);
	}
	async function planContinue() {
		if (planBusy()) return;
		error.set("");
		const base = continueFields();
		if (!base) return;
		const revision = inputRevision();
		planBusy.set(true);
		try {
			const result = await threadCall({
				op: "thread_continue_plan",
				...base,
				prompt: draft().prompt.trim() || void 0
			});
			if (revision !== inputRevision()) return;
			planResult.set(result);
		} catch (caught) {
			if (revision === inputRevision()) error.set(shortError$4(caught, "Continue planning failed"));
		} finally {
			planBusy.set(false);
		}
	}
	async function startContinue() {
		if (streamBusy()) return;
		error.set("");
		const base = continueFields();
		if (!base) return;
		const owner = props.threadId;
		const prompt = draft().prompt.trim();
		if (!prompt) {
			error.set("Enter a prompt to continue this Thread");
			return;
		}
		streamBusy.set(true);
		try {
			const result = await threadCall({
				op: "thread_continue_stream_start",
				...base,
				prompt
			});
			const jobId = result.job_id;
			if (!jobId) throw new Error("stream start returned no job id");
			const mode = String(result.mode ?? result.plan?.mode ?? "");
			const participant = typeof result.participant === "string" && result.participant ? result.participant : typeof base.participant === "string" ? base.participant : "main";
			startThreadStream(owner, jobId, mode, { participant });
			if (roomDrafts()[owner]?.prompt.trim() === prompt) updateRoomDraft(owner, {
				prompt: "",
				consent: false
			});
			planResult.set(null);
			previewEpoch += 1;
			previewState.set(null);
			previewBusy.set(false);
			settingsOpen.set(false);
			configure.set(false);
			requestThreadRefresh();
			refreshDesk();
		} catch (caught) {
			error.set(shortError$4(caught, "Could not start live ACP session"));
		} finally {
			streamBusy.set(false);
		}
	}
	async function startTerminal() {
		if (terminalBusy()) return;
		error.set("");
		const current = draft();
		if (!current.consent) {
			error.set("Execution requires explicit consent");
			return;
		}
		const command = splitCommandLine(current.terminalCommand);
		if (command.length === 0) {
			error.set("Enter a terminal command");
			return;
		}
		const cwd = current.cwd.trim();
		if (!cwd) {
			error.set("Enter an absolute cwd");
			return;
		}
		const owner = props.threadId;
		terminalBusy.set(true);
		try {
			if (!(await threadCall({
				op: "terminal_start",
				thread: props.threadId,
				cwd,
				command,
				consent: true
			})).id) throw new Error("terminal start returned no id");
			if (roomDrafts()[owner]?.terminalCommand === current.terminalCommand) updateRoomDraft(owner, {
				terminalCommand: "",
				consent: false
			});
			requestThreadRefresh();
			refreshDesk();
		} catch (caught) {
			error.set(shortError$4(caught, "Could not start terminal"));
		} finally {
			terminalBusy.set(false);
		}
	}
	const freshForced = () => selectedTurns().length > 0;
	const freshChecked = () => freshForced() || draft().fresh;
	const activeRun = () => props.activeRun;
	const planMode = () => planResult()?.plan?.mode ?? planResult()?.mode ?? "";
	const planSession = () => planResult()?.plan?.session_id ?? "";
	return (() => {
		const __nsh_hv0 = element("view");
		prop(__nsh_hv0, "testID", "room-composer");
		prop(__nsh_hv0, "class", "shrink-0 flex-col gap-2 border-t border-rule bg-card px-4 py-3");
		const __nsh_hv1 = element("view");
		prop(__nsh_hv1, "class", "flex-row flex-wrap items-center gap-2");
		const __nsh_hv2 = element("view");
		prop(__nsh_hv2, "class", "flex-row rounded-md border border-rule bg-surface p-0.5");
		const __nsh_hv3 = element("view");
		prop(__nsh_hv3, "testID", "room-mode-agent");
		prop(__nsh_hv3, "role", "button");
		prop(__nsh_hv3, "accessibilityLabel", "Agent continuation");
		bindProp(__nsh_hv3, "accessibilityState", () => ({ selected: draft().mode === "agent" }));
		prop(__nsh_hv3, "onPress", () => setMode("agent"));
		bindProp(__nsh_hv3, "class", () => cn("h-6 flex-row items-center gap-1 rounded-sm px-2 active:opacity-80", draft().mode === "agent" ? "bg-card text-ink" : "text-muted"));
		const __nsh_hv4 = clone(__nsh_ht0$7);
		append(__nsh_hv3, __nsh_hv4);
		insert(__nsh_hv3, component(Icon, {
			name: "Bot",
			size: 11,
			get tone() {
				return draft().mode === "agent" ? "ink" : "muted";
			}
		}), __nsh_hv4);
		const __nsh_hv5 = element("view");
		prop(__nsh_hv5, "testID", "room-mode-terminal");
		prop(__nsh_hv5, "role", "button");
		prop(__nsh_hv5, "accessibilityLabel", "Terminal session");
		bindProp(__nsh_hv5, "accessibilityState", () => ({ selected: draft().mode === "terminal" }));
		prop(__nsh_hv5, "onPress", () => setMode("terminal"));
		bindProp(__nsh_hv5, "class", () => cn("h-6 flex-row items-center gap-1 rounded-sm px-2 active:opacity-80", draft().mode === "terminal" ? "bg-card text-ink" : "text-muted"));
		const __nsh_hv6 = clone(__nsh_ht1$6);
		append(__nsh_hv5, __nsh_hv6);
		insert(__nsh_hv5, component(Icon, {
			name: "Terminal",
			size: 11,
			get tone() {
				return draft().mode === "terminal" ? "ink" : "muted";
			}
		}), __nsh_hv6);
		append(__nsh_hv2, __nsh_hv3);
		append(__nsh_hv2, __nsh_hv5);
		const __nsh_hv8 = clone(__nsh_ht2$6);
		append(__nsh_hv1, __nsh_hv2);
		append(__nsh_hv1, __nsh_hv8);
		insert(__nsh_hv1, [cond(() => settingsOpen() || draft().mode === "terminal", () => (() => {
			const __nsh_hv7 = element("text");
			prop(__nsh_hv7, "class", "text-[12px] font-semibold text-ink");
			insert(__nsh_hv7, () => draft().mode === "agent" ? props.canResume ? "Resume agent session" : "Start new session from Version" : "Terminal session");
			return __nsh_hv7;
		})()), cond(() => selectionBadge().length > 0, () => component(Badge, {
			variant: "warning",
			get label() {
				return selectionBadge();
			}
		}))], __nsh_hv8);
		insert(__nsh_hv1, cond(() => settingsOpen(), () => (() => {
			const __nsh_hv9 = element("text");
			prop(__nsh_hv9, "class", "font-mono text-[10px] text-muted");
			const __nsh_hv10 = text("Version ");
			append(__nsh_hv9, __nsh_hv10);
			insert(__nsh_hv9, () => shortHash(props.versionId || props.headVersion, 8));
			return __nsh_hv9;
		})()));
		append(__nsh_hv0, __nsh_hv1);
		insert(__nsh_hv0, [
			cond(() => draft().mode === "agent", () => [
				(() => {
					const __nsh_hv11 = element("view");
					prop(__nsh_hv11, "class", "flex-row flex-wrap items-center gap-2");
					insert(__nsh_hv11, [
						component(Button$1, {
							get variant() {
								return draft().command.trim() ? "ghost" : "outline";
							},
							size: "sm",
							testID: "agent-connect-open",
							onPress: () => agentModal.set(true),
							get children() {
								return [component(Icon, {
									name: "Bot",
									size: 12,
									tone: "ink"
								}), (() => {
									const __nsh_hv12 = element("text");
									prop(__nsh_hv12, "class", "text-[12px] font-medium");
									insert(__nsh_hv12, () => draft().command.trim() ? "Change agent" : "Connect agent");
									return __nsh_hv12;
								})()];
							}
						}),
						component(Button$1, {
							variant: "ghost",
							size: "sm",
							testID: "focus-run-settings",
							onPress: toggleSettings,
							get children() {
								return (() => {
									const __nsh_hv13 = element("text");
									prop(__nsh_hv13, "class", "text-[12px] text-muted");
									insert(__nsh_hv13, () => configExpanded() ? "Hide settings" : "Execution settings");
									return __nsh_hv13;
								})();
							}
						}),
						cond(() => !configExpanded(), () => (() => {
							const __nsh_hv14 = element("text");
							prop(__nsh_hv14, "testID", "room-config-summary");
							prop(__nsh_hv14, "class", "min-w-0 flex-1 truncate font-mono text-[10px] text-muted");
							insert(__nsh_hv14, () => configSummary());
							return __nsh_hv14;
						})())
					]);
					return __nsh_hv11;
				})(),
				component(TextInput, {
					ref: (node) => {
						promptInput = node;
					},
					testID: "continue-prompt",
					accessibilityLabel: "Continue prompt",
					multiline: true,
					class: "min-h-[60px] max-h-[90px]",
					placeholder: "Ask the agent to continue this Thread…",
					get value() {
						return draft().prompt;
					},
					onChange: (value) => patch({ prompt: value })
				}),
				cond(() => details() || referenceTargets().length > 0, () => component(ScrollArea, {
					testID: "room-settings-scroll",
					get class() {
						return windowSize().height < 720 ? "max-h-[126px] shrink-0" : "max-h-[216px] shrink-0";
					},
					contentClass: "gap-2 pr-1",
					get children() {
						return [
							cond(() => !focusMode(), () => (() => {
								const __nsh_hv15 = element("view");
								prop(__nsh_hv15, "testID", "run-banner");
								bindProp(__nsh_hv15, "class", () => cn("gap-1 rounded-md border px-2.5 py-1.5", activeRun()?.status === "running" ? "border-verified/30 bg-verified/10" : "border-rule bg-surface"));
								insert(__nsh_hv15, cond(() => activeRun() !== null && activeRun() !== void 0, () => [(() => {
									const __nsh_hv20 = element("view");
									prop(__nsh_hv20, "class", "flex-row flex-wrap items-center gap-2");
									const __nsh_hv21 = clone(__nsh_ht5$6);
									const __nsh_hv22 = element("text");
									prop(__nsh_hv22, "class", "font-mono text-[10px] text-ink");
									const __nsh_hv23 = text(" · session ");
									append(__nsh_hv22, __nsh_hv23);
									insert(__nsh_hv22, () => activeRun()?.provider, __nsh_hv23);
									insert(__nsh_hv22, () => activeRun()?.session_id ?? "starting");
									append(__nsh_hv20, __nsh_hv21);
									append(__nsh_hv20, __nsh_hv22);
									insert(__nsh_hv20, component(Icon, {
										get name() {
											return activeRun()?.status === "running" ? "LoaderCircle" : "Bot";
										},
										size: 12,
										get tone() {
											return activeRun()?.status === "running" ? "verified" : "muted";
										},
										get class() {
											return activeRun()?.status === "running" ? "animate-spin" : void 0;
										}
									}), __nsh_hv21);
									insert(__nsh_hv20, component(Badge, {
										get variant() {
											return activeRun()?.status === "failed" ? "danger" : activeRun()?.status === "cancelled" ? "warning" : activeRun()?.status === "running" ? "verified" : "default";
										},
										get label() {
											return activeRun()?.status ?? "idle";
										}
									}), __nsh_hv22);
									return __nsh_hv20;
								})(), (() => {
									const __nsh_hv24 = element("text");
									prop(__nsh_hv24, "class", "font-mono text-[10px] text-muted");
									const __nsh_hv25 = text("node ");
									const __nsh_hv26 = text(" · cwd ");
									const __nsh_hv27 = text(" · base");
									const __nsh_hv28 = text(" · last");
									append(__nsh_hv24, __nsh_hv25);
									append(__nsh_hv24, __nsh_hv26);
									append(__nsh_hv24, __nsh_hv27);
									append(__nsh_hv24, __nsh_hv28);
									insert(__nsh_hv24, () => activeRun()?.node_id, __nsh_hv26);
									insert(__nsh_hv24, () => activeRun()?.cwd, __nsh_hv27);
									insert(__nsh_hv24, [" ", () => shortHash(activeRun()?.base_version, 10)], __nsh_hv28);
									insert(__nsh_hv24, [" ", () => shortHash(activeRun()?.last_version, 10)]);
									return __nsh_hv24;
								})()], () => (() => {
									const __nsh_hv16 = element("view");
									prop(__nsh_hv16, "class", "gap-0.5");
									const __nsh_hv17 = element("view");
									prop(__nsh_hv17, "class", "flex-row flex-wrap items-center gap-2");
									const __nsh_hv18 = clone(__nsh_ht3$6);
									const __nsh_hv19 = clone(__nsh_ht4$6);
									append(__nsh_hv17, __nsh_hv18);
									append(__nsh_hv17, __nsh_hv19);
									insert(__nsh_hv17, component(Icon, {
										name: "Bot",
										size: 12,
										tone: "muted"
									}), __nsh_hv18);
									append(__nsh_hv16, __nsh_hv17);
									return __nsh_hv16;
								})()));
								return __nsh_hv15;
							})()),
							cond(() => details(), () => [
								(() => {
									const __nsh_hv29 = element("view");
									prop(__nsh_hv29, "class", "grid grid-cols-2 gap-2 md:grid-cols-4");
									const __nsh_hv30 = element("view");
									prop(__nsh_hv30, "class", "gap-0.5");
									const __nsh_hv31 = clone(__nsh_ht6$6);
									append(__nsh_hv30, __nsh_hv31);
									insert(__nsh_hv30, component(TextInput, {
										testID: "room-participant",
										accessibilityLabel: "Participant",
										placeholder: "main",
										get value() {
											return draft().participant;
										},
										onChange: (value) => patch({ participant: value })
									}));
									const __nsh_hv32 = element("view");
									prop(__nsh_hv32, "class", "gap-0.5");
									const __nsh_hv33 = clone(__nsh_ht7$5);
									append(__nsh_hv32, __nsh_hv33);
									insert(__nsh_hv32, component(TextInput, {
										testID: "continue-node",
										accessibilityLabel: "Node target",
										placeholder: "local",
										get value() {
											return draft().node;
										},
										onChange: (value) => patch({ node: value })
									}));
									const __nsh_hv34 = element("view");
									prop(__nsh_hv34, "class", "gap-0.5");
									const __nsh_hv35 = clone(__nsh_ht8$5);
									append(__nsh_hv34, __nsh_hv35);
									insert(__nsh_hv34, component(TextInput, {
										testID: "continue-provider",
										accessibilityLabel: "Continue provider",
										placeholder: "codex",
										get value() {
											return draft().provider;
										},
										onChange: (value) => patch({ provider: value })
									}));
									const __nsh_hv36 = element("view");
									prop(__nsh_hv36, "class", "gap-0.5");
									const __nsh_hv37 = clone(__nsh_ht9$5);
									append(__nsh_hv36, __nsh_hv37);
									insert(__nsh_hv36, component(TextInput, {
										testID: "continue-cwd",
										accessibilityLabel: "Absolute cwd",
										placeholder: "/absolute/path",
										get value() {
											return draft().cwd;
										},
										onChange: (value) => patch({ cwd: value })
									}));
									append(__nsh_hv29, __nsh_hv30);
									append(__nsh_hv29, __nsh_hv32);
									append(__nsh_hv29, __nsh_hv34);
									append(__nsh_hv29, __nsh_hv36);
									return __nsh_hv29;
								})(),
								(() => {
									const __nsh_hv38 = element("view");
									prop(__nsh_hv38, "class", "gap-0.5");
									const __nsh_hv39 = clone(__nsh_ht10$5);
									append(__nsh_hv38, __nsh_hv39);
									insert(__nsh_hv38, component(TextInput, {
										testID: "continue-command",
										accessibilityLabel: "ACP agent command",
										placeholder: "codex-acp --stdio",
										get value() {
											return draft().command;
										},
										onChange: (value) => patch({ command: value })
									}));
									return __nsh_hv38;
								})(),
								(() => {
									const __nsh_hv40 = element("view");
									prop(__nsh_hv40, "class", "gap-1.5 rounded-md border border-rule bg-surface px-2.5 py-2");
									const __nsh_hv41 = clone(__nsh_ht11$5);
									const __nsh_hv42 = element("view");
									prop(__nsh_hv42, "class", "flex-row flex-wrap items-center gap-2");
									insert(__nsh_hv42, cond(() => executionProfiles().length > 0, () => each(() => executionProfiles(), (profile) => (() => {
										const __nsh_hv43 = element("view");
										prop(__nsh_hv43, "class", "flex-row items-center gap-0.5 rounded-md border border-rule bg-card px-1 py-0.5");
										insert(__nsh_hv43, [component(Button$1, {
											variant: "ghost",
											size: "sm",
											get testID() {
												return `room-profile-apply-${profile().id}`;
											},
											get accessibilityLabel() {
												return `Use profile ${profile().name}`;
											},
											get disabled() {
												return profileBusy();
											},
											onPress: () => applyProfile(profile()),
											get children() {
												return (() => {
													const __nsh_hv44 = element("text");
													prop(__nsh_hv44, "class", "text-[11px] font-medium text-ink");
													insert(__nsh_hv44, () => profileLabel(profile()));
													return __nsh_hv44;
												})();
											}
										}), component(Button$1, {
											variant: "ghost",
											size: "sm",
											get testID() {
												return `room-profile-delete-${profile().id}`;
											},
											get accessibilityLabel() {
												return `Delete profile ${profile().name}`;
											},
											get disabled() {
												return profileBusy();
											},
											onPress: () => {
												removeProfile(profile().id);
											},
											get children() {
												return [component(Icon, {
													name: "Trash2",
													size: 11,
													tone: "muted"
												}), clone(__nsh_ht13$4)];
											}
										})]);
										return __nsh_hv43;
									})(), (profile) => profile.id), () => clone(__nsh_ht12$5)));
									const __nsh_hv45 = element("view");
									prop(__nsh_hv45, "class", "flex-row flex-wrap items-center gap-2");
									const __nsh_hv46 = element("view");
									prop(__nsh_hv46, "class", "min-w-[140px] flex-1");
									insert(__nsh_hv46, component(TextInput, {
										testID: "room-profile-name",
										accessibilityLabel: "Profile name",
										placeholder: "Profile name",
										maxLength: 128,
										get value() {
											return profileName();
										},
										onChange: (value) => profileName.set(value)
									}));
									append(__nsh_hv45, __nsh_hv46);
									insert(__nsh_hv45, component(Button$1, {
										variant: "outline",
										size: "sm",
										testID: "room-profile-save",
										get disabled() {
											return profileBusy();
										},
										get busy() {
											return profileBusy();
										},
										onPress: () => {
											saveCurrentProfile();
										},
										get children() {
											return clone(__nsh_ht14$3);
										}
									}));
									append(__nsh_hv40, __nsh_hv41);
									append(__nsh_hv40, __nsh_hv42);
									append(__nsh_hv40, __nsh_hv45);
									return __nsh_hv40;
								})(),
								(() => {
									const __nsh_hv47 = element("view");
									prop(__nsh_hv47, "class", "gap-1.5");
									const __nsh_hv48 = element("view");
									prop(__nsh_hv48, "class", "flex-row flex-wrap items-center gap-2");
									const __nsh_hv49 = clone(__nsh_ht15$3);
									append(__nsh_hv48, __nsh_hv49);
									insert(__nsh_hv48, component(Button$1, {
										variant: "outline",
										size: "sm",
										testID: "room-mcp-add",
										onPress: addMcpServer,
										get children() {
											return [component(Icon, {
												name: "Plus",
												size: 11,
												tone: "ink"
											}), clone(__nsh_ht16$3)];
										}
									}));
									append(__nsh_hv47, __nsh_hv48);
									insert(__nsh_hv47, cond(() => draft().mcpServers.length > 0, () => each(() => draft().mcpServers, (row, index) => (() => {
										const __nsh_hv50 = element("view");
										prop(__nsh_hv50, "class", "grid grid-cols-1 gap-2 md:grid-cols-[minmax(0,1fr)_minmax(0,1fr)_minmax(0,1fr)_auto] md:items-end");
										const __nsh_hv51 = element("view");
										prop(__nsh_hv51, "class", "gap-0.5");
										const __nsh_hv52 = clone(__nsh_ht17$3);
										append(__nsh_hv51, __nsh_hv52);
										insert(__nsh_hv51, component(TextInput, {
											get testID() {
												return `room-mcp-name-${index()}`;
											},
											get accessibilityLabel() {
												return `MCP server ${index() + 1} name`;
											},
											placeholder: "context7",
											get value() {
												return row().name;
											},
											onChange: (value) => updateMcpServer(index(), { name: value })
										}));
										const __nsh_hv53 = element("view");
										prop(__nsh_hv53, "class", "gap-0.5");
										const __nsh_hv54 = clone(__nsh_ht18$3);
										append(__nsh_hv53, __nsh_hv54);
										insert(__nsh_hv53, component(TextInput, {
											get testID() {
												return `room-mcp-command-${index()}`;
											},
											get accessibilityLabel() {
												return `MCP server ${index() + 1} command`;
											},
											placeholder: "npx",
											get value() {
												return row().command;
											},
											onChange: (value) => updateMcpServer(index(), { command: value })
										}));
										const __nsh_hv55 = element("view");
										prop(__nsh_hv55, "class", "gap-0.5");
										const __nsh_hv56 = clone(__nsh_ht19$3);
										append(__nsh_hv55, __nsh_hv56);
										insert(__nsh_hv55, component(TextInput, {
											get testID() {
												return `room-mcp-args-${index()}`;
											},
											get accessibilityLabel() {
												return `MCP server ${index() + 1} args`;
											},
											placeholder: "-y @upstash/context7-mcp",
											get value() {
												return row().args;
											},
											onChange: (value) => updateMcpServer(index(), { args: value })
										}));
										append(__nsh_hv50, __nsh_hv51);
										append(__nsh_hv50, __nsh_hv53);
										append(__nsh_hv50, __nsh_hv55);
										insert(__nsh_hv50, component(Button$1, {
											variant: "ghost",
											size: "icon",
											get testID() {
												return `room-mcp-remove-${index()}`;
											},
											get accessibilityLabel() {
												return `Remove MCP server ${index() + 1}`;
											},
											onPress: () => removeMcpServer(index()),
											get children() {
												return component(Icon, {
													name: "Trash2",
													size: 12,
													tone: "muted"
												});
											}
										}));
										return __nsh_hv50;
									})(), "index")));
									return __nsh_hv47;
								})()
							]),
							cond(() => referenceTargets().length > 0, () => (() => {
								const __nsh_hv57 = element("view");
								prop(__nsh_hv57, "testID", "room-reference-panel");
								prop(__nsh_hv57, "class", "gap-1.5 rounded-md border border-warn/30 bg-warn/10 px-2.5 py-1.5");
								const __nsh_hv58 = element("view");
								prop(__nsh_hv58, "class", "flex-row flex-wrap items-center gap-2");
								const __nsh_hv59 = element("text");
								prop(__nsh_hv59, "class", "text-[11px] font-semibold text-ink");
								insert(__nsh_hv59, () => referenceIntent() ? "Pinned terminal-history references" : "Explicit cross-Thread references");
								const __nsh_hv60 = clone(__nsh_ht2$6);
								append(__nsh_hv58, __nsh_hv59);
								append(__nsh_hv58, __nsh_hv60);
								insert(__nsh_hv58, component(Icon, {
									name: "Link2",
									size: 12,
									tone: "warn"
								}), __nsh_hv59);
								insert(__nsh_hv58, component(Badge, {
									variant: "warning",
									get label() {
										return `${referenceAddresses()?.length ?? 0} reference(s) · fresh`;
									}
								}), __nsh_hv60);
								insert(__nsh_hv58, component(Button$1, {
									variant: "outline",
									size: "sm",
									testID: "room-reference-preview",
									get disabled() {
										return previewBusy() || referenceAddresses() === null;
									},
									get busy() {
										return previewBusy();
									},
									onPress: () => {
										previewReferences();
									},
									get children() {
										return [component(Icon, {
											name: "Eye",
											size: 11,
											tone: "ink"
										}), (() => {
											const __nsh_hv61 = element("text");
											prop(__nsh_hv61, "class", "text-[12px] font-medium");
											insert(__nsh_hv61, () => visiblePreview() ? "Preview again" : "Preview references");
											return __nsh_hv61;
										})()];
									}
								}));
								const __nsh_hv62 = clone(__nsh_ht20$3);
								append(__nsh_hv57, __nsh_hv58);
								append(__nsh_hv57, __nsh_hv62);
								insert(__nsh_hv57, [
									cond(() => referenceIntent(), () => clone(__nsh_ht21$3)),
									cond(() => referenceAddresses() !== null, () => each(() => referenceAddresses() ?? [], (reference) => (() => {
										const __nsh_hv63 = element("text");
										prop(__nsh_hv63, "class", "min-w-0 font-mono text-[10px] leading-4 text-ink");
										insert(__nsh_hv63, () => reference());
										return __nsh_hv63;
									})(), (reference) => reference), () => clone(__nsh_ht22$3)),
									((__nsh_hw) => cond(__nsh_hw, () => {
										let __nsh_hl;
										return ((preview) => (() => {
											const __nsh_hv64 = element("view");
											prop(__nsh_hv64, "class", "gap-1.5");
											const __nsh_hv66 = element("text");
											prop(__nsh_hv66, "testID", "room-reference-digest");
											prop(__nsh_hv66, "class", "font-mono text-[10px] leading-4 text-muted");
											const __nsh_hv67 = text("digest ");
											append(__nsh_hv66, __nsh_hv67);
											insert(__nsh_hv66, () => preview().digest);
											append(__nsh_hv64, __nsh_hv66);
											insert(__nsh_hv64, component(ScrollArea, {
												class: "max-h-[140px] border border-rule rounded-md bg-card px-2 py-1.5",
												get children() {
													return (() => {
														const __nsh_hv65 = element("text");
														prop(__nsh_hv65, "testID", "room-reference-preview-text");
														prop(__nsh_hv65, "class", "text-[11px] leading-4 text-ink");
														insert(__nsh_hv65, () => preview().text);
														return __nsh_hv65;
													})();
												}
											}), __nsh_hv66);
											insert(__nsh_hv64, component(CheckRow, {
												testID: "room-reference-confirm",
												get checked() {
													return preview().confirmed;
												},
												onChange: (checked) => confirmPreview(checked),
												label: "Confirm these referenced Turns for planning and sending"
											}));
											return __nsh_hv64;
										})())(() => {
											const __nsh_hx = __nsh_hw();
											return __nsh_hx ? __nsh_hl = __nsh_hx : __nsh_hl;
										});
									}))(() => visiblePreview()),
									cond(() => visiblePreview() === null && (referenceAddresses()?.length ?? 0) > 0, () => clone(__nsh_ht23$3))
								]);
								return __nsh_hv57;
							})())
						];
					}
				})),
				(() => {
					const __nsh_hv68 = element("view");
					prop(__nsh_hv68, "class", "flex-row flex-wrap items-center gap-3");
					const __nsh_hv69 = clone(__nsh_ht2$6);
					append(__nsh_hv68, __nsh_hv69);
					insert(__nsh_hv68, [cond(() => settingsOpen(), () => component(CheckRow, {
						testID: "room-fresh",
						get checked() {
							return freshChecked();
						},
						get disabled() {
							return freshForced();
						},
						onChange: (checked) => patch({ fresh: checked }),
						label: "Fresh session",
						text: "Fresh session (no resume)"
					})), component(CheckRow, {
						testID: "continue-consent",
						get checked() {
							return draft().consent;
						},
						onChange: (checked) => patch({ consent: checked }),
						label: "I consent to execution on this node target"
					})], __nsh_hv69);
					insert(__nsh_hv68, [cond(() => settingsOpen(), () => component(Button$1, {
						variant: "outline",
						size: "sm",
						testID: "continue-plan",
						get disabled() {
							return planBusy();
						},
						get busy() {
							return planBusy();
						},
						onPress: () => {
							planContinue();
						},
						get children() {
							return clone(__nsh_ht24$3);
						}
					})), component(Button$1, {
						variant: "primary",
						size: "sm",
						testID: "continue-stream-start",
						get disabled() {
							return streamBusy();
						},
						get busy() {
							return streamBusy();
						},
						onPress: () => {
							startContinue();
						},
						get children() {
							return [component(Icon, {
								name: "Play",
								size: 12,
								tone: "accent-ink"
							}), clone(__nsh_ht25$3)];
						}
					})]);
					return __nsh_hv68;
				})(),
				cond(() => referenceTargets().length === 0 && sameThreadSelection().length > 0, () => (() => {
					const __nsh_hv70 = element("text");
					prop(__nsh_hv70, "testID", "room-seed-info");
					prop(__nsh_hv70, "class", "text-[10px] leading-4 text-warn");
					const __nsh_hv71 = text("Independent reference: ");
					const __nsh_hv72 = text(" selected Turn(s) from this Thread — fresh: true is sent");
					const __nsh_hv73 = text(".");
					append(__nsh_hv70, __nsh_hv71);
					append(__nsh_hv70, __nsh_hv72);
					append(__nsh_hv70, __nsh_hv73);
					insert(__nsh_hv70, () => sameThreadSelection().length, __nsh_hv72);
					insert(__nsh_hv70, () => seedTurnIds().length > 0 ? ` with ${seedTurnIds().length} Turn(s) as the replay seed` : " so the existing session is not resumed", __nsh_hv73);
					return __nsh_hv70;
				})())
			]),
			cond(() => draft().mode === "terminal", () => [
				(() => {
					const __nsh_hv74 = element("view");
					prop(__nsh_hv74, "class", "grid grid-cols-1 gap-2 md:grid-cols-2");
					const __nsh_hv75 = element("view");
					prop(__nsh_hv75, "class", "gap-0.5");
					const __nsh_hv76 = clone(__nsh_ht9$5);
					append(__nsh_hv75, __nsh_hv76);
					insert(__nsh_hv75, component(TextInput, {
						testID: "continue-cwd",
						accessibilityLabel: "Terminal cwd",
						placeholder: "/absolute/path",
						get value() {
							return draft().cwd;
						},
						onChange: (value) => patch({ cwd: value })
					}));
					const __nsh_hv77 = element("view");
					prop(__nsh_hv77, "class", "gap-0.5");
					const __nsh_hv78 = clone(__nsh_ht26$3);
					append(__nsh_hv77, __nsh_hv78);
					insert(__nsh_hv77, component(TextInput, {
						testID: "room-terminal-command",
						accessibilityLabel: "Terminal command",
						placeholder: "git status",
						get value() {
							return draft().terminalCommand;
						},
						onChange: (value) => patch({ terminalCommand: value })
					}));
					append(__nsh_hv74, __nsh_hv75);
					append(__nsh_hv74, __nsh_hv77);
					return __nsh_hv74;
				})(),
				(() => {
					const __nsh_hv79 = element("view");
					prop(__nsh_hv79, "class", "flex-row flex-wrap items-center gap-3");
					const __nsh_hv80 = clone(__nsh_ht2$6);
					append(__nsh_hv79, __nsh_hv80);
					insert(__nsh_hv79, component(CheckRow, {
						testID: "continue-consent",
						get checked() {
							return draft().consent;
						},
						onChange: (checked) => patch({ consent: checked }),
						label: "I consent to running this terminal command on this node target"
					}), __nsh_hv80);
					insert(__nsh_hv79, component(Button$1, {
						variant: "primary",
						size: "sm",
						testID: "room-terminal-start",
						get disabled() {
							return terminalBusy();
						},
						get busy() {
							return terminalBusy();
						},
						onPress: () => {
							startTerminal();
						},
						get children() {
							return [component(Icon, {
								name: "Terminal",
								size: 12,
								tone: "accent-ink"
							}), clone(__nsh_ht27$3)];
						}
					}));
					return __nsh_hv79;
				})(),
				clone(__nsh_ht28$2)
			]),
			cond(() => error().length > 0, () => (() => {
				const __nsh_hv81 = element("text");
				prop(__nsh_hv81, "testID", "room-composer-error");
				prop(__nsh_hv81, "class", "rounded-md border border-danger/30 bg-danger/10 px-2.5 py-1.5 text-[11px] leading-4 text-danger");
				insert(__nsh_hv81, () => error());
				return __nsh_hv81;
			})()),
			cond(() => planResult() !== null, () => (() => {
				const __nsh_hv82 = element("view");
				prop(__nsh_hv82, "testID", "continue-plan-result");
				prop(__nsh_hv82, "class", "gap-1 rounded-md border border-verified/30 bg-verified/10 px-2.5 py-1.5");
				const __nsh_hv83 = element("text");
				prop(__nsh_hv83, "class", "text-[11px] font-semibold text-ink");
				const __nsh_hv84 = text("Plan: ");
				const __nsh_hv85 = text(" (");
				const __nsh_hv86 = text(")");
				append(__nsh_hv83, __nsh_hv84);
				append(__nsh_hv83, __nsh_hv85);
				append(__nsh_hv83, __nsh_hv86);
				insert(__nsh_hv83, () => planMode(), __nsh_hv85);
				insert(__nsh_hv83, () => planResult()?.plan?.reason || planResult()?.reason || "ready", __nsh_hv86);
				const __nsh_hv87 = element("text");
				prop(__nsh_hv87, "class", "font-mono text-[10px] text-muted");
				const __nsh_hv88 = text("provider ");
				append(__nsh_hv87, __nsh_hv88);
				insert(__nsh_hv87, [
					() => planResult()?.plan?.provider,
					() => planMode() === "resume" ? ` · resume session ${planSession()}` : planMode() === "resume_with_delta" ? ` · resume session ${planSession()} with ${planResult()?.plan?.delta_turn_ids.length ?? 0} delta Turn(s)` : " · new agent session (replay seed from selected Turns)",
					() => ` · participant ${planResult()?.plan?.participant ?? planResult()?.participant ?? "main"}`
				]);
				append(__nsh_hv82, __nsh_hv83);
				append(__nsh_hv82, __nsh_hv87);
				insert(__nsh_hv82, cond(() => (planResult()?.plan?.seed_turn_ids.length ?? 0) > 0, () => (() => {
					const __nsh_hv89 = element("text");
					prop(__nsh_hv89, "class", "font-mono text-[10px] text-muted");
					const __nsh_hv90 = text("seed ");
					const __nsh_hv91 = text(" Turn(s) ·");
					append(__nsh_hv89, __nsh_hv90);
					append(__nsh_hv89, __nsh_hv91);
					insert(__nsh_hv89, () => planResult()?.plan?.seed_turn_ids.length, __nsh_hv91);
					insert(__nsh_hv89, [" ", () => (planResult()?.plan?.seed_turn_ids ?? []).map((turn) => shortHash(turn, 8)).join(" · ")]);
					return __nsh_hv89;
				})()));
				return __nsh_hv82;
			})()),
			cond(() => draft().mode === "agent", () => component(AgentConnectModal, {
				get open() {
					return agentModal();
				},
				get currentProvider() {
					return draft().provider;
				},
				get currentCommand() {
					return draft().command;
				},
				onClose: () => agentModal.set(false),
				onConnect: connectAgent,
				onAdvanced: () => {
					agentModal.set(false);
					if (focusMode()) configure.set(true);
					else settingsOpen.set(true);
				}
			}))
		]);
		return __nsh_hv0;
	})();
}

//#endregion
//#region src/screens/room-changes.tsx
const __nsh_ht0$6 = template([
	"text",
	{ class: "text-[10px] leading-4 text-muted" },
	"No complete entries returned."
]);
const __nsh_ht1$5 = template([
	"text",
	{ class: "font-mono text-[10px] uppercase tracking-[0.08em] text-muted" },
	"Untracked"
]);
const __nsh_ht2$5 = template([
	"text",
	{ class: "w-3 shrink-0 text-center font-mono text-[10px] text-muted" },
	"?"
]);
const __nsh_ht3$5 = template([
	"text",
	{ class: "text-[10px] leading-4 text-warn" },
	"Diff truncated for safety; first 32 KiB shown."
]);
const __nsh_ht4$5 = template([
	"text",
	{ class: "font-mono text-[10px] uppercase tracking-[0.08em] text-muted" },
	"Changes"
]);
const __nsh_ht5$5 = template([
	"text",
	{ class: "min-w-0 flex-1 truncate text-[10px] text-muted" },
	"Local Git state · read-only"
]);
const __nsh_ht6$5 = template([
	"text",
	{ class: "text-[11px] text-muted" },
	"Open"
]);
const __nsh_ht7$4 = template([
	"text",
	{
		testID: "room-changes-no-run",
		class: "text-[11px] leading-4 text-muted"
	},
	"No local Run with a working directory is recorded for this Thread."
]);
const __nsh_ht8$4 = template([
	"text",
	{
		testID: "room-changes-loading",
		class: "text-[11px] leading-4 text-muted"
	},
	"Reading local Git state…"
]);
const __nsh_ht9$4 = template([
	"text",
	{ class: "text-[10px] font-medium" },
	"Retry"
]);
const __nsh_ht10$4 = template([
	"text",
	{ class: "text-[10px] font-medium" },
	"Inspect diff"
]);
const __nsh_ht11$4 = template([
	"text",
	{ class: "min-w-0 flex-1 truncate text-[10px] text-muted" },
	"No tracked diff"
]);
const __nsh_ht12$4 = template([
	"text",
	{ class: "text-[13px] font-medium" },
	"Close"
]);
const __nsh_ht13$3 = template([
	"text",
	{ class: "text-[11px] leading-4 text-muted" },
	"No tracked diff to inspect. Untracked files are listed in Changes."
]);
/** Pick the most recently updated Run of this Thread that has a cwd. */
function runForChanges(threadId, runs) {
	let best = null;
	if (!Array.isArray(runs)) return best;
	for (const run of runs) {
		if (!run || run.thread_id !== threadId) continue;
		if (typeof run.cwd !== "string" || run.cwd.trim().length === 0) continue;
		if (!best) {
			best = run;
			continue;
		}
		if (run.updated_at > best.updated_at) {
			best = run;
			continue;
		}
		if (run.updated_at === best.updated_at && run.id > best.id) best = run;
	}
	return best;
}
function branchLabel(branch) {
	if (!branch) return "Unknown branch";
	if (branch.detached) return branch.oid ? `Detached @ ${branch.oid.slice(0, 8)}` : "Detached HEAD";
	if (branch.name) return branch.unborn ? `${branch.name} (unborn)` : branch.name;
	return branch.unborn ? "Unborn branch" : "Unknown branch";
}
function branchDetail(branch) {
	if (!branch) return "";
	const parts = [];
	if (!branch.detached && !branch.unborn && branch.oid) parts.push(branch.oid.slice(0, 8));
	if (branch.upstream) {
		let line = branch.upstream;
		if (typeof branch.ahead === "number" && typeof branch.behind === "number") line += ` ↑${branch.ahead} ↓${branch.behind}`;
		parts.push(line);
	} else if (!branch.detached && !branch.unborn) parts.push("no upstream");
	return parts.join(" · ");
}
function shortError$3(error, fallback) {
	return errorTextOr(error, fallback).replace(/^Request failed \(\d+\):?\s*/, "");
}
function statusTone(code) {
	switch (code) {
		case "A": return "text-verified";
		case "D":
		case "U": return "text-danger";
		case "M":
		case "T": return "text-warn";
		default: return "text-muted";
	}
}
function ChangesList(props) {
	return (() => {
		const __nsh_hv0 = element("view");
		bindProp(__nsh_hv0, "testID", () => props.testID);
		prop(__nsh_hv0, "class", "min-w-0 gap-1");
		const __nsh_hv1 = element("view");
		prop(__nsh_hv1, "class", "flex-row items-center justify-between");
		const __nsh_hv2 = element("text");
		prop(__nsh_hv2, "class", "font-mono text-[10px] uppercase tracking-[0.08em] text-muted");
		insert(__nsh_hv2, () => props.title);
		const __nsh_hv3 = element("text");
		prop(__nsh_hv3, "class", "text-[10px] tabular-nums text-muted");
		insert(__nsh_hv3, () => props.total);
		append(__nsh_hv1, __nsh_hv2);
		append(__nsh_hv1, __nsh_hv3);
		append(__nsh_hv0, __nsh_hv1);
		insert(__nsh_hv0, [
			cond(() => props.entries.length === 0, () => clone(__nsh_ht0$6)),
			each(() => props.entries, (entry) => (() => {
				const __nsh_hv4 = element("view");
				prop(__nsh_hv4, "class", "min-w-0 flex-row items-center gap-1.5");
				bindProp(__nsh_hv4, "accessibilityLabel", () => `${entry().label} ${entry().path}`);
				const __nsh_hv5 = element("text");
				bindProp(__nsh_hv5, "class", () => cn("w-3 shrink-0 text-center font-mono text-[10px] font-semibold", statusTone(entry().code)));
				insert(__nsh_hv5, () => entry().code);
				const __nsh_hv6 = element("text");
				prop(__nsh_hv6, "class", "min-w-0 flex-1 truncate font-mono text-[10px] text-ink");
				insert(__nsh_hv6, () => entry().path);
				append(__nsh_hv4, __nsh_hv5);
				append(__nsh_hv4, __nsh_hv6);
				return __nsh_hv4;
			})(), (entry) => `${entry.code}:${entry.path}`),
			cond(() => props.truncated, () => (() => {
				const __nsh_hv7 = element("text");
				prop(__nsh_hv7, "class", "text-[10px] leading-4 text-warn");
				const __nsh_hv8 = text("Truncated for safety · ");
				const __nsh_hv9 = text(" of ");
				const __nsh_hv10 = text(" shown");
				append(__nsh_hv7, __nsh_hv8);
				append(__nsh_hv7, __nsh_hv9);
				append(__nsh_hv7, __nsh_hv10);
				insert(__nsh_hv7, () => props.entries.length, __nsh_hv9);
				insert(__nsh_hv7, () => props.total, __nsh_hv10);
				return __nsh_hv7;
			})())
		]);
		return __nsh_hv0;
	})();
}
function UntrackedList(props) {
	return (() => {
		const __nsh_hv11 = element("view");
		prop(__nsh_hv11, "testID", "room-changes-untracked");
		prop(__nsh_hv11, "class", "min-w-0 gap-1");
		const __nsh_hv12 = element("view");
		prop(__nsh_hv12, "class", "flex-row items-center justify-between");
		const __nsh_hv13 = clone(__nsh_ht1$5);
		const __nsh_hv14 = element("text");
		prop(__nsh_hv14, "class", "text-[10px] tabular-nums text-muted");
		insert(__nsh_hv14, () => props.total);
		append(__nsh_hv12, __nsh_hv13);
		append(__nsh_hv12, __nsh_hv14);
		append(__nsh_hv11, __nsh_hv12);
		insert(__nsh_hv11, [each(() => props.paths, (path) => (() => {
			const __nsh_hv15 = element("view");
			prop(__nsh_hv15, "class", "min-w-0 flex-row items-center gap-1.5");
			const __nsh_hv16 = clone(__nsh_ht2$5);
			const __nsh_hv17 = element("text");
			prop(__nsh_hv17, "class", "min-w-0 flex-1 truncate font-mono text-[10px] text-ink");
			insert(__nsh_hv17, () => path());
			append(__nsh_hv15, __nsh_hv16);
			append(__nsh_hv15, __nsh_hv17);
			return __nsh_hv15;
		})(), (path) => path), cond(() => props.truncated, () => (() => {
			const __nsh_hv18 = element("text");
			prop(__nsh_hv18, "class", "text-[10px] leading-4 text-warn");
			const __nsh_hv19 = text("Truncated for safety · ");
			const __nsh_hv20 = text(" of ");
			const __nsh_hv21 = text(" shown");
			append(__nsh_hv18, __nsh_hv19);
			append(__nsh_hv18, __nsh_hv20);
			append(__nsh_hv18, __nsh_hv21);
			insert(__nsh_hv18, () => props.paths.length, __nsh_hv20);
			insert(__nsh_hv18, () => props.total, __nsh_hv21);
			return __nsh_hv18;
		})())]);
		return __nsh_hv11;
	})();
}
function DiffBlock(props) {
	return (() => {
		const __nsh_hv22 = element("view");
		prop(__nsh_hv22, "class", "min-w-0 gap-1.5");
		const __nsh_hv23 = element("view");
		prop(__nsh_hv23, "class", "flex-row items-center justify-between gap-2");
		const __nsh_hv24 = element("text");
		prop(__nsh_hv24, "class", "font-mono text-[10px] uppercase tracking-[0.08em] text-muted");
		insert(__nsh_hv24, () => props.title);
		append(__nsh_hv23, __nsh_hv24);
		insert(__nsh_hv23, cond(() => props.section.truncated, () => component(Badge, {
			variant: "warning",
			label: "Truncated"
		})));
		const __nsh_hv25 = element("view");
		prop(__nsh_hv25, "class", "min-w-0 rounded-md border border-rule bg-surface p-2");
		const __nsh_hv26 = element("text");
		bindProp(__nsh_hv26, "testID", () => props.testID);
		prop(__nsh_hv26, "class", "min-w-0 font-mono text-[10px] leading-4 text-ink");
		insert(__nsh_hv26, () => props.section.text);
		append(__nsh_hv25, __nsh_hv26);
		append(__nsh_hv22, __nsh_hv23);
		append(__nsh_hv22, __nsh_hv25);
		insert(__nsh_hv22, cond(() => props.section.truncated, () => clone(__nsh_ht3$5)));
		return __nsh_hv22;
	})();
}
/**
* On-demand local Git working surface for the current Thread Run. Nothing is
* read until the rail section is opened; changes are local state, never
* attributed to an agent.
*/
function RoomChanges(props) {
	const surface = () => props.mode === "surface";
	const open = signal(props.mode === "surface");
	const reloadVersion = signal(0);
	const loading = signal(false);
	const error = signal("");
	const data = signal(null);
	const diffOpen = signal(false);
	const chosenId = signal("");
	const candidates = computed(() => props.runs.filter((run) => run.thread_id === props.threadId && !!run.cwd?.trim()));
	const activeRun = computed(() => chosenId() ? candidates().find((run) => run.id === chosenId()) ?? null : runForChanges(props.threadId, candidates()));
	const activeRunId = computed(() => activeRun()?.id ?? "");
	const requestKey = computed(() => {
		const runId = activeRunId();
		if (!open() && !surface() || !runId) return "";
		return `${props.threadId}\n${runId}\n${reloadVersion()}`;
	});
	const branch = computed(() => data()?.branch ?? null);
	const staged = computed(() => data()?.staged ?? []);
	const unstaged = computed(() => data()?.unstaged ?? []);
	const untrackedFiles = computed(() => data()?.untracked ?? []);
	const stagedTotal = computed(() => data()?.staged_total ?? staged().length);
	const unstagedTotal = computed(() => data()?.unstaged_total ?? unstaged().length);
	const untrackedTotal = computed(() => data()?.untracked_total ?? untrackedFiles().length);
	const totalChanges = computed(() => {
		if (data() === null) return null;
		return stagedTotal() + unstagedTotal() + untrackedTotal();
	});
	const stagedTruncated = computed(() => data()?.truncated?.staged === true);
	const unstagedTruncated = computed(() => data()?.truncated?.unstaged === true);
	const untrackedTruncated = computed(() => data()?.truncated?.untracked === true);
	const stagedDiff = computed(() => data()?.diff?.staged ?? {
		text: "",
		truncated: false
	});
	const unstagedDiff = computed(() => data()?.diff?.unstaged ?? {
		text: "",
		truncated: false
	});
	const hasDiff = computed(() => stagedDiff().text.length > 0 || unstagedDiff().text.length > 0);
	let generation = 0;
	effect(() => {
		const key = requestKey();
		const current = ++generation;
		const threadId = untracked(() => props.threadId);
		const runId = untracked(() => activeRunId());
		untracked(() => {
			data.set(null);
			error.set("");
			loading.set(false);
			diffOpen.set(false);
			if (key.length > 0) loading.set(true);
		});
		if (key.length === 0 || threadId.length === 0 || runId.length === 0) return () => {
			generation += 1;
		};
		(async () => {
			try {
				const result = await threadCall({
					op: "attention_changes",
					thread: threadId,
					run_id: runId
				});
				if (current !== generation) return;
				untracked(() => {
					data.set(result);
					loading.set(false);
				});
			} catch (cause) {
				if (current !== generation) return;
				untracked(() => {
					error.set(shortError$3(cause, "Could not read local Git state"));
					loading.set(false);
				});
			}
		})();
		return () => {
			generation += 1;
		};
	});
	const refresh = () => {
		reloadVersion.update((value) => value + 1);
	};
	return (() => {
		const __nsh_hv27 = element("view");
		bindProp(__nsh_hv27, "testID", () => surface() ? "surface-changes" : "room-changes");
		bindProp(__nsh_hv27, "class", () => cn("min-w-0 w-full flex-col", surface() ? "min-h-0 flex-1" : "shrink-0 border-t border-rule"));
		const __nsh_hv28 = element("view");
		prop(__nsh_hv28, "testID", "room-changes-toggle");
		prop(__nsh_hv28, "role", "button");
		bindProp(__nsh_hv28, "accessibilityLabel", () => open() ? "Collapse Changes" : "Expand Changes");
		bindProp(__nsh_hv28, "accessibilityState", () => ({ expanded: open() }));
		prop(__nsh_hv28, "onPress", () => {
			if (surface()) return;
			chosenId.set(open() ? "" : activeRun()?.id ?? "");
			open.set(!open());
		});
		prop(__nsh_hv28, "class", "flex-row items-center justify-between px-3 py-2 active:opacity-80");
		const __nsh_hv29 = element("view");
		prop(__nsh_hv29, "class", "flex-row items-center gap-1.5");
		const __nsh_hv30 = clone(__nsh_ht4$5);
		append(__nsh_hv29, __nsh_hv30);
		insert(__nsh_hv29, component(Icon, {
			get name() {
				return open() ? "ChevronDown" : "ChevronRight";
			},
			size: 12,
			tone: "muted"
		}), __nsh_hv30);
		const __nsh_hv31 = element("view");
		prop(__nsh_hv31, "class", "flex-row items-center gap-1.5");
		insert(__nsh_hv31, [cond(() => totalChanges() !== null, () => (() => {
			const __nsh_hv32 = element("text");
			prop(__nsh_hv32, "testID", "room-changes-count");
			prop(__nsh_hv32, "class", "text-[10px] tabular-nums text-muted");
			insert(__nsh_hv32, () => totalChanges() === 0 ? "clean" : `${totalChanges()}`);
			return __nsh_hv32;
		})()), component(Icon, {
			name: "GitBranch",
			size: 11,
			tone: "muted"
		})]);
		append(__nsh_hv28, __nsh_hv29);
		append(__nsh_hv28, __nsh_hv31);
		append(__nsh_hv27, __nsh_hv28);
		insert(__nsh_hv27, [cond(() => open() || surface(), () => (() => {
			const __nsh_hv33 = element("view");
			prop(__nsh_hv33, "testID", "room-changes-body");
			bindProp(__nsh_hv33, "class", () => surface() ? "min-h-0 flex-1 min-w-0 flex-col" : "min-w-0 flex-col border-t border-rule/70");
			insert(__nsh_hv33, component(ScrollArea, {
				testID: "room-changes-scroll",
				get class() {
					return surface() ? "min-h-0 flex-1" : "max-h-[240px] w-full";
				},
				contentClass: "gap-2 px-3 py-2",
				get children() {
					return [
						(() => {
							const __nsh_hv34 = element("view");
							prop(__nsh_hv34, "class", "min-w-0 flex-row items-center justify-between gap-2");
							const __nsh_hv35 = clone(__nsh_ht5$5);
							append(__nsh_hv34, __nsh_hv35);
							insert(__nsh_hv34, [component(Button$1, {
								variant: "ghost",
								size: "sm",
								class: "h-6 px-1.5",
								accessibilityLabel: "Refresh local Git state",
								get testID() {
									return surface() ? "surface-changes-refresh" : "room-changes-refresh";
								},
								get disabled() {
									return loading() || activeRun() === null;
								},
								onPress: refresh,
								get children() {
									return component(Icon, {
										name: "RefreshCw",
										size: 11,
										tone: "muted"
									});
								}
							}), cond(() => !surface() && props.onOpen !== void 0, () => component(Button$1, {
								variant: "ghost",
								size: "sm",
								class: "h-6 px-1.5",
								accessibilityLabel: "Open Changes in the main view",
								testID: "room-changes-open",
								onPress: () => props.onOpen?.(),
								get children() {
									return [component(Icon, {
										name: "ArrowUpRight",
										size: 11,
										tone: "muted"
									}), clone(__nsh_ht6$5)];
								}
							}))]);
							return __nsh_hv34;
						})(),
						cond(() => candidates().length > 1, () => each(() => candidates(), (run) => (() => {
							const __nsh_hv36 = element("view");
							prop(__nsh_hv36, "role", "button");
							bindProp(__nsh_hv36, "testID", () => `changes-run-${run().id}`);
							bindProp(__nsh_hv36, "accessibilityLabel", () => `Inspect ${run().participant} in ${run().cwd}`);
							bindProp(__nsh_hv36, "accessibilityState", () => ({ selected: run().id === activeRunId() }));
							prop(__nsh_hv36, "onPress", () => chosenId.set(run().id));
							bindProp(__nsh_hv36, "class", () => cn("px-2 py-1 rounded-sm hover:bg-surface", run().id === activeRunId() && "bg-selection"));
							const __nsh_hv37 = element("text");
							prop(__nsh_hv37, "class", "text-[11px] text-ink truncate");
							const __nsh_hv38 = text(" · ");
							append(__nsh_hv37, __nsh_hv38);
							insert(__nsh_hv37, () => run().participant, __nsh_hv38);
							insert(__nsh_hv37, () => run().cwd);
							append(__nsh_hv36, __nsh_hv37);
							return __nsh_hv36;
						})(), (run) => run.id)),
						cond(() => activeRun() === null, () => clone(__nsh_ht7$4)),
						cond(() => activeRun() !== null, () => (() => {
							const __nsh_hv39 = element("text");
							prop(__nsh_hv39, "testID", "room-changes-run");
							prop(__nsh_hv39, "class", "truncate text-[10px] text-muted");
							const __nsh_hv40 = text("Run ");
							const __nsh_hv41 = text(" ·");
							const __nsh_hv42 = text(" · not attributed to an agent");
							append(__nsh_hv39, __nsh_hv40);
							append(__nsh_hv39, __nsh_hv41);
							append(__nsh_hv39, __nsh_hv42);
							insert(__nsh_hv39, () => activeRun()?.provider ?? "local", __nsh_hv41);
							insert(__nsh_hv39, [" ", () => (activeRun()?.id ?? "").slice(0, 8)], __nsh_hv42);
							return __nsh_hv39;
						})()),
						cond(() => activeRun() !== null && loading(), () => clone(__nsh_ht8$4)),
						cond(() => error().length > 0, () => (() => {
							const __nsh_hv43 = element("view");
							prop(__nsh_hv43, "class", "min-w-0 gap-1.5");
							const __nsh_hv44 = element("text");
							bindProp(__nsh_hv44, "testID", () => surface() ? "surface-changes-error" : "room-changes-error");
							prop(__nsh_hv44, "class", "text-[10px] leading-4 text-danger");
							insert(__nsh_hv44, () => error());
							append(__nsh_hv43, __nsh_hv44);
							insert(__nsh_hv43, component(Button$1, {
								variant: "outline",
								size: "sm",
								class: "h-6 px-2",
								testID: "room-changes-retry",
								onPress: refresh,
								get children() {
									return clone(__nsh_ht9$4);
								}
							}));
							return __nsh_hv43;
						})()),
						cond(() => data() !== null, () => [
							(() => {
								const __nsh_hv45 = element("view");
								prop(__nsh_hv45, "class", "min-w-0 gap-1 rounded-md border border-rule bg-card px-2 py-1.5");
								const __nsh_hv46 = element("view");
								prop(__nsh_hv46, "class", "min-w-0 flex-row items-center gap-1.5");
								const __nsh_hv47 = element("text");
								bindProp(__nsh_hv47, "testID", () => surface() ? "surface-changes-branch" : "room-changes-branch");
								prop(__nsh_hv47, "class", "min-w-0 flex-1 truncate font-mono text-[11px] font-medium text-ink");
								insert(__nsh_hv47, () => branchLabel(branch()));
								append(__nsh_hv46, __nsh_hv47);
								insert(__nsh_hv46, component(Icon, {
									name: "GitBranch",
									size: 11,
									tone: "muted"
								}), __nsh_hv47);
								append(__nsh_hv45, __nsh_hv46);
								insert(__nsh_hv45, cond(() => branchDetail(branch()).length > 0, () => (() => {
									const __nsh_hv48 = element("text");
									prop(__nsh_hv48, "testID", "room-changes-branch-detail");
									prop(__nsh_hv48, "class", "min-w-0 truncate text-[10px] text-muted");
									insert(__nsh_hv48, () => branchDetail(branch()));
									return __nsh_hv48;
								})()));
								return __nsh_hv45;
							})(),
							cond(() => totalChanges() === 0, () => (() => {
								const __nsh_hv49 = element("text");
								bindProp(__nsh_hv49, "testID", () => surface() ? "surface-changes-empty" : "room-changes-clean");
								prop(__nsh_hv49, "class", "text-[10px] leading-4 text-muted");
								const __nsh_hv50 = text("Working tree clean.");
								append(__nsh_hv49, __nsh_hv50);
								return __nsh_hv49;
							})()),
							cond(() => stagedTotal() > 0 || staged().length > 0, () => component(ChangesList, {
								title: "Staged",
								testID: "room-changes-staged",
								get entries() {
									return staged();
								},
								get total() {
									return stagedTotal();
								},
								get truncated() {
									return stagedTruncated();
								}
							})),
							cond(() => unstagedTotal() > 0 || unstaged().length > 0, () => component(ChangesList, {
								title: "Working tree",
								testID: "room-changes-unstaged",
								get entries() {
									return unstaged();
								},
								get total() {
									return unstagedTotal();
								},
								get truncated() {
									return unstagedTruncated();
								}
							})),
							cond(() => untrackedTotal() > 0 || untrackedFiles().length > 0, () => component(UntrackedList, {
								get paths() {
									return untrackedFiles();
								},
								get total() {
									return untrackedTotal();
								},
								get truncated() {
									return untrackedTruncated();
								}
							})),
							cond(() => surface() && hasDiff(), () => (() => {
								const __nsh_hv51 = element("view");
								prop(__nsh_hv51, "testID", "surface-changes-diffs");
								prop(__nsh_hv51, "class", "min-w-0 gap-2");
								insert(__nsh_hv51, [cond(() => stagedDiff().text.length > 0, () => component(DiffBlock, {
									title: "Staged diff",
									testID: "surface-changes-diff-staged",
									get section() {
										return stagedDiff();
									}
								})), cond(() => unstagedDiff().text.length > 0, () => component(DiffBlock, {
									title: "Working tree diff",
									testID: "surface-changes-diff-unstaged",
									get section() {
										return unstagedDiff();
									}
								}))]);
								return __nsh_hv51;
							})()),
							(() => {
								const __nsh_hv52 = element("view");
								prop(__nsh_hv52, "class", "min-w-0 flex-row items-center gap-2");
								insert(__nsh_hv52, [component(Button$1, {
									variant: "outline",
									size: "sm",
									class: "h-6 px-2",
									get testID() {
										return surface() ? "surface-changes-diff-open" : "room-changes-diff-open";
									},
									get disabled() {
										return !hasDiff();
									},
									onPress: () => diffOpen.set(true),
									get children() {
										return [component(Icon, {
											name: "GitCompare",
											size: 11,
											tone: "muted"
										}), clone(__nsh_ht10$4)];
									}
								}), cond(() => !hasDiff(), () => clone(__nsh_ht11$4))]);
								return __nsh_hv52;
							})()
						])
					];
				}
			}));
			return __nsh_hv33;
		})()), component(Modal, {
			get open() {
				return diffOpen();
			},
			title: "Local changes diff",
			description: "Read-only Git diff from the Run working directory. Local changes are not attributed to an agent.",
			onOpenChange: (next) => {
				if (!next) diffOpen.set(false);
			},
			get footer() {
				return component(Button$1, {
					variant: "outline",
					onPress: () => diffOpen.set(false),
					get children() {
						return clone(__nsh_ht12$4);
					}
				});
			},
			get children() {
				return component(ScrollArea, {
					class: "max-h-[420px]",
					contentClass: "gap-3",
					get children() {
						return [
							cond(() => stagedDiff().text.length > 0, () => component(DiffBlock, {
								title: "Staged diff",
								testID: "room-changes-staged-diff",
								get section() {
									return stagedDiff();
								}
							})),
							cond(() => unstagedDiff().text.length > 0, () => component(DiffBlock, {
								title: "Working tree diff",
								testID: "room-changes-unstaged-diff",
								get section() {
									return unstagedDiff();
								}
							})),
							cond(() => !hasDiff(), () => clone(__nsh_ht13$3))
						];
					}
				});
			}
		})]);
		return __nsh_hv27;
	})();
}
/** Full-width Changes Surface for the foreground Thread. */
function ChangesSurface(props) {
	return component(RoomChanges, {
		get threadId() {
			return props.threadId;
		},
		get runs() {
			return props.runs;
		},
		mode: "surface"
	});
}

//#endregion
//#region src/console/activity-layout.ts
/** Layout defaults tuned for the 290px right-hand activity rail. */
const ACTIVITY_GRAPH_DEFAULT_WIDTH = 290;
const ACTIVITY_ROW_HEIGHT = 48;
const ACTIVITY_COMPACT_ROW_HEIGHT = 28;
const LANE_WIDTH = 16;
const LANE_PADDING = 8;
const COMPACT_INDENT_STEP = 8;
const COMPACT_INDENT_PADDING = 8;
const MAX_VISIBLE_LANES = 4;
const MAX_TREE_INDENT = 4;
function activityKind(value) {
	switch (String(value ?? "").trim().toLowerCase()) {
		case "agent": return "agent";
		case "subagent": return "subagent";
		case "terminal": return "terminal";
		case "tool": return "tool";
		case "check": return "check";
		default: return "other";
	}
}
function activityKindLabel(kind) {
	return kind === "other" ? "activity" : kind;
}
function activityState(value) {
	switch (String(value ?? "").trim().toLowerCase()) {
		case "running": return "running";
		case "waiting": return "waiting";
		case "completed": return "completed";
		case "failed": return "failed";
		case "cancelled": return "cancelled";
		default: return "unknown";
	}
}
function activityStateLabel(state) {
	return state;
}
function activityStateTone(state) {
	switch (state) {
		case "running": return "verified";
		case "waiting": return "warn";
		case "failed": return "danger";
		default: return "muted";
	}
}
/**
* Maps declared edge kinds onto graph roles. The daemon writes "awaits",
* "returns" and "references"; singular aliases and "fork" remain supported.
*/
function activityEdgeRole(kind) {
	switch (String(kind ?? "").trim().toLowerCase()) {
		case "wait":
		case "waits":
		case "await":
		case "awaits": return "wait";
		case "return":
		case "returns": return "return";
		case "fork":
		case "forks": return "fork";
		case "parent": return "parent";
		case "reference":
		case "references": return "reference";
		default: return "other";
	}
}
function sanitizeWidth(width) {
	return typeof width === "number" && Number.isFinite(width) && width > 0 ? width : 290;
}
/** Maximum visible git lanes that fit a rail of `width` points. */
function maxLanesForWidth(width) {
	const available = sanitizeWidth(width);
	return Math.max(1, Math.min(4, Math.floor(available / 64)));
}
/** Maximum compact-tree indent steps that fit a rail of `width` points. */
function maxIndentForWidth(width) {
	const available = sanitizeWidth(width);
	return Math.max(0, Math.min(4, Math.floor((available - 120) / 40)));
}
/** X coordinate of a gutter column's center for the active mode. */
function activityColumnX(mode, column) {
	const safeColumn = Number.isFinite(column) && column > 0 ? Math.floor(column) : 0;
	return mode === "tree" ? 8 + safeColumn * 8 : 8 + safeColumn * 16;
}
function normalizeActivities(activities) {
	const source = Array.isArray(activities) ? activities : [];
	const candidates = [];
	for (let inputIndex = 0; inputIndex < source.length; inputIndex += 1) {
		const activity = source[inputIndex];
		if (!activity || typeof activity !== "object") continue;
		const rawSeq = activity.seq;
		const seq = typeof rawSeq === "number" && Number.isFinite(rawSeq) ? rawSeq : Number.POSITIVE_INFINITY;
		candidates.push({
			activity,
			id: typeof activity.id === "string" ? activity.id : String(activity.id ?? ""),
			inputIndex,
			seq
		});
	}
	candidates.sort((left, right) => {
		if (left.seq !== right.seq) return left.seq < right.seq ? -1 : 1;
		return left.inputIndex - right.inputIndex;
	});
	const seen = /* @__PURE__ */ new Set();
	const items = [];
	let duplicateCount = 0;
	for (const candidate of candidates) {
		if (seen.has(candidate.id)) {
			duplicateCount += 1;
			continue;
		}
		seen.add(candidate.id);
		items.push(candidate);
	}
	return {
		items,
		duplicateCount
	};
}
function buildForest(activities) {
	const { items, duplicateCount } = normalizeActivities(activities);
	const count = items.length;
	const idToIndex = /* @__PURE__ */ new Map();
	for (let index = 0; index < count; index += 1) {
		const id = items[index].id;
		if (!idToIndex.has(id)) idToIndex.set(id, index);
	}
	const parentIndex = new Array(count).fill(null);
	const missingParent = new Array(count).fill(false);
	const cycleBroken = new Array(count).fill(false);
	for (let index = 0; index < count; index += 1) {
		const rawParent = items[index].activity.parent;
		if (typeof rawParent !== "string" || rawParent.trim() === "") continue;
		const parent = idToIndex.get(rawParent);
		if (parent === void 0) {
			missingParent[index] = true;
			continue;
		}
		parentIndex[index] = parent;
	}
	const state = new Uint8Array(count);
	for (let start = 0; start < count; start += 1) {
		if (state[start] !== 0) continue;
		const path = [];
		const position = /* @__PURE__ */ new Map();
		let current = start;
		while (current !== null) {
			const currentState = state[current];
			if (currentState === 2) break;
			if (currentState === 1) {
				const cycleStart = position.get(current);
				if (cycleStart !== void 0) {
					let breakNode = path[cycleStart];
					for (let k = cycleStart + 1; k < path.length; k += 1) if (path[k] < breakNode) breakNode = path[k];
					parentIndex[breakNode] = null;
					cycleBroken[breakNode] = true;
				}
				break;
			}
			state[current] = 1;
			position.set(current, path.length);
			path.push(current);
			current = parentIndex[current];
		}
		for (const node of path) state[node] = 2;
	}
	const depth = new Array(count).fill(-1);
	for (let index = 0; index < count; index += 1) {
		if (depth[index] !== -1) continue;
		const chain = [];
		let current = index;
		while (current !== null && depth[current] === -1) {
			chain.push(current);
			current = parentIndex[current];
		}
		let nextDepth = current !== null ? depth[current] : -1;
		for (let k = chain.length - 1; k >= 0; k -= 1) {
			nextDepth += 1;
			depth[chain[k]] = nextDepth;
		}
	}
	const children = Array.from({ length: count }, () => []);
	for (let index = 0; index < count; index += 1) {
		const parent = parentIndex[index];
		if (parent !== null) children[parent].push(index);
	}
	const hasLaterSibling = new Array(count).fill(false);
	for (const kids of children) for (let k = 0; k < kids.length - 1; k += 1) hasLaterSibling[kids[k]] = true;
	const declared = [];
	const seenEdges = /* @__PURE__ */ new Set();
	for (let index = 0; index < count; index += 1) {
		const parent = parentIndex[index];
		if (parent !== null) seenEdges.add(`${parent}|parent|${index}`);
	}
	for (let from = 0; from < count; from += 1) {
		const edges = items[from].activity.edges;
		if (!Array.isArray(edges)) continue;
		for (const edge of edges) {
			if (!edge || typeof edge !== "object") continue;
			const targetId = typeof edge.target === "string" ? edge.target : "";
			if (!targetId) continue;
			const to = idToIndex.get(targetId);
			if (to === void 0 || to === from) continue;
			const trimmedKind = (typeof edge.kind === "string" ? edge.kind : "").trim();
			const kind = trimmedKind.toLowerCase() || "other";
			const key = `${from}|${kind}|${to}`;
			if (seenEdges.has(key)) continue;
			seenEdges.add(key);
			declared.push({
				from,
				to,
				kind,
				rawKind: trimmedKind || kind,
				structural: false
			});
		}
	}
	return {
		items,
		duplicateCount,
		idToIndex,
		parentIndex,
		children,
		depth,
		missingParent,
		cycleBroken,
		hasLaterSibling,
		declared
	};
}
function allocateLane(pending, forbid) {
	for (let index = 0; index < pending.length; index += 1) if (index !== forbid && pending[index] === null) return index;
	pending.push(null);
	return pending.length - 1;
}
/**
* Use child lookahead for an initial snapshot only. A live graph pins lanes
* from the previous paint; a late child forks around an occupied old lane.
*/
function computeGraphGeometry(forest, maxLanes, previous) {
	const count = forest.items.length;
	const lane = new Array(count).fill(0);
	const visibleLane = new Array(count).fill(0);
	const laneClamped = new Array(count).fill(false);
	const through = Array.from({ length: count }, () => []);
	const top = Array.from({ length: count }, () => []);
	const bottom = Array.from({ length: count }, () => []);
	if (count === 0) return {
		lane,
		visibleLane,
		laneClamped,
		through,
		top,
		bottom,
		laneCount: 0,
		visibleLaneCount: 0
	};
	const futureChildren = new Array(count).fill(0);
	for (let index = 0; index < count; index += 1) for (const child of forest.children[index]) if (child > index) futureChildren[index] += 1;
	const pending = [];
	const firstChildTaken = /* @__PURE__ */ new Set();
	let laneCount = 0;
	for (let index = 0; index < count; index += 1) {
		const before = pending.slice();
		const parent = forest.parentIndex[index];
		let chosen;
		let continued = false;
		const prior = previous?.get(forest.items[index].id);
		if (prior !== void 0) {
			chosen = prior;
			while (pending.length <= chosen) pending.push(null);
			continued = parent !== null && parent < index && pending[chosen] === forest.items[parent].id;
			if (!continued) before[chosen] = null;
		} else if (parent !== null && parent < index) {
			const parentLane = lane[parent];
			if (!firstChildTaken.has(parent) && pending[parentLane] === forest.items[parent].id) {
				chosen = parentLane;
				continued = true;
			} else chosen = allocateLane(pending, parentLane);
		} else chosen = allocateLane(pending, -1);
		if (continued && parent !== null) firstChildTaken.add(parent);
		lane[index] = chosen;
		if (chosen + 1 > laneCount) laneCount = chosen + 1;
		visibleLane[index] = Math.min(chosen, maxLanes - 1);
		laneClamped[index] = chosen > maxLanes - 1;
		pending[chosen] = futureChildren[index] > 0 ? forest.items[index].id : null;
		const topSet = /* @__PURE__ */ new Set();
		const bottomSet = /* @__PURE__ */ new Set();
		const throughSet = /* @__PURE__ */ new Set();
		const length = Math.max(before.length, pending.length);
		for (let raw = 0; raw < length; raw += 1) {
			const had = raw < before.length ? before[raw] : null;
			const has = raw < pending.length ? pending[raw] : null;
			const clamped = Math.min(raw, maxLanes - 1);
			if (raw === chosen) {
				if (had !== null) topSet.add(clamped);
				if (has !== null) bottomSet.add(clamped);
				continue;
			}
			if (had !== null && has !== null) throughSet.add(clamped);
			else if (had !== null) topSet.add(clamped);
			else if (has !== null) bottomSet.add(clamped);
		}
		through[index] = [...throughSet].sort((left, right) => left - right);
		top[index] = [...topSet].sort((left, right) => left - right);
		bottom[index] = [...bottomSet].sort((left, right) => left - right);
	}
	return {
		lane,
		visibleLane,
		laneClamped,
		through,
		top,
		bottom,
		laneCount,
		visibleLaneCount: Math.min(laneCount, maxLanes)
	};
}
/**
* Compact tree in depth-first pre-order. Indentation is the parent depth,
* clamped to the rail; ancestors with later siblings keep a vertical guide.
*/
function computeTreeGeometry(forest, maxIndent) {
	const count = forest.items.length;
	const order = [];
	const position = new Array(count).fill(-1);
	const column = new Array(count).fill(0);
	const through = Array.from({ length: count }, () => []);
	const top = Array.from({ length: count }, () => []);
	const bottom = Array.from({ length: count }, () => []);
	const elbowFrom = new Array(count).fill(null);
	if (count === 0) return {
		order,
		position,
		column,
		through,
		top,
		bottom,
		elbowFrom,
		maxDepth: 0,
		columnCount: 0
	};
	const stack = [];
	for (let index = count - 1; index >= 0; index -= 1) if (forest.parentIndex[index] === null) stack.push(index);
	while (stack.length > 0) {
		const current = stack.pop();
		if (current === void 0) break;
		order.push(current);
		const kids = forest.children[current];
		for (let k = kids.length - 1; k >= 0; k -= 1) stack.push(kids[k]);
	}
	if (order.length < count) {
		const reached = new Set(order);
		for (let index = 0; index < count; index += 1) if (!reached.has(index)) order.push(index);
	}
	let maxDepth = 0;
	for (let index = 0; index < count; index += 1) {
		const depth = forest.depth[index];
		if (depth > maxDepth) maxDepth = depth;
		column[index] = Math.min(depth, maxIndent);
	}
	for (let row = 0; row < order.length; row += 1) position[order[row]] = row;
	let columnCount = 1;
	for (const activityIndex of order) {
		const parent = forest.parentIndex[activityIndex];
		const depth = forest.depth[activityIndex];
		const ownColumn = column[activityIndex];
		if (ownColumn + 1 > columnCount) columnCount = ownColumn + 1;
		if (parent === null) {
			elbowFrom[activityIndex] = null;
			top[activityIndex] = [];
			through[activityIndex] = [];
		} else {
			const parentColumn = column[parent];
			elbowFrom[activityIndex] = parentColumn !== ownColumn ? parentColumn : null;
			top[activityIndex] = [parentColumn];
			const guideSet = new Set(through[parent]);
			if (forest.hasLaterSibling[parent] && depth >= 2) guideSet.add(Math.min(depth - 2, maxIndent));
			through[activityIndex] = [...guideSet].sort((left, right) => left - right);
		}
		const bottomSet = /* @__PURE__ */ new Set();
		if (forest.children[activityIndex].length > 0) bottomSet.add(ownColumn);
		if (parent !== null && forest.hasLaterSibling[activityIndex]) bottomSet.add(column[parent]);
		bottom[activityIndex] = [...bottomSet].sort((left, right) => left - right);
	}
	return {
		order,
		position,
		column,
		through,
		top,
		bottom,
		elbowFrom,
		maxDepth,
		columnCount
	};
}
function edgeDrafts(forest) {
	const drafts = [];
	for (let to = 0; to < forest.items.length; to += 1) {
		const from = forest.parentIndex[to];
		if (from === null) continue;
		drafts.push({
			from,
			to,
			kind: "parent",
			rawKind: "parent",
			structural: true
		});
	}
	for (const edge of forest.declared) drafts.push(edge);
	return drafts;
}
/**
* Compute the activity graph layout for a git-lane graph (default) or compact
* tree, clamped to the rail width. Relations come only from `parent` and
* `edges`; missing parents become roots, cycles are broken deterministically,
* duplicate ids keep their earliest seq, and self/unknown edges are dropped.
*/
function layoutActivities(activities, options = {}) {
	const mode = options.compact ? "tree" : "graph";
	const width = sanitizeWidth(options.width);
	const maxLanes = typeof options.maxLanes === "number" && Number.isFinite(options.maxLanes) ? Math.max(1, Math.floor(options.maxLanes)) : maxLanesForWidth(width);
	const maxIndent = typeof options.maxIndent === "number" && Number.isFinite(options.maxIndent) ? Math.max(0, Math.floor(options.maxIndent)) : maxIndentForWidth(width);
	const forest = buildForest(activities);
	const graph = computeGraphGeometry(forest, maxLanes, options.previousLanes);
	const tree = computeTreeGeometry(forest, maxIndent);
	const count = forest.items.length;
	const rows = (mode === "tree" ? tree.order : Array.from({ length: count }, (_, index) => index)).map((activityIndex, rowIndex) => {
		const item = forest.items[activityIndex];
		const parent = forest.parentIndex[activityIndex];
		const inTree = mode === "tree";
		const column = inTree ? tree.column[activityIndex] : graph.visibleLane[activityIndex];
		return {
			activity: item.activity,
			id: item.id,
			row: rowIndex,
			order: activityIndex,
			seq: item.seq,
			kind: activityKind(item.activity.kind),
			state: activityState(item.activity.state),
			lane: graph.lane[activityIndex],
			visibleLane: graph.visibleLane[activityIndex],
			laneClamped: graph.laneClamped[activityIndex],
			depth: forest.depth[activityIndex],
			indent: tree.column[activityIndex],
			indentClamped: forest.depth[activityIndex] > maxIndent,
			column,
			parent: parent !== null ? forest.items[parent].id : null,
			missingParent: forest.missingParent[activityIndex],
			cycleBroken: forest.cycleBroken[activityIndex],
			hasChildren: forest.children[activityIndex].length > 0,
			hasLaterSibling: forest.hasLaterSibling[activityIndex],
			through: inTree ? tree.through[activityIndex] : graph.through[activityIndex],
			top: inTree ? tree.top[activityIndex] : graph.top[activityIndex],
			bottom: inTree ? tree.bottom[activityIndex] : graph.bottom[activityIndex],
			elbowFrom: inTree ? tree.elbowFrom[activityIndex] : null
		};
	});
	const positionOf = (activityIndex) => mode === "tree" ? tree.position[activityIndex] : activityIndex;
	const columnOf = (activityIndex) => mode === "tree" ? tree.column[activityIndex] : graph.visibleLane[activityIndex];
	const nextInLane = /* @__PURE__ */ new Map();
	const connected = /* @__PURE__ */ new Set();
	for (let i = 0; i < count; i++) {
		const parent = forest.parentIndex[i];
		const previous = nextInLane.get(graph.lane[i]);
		if (parent !== null && parent === previous) connected.add(i);
		nextInLane.set(graph.lane[i], i);
	}
	const edges = edgeDrafts(forest).map((draft) => {
		const fromRow = positionOf(draft.from);
		const toRow = positionOf(draft.to);
		const fromColumn = columnOf(draft.from);
		const toColumn = columnOf(draft.to);
		const direction = toRow > fromRow ? "down" : toRow < fromRow ? "up" : "same";
		const drawn = draft.structural ? mode === "graph" && (!connected.has(draft.to) || toRow < fromRow) : true;
		const fromId = forest.items[draft.from].id;
		const toId = forest.items[draft.to].id;
		return {
			id: `${fromId}|${draft.kind}|${toId}`,
			kind: draft.kind,
			rawKind: draft.rawKind,
			role: activityEdgeRole(draft.kind),
			from: fromId,
			to: toId,
			fromRow,
			toRow,
			fromColumn,
			toColumn,
			direction,
			drawn
		};
	});
	const columns = count === 0 ? 0 : mode === "tree" ? tree.columnCount : graph.visibleLaneCount;
	const gutterWidth = columns === 0 ? 0 : mode === "tree" ? 16 + Math.max(0, columns - 1) * 8 : 16 + Math.max(0, columns - 1) * 16;
	const clamped = mode === "tree" ? rows.some((row) => row.indentClamped) : rows.some((row) => row.laneClamped);
	return {
		mode,
		width,
		rows,
		edges,
		laneCount: graph.laneCount,
		columns,
		gutterWidth,
		rowHeight: mode === "tree" ? 28 : 48,
		maxDepth: tree.maxDepth,
		maxLanes,
		maxIndent,
		duplicateCount: forest.duplicateCount,
		clamped
	};
}
/** Keep roots, active paths and anything the user must decide. An orphan is a
* visible entry point, not evidence that two unrelated calls belong together. */
function glanceActivities(items, requested) {
	const byId = new Map(items.map((a) => [a.id, a]));
	const visible = /* @__PURE__ */ new Set();
	const paths = [...requested];
	for (const a of items) {
		if (!a.parent || !byId.has(a.parent) || a.state === "running" || a.state === "waiting") paths.push(a.id);
		if (a.state === "running" || a.state === "waiting") {
			for (const edge of a.edges ?? []) if (edge.kind === "awaits") paths.push(edge.target);
		}
	}
	for (const id of paths) {
		let cursor = byId.get(id);
		while (cursor && !visible.has(cursor.id)) {
			visible.add(cursor.id);
			cursor = cursor.parent ? byId.get(cursor.parent) : void 0;
		}
	}
	return items.filter((a) => visible.has(a.id));
}

//#endregion
//#region src/console/activity-graph.tsx
const __nsh_ht0$5 = template([
	"text",
	{
		testID: "activity-graph-empty",
		class: "px-3 py-3 text-[12px] leading-5 text-muted"
	},
	"No activity yet"
]);
const KIND_ICONS = {
	agent: "Bot",
	subagent: "GitFork",
	terminal: "Terminal",
	tool: "Cpu",
	check: "CheckCircle2",
	other: "Activity"
};
const STATE_TEXT_CLASS = {
	verified: "text-verified",
	warn: "text-warn",
	danger: "text-danger",
	muted: "text-muted"
};
function activityTitle(row) {
	return (typeof row.activity.title === "string" ? row.activity.title.trim() : "") || row.id || "Untitled activity";
}
function activityMeta(activity) {
	const parts = [];
	if (typeof activity.detail === "string" && activity.detail.trim()) parts.push(activity.detail.trim());
	if (typeof activity.participant === "string" && activity.participant.trim()) parts.push(activity.participant.trim());
	return parts.join(" · ");
}
function edgeStroke(edge, palette) {
	switch (edge.role) {
		case "wait": return palette.warn;
		case "return": return palette.ink;
		case "fork": return palette.muted;
		case "reference":
		case "parent": return palette.rule;
		default: return palette.muted;
	}
}
function drawActivityGraph(cx, layout, selectedId) {
	const { width, height } = cx.canvas;
	cx.clearRect(0, 0, width, height);
	if (layout.rows.length === 0) return;
	cx.lineCap = "round";
	cx.lineJoin = "round";
	const palette = {
		rule: token("rule"),
		muted: token("muted"),
		ink: token("ink"),
		background: token("background"),
		verified: token("verified"),
		warn: token("warn"),
		danger: token("danger")
	};
	const rowHeight = layout.rowHeight;
	const xOf = (column) => activityColumnX(layout.mode, column);
	const midY = (row) => row * rowHeight + rowHeight / 2;
	cx.strokeStyle = palette.rule;
	cx.lineWidth = 1.5;
	for (const row of layout.rows) {
		const top = row.row * rowHeight;
		const bottom = top + rowHeight;
		const center = top + rowHeight / 2;
		for (const column of row.through) {
			const x = xOf(column);
			cx.beginPath();
			cx.moveTo(x, top);
			cx.lineTo(x, bottom);
			cx.stroke();
		}
		for (const column of row.top) {
			const x = xOf(column);
			cx.beginPath();
			cx.moveTo(x, top);
			cx.lineTo(x, center);
			cx.stroke();
		}
		for (const column of row.bottom) {
			const x = xOf(column);
			cx.beginPath();
			cx.moveTo(x, center);
			cx.lineTo(x, bottom);
			cx.stroke();
		}
		if (row.elbowFrom !== null) {
			cx.beginPath();
			cx.moveTo(xOf(row.elbowFrom), center);
			cx.lineTo(xOf(row.column), center);
			cx.stroke();
		}
	}
	for (const edge of layout.edges) {
		if (!edge.drawn) continue;
		const x0 = xOf(edge.fromColumn);
		const y0 = midY(edge.fromRow);
		const x1 = xOf(edge.toColumn);
		const y1 = midY(edge.toRow);
		cx.strokeStyle = edgeStroke(edge, palette);
		cx.lineWidth = edge.role === "wait" ? 1.4 : 1.25;
		cx.beginPath();
		cx.moveTo(x0, y0);
		if (x0 === x1) cx.lineTo(x1, y1);
		else {
			const half = (y1 - y0) * .5;
			cx.bezierCurveTo(x0, y0 + half, x1, y1 - half, x1, y1);
		}
		cx.stroke();
	}
	for (const row of layout.rows) {
		const x = xOf(row.column);
		const y = midY(row.row);
		const state = row.state;
		const selected = selectedId !== void 0 && row.id === selectedId;
		const active = state === "running" || state === "waiting" || state === "failed";
		const fill = state === "running" ? palette.verified : state === "waiting" ? palette.warn : state === "failed" ? palette.danger : state === "completed" ? palette.muted : palette.background;
		if (active) {
			cx.globalAlpha = .22;
			cx.beginPath();
			cx.arc(x, y, 7, 0, Math.PI * 2);
			cx.fillStyle = fill;
			cx.fill();
			cx.globalAlpha = 1;
		}
		cx.beginPath();
		cx.arc(x, y, active ? 4 : 3.5, 0, Math.PI * 2);
		if (state === "cancelled" || state === "unknown") {
			cx.fillStyle = palette.background;
			cx.fill();
			cx.strokeStyle = palette.muted;
			cx.lineWidth = 1.4;
			cx.stroke();
		} else {
			cx.fillStyle = fill;
			cx.fill();
		}
		if (selected) {
			cx.beginPath();
			cx.arc(x, y, 8, 0, Math.PI * 2);
			cx.strokeStyle = palette.ink;
			cx.lineWidth = 1.2;
			cx.stroke();
		}
	}
}
function ActivityRowItem(props) {
	const row = () => props.row;
	const layout = () => props.layout;
	const selected = () => props.selected;
	const compact = () => props.compact;
	const title = () => activityTitle(row());
	const meta = () => activityMeta(row().activity);
	const stateClass = () => STATE_TEXT_CLASS[activityStateTone(row().state)];
	const rowClass = () => cn("w-full min-w-0 border-b border-rule/70 last:border-b-0 active:opacity-85", selected() ? "bg-selection" : "hover:bg-surface/60", compact() ? "flex-row items-center gap-1.5" : "flex-col justify-center gap-0.5");
	return (() => {
		const __nsh_hv0 = element("view");
		bindProp(__nsh_hv0, "testID", () => `activity-row-${row().id}`);
		prop(__nsh_hv0, "role", "button");
		bindProp(__nsh_hv0, "accessibilityLabel", () => `${title()}, ${activityKindLabel(row().kind)}, ${activityStateLabel(row().state)}`);
		bindProp(__nsh_hv0, "accessibilityState", () => ({ selected: selected() }));
		prop(__nsh_hv0, "onPress", () => props.onSelect(row().id));
		bindProp(__nsh_hv0, "class", () => rowClass());
		bindProp(__nsh_hv0, "style", () => ({
			height: layout().rowHeight,
			paddingLeft: layout().gutterWidth + 4,
			paddingRight: compact() ? 8 : 10,
			overflow: "hidden"
		}));
		insert(__nsh_hv0, cond(() => compact(), () => [
			component(Icon, {
				get name() {
					return KIND_ICONS[row().kind];
				},
				size: 12,
				get tone() {
					return selected() ? "ink" : "muted";
				}
			}),
			(() => {
				const __nsh_hv7 = element("text");
				bindProp(__nsh_hv7, "class", () => cn("min-w-0 flex-1 shrink truncate text-[12px] leading-4", selected() ? "font-semibold text-ink" : "text-ink"));
				insert(__nsh_hv7, () => title());
				return __nsh_hv7;
			})(),
			(() => {
				const __nsh_hv8 = element("text");
				bindProp(__nsh_hv8, "class", () => cn("shrink-0 text-[11px] leading-4", stateClass()));
				insert(__nsh_hv8, () => activityStateLabel(row().state));
				return __nsh_hv8;
			})()
		], () => [(() => {
			const __nsh_hv1 = element("view");
			prop(__nsh_hv1, "class", "min-w-0 flex-row items-center gap-1.5");
			const __nsh_hv2 = element("text");
			bindProp(__nsh_hv2, "class", () => cn("min-w-0 flex-1 shrink truncate text-[13px] leading-4", selected() ? "font-semibold text-ink" : "font-medium text-ink"));
			insert(__nsh_hv2, () => title());
			append(__nsh_hv1, __nsh_hv2);
			insert(__nsh_hv1, component(Icon, {
				get name() {
					return KIND_ICONS[row().kind];
				},
				size: 12,
				get tone() {
					return selected() ? "ink" : "muted";
				}
			}), __nsh_hv2);
			return __nsh_hv1;
		})(), (() => {
			const __nsh_hv3 = element("view");
			prop(__nsh_hv3, "class", "min-w-0 flex-row items-center gap-1.5");
			const __nsh_hv4 = element("text");
			prop(__nsh_hv4, "class", "shrink-0 text-[11px] leading-4 text-muted");
			insert(__nsh_hv4, () => activityKindLabel(row().kind));
			const __nsh_hv5 = element("text");
			bindProp(__nsh_hv5, "class", () => cn("shrink-0 text-[11px] leading-4", stateClass()));
			insert(__nsh_hv5, () => activityStateLabel(row().state));
			append(__nsh_hv3, __nsh_hv4);
			append(__nsh_hv3, __nsh_hv5);
			insert(__nsh_hv3, cond(() => Boolean(meta()), () => (() => {
				const __nsh_hv6 = element("text");
				prop(__nsh_hv6, "class", "min-w-0 flex-1 shrink truncate text-[11px] leading-4 text-muted");
				insert(__nsh_hv6, () => meta());
				return __nsh_hv6;
			})()));
			return __nsh_hv3;
		})()]));
		return __nsh_hv0;
	})();
}
/** Native git-lane activity graph (or compact tree) sized for the 290px rail. */
function ActivityGraph(props) {
	let previousLanes = /* @__PURE__ */ new Map();
	const layout = computed(() => {
		const next = layoutActivities(props.activities ?? [], {
			compact: Boolean(props.compact),
			previousLanes
		});
		previousLanes = new Map(next.rows.map((row) => [row.id, row.lane]));
		return next;
	});
	const selectedId = () => props.selected;
	const compact = () => Boolean(props.compact);
	return (() => {
		const __nsh_hv9 = element("view");
		prop(__nsh_hv9, "testID", "activity-graph");
		prop(__nsh_hv9, "class", "min-w-0 w-full flex-col");
		insert(__nsh_hv9, cond(() => layout().rows.length > 0, () => (() => {
			const __nsh_hv10 = element("view");
			prop(__nsh_hv10, "testID", "activity-graph-rows");
			prop(__nsh_hv10, "class", "relative w-full min-w-0");
			insert(__nsh_hv10, [each(() => layout().rows, (row) => component(ActivityRowItem, {
				get row() {
					return row();
				},
				get layout() {
					return layout();
				},
				get selected() {
					return selectedId() === row().id;
				},
				get compact() {
					return compact();
				},
				get onSelect() {
					return props.onSelect;
				}
			}), (row) => row.id), component(Canvas, {
				testID: "activity-graph-canvas",
				get style() {
					return {
						position: "absolute",
						left: 0,
						top: 0,
						width: layout().gutterWidth,
						height: layout().rows.length * layout().rowHeight,
						pointerEvents: "none",
						zIndex: 5
					};
				},
				draw: (cx) => {
					drawActivityGraph(cx, layout(), selectedId());
				}
			})]);
			return __nsh_hv10;
		})(), () => clone(__nsh_ht0$5)));
		return __nsh_hv9;
	})();
}

//#endregion
//#region src/screens/room-activity.tsx
const __nsh_ht0$4 = template([
	"text",
	{ class: "text-[12px] font-semibold text-ink" },
	"Terminal"
]);
const __nsh_ht1$4 = template(["view", { class: "flex-1" }]);
const __nsh_ht2$4 = template([
	"text",
	{ class: "text-[11px] font-medium" },
	"Stop"
]);
const __nsh_ht3$4 = template([
	"text",
	{ class: "text-[11px] leading-4 text-muted" },
	"Child terminal call — only root terminal activities owned by this Thread can be read, given input, or stopped."
]);
const __nsh_ht4$4 = template([
	"text",
	{ class: "text-[11px] font-medium" },
	"Send"
]);
const __nsh_ht5$4 = template([
	"text",
	{ class: "text-[10px] text-muted" },
	"Terminal session ended."
]);
const __nsh_ht6$4 = template([
	"text",
	{ class: "font-mono text-[10px] uppercase tracking-[0.08em] text-muted" },
	"Source"
]);
const __nsh_ht7$3 = template([
	"text",
	{ class: "w-16 shrink-0 text-[10px] text-muted" },
	"Thread"
]);
const __nsh_ht8$3 = template([
	"text",
	{ class: "w-16 shrink-0 text-[10px] text-muted" },
	"Origin"
]);
const __nsh_ht9$3 = template([
	"text",
	{ class: "w-16 shrink-0 text-[10px] text-muted" },
	"Parent"
]);
const __nsh_ht10$3 = template([
	"text",
	{ class: "w-16 shrink-0 text-[10px] text-muted" },
	"Job"
]);
const __nsh_ht11$3 = template([
	"text",
	{ class: "text-[10px] font-medium" },
	"Cancel run"
]);
const __nsh_ht12$3 = template([
	"text",
	{ class: "w-16 shrink-0 text-[10px] text-muted" },
	"Result"
]);
const __nsh_ht13$2 = template([
	"text",
	{ class: "font-mono text-[10px] uppercase tracking-[0.08em] text-muted" },
	"Detail"
]);
const __nsh_ht14$2 = template([
	"text",
	{ class: "font-mono text-[10px] uppercase tracking-[0.08em] text-muted" },
	"Child calls"
]);
const __nsh_ht15$2 = template([
	"text",
	{ class: "text-[11px] text-muted" },
	"No child calls recorded."
]);
const __nsh_ht16$2 = template([
	"text",
	{ class: "font-mono text-[10px] uppercase tracking-[0.08em] text-muted" },
	"Version results"
]);
const __nsh_ht17$2 = template([
	"text",
	{ class: "text-[10px] leading-4 text-muted" },
	"Result Version recorded on this activity; Version metadata is not loaded yet."
]);
const __nsh_ht18$2 = template([
	"text",
	{ class: "text-[11px] text-muted" },
	"No Version result linked to this activity yet."
]);
const __nsh_ht19$2 = template([
	"text",
	{ class: "text-[10px] font-medium" },
	"View version"
]);
const __nsh_ht20$2 = template([
	"text",
	{ class: "font-mono text-[10px] uppercase tracking-[0.08em] text-muted" },
	"Parallel forks"
]);
const __nsh_ht21$2 = template([
	"text",
	{ class: "text-[10px] font-medium" },
	"View fork"
]);
const __nsh_ht22$2 = template([
	"view",
	{
		testID: "activity-surface-empty",
		class: "flex-1 items-center justify-center gap-2 p-6"
	},
	[
		"text",
		{ class: "text-[13px] font-medium text-ink" },
		"Activity not available"
	],
	[
		"text",
		{ class: "max-w-[360px] text-center text-[12px] leading-5 text-muted" },
		"This activity is not in the local snapshot. Open Live graph to choose another activity."
	]
]);
const __nsh_ht23$2 = template([
	"text",
	{ class: "text-[12px] font-medium text-ink" },
	"Live graph"
]);
const __nsh_ht24$2 = template([
	"text",
	{ class: "shrink-0 border-t border-rule px-4 py-2 text-[10px] leading-4 text-muted" },
	"Select any node to Peek at it in the side rail without leaving this topology."
]);
const __nsh_ht25$2 = template([
	"text",
	{ class: "text-[13px] font-medium text-ink" },
	"No terminal selected"
]);
const __nsh_ht26$2 = template([
	"text",
	{ class: "max-w-[360px] text-center text-[12px] leading-5 text-muted" },
	"Start a terminal from the composer, then choose its node in the Live graph to read output and send input."
]);
const __nsh_ht27$2 = template([
	"text",
	{ class: "text-[12px] font-medium text-ink" },
	"Activity not found"
]);
const __nsh_ht28$1 = template([
	"text",
	{ class: "text-[11px] leading-4 text-muted" },
	"This activity is not part of the Thread's local snapshot."
]);
const __nsh_ht29$1 = template([
	"text",
	{ class: "text-[11px] font-medium" },
	"Back to Live graph"
]);
const __nsh_ht30$1 = template([
	"text",
	{
		testID: "room-mode-label",
		class: "font-mono text-[10px] uppercase tracking-[0.08em] text-muted"
	},
	"Live graph"
]);
const __nsh_ht31$1 = template([
	"text",
	{
		testID: "room-mode-label",
		class: "font-mono text-[10px] uppercase tracking-[0.08em] text-muted"
	},
	"Peek"
]);
const __nsh_ht32$1 = template([
	"text",
	{ class: "font-mono text-[10px] uppercase tracking-[0.08em] text-muted" },
	"Activity"
]);
const __nsh_ht33$1 = template([
	"text",
	{ class: "border-b border-rule/70 px-3 py-1.5 text-[10px] leading-4 text-muted" },
	"Agents, subagents, terminals and tool calls share one graph. Select a node to Peek."
]);
const __nsh_ht34$1 = template([
	"text",
	{ class: "font-mono text-[10px] uppercase tracking-[0.08em] text-muted" },
	"Background policy"
]);
const __nsh_ht35$1 = template([
	"text",
	{ class: "text-[10px] text-muted" },
	"saving…"
]);
function shortError$2(error, fallback) {
	return errorTextOr(error, fallback).replace(/^Request failed \(\d+\):?\s*/, "");
}
const POLICY_OPTIONS = [
	"background",
	"quiet",
	"watch"
];
function policyLabel(policy) {
	switch (policy) {
		case "quiet": return "Quiet";
		case "watch": return "Watch";
		default: return "Background";
	}
}
function kindIcon(kind) {
	switch (kind) {
		case "agent": return "Bot";
		case "subagent": return "GitFork";
		case "terminal": return "Terminal";
		case "tool": return "Cpu";
		case "check": return "CheckCircle2";
		default: return "Activity";
	}
}
function stateVariant(state) {
	switch (state) {
		case "failed": return "danger";
		case "waiting":
		case "cancelled": return "warning";
		case "running":
		case "completed": return "verified";
		default: return "default";
	}
}
function sortedActivities(activities) {
	return [...activities].sort((left, right) => (left.seq ?? 0) - (right.seq ?? 0));
}
function descendantRows(rootId, activities) {
	const ordered = sortedActivities(activities);
	const byParent = /* @__PURE__ */ new Map();
	for (const activity of ordered) {
		if (!activity.parent) continue;
		const list = byParent.get(activity.parent);
		if (list) list.push(activity);
		else byParent.set(activity.parent, [activity]);
	}
	const seen = /* @__PURE__ */ new Set([rootId]);
	const rows = [];
	const walk = (id, depth) => {
		for (const child of byParent.get(id) ?? []) {
			if (seen.has(child.id)) continue;
			seen.add(child.id);
			rows.push({
				activity: child,
				depth
			});
			walk(child.id, depth + 1);
		}
	};
	walk(rootId, 0);
	return rows;
}
function headLineage(headId, versions) {
	const byId = new Map(versions.map((version) => [version.id, version]));
	const seen = /* @__PURE__ */ new Set();
	const stack = [headId];
	while (stack.length > 0) {
		const id = stack.pop();
		if (!id || seen.has(id)) continue;
		seen.add(id);
		const version = byId.get(id);
		if (!version) continue;
		for (const parent of version.parents ?? []) if (parent && !seen.has(parent)) stack.push(parent);
	}
	return seen;
}
function versionRole(version, headId, lineage) {
	if (version.is_head === true || version.id === headId) return {
		label: "Head",
		variant: "verified"
	};
	if (!lineage.has(version.id)) return {
		label: "Parallel fork",
		variant: "warning"
	};
	return {
		label: "History",
		variant: "default"
	};
}
function TerminalConsole(props) {
	const eligible = () => Boolean(props.threadId) && props.kind === "terminal" && !props.parent;
	const output = signal("");
	const done = signal(false);
	const readError = signal("");
	const actionError = signal("");
	const input = signal("");
	const sending = signal(false);
	const stopping = signal(false);
	let generation = 0;
	effect(() => {
		const id = props.id;
		const kind = props.kind;
		const parent = props.parent ?? "";
		const threadId = props.threadId;
		const isEligible = Boolean(threadId && kind === "terminal" && !parent);
		const current = ++generation;
		untracked(() => {
			output.set("");
			done.set(false);
			readError.set("");
			actionError.set("");
		});
		if (!id || !isEligible) return;
		let timer;
		const tick = async () => {
			if (current !== generation) return;
			try {
				const result = await threadCall({
					op: "terminal_read",
					id
				});
				if (current !== generation) return;
				untracked(() => {
					output.set(typeof result.text === "string" ? result.text : "");
					done.set(Boolean(result.done));
					readError.set("");
				});
				if (!result.done) timer = setTimeout(() => {
					tick();
				}, 400);
			} catch (error) {
				if (current !== generation) return;
				untracked(() => {
					readError.set(shortError$2(error, "Could not read terminal output"));
				});
				timer = setTimeout(() => {
					tick();
				}, 500);
			}
		};
		tick();
		return () => {
			generation += 1;
			if (timer !== void 0) clearTimeout(timer);
		};
	});
	const canStop = () => eligible() && !done() && props.state !== "completed" && props.state !== "failed" && props.state !== "cancelled";
	const canControl = () => canStop() && readError().length === 0;
	async function sendInput(withNewline) {
		if (!eligible() || !canControl() || sending()) return;
		const submitted = input();
		const text = withNewline && !/[\r\n]$/.test(submitted) ? `${submitted}\n` : submitted;
		if (text.length === 0) {
			actionError.set("Enter terminal input");
			return;
		}
		sending.set(true);
		actionError.set("");
		try {
			await threadCall({
				op: "terminal_input",
				id: props.id,
				text,
				consent: true
			});
			untracked(() => {
				if (input() === submitted) input.set("");
			});
			refreshDesk();
		} catch (error) {
			actionError.set(shortError$2(error, "Terminal input failed"));
		} finally {
			sending.set(false);
		}
	}
	async function stopSession() {
		if (!eligible() || stopping()) return;
		stopping.set(true);
		actionError.set("");
		try {
			await threadCall({
				op: "terminal_stop",
				id: props.id
			});
			untracked(() => done.set(true));
			refreshDesk();
		} catch (error) {
			actionError.set(shortError$2(error, "Could not stop terminal"));
		} finally {
			stopping.set(false);
		}
	}
	if (props.kind !== "terminal") return null;
	return (() => {
		const __nsh_hv0 = element("view");
		prop(__nsh_hv0, "testID", "room-inspect-terminal");
		prop(__nsh_hv0, "class", "gap-2 rounded-md border border-rule bg-card p-2.5");
		const __nsh_hv1 = element("view");
		prop(__nsh_hv1, "class", "flex-row items-center gap-2");
		const __nsh_hv2 = clone(__nsh_ht0$4);
		const __nsh_hv3 = clone(__nsh_ht1$4);
		append(__nsh_hv1, __nsh_hv2);
		append(__nsh_hv1, __nsh_hv3);
		insert(__nsh_hv1, component(Icon, {
			name: "Terminal",
			size: 12,
			tone: "muted"
		}), __nsh_hv2);
		insert(__nsh_hv1, component(Badge, {
			get variant() {
				return done() ? "default" : stateVariant(props.state);
			},
			get label() {
				return done() ? "done" : props.state || "running";
			}
		}), __nsh_hv3);
		insert(__nsh_hv1, cond(() => canStop(), () => component(Button$1, {
			variant: "danger-outline",
			size: "sm",
			class: "h-6 px-2",
			testID: "room-terminal-stop",
			get disabled() {
				return stopping();
			},
			get busy() {
				return stopping();
			},
			onPress: () => {
				stopSession();
			},
			get children() {
				return clone(__nsh_ht2$4);
			}
		})));
		append(__nsh_hv0, __nsh_hv1);
		insert(__nsh_hv0, cond(() => eligible(), () => (() => {
			const __nsh_hv4 = element("view");
			prop(__nsh_hv4, "class", "gap-1.5");
			const __nsh_hv5 = element("view");
			prop(__nsh_hv5, "class", "rounded-md border border-rule bg-background px-2 py-1.5");
			insert(__nsh_hv5, component(ScrollArea, {
				class: "max-h-56",
				contentClass: "gap-0",
				get children() {
					return (() => {
						const __nsh_hv6 = element("text");
						prop(__nsh_hv6, "testID", "room-terminal-output");
						prop(__nsh_hv6, "class", "font-mono text-[10px] leading-4 text-ink");
						insert(__nsh_hv6, () => output() || (done() ? "(no output)" : "Waiting for output…"));
						return __nsh_hv6;
					})();
				}
			}));
			append(__nsh_hv4, __nsh_hv5);
			insert(__nsh_hv4, [
				cond(() => readError().length > 0, () => (() => {
					const __nsh_hv7 = element("text");
					prop(__nsh_hv7, "testID", "room-terminal-read-error");
					prop(__nsh_hv7, "class", "text-[10px] leading-4 text-danger");
					insert(__nsh_hv7, () => readError());
					return __nsh_hv7;
				})()),
				cond(() => canControl(), () => (() => {
					const __nsh_hv8 = element("view");
					prop(__nsh_hv8, "class", "flex-row items-center gap-1.5");
					insert(__nsh_hv8, [component(TextInput, {
						testID: "room-terminal-input",
						accessibilityLabel: "Terminal input",
						placeholder: "Terminal input (Enter sends with newline)",
						get value() {
							return input();
						},
						get onChange() {
							return input.set;
						},
						onSubmit: () => {
							sendInput(true);
						}
					}), component(Button$1, {
						variant: "primary",
						size: "sm",
						testID: "room-terminal-send",
						get disabled() {
							return sending() || input().length === 0;
						},
						get busy() {
							return sending();
						},
						onPress: () => {
							sendInput(false);
						},
						get children() {
							return clone(__nsh_ht4$4);
						}
					})]);
					return __nsh_hv8;
				})()),
				cond(() => !canControl() && done(), () => clone(__nsh_ht5$4)),
				cond(() => actionError().length > 0, () => (() => {
					const __nsh_hv9 = element("text");
					prop(__nsh_hv9, "testID", "room-terminal-error");
					prop(__nsh_hv9, "class", "text-[10px] leading-4 text-danger");
					insert(__nsh_hv9, () => actionError());
					return __nsh_hv9;
				})())
			]);
			return __nsh_hv4;
		})(), () => clone(__nsh_ht3$4)));
		return __nsh_hv0;
	})();
}
function RoomInspector(props) {
	const activity = () => props.activity;
	const threadActivities = computed(() => desk().activities.filter((item) => item.thread === props.threadId));
	const children = computed(() => descendantRows(activity().id, threadActivities()));
	const parentActivity = computed(() => {
		const parent = activity().parent;
		if (!parent) return void 0;
		return threadActivities().find((item) => item.id === parent);
	});
	const related = computed(() => {
		const versions = props.versions;
		const a = activity();
		const direct = [];
		const directIds = /* @__PURE__ */ new Set();
		const add = (version) => {
			if (!version || directIds.has(version.id)) return;
			directIds.add(version.id);
			direct.push(version);
		};
		if (a.version) add(versions.find((version) => version.id === a.version));
		for (const version of versions) if (a.job && version.run_id === a.job || version.run_id === a.id) add(version);
		const lineage = headLineage(props.headVersion, versions);
		return {
			direct,
			parallel: versions.filter((version) => !lineage.has(version.id) && !directIds.has(version.id)),
			lineage,
			missingReported: Boolean(a.version && !versions.some((version) => version.id === a.version))
		};
	});
	const jobState = computed(() => {
		const job = activity().job;
		if (!job) return void 0;
		return streamJobs()[job];
	});
	const cancelBusy = signal(false);
	const cancelError = signal("");
	const edges = computed(() => activity().edges ?? []);
	const detail = computed(() => activity().detail?.trim() ?? "");
	function inspect(id) {
		if (!id) return;
		if (props.onSelectActivity) props.onSelectActivity(id);
		else inspectId.set(id);
	}
	async function cancelJob(job) {
		if (!job || cancelBusy()) return;
		cancelBusy.set(true);
		cancelError.set("");
		try {
			await cancelThreadStream(job);
			await refreshDesk();
		} catch (error) {
			cancelError.set(shortError$2(error, "Could not cancel activity"));
		} finally {
			cancelBusy.set(false);
		}
	}
	return component(ScrollArea, {
		testID: "room-inspect-scroll",
		class: "min-h-0 flex-1",
		contentClass: "gap-3 p-3",
		get children() {
			return (() => {
				const __nsh_hv10 = element("view");
				prop(__nsh_hv10, "testID", "room-inspector");
				prop(__nsh_hv10, "class", "min-w-0 gap-3");
				const __nsh_hv11 = element("view");
				prop(__nsh_hv11, "class", "gap-1");
				const __nsh_hv12 = element("view");
				prop(__nsh_hv12, "class", "flex-row items-start gap-2");
				const __nsh_hv13 = element("text");
				prop(__nsh_hv13, "class", "min-w-0 flex-1 shrink text-[13px] font-semibold leading-5 text-ink");
				insert(__nsh_hv13, () => activity().title || activity().id);
				append(__nsh_hv12, __nsh_hv13);
				insert(__nsh_hv12, component(Icon, {
					get name() {
						return kindIcon(activity().kind);
					},
					size: 14,
					tone: "ink"
				}), __nsh_hv13);
				insert(__nsh_hv12, component(Badge, {
					get variant() {
						return stateVariant(activity().state);
					},
					get label() {
						return activity().state;
					}
				}));
				const __nsh_hv14 = element("view");
				prop(__nsh_hv14, "class", "flex-row flex-wrap items-center gap-1.5");
				const __nsh_hv16 = element("text");
				prop(__nsh_hv16, "class", "font-mono text-[10px] text-muted");
				const __nsh_hv17 = text("#");
				append(__nsh_hv16, __nsh_hv17);
				insert(__nsh_hv16, () => activity().seq);
				const __nsh_hv18 = element("text");
				prop(__nsh_hv18, "class", "font-mono text-[10px] text-muted");
				insert(__nsh_hv18, () => shortHash(activity().id, 12));
				append(__nsh_hv14, __nsh_hv16);
				append(__nsh_hv14, __nsh_hv18);
				insert(__nsh_hv14, [component(Badge, {
					variant: "default",
					get label() {
						return activity().kind;
					}
				}), cond(() => Boolean(activity().participant), () => (() => {
					const __nsh_hv15 = element("text");
					prop(__nsh_hv15, "class", "font-mono text-[10px] text-muted");
					insert(__nsh_hv15, () => activity().participant);
					return __nsh_hv15;
				})())], __nsh_hv16);
				append(__nsh_hv11, __nsh_hv12);
				append(__nsh_hv11, __nsh_hv14);
				const __nsh_hv19 = element("view");
				prop(__nsh_hv19, "testID", "room-inspect-source");
				prop(__nsh_hv19, "class", "gap-1.5");
				const __nsh_hv20 = clone(__nsh_ht6$4);
				const __nsh_hv21 = element("view");
				prop(__nsh_hv21, "class", "gap-1 rounded-md border border-rule bg-card px-2.5 py-2");
				const __nsh_hv22 = element("view");
				prop(__nsh_hv22, "class", "flex-row items-center gap-2");
				const __nsh_hv23 = clone(__nsh_ht7$3);
				const __nsh_hv24 = element("text");
				prop(__nsh_hv24, "class", "min-w-0 flex-1 truncate font-mono text-[10px] text-ink");
				insert(__nsh_hv24, () => activity().thread || props.threadId);
				append(__nsh_hv22, __nsh_hv23);
				append(__nsh_hv22, __nsh_hv24);
				const __nsh_hv25 = element("view");
				prop(__nsh_hv25, "class", "flex-row items-center gap-2");
				const __nsh_hv26 = clone(__nsh_ht8$3);
				const __nsh_hv27 = element("text");
				prop(__nsh_hv27, "class", "min-w-0 flex-1 truncate font-mono text-[10px] text-ink");
				insert(__nsh_hv27, [
					() => activity().kind,
					() => activity().participant ? ` · ${activity().participant}` : "",
					() => activity().parent ? " · child call" : " · root activity"
				]);
				append(__nsh_hv25, __nsh_hv26);
				append(__nsh_hv25, __nsh_hv27);
				append(__nsh_hv21, __nsh_hv22);
				append(__nsh_hv21, __nsh_hv25);
				insert(__nsh_hv21, [
					cond(() => Boolean(activity().parent), () => (() => {
						const __nsh_hv28 = element("view");
						prop(__nsh_hv28, "class", "flex-row items-center gap-2");
						const __nsh_hv29 = clone(__nsh_ht9$3);
						append(__nsh_hv28, __nsh_hv29);
						insert(__nsh_hv28, cond(() => parentActivity() !== void 0, () => (() => {
							const __nsh_hv31 = element("view");
							prop(__nsh_hv31, "testID", "room-parent-link");
							prop(__nsh_hv31, "role", "button");
							prop(__nsh_hv31, "accessibilityLabel", "Inspect parent call");
							prop(__nsh_hv31, "onPress", () => inspect(activity().parent ?? ""));
							prop(__nsh_hv31, "class", "min-w-0 flex-1 flex-row items-center gap-1 active:opacity-70");
							const __nsh_hv32 = element("text");
							prop(__nsh_hv32, "class", "min-w-0 shrink truncate font-mono text-[10px] text-ink");
							insert(__nsh_hv32, () => parentActivity()?.title || shortHash(activity().parent, 12));
							append(__nsh_hv31, __nsh_hv32);
							insert(__nsh_hv31, component(Icon, {
								name: "ChevronRight",
								size: 10,
								tone: "muted"
							}));
							return __nsh_hv31;
						})(), () => (() => {
							const __nsh_hv30 = element("text");
							prop(__nsh_hv30, "class", "min-w-0 flex-1 truncate font-mono text-[10px] text-muted");
							insert(__nsh_hv30, () => shortHash(activity().parent, 12));
							return __nsh_hv30;
						})()));
						return __nsh_hv28;
					})()),
					cond(() => Boolean(activity().job), () => (() => {
						const __nsh_hv33 = element("view");
						prop(__nsh_hv33, "class", "flex-row items-center gap-2");
						const __nsh_hv34 = clone(__nsh_ht10$3);
						const __nsh_hv35 = element("text");
						prop(__nsh_hv35, "class", "min-w-0 flex-1 truncate font-mono text-[10px] text-ink");
						insert(__nsh_hv35, [() => shortHash(activity().job, 12), () => jobState() ? ` · ${jobState()?.status}` : ` · ${activity().state}`]);
						append(__nsh_hv33, __nsh_hv34);
						append(__nsh_hv33, __nsh_hv35);
						insert(__nsh_hv33, [cond(() => Boolean(activity().job) && (activity().state === "running" || activity().state === "waiting"), () => [component(Button$1, {
							variant: "outline",
							size: "sm",
							class: "h-6 px-2",
							testID: "room-inspect-cancel-job",
							get disabled() {
								return cancelBusy();
							},
							get busy() {
								return cancelBusy();
							},
							onPress: () => {
								const job = activity().job;
								if (job) cancelJob(job);
							},
							get children() {
								return clone(__nsh_ht11$3);
							}
						}), cond(() => !!cancelError(), () => (() => {
							const __nsh_hv36 = element("text");
							prop(__nsh_hv36, "class", "text-[12px] text-danger");
							insert(__nsh_hv36, () => cancelError());
							return __nsh_hv36;
						})())]), cond(() => Boolean(jobState()?.error), () => (() => {
							const __nsh_hv37 = element("text");
							prop(__nsh_hv37, "testID", "room-inspect-job-error");
							prop(__nsh_hv37, "class", "min-w-0 shrink text-[10px] leading-4 text-danger");
							insert(__nsh_hv37, () => jobState()?.error);
							return __nsh_hv37;
						})())]);
						return __nsh_hv33;
					})()),
					cond(() => Boolean(activity().version), () => (() => {
						const __nsh_hv38 = element("view");
						prop(__nsh_hv38, "class", "flex-row items-center gap-2");
						const __nsh_hv39 = clone(__nsh_ht12$3);
						const __nsh_hv40 = element("text");
						prop(__nsh_hv40, "class", "min-w-0 flex-1 truncate font-mono text-[10px] text-ink");
						const __nsh_hv41 = text("Version ");
						append(__nsh_hv40, __nsh_hv41);
						insert(__nsh_hv40, () => shortHash(activity().version, 12));
						append(__nsh_hv38, __nsh_hv39);
						append(__nsh_hv38, __nsh_hv40);
						return __nsh_hv38;
					})()),
					each(() => edges(), (edge) => (() => {
						const __nsh_hv42 = element("view");
						prop(__nsh_hv42, "class", "flex-row items-center gap-2");
						const __nsh_hv43 = element("text");
						prop(__nsh_hv43, "class", "w-16 shrink-0 text-[10px] text-muted");
						insert(__nsh_hv43, () => edge().kind);
						const __nsh_hv44 = element("view");
						prop(__nsh_hv44, "role", "button");
						bindProp(__nsh_hv44, "accessibilityLabel", () => `Inspect ${edge().kind} target`);
						prop(__nsh_hv44, "onPress", () => inspect(edge().target));
						prop(__nsh_hv44, "class", "min-w-0 flex-1 flex-row items-center gap-1 active:opacity-70");
						const __nsh_hv45 = element("text");
						prop(__nsh_hv45, "class", "min-w-0 shrink truncate font-mono text-[10px] text-ink");
						insert(__nsh_hv45, () => shortHash(edge().target, 12));
						append(__nsh_hv44, __nsh_hv45);
						insert(__nsh_hv44, component(Icon, {
							name: "ChevronRight",
							size: 10,
							tone: "muted"
						}));
						append(__nsh_hv42, __nsh_hv43);
						append(__nsh_hv42, __nsh_hv44);
						return __nsh_hv42;
					})(), (edge, index) => `${edge.kind}:${edge.target}:${index}`)
				]);
				append(__nsh_hv19, __nsh_hv20);
				append(__nsh_hv19, __nsh_hv21);
				const __nsh_hv46 = element("view");
				prop(__nsh_hv46, "testID", "room-inspect-detail");
				prop(__nsh_hv46, "class", "gap-1.5");
				const __nsh_hv47 = clone(__nsh_ht13$2);
				const __nsh_hv48 = element("view");
				prop(__nsh_hv48, "class", "rounded-md border border-rule bg-surface px-2.5 py-2");
				insert(__nsh_hv48, component(ScrollArea, {
					class: "max-h-44",
					contentClass: "gap-0",
					get children() {
						return (() => {
							const __nsh_hv49 = element("text");
							prop(__nsh_hv49, "class", "font-mono text-[10px] leading-4 text-ink");
							insert(__nsh_hv49, () => detail() || "No detail recorded.");
							return __nsh_hv49;
						})();
					}
				}));
				append(__nsh_hv46, __nsh_hv47);
				append(__nsh_hv46, __nsh_hv48);
				const __nsh_hv50 = element("view");
				prop(__nsh_hv50, "testID", "room-inspect-children");
				prop(__nsh_hv50, "class", "gap-1.5");
				const __nsh_hv51 = element("view");
				prop(__nsh_hv51, "class", "flex-row items-center justify-between");
				const __nsh_hv52 = clone(__nsh_ht14$2);
				const __nsh_hv53 = element("text");
				prop(__nsh_hv53, "class", "text-[10px] tabular-nums text-muted");
				insert(__nsh_hv53, () => children().length);
				append(__nsh_hv51, __nsh_hv52);
				append(__nsh_hv51, __nsh_hv53);
				append(__nsh_hv50, __nsh_hv51);
				insert(__nsh_hv50, cond(() => children().length > 0, () => (() => {
					const __nsh_hv54 = element("view");
					prop(__nsh_hv54, "class", "gap-1.5");
					insert(__nsh_hv54, each(() => children(), (row) => (() => {
						const __nsh_hv55 = element("view");
						bindProp(__nsh_hv55, "testID", () => `room-child-${row().activity.id}`);
						prop(__nsh_hv55, "role", "button");
						bindProp(__nsh_hv55, "accessibilityLabel", () => `Inspect ${row().activity.title}`);
						prop(__nsh_hv55, "onPress", () => inspect(row().activity.id));
						prop(__nsh_hv55, "class", "gap-1 rounded-md border border-rule bg-card px-2 py-1.5 active:opacity-80");
						bindProp(__nsh_hv55, "style", () => ({ marginLeft: row().depth * 10 }));
						const __nsh_hv56 = element("view");
						prop(__nsh_hv56, "class", "flex-row items-center gap-1.5");
						const __nsh_hv57 = element("text");
						prop(__nsh_hv57, "class", "min-w-0 flex-1 shrink truncate text-[11px] font-medium text-ink");
						insert(__nsh_hv57, () => row().activity.title || row().activity.id);
						append(__nsh_hv56, __nsh_hv57);
						insert(__nsh_hv56, component(Icon, {
							get name() {
								return kindIcon(row().activity.kind);
							},
							size: 11,
							tone: "muted"
						}), __nsh_hv57);
						insert(__nsh_hv56, component(Badge, {
							get variant() {
								return stateVariant(row().activity.state);
							},
							get label() {
								return row().activity.state;
							}
						}));
						const __nsh_hv58 = element("text");
						prop(__nsh_hv58, "class", "font-mono text-[10px] text-muted");
						const __nsh_hv59 = text("· ");
						append(__nsh_hv58, __nsh_hv59);
						insert(__nsh_hv58, [
							() => row().activity.kind,
							() => row().activity.participant ? ` · ${row().activity.participant}` : "",
							" "
						], __nsh_hv59);
						insert(__nsh_hv58, () => shortHash(row().activity.id, 10));
						append(__nsh_hv55, __nsh_hv56);
						append(__nsh_hv55, __nsh_hv58);
						return __nsh_hv55;
					})(), (row) => row.activity.id));
					return __nsh_hv54;
				})(), () => clone(__nsh_ht15$2)));
				const __nsh_hv60 = element("view");
				prop(__nsh_hv60, "testID", "room-inspect-versions");
				prop(__nsh_hv60, "class", "gap-1.5");
				const __nsh_hv61 = clone(__nsh_ht16$2);
				append(__nsh_hv60, __nsh_hv61);
				insert(__nsh_hv60, [
					cond(() => related().missingReported, () => (() => {
						const __nsh_hv62 = element("view");
						prop(__nsh_hv62, "class", "gap-1 rounded-md border border-rule bg-card px-2.5 py-2");
						const __nsh_hv63 = element("text");
						prop(__nsh_hv63, "class", "font-mono text-[11px] text-ink");
						const __nsh_hv64 = text("Version ");
						append(__nsh_hv63, __nsh_hv64);
						insert(__nsh_hv63, () => shortHash(activity().version, 12));
						const __nsh_hv65 = clone(__nsh_ht17$2);
						append(__nsh_hv62, __nsh_hv63);
						append(__nsh_hv62, __nsh_hv65);
						return __nsh_hv62;
					})()),
					cond(() => related().direct.length > 0, () => (() => {
						const __nsh_hv66 = element("view");
						prop(__nsh_hv66, "class", "gap-1.5");
						insert(__nsh_hv66, each(() => related().direct, (version) => {
							const role = () => versionRole(version(), props.headVersion, related().lineage);
							return (() => {
								const __nsh_hv67 = element("view");
								bindProp(__nsh_hv67, "testID", () => `room-result-version-${shortHash(version().id)}`);
								prop(__nsh_hv67, "class", "gap-1 rounded-md border border-verified/30 bg-verified/10 px-2.5 py-2");
								const __nsh_hv68 = element("view");
								prop(__nsh_hv68, "class", "flex-row flex-wrap items-center gap-1.5");
								const __nsh_hv69 = element("text");
								prop(__nsh_hv69, "class", "font-mono text-[11px] font-semibold text-ink");
								insert(__nsh_hv69, () => shortHash(version().id, 10));
								append(__nsh_hv68, __nsh_hv69);
								insert(__nsh_hv68, [
									component(Badge, {
										variant: "default",
										label: "Activity result"
									}),
									component(Badge, {
										get variant() {
											return role().variant;
										},
										get label() {
											return role().label;
										}
									}),
									component(Badge, {
										variant: "default",
										get label() {
											return versionRelationLabel(version().relation);
										}
									})
								]);
								const __nsh_hv70 = element("text");
								prop(__nsh_hv70, "class", "text-[11px] leading-4 text-ink");
								insert(__nsh_hv70, () => version().message || version().created_by);
								const __nsh_hv71 = element("view");
								prop(__nsh_hv71, "class", "flex-row flex-wrap items-center gap-2");
								const __nsh_hv72 = element("text");
								prop(__nsh_hv72, "class", "font-mono text-[10px] text-muted");
								const __nsh_hv73 = text(" ·");
								const __nsh_hv74 = text(" Turn(s)");
								append(__nsh_hv72, __nsh_hv73);
								append(__nsh_hv72, __nsh_hv74);
								insert(__nsh_hv72, () => versionParentsText(version().parents ?? []), __nsh_hv73);
								insert(__nsh_hv72, [" ", () => (version().turns ?? []).length], __nsh_hv74);
								const __nsh_hv75 = clone(__nsh_ht1$4);
								append(__nsh_hv71, __nsh_hv72);
								append(__nsh_hv71, __nsh_hv75);
								insert(__nsh_hv71, component(Button$1, {
									variant: "outline",
									size: "sm",
									class: "h-6 px-2",
									get testID() {
										return `room-result-view-${shortHash(version().id)}`;
									},
									onPress: () => props.onViewVersion(version()),
									get children() {
										return clone(__nsh_ht19$2);
									}
								}));
								append(__nsh_hv67, __nsh_hv68);
								append(__nsh_hv67, __nsh_hv70);
								append(__nsh_hv67, __nsh_hv71);
								return __nsh_hv67;
							})();
						}, (version) => `direct:${version.id}`));
						return __nsh_hv66;
					})(), () => cond(() => !related().missingReported, () => clone(__nsh_ht18$2))),
					cond(() => related().parallel.length > 0, () => (() => {
						const __nsh_hv76 = element("view");
						prop(__nsh_hv76, "class", "gap-1.5");
						const __nsh_hv77 = element("view");
						prop(__nsh_hv77, "class", "flex-row items-center justify-between");
						const __nsh_hv78 = clone(__nsh_ht20$2);
						const __nsh_hv79 = element("text");
						prop(__nsh_hv79, "class", "text-[10px] tabular-nums text-muted");
						insert(__nsh_hv79, () => related().parallel.length);
						append(__nsh_hv77, __nsh_hv78);
						append(__nsh_hv77, __nsh_hv79);
						append(__nsh_hv76, __nsh_hv77);
						insert(__nsh_hv76, each(() => related().parallel, (version) => {
							const role = () => versionRole(version(), props.headVersion, related().lineage);
							return (() => {
								const __nsh_hv80 = element("view");
								bindProp(__nsh_hv80, "testID", () => `room-parallel-version-${shortHash(version().id)}`);
								prop(__nsh_hv80, "class", "gap-1 rounded-md border border-warn/30 bg-warn/10 px-2.5 py-2");
								const __nsh_hv81 = element("view");
								prop(__nsh_hv81, "class", "flex-row flex-wrap items-center gap-1.5");
								const __nsh_hv82 = element("text");
								prop(__nsh_hv82, "class", "font-mono text-[11px] font-semibold text-ink");
								insert(__nsh_hv82, () => shortHash(version().id, 10));
								append(__nsh_hv81, __nsh_hv82);
								insert(__nsh_hv81, [component(Badge, {
									get variant() {
										return role().variant;
									},
									get label() {
										return role().label;
									}
								}), component(Badge, {
									variant: "default",
									get label() {
										return versionRelationLabel(version().relation);
									}
								})]);
								const __nsh_hv83 = element("text");
								prop(__nsh_hv83, "class", "text-[11px] leading-4 text-ink");
								insert(__nsh_hv83, () => version().message || version().created_by);
								const __nsh_hv84 = element("view");
								prop(__nsh_hv84, "class", "flex-row flex-wrap items-center gap-2");
								const __nsh_hv85 = element("text");
								prop(__nsh_hv85, "class", "font-mono text-[10px] text-muted");
								const __nsh_hv86 = text(" · head unchanged");
								append(__nsh_hv85, __nsh_hv86);
								insert(__nsh_hv85, () => versionParentsText(version().parents ?? []), __nsh_hv86);
								const __nsh_hv87 = clone(__nsh_ht1$4);
								append(__nsh_hv84, __nsh_hv85);
								append(__nsh_hv84, __nsh_hv87);
								insert(__nsh_hv84, component(Button$1, {
									variant: "outline",
									size: "sm",
									class: "h-6 px-2",
									get testID() {
										return `room-parallel-view-${shortHash(version().id)}`;
									},
									onPress: () => props.onViewVersion(version()),
									get children() {
										return clone(__nsh_ht21$2);
									}
								}));
								append(__nsh_hv80, __nsh_hv81);
								append(__nsh_hv80, __nsh_hv83);
								append(__nsh_hv80, __nsh_hv84);
								return __nsh_hv80;
							})();
						}, (version) => `parallel:${version.id}`));
						return __nsh_hv76;
					})())
				]);
				append(__nsh_hv10, __nsh_hv11);
				append(__nsh_hv10, __nsh_hv19);
				append(__nsh_hv10, __nsh_hv46);
				append(__nsh_hv10, __nsh_hv50);
				append(__nsh_hv10, __nsh_hv60);
				insert(__nsh_hv10, cond(() => activity().kind === "terminal", () => each(() => [activity()], (item) => component(TerminalConsole, {
					get threadId() {
						return props.threadId;
					},
					get id() {
						return item().id;
					},
					get kind() {
						return item().kind;
					},
					get state() {
						return item().state;
					},
					get parent() {
						return item().parent;
					}
				}), (item) => `terminal:${item.id}`)), __nsh_hv19);
				return __nsh_hv10;
			})();
		}
	});
}
function ActivityDetail(props) {
	const rows = computed(() => {
		const activity = desk().activities.find((item) => item.thread === props.threadId && item.id === props.activityId);
		return activity ? [activity] : [];
	});
	return (() => {
		const __nsh_hv88 = element("view");
		prop(__nsh_hv88, "testID", "activity-surface");
		prop(__nsh_hv88, "class", "min-h-0 flex-1 flex-col");
		insert(__nsh_hv88, cond(() => rows().length > 0, () => (() => {
			const __nsh_hv89 = element("view");
			prop(__nsh_hv89, "testID", "activity-surface-detail");
			prop(__nsh_hv89, "class", "min-h-0 flex-1 flex-col");
			insert(__nsh_hv89, each(() => rows(), (activity) => component(RoomInspector, {
				get activity() {
					return activity();
				},
				get threadId() {
					return props.threadId;
				},
				get versions() {
					return props.versions;
				},
				get headVersion() {
					return props.headVersion;
				},
				get onViewVersion() {
					return props.onViewVersion;
				},
				onSelectActivity: (id) => surfaceActivityId.set(id)
			}), (activity) => activity.id));
			return __nsh_hv89;
		})(), () => clone(__nsh_ht22$2)));
		return __nsh_hv88;
	})();
}
/** Full topology for the Thread's single live graph: agents, subagents, terminals and tools. */
function ActivityGraphSurface(props) {
	const threadActivities = computed(() => desk().activities.filter((activity) => activity.thread === props.threadId));
	const compact = signal(false);
	return (() => {
		const __nsh_hv90 = element("view");
		prop(__nsh_hv90, "testID", "live-graph-surface");
		prop(__nsh_hv90, "class", "min-h-0 flex-1 flex-col");
		const __nsh_hv91 = element("view");
		prop(__nsh_hv91, "class", "shrink-0 flex-row flex-wrap items-center gap-2 border-b border-rule px-4 py-2");
		const __nsh_hv92 = clone(__nsh_ht23$2);
		const __nsh_hv93 = element("text");
		prop(__nsh_hv93, "class", "text-[11px] text-muted");
		const __nsh_hv94 = text(" agent, terminal and tool activities in one topology");
		append(__nsh_hv93, __nsh_hv94);
		insert(__nsh_hv93, () => threadActivities().length, __nsh_hv94);
		const __nsh_hv95 = clone(__nsh_ht1$4);
		append(__nsh_hv91, __nsh_hv92);
		append(__nsh_hv91, __nsh_hv93);
		append(__nsh_hv91, __nsh_hv95);
		insert(__nsh_hv91, component(Icon, {
			name: "Layers3",
			size: 13,
			tone: "muted"
		}), __nsh_hv92);
		insert(__nsh_hv91, component(Button$1, {
			testID: "live-graph-surface-toggle",
			size: "sm",
			variant: "ghost",
			onPress: () => compact.set(!compact()),
			get children() {
				return (() => {
					const __nsh_hv96 = element("text");
					prop(__nsh_hv96, "class", "text-[11px] text-muted");
					insert(__nsh_hv96, () => compact() ? "Show lanes" : "Show tree");
					return __nsh_hv96;
				})();
			}
		}));
		const __nsh_hv97 = clone(__nsh_ht24$2);
		append(__nsh_hv90, __nsh_hv91);
		append(__nsh_hv90, __nsh_hv97);
		insert(__nsh_hv90, component(ScrollArea, {
			testID: "live-graph-surface-scroll",
			class: "min-h-0 flex-1",
			contentClass: "gap-0 py-2",
			get children() {
				return component(ActivityGraph, {
					get activities() {
						return threadActivities();
					},
					get selected() {
						return inspectId() || void 0;
					},
					onSelect: (id) => peek(id),
					get compact() {
						return compact();
					}
				});
			}
		}), __nsh_hv97);
		return __nsh_hv90;
	})();
}
function TerminalSurface(props) {
	const selected = computed(() => {
		const terminals = desk().activities.filter((activity) => activity.thread === props.threadId && activity.kind === "terminal" && !activity.parent);
		const id = props.activityId || terminals[0]?.id || "";
		return terminals.find((activity) => activity.id === id);
	});
	return (() => {
		const __nsh_hv98 = element("view");
		prop(__nsh_hv98, "testID", "terminal-surface");
		prop(__nsh_hv98, "class", "min-h-0 flex-1 flex-col");
		insert(__nsh_hv98, cond(() => selected() !== void 0, () => each(() => selected() ? [selected()] : [], (activity) => (() => {
			const __nsh_hv102 = element("view");
			prop(__nsh_hv102, "class", "min-h-0 flex-1 flex-col p-4");
			insert(__nsh_hv102, component(TerminalConsole, {
				get threadId() {
					return props.threadId;
				},
				get id() {
					return activity().id;
				},
				get kind() {
					return activity().kind;
				},
				get state() {
					return activity().state;
				},
				get parent() {
					return activity().parent;
				}
			}));
			return __nsh_hv102;
		})(), (activity) => activity.id), () => (() => {
			const __nsh_hv99 = element("view");
			prop(__nsh_hv99, "testID", "terminal-surface-empty");
			prop(__nsh_hv99, "class", "flex-1 items-center justify-center gap-2 p-6");
			const __nsh_hv100 = clone(__nsh_ht25$2);
			const __nsh_hv101 = clone(__nsh_ht26$2);
			append(__nsh_hv99, __nsh_hv100);
			append(__nsh_hv99, __nsh_hv101);
			insert(__nsh_hv99, component(Icon, {
				name: "Terminal",
				size: 20,
				tone: "muted"
			}), __nsh_hv100);
			return __nsh_hv99;
		})()));
		return __nsh_hv98;
	})();
}
/** Live graph by default; Peek shows one activity beside the foreground without changing it. */
function RoomRail(props) {
	const threadActivities = computed(() => desk().activities.filter((activity) => activity.thread === props.threadId));
	const selected = computed(() => {
		const activity = peekActivity();
		return activity && activity.thread === props.threadId ? activity : void 0;
	});
	const policy = computed(() => desk().policies[props.threadId] ?? "background");
	const requestCount = computed(() => policy() === "quiet" ? 0 : desk().requests.filter((request) => request.thread === props.threadId).length);
	const compact = signal(false);
	const expanded = signal(false);
	const summary = computed(() => glanceActivities(threadActivities(), desk().requests.filter((request) => request.thread === props.threadId).map((request) => request.activity)));
	const policyBusy = signal("");
	const policyError = signal("");
	function peekBack() {
		const parent = selected()?.parent;
		if (parent && threadActivities().some((activity) => activity.id === parent)) peek(parent);
		else closePeek();
	}
	async function choosePolicy(next) {
		if (policyBusy()) return;
		policyBusy.set(next);
		policyError.set("");
		try {
			await setPolicy(props.threadId, next);
			await refreshDesk();
		} catch (error) {
			policyError.set(shortError$2(error, "Could not set background policy"));
		} finally {
			policyBusy.set("");
		}
	}
	function renderPeekBody() {
		const activity = selected();
		if (!activity) return (() => {
			const __nsh_hv103 = element("view");
			prop(__nsh_hv103, "testID", "room-inspector");
			prop(__nsh_hv103, "class", "gap-2 p-3");
			const __nsh_hv104 = clone(__nsh_ht27$2);
			const __nsh_hv105 = clone(__nsh_ht28$1);
			append(__nsh_hv103, __nsh_hv104);
			append(__nsh_hv103, __nsh_hv105);
			insert(__nsh_hv103, component(Button$1, {
				variant: "outline",
				size: "sm",
				testID: "room-peek-not-found-back",
				onPress: () => closePeek(),
				get children() {
					return clone(__nsh_ht29$1);
				}
			}));
			return __nsh_hv103;
		})();
		return each(() => [activity], (item) => component(RoomInspector, {
			get activity() {
				return item();
			},
			get threadId() {
				return props.threadId;
			},
			get versions() {
				return props.versions;
			},
			get headVersion() {
				return props.headVersion;
			},
			get onViewVersion() {
				return props.onViewVersion;
			}
		}), (item) => item.thread + ":" + item.id);
	}
	return (() => {
		const __nsh_hv106 = element("view");
		prop(__nsh_hv106, "testID", "room-rail");
		bindProp(__nsh_hv106, "class", () => cn("flex-col border-l border-rule bg-background", windowSize().width < 820 ? "flex-1 min-w-0" : "w-[290px] shrink-0"));
		const __nsh_hv107 = element("view");
		prop(__nsh_hv107, "class", "h-10 shrink-0 flex-row items-center gap-1.5 border-b border-rule px-3");
		insert(__nsh_hv107, cond(() => peekOpen(), () => [
			component(IconButton, {
				icon: "ArrowLeft",
				label: "Back to parent or Live graph",
				testID: "room-peek-back",
				class: "h-7 w-7",
				iconSize: 13,
				onPress: peekBack
			}),
			component(Icon, {
				name: "Eye",
				size: 13,
				tone: "muted"
			}),
			clone(__nsh_ht31$1),
			clone(__nsh_ht1$4),
			component(IconButton, {
				icon: "ArrowUpRight",
				label: "Open in Surface",
				testID: "room-peek-promote",
				class: "h-7 w-7",
				iconSize: 13,
				onPress: () => promotePeek()
			}),
			component(IconButton, {
				icon: "X",
				label: "Close peek",
				testID: "room-peek-close",
				class: "h-7 w-7",
				iconSize: 13,
				onPress: () => closePeek()
			})
		], () => [
			component(Icon, {
				name: "Activity",
				size: 13,
				tone: "muted"
			}),
			clone(__nsh_ht30$1),
			(() => {
				const __nsh_hv108 = element("text");
				prop(__nsh_hv108, "class", "text-[10px] tabular-nums text-muted");
				insert(__nsh_hv108, () => threadActivities().length);
				return __nsh_hv108;
			})(),
			clone(__nsh_ht1$4),
			cond(() => requestCount() > 0, () => (() => {
				const __nsh_hv109 = element("view");
				prop(__nsh_hv109, "role", "button");
				prop(__nsh_hv109, "testID", "room-radar-inbox");
				prop(__nsh_hv109, "onPress", () => interrupt({ name: "inbox" }));
				insert(__nsh_hv109, component(Badge, {
					variant: "warning",
					get label() {
						return String(requestCount()) + " waiting";
					}
				}));
				return __nsh_hv109;
			})()),
			component(IconButton, {
				icon: "Layers3",
				label: "Expand live graph",
				testID: "room-graph-expand",
				class: "h-7 w-7",
				iconSize: 13,
				onPress: () => showSurface("graph")
			})
		]));
		const __nsh_hv110 = element("view");
		prop(__nsh_hv110, "class", "min-h-0 flex-1 flex-col");
		insert(__nsh_hv110, [cond(() => peekOpen(), () => () => renderPeekBody()), cond(() => !peekOpen(), () => (() => {
			const __nsh_hv111 = element("view");
			prop(__nsh_hv111, "testID", "room-glance");
			prop(__nsh_hv111, "class", "min-h-0 flex-1 flex-col");
			const __nsh_hv112 = element("view");
			prop(__nsh_hv112, "class", "min-h-0 flex-1 flex-col");
			const __nsh_hv113 = element("view");
			prop(__nsh_hv113, "class", "flex-row items-center justify-between border-b border-rule px-3 py-2");
			const __nsh_hv114 = clone(__nsh_ht32$1);
			append(__nsh_hv113, __nsh_hv114);
			insert(__nsh_hv113, component(Button$1, {
				testID: "activity-view-toggle",
				size: "sm",
				variant: "ghost",
				onPress: () => compact.set(!compact()),
				get children() {
					return (() => {
						const __nsh_hv115 = element("text");
						prop(__nsh_hv115, "class", "text-[11px] text-muted");
						insert(__nsh_hv115, () => compact() ? "Show lanes" : "Show tree");
						return __nsh_hv115;
					})();
				}
			}));
			const __nsh_hv116 = clone(__nsh_ht33$1);
			append(__nsh_hv112, __nsh_hv113);
			append(__nsh_hv112, __nsh_hv116);
			insert(__nsh_hv112, [component(ScrollArea, {
				testID: "room-rail-scroll",
				class: "min-h-0 flex-1",
				contentClass: "gap-0",
				get children() {
					return component(ActivityGraph, {
						get activities() {
							return expanded() ? threadActivities() : summary();
						},
						get selected() {
							return inspectId() || void 0;
						},
						onSelect: (id) => peek(id),
						get compact() {
							return compact();
						}
					});
				}
			}), cond(() => summary().length < threadActivities().length, () => component(Button$1, {
				size: "sm",
				variant: "ghost",
				testID: "activity-show-resolved",
				onPress: () => expanded.set(!expanded()),
				get children() {
					return (() => {
						const __nsh_hv117 = element("text");
						prop(__nsh_hv117, "class", "text-[11px] text-muted");
						insert(__nsh_hv117, () => expanded() ? "Collapse finished paths" : "Show " + (threadActivities().length - summary().length) + " finished calls");
						return __nsh_hv117;
					})();
				}
			}))]);
			const __nsh_hv118 = element("view");
			prop(__nsh_hv118, "testID", "room-policy");
			prop(__nsh_hv118, "class", "shrink-0 gap-1 border-t border-rule px-3 py-2");
			const __nsh_hv119 = element("view");
			prop(__nsh_hv119, "class", "flex-row items-center justify-between");
			const __nsh_hv120 = clone(__nsh_ht34$1);
			append(__nsh_hv119, __nsh_hv120);
			insert(__nsh_hv119, cond(() => policyBusy().length > 0, () => clone(__nsh_ht35$1)));
			const __nsh_hv121 = element("view");
			prop(__nsh_hv121, "class", "flex-row items-center gap-1");
			insert(__nsh_hv121, each(() => POLICY_OPTIONS, (item) => (() => {
				const __nsh_hv122 = element("view");
				bindProp(__nsh_hv122, "testID", () => "room-policy-" + item());
				prop(__nsh_hv122, "role", "button");
				bindProp(__nsh_hv122, "accessibilityLabel", () => "Background policy " + policyLabel(item()));
				bindProp(__nsh_hv122, "accessibilityState", () => ({ selected: policy() === item() }));
				prop(__nsh_hv122, "onPress", () => {
					choosePolicy(item());
				});
				bindProp(__nsh_hv122, "class", () => cn("h-6 flex-1 flex-row items-center justify-center rounded-sm border active:opacity-80", policy() === item() ? "border-rule bg-selection text-ink" : "border-rule bg-card text-muted hover:bg-surface"));
				const __nsh_hv123 = element("text");
				bindProp(__nsh_hv123, "class", () => cn("text-[11px]", policy() === item() ? "font-medium text-ink" : "text-muted"));
				insert(__nsh_hv123, () => policyLabel(item()));
				append(__nsh_hv122, __nsh_hv123);
				return __nsh_hv122;
			})(), (item) => item));
			append(__nsh_hv118, __nsh_hv119);
			append(__nsh_hv118, __nsh_hv121);
			insert(__nsh_hv118, cond(() => policyError().length > 0, () => (() => {
				const __nsh_hv124 = element("text");
				prop(__nsh_hv124, "testID", "room-policy-error");
				prop(__nsh_hv124, "class", "text-[10px] leading-4 text-danger");
				insert(__nsh_hv124, () => policyError());
				return __nsh_hv124;
			})()));
			append(__nsh_hv111, __nsh_hv112);
			append(__nsh_hv111, __nsh_hv118);
			insert(__nsh_hv111, component(RoomChanges, {
				get threadId() {
					return props.threadId;
				},
				get runs() {
					return props.runs;
				},
				onOpen: () => showSurface("changes")
			}), __nsh_hv118);
			return __nsh_hv111;
		})())]);
		append(__nsh_hv106, __nsh_hv107);
		append(__nsh_hv106, __nsh_hv110);
		return __nsh_hv106;
	})();
}

//#endregion
//#region src/screens/room-versions.tsx
const __nsh_ht0$3 = template([
	"text",
	{ class: "text-[11px] font-medium" },
	"Retry versions"
]);
const __nsh_ht1$3 = template([
	"text",
	{ class: "text-[11px] text-muted" },
	"Loading Versions…"
]);
const __nsh_ht2$3 = template([
	"text",
	{ class: "text-[11px] text-muted" },
	"No Versions yet."
]);
const __nsh_ht3$3 = template([
	"text",
	{ class: "text-[11px] font-medium" },
	"View"
]);
const __nsh_ht4$3 = template([
	"text",
	{ class: "text-[11px] font-medium" },
	"Restore"
]);
const __nsh_ht5$3 = template([
	"text",
	{ class: "text-[11px] font-medium" },
	"Fork"
]);
const __nsh_ht6$3 = template(["view", { class: "flex-1" }]);
const VERSION_ROW_HEIGHT = 136;
const VERSION_LANE_WIDTH = 18;
function drawVersionGraph(cx, graph, activeId, rowHeight) {
	const { width, height } = cx.canvas;
	cx.clearRect(0, 0, width, height);
	cx.lineCap = "round";
	cx.lineJoin = "round";
	const line = token("rule");
	const ink = token("ink");
	const muted = token("muted");
	const background = token("background");
	const laneX = (lane) => lane * VERSION_LANE_WIDTH + VERSION_LANE_WIDTH / 2;
	for (let index = 0; index < graph.rows.length; index += 1) {
		const row = graph.rows[index];
		if (!row) continue;
		const top = index * rowHeight;
		const mid = top + rowHeight / 2;
		const bottom = top + rowHeight;
		cx.strokeStyle = line;
		cx.lineWidth = 1.5;
		for (const lane of row.through) {
			cx.beginPath();
			cx.moveTo(laneX(lane), top);
			cx.lineTo(laneX(lane), bottom);
			cx.stroke();
		}
		for (const lane of row.top) {
			cx.beginPath();
			cx.moveTo(laneX(lane), top);
			cx.lineTo(laneX(lane), mid);
			cx.stroke();
		}
		for (const lane of row.bottom) {
			cx.beginPath();
			cx.moveTo(laneX(lane), mid);
			cx.lineTo(laneX(lane), bottom);
			cx.stroke();
		}
		for (const edge of row.edges) {
			const fromX = laneX(edge.from);
			const toX = laneX(edge.to);
			if (fromX === toX) continue;
			cx.beginPath();
			cx.moveTo(fromX, mid);
			cx.bezierCurveTo(fromX, mid + 10, toX, mid - 10, toX, mid);
			cx.stroke();
		}
		const x = laneX(row.lane);
		const active = activeId === row.version.id;
		const head = row.version.is_head === true;
		cx.beginPath();
		cx.arc(x, mid, active ? 4.5 : head ? 4 : 3.5, 0, Math.PI * 2);
		if (head || active) {
			cx.fillStyle = ink;
			cx.fill();
		} else {
			cx.fillStyle = background;
			cx.fill();
			cx.strokeStyle = muted;
			cx.lineWidth = 1.5;
			cx.stroke();
		}
		if (active) {
			cx.beginPath();
			cx.arc(x, mid, 7.5, 0, Math.PI * 2);
			cx.strokeStyle = ink;
			cx.lineWidth = 1.2;
			cx.stroke();
		}
	}
}
/** Compact Git-lane Version graph for the Thread Room right rail. */
function RoomVersionGraph(props) {
	const versions = () => props.versions;
	const graph = computed(() => buildVersionGraph(versions()));
	const activeId = () => props.viewingVersion ?? props.headVersion;
	const graphWidth = () => Math.max(22, graph().laneCount * VERSION_LANE_WIDTH + 8);
	const graphHeight = () => graph().rows.length * 136;
	return (() => {
		const __nsh_hv0 = element("view");
		prop(__nsh_hv0, "testID", "room-version-graph");
		prop(__nsh_hv0, "class", "min-w-0 w-full flex-col");
		insert(__nsh_hv0, [
			cond(() => props.errorMessage.length > 0 && versions().length === 0, () => (() => {
				const __nsh_hv1 = element("view");
				prop(__nsh_hv1, "class", "gap-2 px-3 py-3");
				const __nsh_hv2 = element("text");
				prop(__nsh_hv2, "class", "text-[11px] leading-4 text-danger");
				insert(__nsh_hv2, () => props.errorMessage);
				append(__nsh_hv1, __nsh_hv2);
				insert(__nsh_hv1, component(Button$1, {
					variant: "outline",
					size: "sm",
					get onPress() {
						return props.onRetry;
					},
					get children() {
						return clone(__nsh_ht0$3);
					}
				}));
				return __nsh_hv1;
			})()),
			cond(() => versions().length === 0 && props.errorMessage.length === 0, () => (() => {
				const __nsh_hv3 = element("view");
				prop(__nsh_hv3, "class", "px-3 py-3");
				insert(__nsh_hv3, [cond(() => props.loading, () => clone(__nsh_ht1$3)), cond(() => !props.loading, () => clone(__nsh_ht2$3))]);
				return __nsh_hv3;
			})()),
			cond(() => versions().length > 0, () => (() => {
				const __nsh_hv4 = element("view");
				prop(__nsh_hv4, "testID", "version-graph");
				prop(__nsh_hv4, "class", "relative w-full min-w-0");
				insert(__nsh_hv4, [each(() => graph().rows, (row) => (() => {
					const __nsh_hv5 = element("view");
					bindProp(__nsh_hv5, "testID", () => `version-${row().version.id}`);
					prop(__nsh_hv5, "class", "gap-1 border-b border-rule/70 pr-2 hover:bg-surface/40 last:border-b-0");
					bindProp(__nsh_hv5, "style", () => ({
						height: 136,
						paddingLeft: graphWidth() + 6,
						paddingTop: 6,
						paddingBottom: 6,
						overflow: "hidden"
					}));
					const __nsh_hv6 = element("view");
					prop(__nsh_hv6, "class", "flex-row items-center gap-1.5");
					const __nsh_hv7 = element("text");
					prop(__nsh_hv7, "class", "shrink-0 font-mono text-[11px] font-semibold text-ink");
					insert(__nsh_hv7, () => shortHash(row().version.id, 10));
					append(__nsh_hv6, __nsh_hv7);
					insert(__nsh_hv6, [cond(() => row().version.is_head === true || row().version.id === props.headVersion, () => component(Badge, {
						variant: "verified",
						label: "Head"
					})), component(Badge, {
						variant: "default",
						get label() {
							return versionRelationLabel(row().version.relation);
						}
					})]);
					const __nsh_hv8 = element("view");
					prop(__nsh_hv8, "class", "flex-row items-center gap-1.5");
					const __nsh_hv9 = element("text");
					prop(__nsh_hv9, "class", "min-w-0 flex-1 shrink truncate text-[10px] text-muted");
					insert(__nsh_hv9, () => versionParentsText(row().version.parents ?? []));
					const __nsh_hv10 = element("text");
					prop(__nsh_hv10, "class", "shrink-0 text-[10px] text-muted");
					const __nsh_hv11 = text("· ");
					const __nsh_hv12 = text(" Turn(s)");
					append(__nsh_hv10, __nsh_hv11);
					append(__nsh_hv10, __nsh_hv12);
					insert(__nsh_hv10, () => (row().version.turns ?? []).length, __nsh_hv12);
					append(__nsh_hv8, __nsh_hv9);
					append(__nsh_hv8, __nsh_hv10);
					const __nsh_hv13 = element("text");
					prop(__nsh_hv13, "class", "min-w-0 truncate text-[11px] leading-4 text-ink");
					insert(__nsh_hv13, () => row().version.message || row().version.created_by);
					const __nsh_hv14 = element("view");
					prop(__nsh_hv14, "class", "h-[22px] flex-row flex-wrap items-center gap-1 overflow-hidden");
					insert(__nsh_hv14, [each(() => row().version.labels ?? [], (label) => component(Badge, {
						variant: "default",
						get label() {
							return label();
						}
					}), (label) => label), each(() => row().version.annotations ?? [], (annotation) => component(Badge, {
						variant: "default",
						get label() {
							return `${annotation().kind}:${annotation().position}${annotation().label ? ` ${annotation().label}` : ""}`;
						}
					}), (annotation) => `${annotation.kind}-${annotation.position}`)]);
					const __nsh_hv15 = element("view");
					prop(__nsh_hv15, "class", "flex-row items-center gap-1.5");
					const __nsh_hv16 = clone(__nsh_ht6$3);
					append(__nsh_hv15, __nsh_hv16);
					insert(__nsh_hv15, [
						component(Button$1, {
							variant: "outline",
							size: "sm",
							class: "h-6 px-2",
							get testID() {
								return `view-version-${shortHash(row().version.id)}`;
							},
							onPress: () => props.onView(row().version),
							get children() {
								return clone(__nsh_ht3$3);
							}
						}),
						component(Button$1, {
							variant: "outline",
							size: "sm",
							class: "h-6 px-2",
							get testID() {
								return `restore-version-${shortHash(row().version.id)}`;
							},
							get disabled() {
								return props.actionBusy !== null;
							},
							onPress: () => props.onRestore(row().version),
							get children() {
								return clone(__nsh_ht4$3);
							}
						}),
						component(Button$1, {
							variant: "ghost",
							size: "sm",
							class: "h-6 px-2",
							get testID() {
								return `fork-version-${shortHash(row().version.id)}`;
							},
							get disabled() {
								return props.actionBusy !== null;
							},
							onPress: () => props.onFork(row().version),
							get children() {
								return clone(__nsh_ht5$3);
							}
						})
					], __nsh_hv16);
					insert(__nsh_hv15, component(Icon, {
						name: "GitBranch",
						size: 11,
						tone: "muted"
					}));
					append(__nsh_hv5, __nsh_hv6);
					append(__nsh_hv5, __nsh_hv8);
					append(__nsh_hv5, __nsh_hv13);
					append(__nsh_hv5, __nsh_hv14);
					append(__nsh_hv5, __nsh_hv15);
					return __nsh_hv5;
				})(), (row) => row.version.id), component(Canvas, {
					testID: "version-graph-canvas",
					get style() {
						return {
							position: "absolute",
							left: 0,
							top: 0,
							width: graphWidth(),
							height: graphHeight(),
							pointerEvents: "none",
							zIndex: 5
						};
					},
					draw: (cx) => {
						drawVersionGraph(cx, graph(), activeId(), 136);
					}
				})]);
				return __nsh_hv4;
			})())
		]);
		return __nsh_hv0;
	})();
}

//#endregion
//#region src/screens/thread-detail.tsx
const __nsh_ht0$2 = template(["view", { class: "flex-1" }]);
const __nsh_ht1$2 = template([
	"text",
	{ class: "text-[12px] font-semibold text-ink" },
	"Live session stream"
]);
const __nsh_ht2$2 = template([
	"text",
	{ class: "text-[10px] font-medium" },
	"Inspect"
]);
const __nsh_ht3$2 = template([
	"text",
	{ class: "text-[11px] leading-4 text-warn" },
	"Stream cancelled — no Turn committed."
]);
const __nsh_ht4$2 = template([
	"text",
	{ class: "text-[10px] leading-4 text-muted" },
	"ACP session/update notifications stream here; the Turn and Version commit on completion. Other jobs and Threads stay independent."
]);
const __nsh_ht5$2 = template([
	"text",
	{ class: "text-[10px] leading-4 text-warn" },
	"The head advanced elsewhere while this run finished, so the result was kept as a parallel version."
]);
const __nsh_ht6$2 = template([
	"text",
	{ class: "text-[12px] font-medium text-ink" },
	"Fork origin"
]);
const __nsh_ht7$2 = template([
	"text",
	{ class: "text-[10px] font-medium uppercase tracking-[0.08em] text-muted" },
	"In this work"
]);
const __nsh_ht8$2 = template([
	"text",
	{ class: "text-[11px] text-muted" },
	"Live graph"
]);
const __nsh_ht9$2 = template([
	"text",
	{ class: "text-[13px] font-semibold text-ink" },
	"Version-scoped snapshot share"
]);
const __nsh_ht10$2 = template([
	"text",
	{ class: "text-[12px] leading-5 text-muted" },
	"Shares are capability grants on this exact immutable Version. Secrets and local paths are redacted before bytes leave this device. Hosted links are server-side decrypted by the share Worker; device capabilities are end-to-end encrypted to a registered recipient."
]);
const __nsh_ht11$2 = template([
	"text",
	{ class: "text-[11px] text-muted" },
	"Expires (optional, e.g. 7d)"
]);
const __nsh_ht12$2 = template([
	"text",
	{ class: "text-[11px] text-muted" },
	"Delivery"
]);
const __nsh_ht13$1 = template([
	"text",
	{ class: "text-[11px] text-muted" },
	"Registered recipient device"
]);
const __nsh_ht14$1 = template([
	"text",
	{ class: "text-[12px] font-medium" },
	"Preview disclosure"
]);
const __nsh_ht15$1 = template([
	"text",
	{ class: "text-[12px] font-medium" },
	"Create fixed snapshot share"
]);
const __nsh_ht16$1 = template([
	"text",
	{ class: "text-[13px] font-semibold text-ink" },
	"Disclosure preview"
]);
const __nsh_ht17$1 = template([
	"text",
	{ class: "text-[11px] text-muted" },
	"The confirmation digest locks the exact redacted payload. Any Version change requires a new preview."
]);
const __nsh_ht18$1 = template([
	"text",
	{ class: "text-[13px] font-semibold text-ink" },
	"Snapshot share created"
]);
const __nsh_ht19$1 = template(["view", {
	testID: "thread-loading-bar",
	class: "absolute left-0 right-0 top-0 z-30 h-[2px] bg-accent/60 animate-pulse"
}]);
const __nsh_ht20$1 = template([
	"view",
	{ class: "flex-row items-center gap-1 rounded-full bg-verified/10 px-1.5 py-0.5" },
	["view", { class: "h-1.5 w-1.5 rounded-full bg-verified" }],
	[
		"text",
		{ class: "text-[10px] text-muted" },
		"working"
	]
]);
const __nsh_ht21$1 = template([
	"text",
	{ class: "text-[12px] font-medium" },
	"More"
]);
const __nsh_ht22$1 = template([
	"text",
	{ class: "text-[12px] font-medium" },
	"Conversation"
]);
const __nsh_ht23$1 = template([
	"text",
	{ class: "text-[10px] text-muted" },
	"Esc returns to Conversation"
]);
const __nsh_ht24$1 = template([
	"text",
	{ class: "text-[13px] font-medium" },
	"Close"
]);
const __nsh_ht25$1 = template([
	"text",
	{ class: "text-[12px] font-medium" },
	"Continue"
]);
const __nsh_ht26$1 = template([
	"text",
	{ class: "text-[12px] font-medium" },
	"Share"
]);
const __nsh_ht27$1 = template([
	"text",
	{ class: "text-[12px] font-medium" },
	"Fork"
]);
const __nsh_ht28 = template([
	"text",
	{ class: "text-[12px] font-medium" },
	"Merge"
]);
const __nsh_ht29 = template([
	"text",
	{ class: "text-[12px] font-medium" },
	"Compose"
]);
const __nsh_ht30 = template([
	"text",
	{ class: "text-[12px] font-medium" },
	"Split"
]);
const __nsh_ht31 = template([
	"text",
	{ class: "text-[12px] font-medium" },
	"Version history"
]);
const __nsh_ht32 = template([
	"text",
	{ class: "text-[13px] font-medium" },
	"Cancel"
]);
const __nsh_ht33 = template([
	"text",
	{ class: "text-[13px] font-medium" },
	"Create fork"
]);
const __nsh_ht34 = template([
	"text",
	{ class: "text-[12px] font-medium text-ink" },
	"Fork title (optional)"
]);
const __nsh_ht35 = template([
	"text",
	{ class: "text-[13px] font-medium" },
	"Merge into Thread"
]);
const __nsh_ht36 = template([
	"text",
	{ class: "text-[12px] font-medium text-ink" },
	"Source Thread id or ref"
]);
const __nsh_ht37 = template([
	"text",
	{ class: "text-[12px] font-medium text-ink" },
	"Selected Turn ids (optional, all when empty)"
]);
const __nsh_ht38 = template([
	"text",
	{ class: "text-[13px] font-medium" },
	"Create composed Thread"
]);
const __nsh_ht39 = template([
	"text",
	{ class: "text-[12px] font-medium text-ink" },
	"Source Threads or version refs (one per line)"
]);
const __nsh_ht40 = template([
	"text",
	{ class: "text-[12px] font-medium text-ink" },
	"Title"
]);
const __nsh_ht41 = template([
	"text",
	{ class: "text-[13px] font-medium" },
	"Create split Thread"
]);
const __nsh_ht42 = template([
	"text",
	{ class: "text-[12px] font-medium text-ink" },
	"Turn ids for the new Thread"
]);
function shortError$1(error, fallback) {
	return errorTextOr(error, fallback).replace(/^Request failed \(\d+\):?\s*/, "");
}
function SegmentView(props) {
	const view = () => segmentFields(props.segment);
	return (() => {
		const __nsh_hv0 = element("view");
		prop(__nsh_hv0, "class", "gap-1");
		insert(__nsh_hv0, [
			cond(() => view().kind === "attachment", () => (() => {
				const __nsh_hv1 = element("view");
				prop(__nsh_hv1, "class", "flex-row flex-wrap items-center gap-1.5 rounded-md border border-rule bg-surface px-2 py-1.5");
				const __nsh_hv2 = element("text");
				prop(__nsh_hv2, "class", "text-[12px] font-medium text-ink");
				insert(__nsh_hv2, () => view().name);
				const __nsh_hv3 = element("text");
				prop(__nsh_hv3, "class", "font-mono text-[11px] text-muted");
				insert(__nsh_hv3, () => view().mediaType);
				append(__nsh_hv1, __nsh_hv2);
				append(__nsh_hv1, __nsh_hv3);
				insert(__nsh_hv1, component(Icon, {
					name: "Paperclip",
					size: 12,
					tone: "muted"
				}), __nsh_hv2);
				insert(__nsh_hv1, [cond(() => Boolean(view().hash), () => (() => {
					const __nsh_hv4 = element("text");
					prop(__nsh_hv4, "class", "font-mono text-[10px] text-muted");
					insert(__nsh_hv4, () => shortHash(view().hash, 10));
					return __nsh_hv4;
				})()), cond(() => Boolean(view().bytes), () => (() => {
					const __nsh_hv5 = element("text");
					prop(__nsh_hv5, "class", "font-mono text-[10px] text-muted");
					insert(__nsh_hv5, () => view().bytes);
					return __nsh_hv5;
				})())]);
				return __nsh_hv1;
			})()),
			cond(() => view().kind === "message", () => (() => {
				const __nsh_hv6 = element("view");
				prop(__nsh_hv6, "class", "gap-0.5");
				const __nsh_hv7 = element("view");
				prop(__nsh_hv7, "class", "flex-row items-center gap-1.5");
				const __nsh_hv8 = element("text");
				prop(__nsh_hv8, "class", "font-mono text-[10px] uppercase tracking-[0.08em] text-muted");
				insert(__nsh_hv8, () => view().role);
				append(__nsh_hv7, __nsh_hv8);
				insert(__nsh_hv7, cond(() => Boolean(view().label), () => (() => {
					const __nsh_hv9 = element("text");
					prop(__nsh_hv9, "class", "font-mono text-[10px] text-muted");
					insert(__nsh_hv9, () => view().label);
					return __nsh_hv9;
				})()));
				append(__nsh_hv6, __nsh_hv7);
				insert(__nsh_hv6, component(MarkdownView, {
					get text() {
						return view().text;
					},
					testID: "message-markdown"
				}));
				return __nsh_hv6;
			})()),
			cond(() => view().kind === "action", () => (() => {
				const __nsh_hv10 = element("view");
				prop(__nsh_hv10, "class", "gap-1");
				const __nsh_hv11 = element("view");
				prop(__nsh_hv11, "class", "flex-row flex-wrap items-center gap-1.5");
				const __nsh_hv12 = element("text");
				prop(__nsh_hv12, "class", "font-mono text-[11px] font-medium text-ink");
				insert(__nsh_hv12, () => view().target);
				append(__nsh_hv11, __nsh_hv12);
				insert(__nsh_hv11, component(Icon, {
					name: "Terminal",
					size: 12,
					tone: "muted"
				}), __nsh_hv12);
				insert(__nsh_hv11, cond(() => Boolean(view().status), () => component(Badge, {
					variant: "default",
					get label() {
						return view().status;
					}
				})));
				append(__nsh_hv10, __nsh_hv11);
				insert(__nsh_hv10, [cond(() => Boolean(view().input), () => (() => {
					const __nsh_hv13 = element("view");
					prop(__nsh_hv13, "class", "rounded-md border border-rule bg-surface px-2 py-1");
					const __nsh_hv14 = element("text");
					prop(__nsh_hv14, "class", "font-mono text-[11px] leading-4 text-ink");
					insert(__nsh_hv14, () => view().input);
					append(__nsh_hv13, __nsh_hv14);
					return __nsh_hv13;
				})()), cond(() => Boolean(view().output), () => (() => {
					const __nsh_hv15 = element("view");
					prop(__nsh_hv15, "class", "rounded-md border border-rule bg-background px-2 py-1");
					const __nsh_hv16 = element("text");
					prop(__nsh_hv16, "class", "font-mono text-[11px] leading-4 text-muted");
					insert(__nsh_hv16, () => view().output);
					append(__nsh_hv15, __nsh_hv16);
					return __nsh_hv15;
				})())]);
				return __nsh_hv10;
			})())
		]);
		return __nsh_hv0;
	})();
}
function TurnCard(props) {
	const turn = () => props.turn;
	const segments = () => turnSegments(turn());
	const messages = () => segments().filter((segment) => segmentFields(segment).kind !== "action");
	const actions = () => segments().filter((segment) => segmentFields(segment).kind === "action");
	const actionsOpen = signal(false);
	return (() => {
		const __nsh_hv17 = element("view");
		bindProp(__nsh_hv17, "testID", () => `turn-${turn().turn_id}`);
		bindProp(__nsh_hv17, "class", () => cn("gap-2 border-b border-rule px-4 py-3 last:border-b-0", props.selected && "bg-selection/50"));
		const __nsh_hv18 = element("view");
		prop(__nsh_hv18, "class", "flex-row flex-wrap items-center gap-2");
		const __nsh_hv19 = element("view");
		bindProp(__nsh_hv19, "testID", () => `turn-select-${turn().turn_id}`);
		prop(__nsh_hv19, "role", "checkbox");
		bindProp(__nsh_hv19, "accessibilityLabel", () => `Select Turn ${props.number}`);
		bindProp(__nsh_hv19, "accessibilityState", () => ({ checked: props.selected }));
		bindProp(__nsh_hv19, "onPress", () => props.onToggleSelection);
		bindProp(__nsh_hv19, "class", () => cn("h-4 w-4 shrink-0 flex-row items-center justify-center rounded-sm border active:opacity-70", props.selected ? "border-accent bg-accent" : "border-rule bg-card"));
		insert(__nsh_hv19, cond(() => props.selected, () => component(Icon, {
			name: "Check",
			size: 11,
			tone: "accent-ink"
		})));
		const __nsh_hv20 = element("text");
		prop(__nsh_hv20, "testID", "turn-number");
		prop(__nsh_hv20, "class", "font-mono text-[11px] font-semibold text-muted");
		insert(__nsh_hv20, () => props.number);
		const __nsh_hv22 = clone(__nsh_ht0$2);
		const __nsh_hv23 = element("text");
		prop(__nsh_hv23, "class", "shrink-0 font-mono text-[10px] text-muted");
		insert(__nsh_hv23, () => shortHash(turn().turn_id, 8));
		append(__nsh_hv18, __nsh_hv19);
		append(__nsh_hv18, __nsh_hv20);
		append(__nsh_hv18, __nsh_hv22);
		append(__nsh_hv18, __nsh_hv23);
		insert(__nsh_hv18, cond(() => Boolean(turn().provenance.source_kind && turn().provenance.source_kind !== "manual"), () => (() => {
			const __nsh_hv21 = element("text");
			prop(__nsh_hv21, "class", "text-[11px] text-muted");
			insert(__nsh_hv21, () => turn().provenance.source_kind);
			return __nsh_hv21;
		})()), __nsh_hv22);
		insert(__nsh_hv18, cond(() => Boolean(turn().derived_from), () => component(Badge, {
			variant: "warning",
			get label() {
				return "derived " + shortHash(turn().derived_from, 8);
			}
		})), __nsh_hv23);
		const __nsh_hv24 = element("view");
		prop(__nsh_hv24, "class", "gap-2");
		insert(__nsh_hv24, each(() => messages(), (segment) => component(SegmentView, { get segment() {
			return segment();
		} }), (segment) => segment.key));
		append(__nsh_hv17, __nsh_hv18);
		append(__nsh_hv17, __nsh_hv24);
		insert(__nsh_hv17, cond(() => actions().length > 0, () => (() => {
			const __nsh_hv25 = element("view");
			prop(__nsh_hv25, "class", "gap-1.5 rounded-md border border-rule bg-surface/60 px-2.5 py-1.5");
			const __nsh_hv26 = element("view");
			prop(__nsh_hv26, "class", "flex-row items-center gap-2");
			const __nsh_hv27 = element("text");
			prop(__nsh_hv27, "class", "min-w-0 flex-1 text-[11px] text-muted");
			const __nsh_hv28 = text(" action");
			const __nsh_hv29 = text(" kept off the mainline");
			append(__nsh_hv27, __nsh_hv28);
			append(__nsh_hv27, __nsh_hv29);
			insert(__nsh_hv27, () => actions().length, __nsh_hv28);
			insert(__nsh_hv27, () => actions().length === 1 ? "" : "s", __nsh_hv29);
			append(__nsh_hv26, __nsh_hv27);
			insert(__nsh_hv26, component(Icon, {
				name: "Terminal",
				size: 11,
				tone: "muted"
			}), __nsh_hv27);
			insert(__nsh_hv26, component(Button$1, {
				variant: "ghost",
				size: "sm",
				class: "h-6 px-2",
				get testID() {
					return "turn-actions-toggle-" + turn().turn_id;
				},
				onPress: () => actionsOpen.update((value) => !value),
				get children() {
					return (() => {
						const __nsh_hv30 = element("text");
						prop(__nsh_hv30, "class", "text-[11px] text-muted");
						insert(__nsh_hv30, () => actionsOpen() ? "Hide" : "Show");
						return __nsh_hv30;
					})();
				}
			}));
			append(__nsh_hv25, __nsh_hv26);
			insert(__nsh_hv25, cond(() => actionsOpen(), () => (() => {
				const __nsh_hv31 = element("view");
				prop(__nsh_hv31, "class", "gap-2");
				insert(__nsh_hv31, each(() => actions(), (segment) => component(SegmentView, { get segment() {
					return segment();
				} }), (segment) => segment.key));
				return __nsh_hv31;
			})()));
			return __nsh_hv25;
		})()));
		return __nsh_hv17;
	})();
}
function streamIcon(status) {
	if (status === "running") return "LoaderCircle";
	if (status === "error") return "TriangleAlert";
	if (status === "cancelled") return "Ban";
	return "CheckCircle2";
}
function streamTone(status) {
	if (status === "running" || status === "done") return "verified";
	if (status === "error") return "danger";
	if (status === "cancelled") return "warn";
	return "muted";
}
function StreamJobCard(props) {
	const job = () => props.job;
	const primary = () => props.primary;
	const resultVersion = () => job().result?.version?.id ?? "";
	const resultTurns = () => job().result?.version?.turns?.length ?? 0;
	const branch = () => job().result?.branch === true;
	const canInspect = () => desk().activities.some((item) => item.id === job().jobId);
	return (() => {
		const __nsh_hv32 = element("view");
		bindProp(__nsh_hv32, "testID", () => `stream-job-${job().jobId}`);
		bindProp(__nsh_hv32, "class", () => cn("gap-1 rounded-md border px-2.5 py-2", job().status === "error" ? "border-danger/30 bg-danger/10" : job().status === "done" ? "border-verified/30 bg-verified/10" : job().status === "cancelled" ? "border-warn/30 bg-warn/10" : "border-rule bg-card"));
		const __nsh_hv33 = element("view");
		prop(__nsh_hv33, "class", "flex-row flex-wrap items-center gap-1.5");
		const __nsh_hv34 = clone(__nsh_ht1$2);
		const __nsh_hv35 = element("text");
		prop(__nsh_hv35, "class", "min-w-0 flex-1 shrink truncate font-mono text-[10px] text-muted");
		insert(__nsh_hv35, () => job().jobId);
		append(__nsh_hv33, __nsh_hv34);
		append(__nsh_hv33, __nsh_hv35);
		insert(__nsh_hv33, component(Icon, {
			get name() {
				return streamIcon(job().status);
			},
			size: 12,
			get tone() {
				return streamTone(job().status);
			},
			get class() {
				return job().status === "running" ? "animate-spin" : void 0;
			}
		}), __nsh_hv34);
		insert(__nsh_hv33, [
			component(Badge, {
				get variant() {
					return job().status === "error" ? "danger" : job().status === "cancelled" ? "warning" : job().status === "done" ? "verified" : "default";
				},
				get label() {
					return job().status;
				}
			}),
			cond(() => job().mode.length > 0, () => component(Badge, {
				variant: "default",
				get label() {
					return job().mode;
				}
			})),
			cond(() => job().participant.length > 0, () => component(Badge, {
				variant: "default",
				get label() {
					return job().participant;
				}
			}))
		], __nsh_hv35);
		insert(__nsh_hv33, [
			cond(() => canInspect(), () => component(Button$1, {
				variant: "ghost",
				size: "sm",
				class: "h-6 px-2",
				get testID() {
					return `stream-inspect-${job().jobId}`;
				},
				onPress: () => inspectId.set(job().jobId),
				get children() {
					return clone(__nsh_ht2$2);
				}
			})),
			cond(() => job().status === "running", () => component(Button$1, {
				variant: "outline",
				size: "sm",
				class: "h-6 px-2",
				get testID() {
					return `stream-cancel-${job().jobId}`;
				},
				get disabled() {
					return job().cancelRequested;
				},
				onPress: () => {
					cancelThreadStream(job().jobId);
				},
				get children() {
					return (() => {
						const __nsh_hv36 = element("text");
						prop(__nsh_hv36, "class", "text-[10px] font-medium");
						insert(__nsh_hv36, () => job().cancelRequested ? "Cancelling…" : "Cancel");
						return __nsh_hv36;
					})();
				}
			})),
			cond(() => job().status !== "running", () => component(IconButton, {
				icon: "X",
				label: "Dismiss stream",
				get testID() {
					return `stream-dismiss-${job().jobId}`;
				},
				class: "h-6 w-6",
				iconSize: 11,
				onPress: () => dismissStreamJob(job().jobId)
			}))
		]);
		append(__nsh_hv32, __nsh_hv33);
		insert(__nsh_hv32, [
			cond(() => job().text.length > 0, () => component(ScrollArea, {
				class: "max-h-24",
				contentClass: "gap-0",
				get children() {
					return component(MarkdownView, {
						get text() {
							return job().text;
						},
						get testID() {
							return primary() ? "stream-markdown" : `stream-markdown-${job().jobId}`;
						}
					});
				}
			})),
			cond(() => job().error.length > 0, () => (() => {
				const __nsh_hv37 = element("text");
				bindProp(__nsh_hv37, "testID", () => `stream-error-${job().jobId}`);
				prop(__nsh_hv37, "class", "text-[11px] leading-4 text-danger");
				insert(__nsh_hv37, () => job().error);
				return __nsh_hv37;
			})()),
			cond(() => job().status === "done", () => (() => {
				const __nsh_hv38 = element("view");
				bindProp(__nsh_hv38, "testID", () => `stream-result-${job().jobId}`);
				prop(__nsh_hv38, "class", "flex-row flex-wrap items-center gap-1.5");
				const __nsh_hv39 = element("text");
				prop(__nsh_hv39, "class", "text-[11px] leading-4 text-muted");
				const __nsh_hv40 = text("Turn committed to this Thread");
				append(__nsh_hv39, __nsh_hv40);
				insert(__nsh_hv39, () => branch() ? " · saved to a separate version (parallel fork)" : "");
				append(__nsh_hv38, __nsh_hv39);
				insert(__nsh_hv38, cond(() => resultVersion().length > 0, () => (() => {
					const __nsh_hv41 = element("text");
					prop(__nsh_hv41, "class", "font-mono text-[10px] text-ink");
					const __nsh_hv42 = text("Version ");
					append(__nsh_hv41, __nsh_hv42);
					insert(__nsh_hv41, [() => shortHash(resultVersion(), 10), () => resultTurns() > 0 ? ` · ${resultTurns()} Turn(s)` : ""]);
					return __nsh_hv41;
				})()));
				return __nsh_hv38;
			})()),
			cond(() => job().status === "cancelled", () => clone(__nsh_ht3$2)),
			cond(() => job().status === "running", () => clone(__nsh_ht4$2)),
			cond(() => branch() && job().status === "done", () => clone(__nsh_ht5$2))
		]);
		return __nsh_hv32;
	})();
}
function ThreadDetailScreen(props) {
	const viewingVersion = linkedSignal(() => roomVersions.get(props.threadId));
	effect(() => {
		const id = props.threadId;
		const version = viewingVersion();
		if (version) roomVersions.set(id, version);
		else roomVersions.delete(id);
	});
	const turnContextKey = computed(() => roomPositionKey(props.threadId, viewingVersion()));
	const turnBaseKey = computed(() => `${turnContextKey()}:${threadRefreshVersion()}`);
	const turnPage = linkedSignal(() => {
		return roomPages.get(turnContextKey()) ?? 1;
	});
	const pageKey = computed(() => `${turnBaseKey()}:${turnPage()}`);
	const initialShow = untracked(() => cachedThreadShow(props.threadId, viewingVersion(), turnPage()));
	const initialVersions = untracked(() => cachedThreadVersions(props.threadId));
	const show = signal(initialShow);
	const showError = signal(void 0);
	const showLoading = signal(false);
	const versionsList = signal(initialVersions?.versions ?? []);
	const versionsThread = signal(initialVersions ? props.threadId : "");
	const versionsError = signal(void 0);
	const versionsLoading = signal(false);
	const versions = computed(() => versionsThread() === props.threadId ? versionsList() : []);
	let lastShowKey = "";
	let showRequestGeneration = 0;
	effect(() => {
		const key = pageKey();
		if (key === lastShowKey) return;
		lastShowKey = key;
		const threadId = props.threadId;
		const version = viewingVersion();
		const page = turnPage();
		const cached = cachedThreadShow(threadId, version, page);
		if (cached) untracked(() => {
			show.set(cached);
			showError.set(void 0);
		});
		untracked(() => {
			showLoading.set(true);
			showError.set(void 0);
		});
		const generation = ++showRequestGeneration;
		(async () => {
			try {
				const result = await showThread({
					thread: threadId,
					version,
					turn_offset: (page - 1) * 20,
					turn_limit: 20,
					include_items: true
				});
				cacheThreadShow(threadId, version, page, result);
				if (generation !== showRequestGeneration) return;
				untracked(() => {
					show.set(result);
					showError.set(void 0);
					showLoading.set(false);
				});
			} catch (error) {
				if (generation !== showRequestGeneration) return;
				untracked(() => {
					showError.set(error);
					showLoading.set(false);
				});
			}
		})();
	});
	let lastVersionsKey = "";
	let versionsRequestGeneration = 0;
	effect(() => {
		const key = `${props.threadId}:${threadRefreshVersion()}`;
		if (key === lastVersionsKey) return;
		lastVersionsKey = key;
		const threadId = props.threadId;
		const cached = cachedThreadVersions(threadId);
		if (cached) untracked(() => {
			versionsThread.set(threadId);
			versionsList.set(cached.versions);
			versionsError.set(void 0);
		});
		untracked(() => {
			versionsLoading.set(true);
			versionsError.set(void 0);
		});
		const generation = ++versionsRequestGeneration;
		(async () => {
			try {
				const result = await getThreadVersions(threadId);
				cacheThreadVersions(threadId, result);
				if (generation !== versionsRequestGeneration) return;
				untracked(() => {
					versionsThread.set(threadId);
					versionsList.set(result.versions);
					versionsError.set(void 0);
					versionsLoading.set(false);
				});
			} catch (error) {
				if (generation !== versionsRequestGeneration) return;
				untracked(() => {
					versionsError.set(error);
					versionsLoading.set(false);
				});
			}
		})();
	});
	const showForThread = computed(() => {
		const value = show();
		return value && value.thread.id === props.threadId ? value : void 0;
	});
	const thread = computed(() => showForThread()?.thread);
	const turns = computed(() => showForThread()?.turns ?? []);
	const totalTurns = computed(() => showForThread()?.total_turns ?? turns().length);
	const totalTurnPages = computed(() => Math.max(1, Math.ceil(totalTurns() / 20)));
	const turnPageStart = computed(() => turns().length === 0 ? 0 : (turnPage() - 1) * 20 + 1);
	const turnPageEnd = computed(() => (turnPage() - 1) * 20 + turns().length);
	const isHead = computed(() => showForThread()?.is_head ?? true);
	const activeRun = computed(() => showForThread()?.active_run ?? null);
	const forkOrigin = computed(() => showForThread()?.fork_origin ?? thread()?.forked_from ?? null);
	const headVersion = computed(() => thread()?.head_version ?? versions().find((version) => version.is_head)?.id ?? show()?.thread.head_version ?? "");
	const targetVersion = computed(() => viewingVersion() ?? headVersion());
	const canResume = computed(() => {
		const current = activeRun();
		return Boolean(current && current.session_id && current.status !== "failed" && current.status !== "cancelled" && current.last_version === targetVersion());
	});
	const selectionVersionId = computed(() => showForThread()?.version.id ?? "");
	const threadTitle = computed(() => thread()?.title ?? props.threadId);
	function selectionItemFor(turn) {
		const index = turns().findIndex((candidate) => candidate.turn_id === turn.turn_id);
		return {
			key: selectionKey(props.threadId, selectionVersionId(), turn.turn_id),
			threadId: props.threadId,
			threadTitle: threadTitle(),
			versionId: selectionVersionId(),
			turnId: turn.turn_id,
			number: turn.number ?? turn.position ?? turnNumber(turn, index < 0 ? 0 : index, (turnPage() - 1) * 20),
			preview: turnPreview(turn)
		};
	}
	function toggleTurn(turn) {
		toggleTurnSelection(selectionItemFor(turn));
	}
	const pageAllSelected = computed(() => {
		const items = turns();
		const versionId = selectionVersionId();
		return items.length > 0 && items.every((turn) => isTurnSelected(selectionKey(props.threadId, versionId, turn.turn_id)));
	});
	function togglePageSelection() {
		const items = turns().map(selectionItemFor);
		if (pageAllSelected()) deselectTurns(items.map((item) => item.key));
		else selectTurns(items);
	}
	function goToTurnPage(next) {
		const target = Math.min(Math.max(1, next), totalTurnPages());
		if (target !== turnPage()) {
			roomPages.set(turnContextKey(), target);
			turnPage.set(target);
		}
	}
	const actionBusy = signal(null);
	const forkModal = signal(false);
	const forkTitle = signal("");
	const mergeModal = signal(false);
	const mergeSource = signal("");
	const mergeTurns = signal("");
	const composeModal = signal(false);
	const composeSources = signal("");
	const composeTitle = signal("");
	const splitModal = signal(false);
	const splitTurns = signal("");
	const splitTitle = signal("");
	const archiveModal = signal(false);
	const deleteModal = signal(false);
	const shareModal = signal(false);
	const restoreTarget = signal(null);
	const composerFocusRequest = signal(0);
	const narrowRail = signal(false);
	let handledContinueRequest = untracked(() => continueDialogRequested());
	let handledShareRequest = untracked(() => threadShareRequested());
	function requestComposerFocus() {
		showSurface("conversation");
		closePeek();
		narrowRail.set(false);
		composerFocusRequest.update((value) => value + 1);
	}
	effect(() => {
		const request = continueDialogRequested();
		if (request === 0 || request === handledContinueRequest) return;
		handledContinueRequest = request;
		if (route().name === "threads" && props.threadId) requestComposerFocus();
	});
	async function runAction(key, request, success) {
		if (actionBusy()) return null;
		actionBusy.set(key);
		try {
			const result = await threadCall(request);
			toast.success(success);
			requestThreadRefresh();
			return result;
		} catch (error) {
			toast.error(shortError$1(error, "Thread operation failed"));
			return null;
		} finally {
			actionBusy.set(null);
		}
	}
	async function submitFork() {
		const result = await runAction("fork", {
			op: "thread_fork",
			thread: props.threadId,
			title: forkTitle().trim() || void 0
		}, "Forked Thread at this Version (zero body copy, no inherited Runs)");
		if (result) {
			forkModal.set(false);
			forkTitle.set("");
			const createdId = result.thread?.id;
			if (createdId) openOtherThread(createdId);
		}
	}
	function openOtherThread(threadId) {
		inspectId.set("");
		focusMode.set(false);
		navigate({
			name: "threads",
			threadId,
			tab: "workline"
		});
	}
	async function forkVersion(version) {
		const created = (await runAction("fork-version", {
			op: "thread_fork",
			thread: props.threadId,
			version: version.id
		}, `Forked Thread at ${shortHash(version.id)}`))?.thread;
		if (created?.id) {
			historyOpen.set(false);
			openOtherThread(created.id);
		}
	}
	async function submitMerge() {
		const source = mergeSource().trim();
		if (!source) {
			toast.info("Enter a source Thread or version ref");
			return;
		}
		const turnList = mergeTurns().split(/[,\s]+/).map((value) => value.trim()).filter(Boolean);
		const sourceObject = source.startsWith("thread/") ? { ref: source } : source.startsWith("version:") ? { version: source.slice(8) } : { thread: source };
		if (turnList.length > 0) sourceObject.turns = turnList;
		if (await runAction("merge", {
			op: "thread_merge",
			thread: props.threadId,
			expected: headVersion(),
			sources: [sourceObject],
			message: `merge from ${source}`
		}, "Merged selected Turns into a new Version")) {
			mergeModal.set(false);
			mergeSource.set("");
			mergeTurns.set("");
			viewingVersion.set(void 0);
		}
	}
	async function submitCompose() {
		const refs = composeSources().split(/[\n,]+/).map((value) => value.trim()).filter(Boolean);
		if (refs.length === 0) {
			toast.info("Enter at least one source Thread or version ref");
			return;
		}
		const result = await runAction("compose", {
			op: "thread_compose",
			sources: refs.map((source) => source.startsWith("thread/") ? { ref: source } : source.startsWith("version:") ? { version: source.slice(8) } : { thread: source }),
			title: composeTitle().trim() || void 0
		}, "Composed a new Thread with a multi-parent Version");
		if (result) {
			composeModal.set(false);
			composeSources.set("");
			composeTitle.set("");
			const created = result.thread;
			if (created?.id) openOtherThread(created.id);
		}
	}
	async function submitSplit() {
		const selected = splitTurns().split(/[,\s]+/).map((value) => value.trim()).filter(Boolean);
		if (selected.length === 0) {
			toast.info("Enter Turn ids to split into a new Thread");
			return;
		}
		const result = await runAction("split", {
			op: "thread_split",
			thread: props.threadId,
			version: viewingVersion() ?? headVersion(),
			turns: selected,
			title: splitTitle().trim() || void 0
		}, "Split selected Turns into a new Thread");
		if (result) {
			splitModal.set(false);
			splitTurns.set("");
			splitTitle.set("");
			const created = result.thread;
			if (created?.id) openOtherThread(created.id);
		}
	}
	async function restoreVersion(version) {
		if (await runAction("restore", {
			op: "thread_restore",
			thread: props.threadId,
			expected: headVersion(),
			version: version.id
		}, `Restored a new Version from ${shortHash(version.id)}`)) {
			restoreTarget.set(null);
			viewingVersion.set(void 0);
			historyOpen.set(false);
		}
	}
	const shareIncludeAttachments = signal(true);
	const shareExpires = signal("");
	const shareMode = signal("hosted");
	const shareRecipient = signal("");
	const sharePreview = signal(null);
	const shareConfirm = signal(false);
	const shareCreated = signal(null);
	const shareBusy = signal(false);
	effect(() => {
		const request = threadShareRequested();
		if (request === 0 || request === handledShareRequest) return;
		handledShareRequest = request;
		if (route().name === "threads" && props.threadId) queueMicrotask(() => {
			threadShareRequested.set(0);
			sharePreview.set(null);
			shareCreated.set(null);
			shareModal.set(true);
		});
	});
	async function previewShare() {
		if (shareBusy()) return;
		shareBusy.set(true);
		sharePreview.set(null);
		shareCreated.set(null);
		try {
			const result = await threadCall({
				op: "thread_share",
				thread: props.threadId,
				version: viewingVersion() ?? headVersion(),
				include_attachments: shareIncludeAttachments(),
				expires: shareExpires().trim() || void 0
			});
			sharePreview.set(result);
			toast.success("Disclosure preview ready — review the digest before confirming");
		} catch (error) {
			toast.error(shortError$1(error, "Share preview failed"));
		} finally {
			shareBusy.set(false);
		}
	}
	async function confirmShare() {
		const preview = sharePreview();
		if (!preview?.digest) return;
		shareBusy.set(true);
		try {
			const result = await threadCall({
				op: "thread_share",
				thread: props.threadId,
				version: viewingVersion() ?? headVersion(),
				include_attachments: shareIncludeAttachments(),
				expires: shareExpires().trim() || void 0,
				confirm: true,
				preview: preview.digest,
				mode: shareMode(),
				recipient: shareMode() === "device" ? shareRecipient().trim() : void 0
			});
			shareCreated.set(result);
			shareConfirm.set(false);
			toast.success(result.mode === "device" ? `Device snapshot share created (${result.id ?? ""})` : "Read-only snapshot link created");
		} catch (error) {
			toast.error(shortError$1(error, "Share confirmation failed"));
		} finally {
			shareBusy.set(false);
		}
	}
	const archived = computed(() => thread()?.archived ?? false);
	const deleted = computed(() => thread()?.deleted ?? false);
	const moreModal = signal(false);
	const historyOpen = signal(false);
	const modalOpen = computed(() => forkModal() || mergeModal() || composeModal() || splitModal() || shareModal() || shareConfirm() || archiveModal() || deleteModal() || restoreTarget() !== null || moreModal() || historyOpen());
	const showRail = computed(() => {
		if (focusMode() || !railVisible()) return false;
		return peekOpen() || windowSize().width >= 820 || narrowRail();
	});
	function toggleRailPanel() {
		if (windowSize().width < 820) narrowRail.update((value) => !value);
		else toggleRadar();
	}
	const roomModeLabel = computed(() => peekOpen() ? "Peek" : focusMode() ? "Focus" : "Live graph");
	const rootActivities = computed(() => desk().activities.filter((activity) => activity.thread === props.threadId && !activity.parent).slice(-4));
	const promotedActivity = computed(() => desk().activities.find((activity) => activity.thread === props.threadId && activity.id === surfaceActivityId()));
	const promotedTerminal = computed(() => desk().activities.find((activity) => activity.thread === props.threadId && activity.id === surfaceTerminalId()));
	const focusedSurfaceTitle = computed(() => {
		switch (workSurface()) {
			case "graph": return "Live graph";
			case "changes": return "Changes";
			case "terminal": return promotedTerminal()?.title || "Terminal";
			case "activity": return promotedActivity()?.title || "Activity";
			default: return "Conversation";
		}
	});
	const focusedSurfaceKind = computed(() => {
		switch (workSurface()) {
			case "graph": return "Agents, terminals and tools";
			case "changes": return "Read-only Git state";
			case "terminal": return "Terminal session";
			case "activity": return promotedActivity()?.kind || "Activity";
			default: return "";
		}
	});
	function toggleFocus() {
		if (focusMode()) focusMode.set(false);
		else {
			closePeek();
			focusMode.set(true);
		}
	}
	function openActivityInSurface(activityId) {
		peek(activityId);
	}
	function unwindInspect() {
		const current = inspectId();
		if (!current) return;
		const parent = desk().activities.find((item) => item.id === current)?.parent;
		if (parent && desk().activities.some((item) => item.id === parent && item.thread === props.threadId)) inspectId.set(parent);
		else inspectId.set("");
	}
	function unwindEscape() {
		if (peekOpen()) {
			unwindInspect();
			return;
		}
		if (workSurface() !== "conversation") {
			showSurface("conversation");
			return;
		}
		if (viewingVersion() !== void 0) {
			viewingVersion.set(void 0);
			return;
		}
		if (focusMode()) focusMode.set(false);
	}
	effect(() => {
		const blocked = modalOpen();
		const hasLayer = peekOpen() || workSurface() !== "conversation" || viewingVersion() !== void 0 || focusMode();
		if (blocked || !hasLayer) return;
		return keymap.bind("escape", () => {
			unwindEscape();
		}, { overFocused: true });
	});
	effect(() => {
		return () => {
			const current = route();
			if (current.name === "inbox") return;
			if (current.name === "threads" && Boolean(current.threadId)) return;
			untracked(() => {
				inspectId.set("");
				focusMode.set(false);
			});
		};
	});
	effect(() => {
		const id = props.threadId;
		const current = inspectId();
		if (!id || !current) return;
		const found = desk().activities.find((item) => item.id === current);
		if (found && found.thread !== id) inspectId.set("");
	});
	let timelineScroller;
	let restoredScrollThread = "";
	effect(() => {
		const threadId = props.threadId;
		if (!(showForThread() !== void 0)) return;
		if (restoredScrollThread === threadId) return;
		restoredScrollThread = threadId;
		const y = roomScrollTop(threadId);
		if (y <= 0) return;
		const apply = () => {
			timelineScroller?.scrollTo({
				y,
				animated: false
			});
		};
		queueMicrotask(apply);
		setTimeout(apply, 0);
	});
	const threadJobs = computed(() => Object.values(streamJobs()).filter((job) => job.threadId === props.threadId).sort((left, right) => left.seq - right.seq));
	const primaryJobId = computed(() => {
		const jobs = threadJobs();
		if (jobs.length === 0) return "";
		for (let index = jobs.length - 1; index >= 0; index -= 1) {
			const job = jobs[index];
			if (job && job.status === "running") return job.jobId;
		}
		return jobs[jobs.length - 1]?.jobId ?? "";
	});
	function viewVersion(version) {
		viewingVersion.set(version.id);
		closePeek();
		narrowRail.set(false);
		historyOpen.set(false);
		showSurface("conversation");
	}
	function renderTimeline() {
		const current = showForThread();
		if (!current) return (() => {
			const __nsh_hv43 = element("view");
			prop(__nsh_hv43, "class", "flex-1 min-h-0 items-center justify-center");
			insert(__nsh_hv43, component(Skeleton, { class: "h-24 w-full" }));
			return __nsh_hv43;
		})();
		const origin = forkOrigin();
		return component(ScrollArea, {
			ref: (node) => {
				timelineScroller = node;
			},
			testID: "thread-timeline",
			class: "min-h-0 flex-1",
			contentClass: "pb-4",
			get contentOffset() {
				return { y: roomScrollTop(props.threadId) };
			},
			onScroll: (event) => rememberRoomScroll(props.threadId, event.offset.y),
			get children() {
				return [
					cond(() => origin !== null && origin !== void 0, () => (() => {
						const __nsh_hv44 = element("view");
						prop(__nsh_hv44, "class", "mx-4 mt-3 flex-row flex-wrap items-center gap-2 rounded-md border border-rule bg-surface px-3 py-2");
						const __nsh_hv45 = clone(__nsh_ht6$2);
						const __nsh_hv46 = element("text");
						prop(__nsh_hv46, "class", "font-mono text-[11px] text-muted");
						const __nsh_hv47 = text(" @ ");
						append(__nsh_hv46, __nsh_hv47);
						insert(__nsh_hv46, () => shortHash(origin?.thread_id, 10), __nsh_hv47);
						insert(__nsh_hv46, () => shortHash(origin?.version_id, 10));
						append(__nsh_hv44, __nsh_hv45);
						append(__nsh_hv44, __nsh_hv46);
						insert(__nsh_hv44, component(Icon, {
							name: "GitFork",
							size: 13,
							tone: "muted"
						}), __nsh_hv45);
						return __nsh_hv44;
					})()),
					cond(() => !isHead(), () => (() => {
						const __nsh_hv48 = element("view");
						prop(__nsh_hv48, "class", "mx-4 mt-2 flex-row flex-wrap items-center gap-2 rounded-md border border-warn/30 bg-warn/10 px-3 py-2");
						const __nsh_hv49 = element("text");
						prop(__nsh_hv49, "class", "text-[12px] font-medium text-ink");
						const __nsh_hv50 = text("Viewing immutable Version ");
						append(__nsh_hv49, __nsh_hv50);
						insert(__nsh_hv49, () => shortHash(current.version.id, 10));
						append(__nsh_hv48, __nsh_hv49);
						insert(__nsh_hv48, component(Icon, {
							name: "History",
							size: 13,
							tone: "warn"
						}), __nsh_hv49);
						insert(__nsh_hv48, component(TextLink, {
							label: "Back to head",
							onPress: () => viewingVersion.set(void 0)
						}));
						return __nsh_hv48;
					})()),
					cond(() => rootActivities().length > 0, () => (() => {
						const __nsh_hv51 = element("view");
						prop(__nsh_hv51, "testID", "delegation-summary");
						prop(__nsh_hv51, "class", "mx-4 mt-3 gap-1.5 rounded-lg border border-rule bg-surface px-3 py-2");
						const __nsh_hv52 = element("view");
						prop(__nsh_hv52, "class", "flex-row items-center gap-2");
						const __nsh_hv53 = clone(__nsh_ht7$2);
						const __nsh_hv54 = clone(__nsh_ht0$2);
						append(__nsh_hv52, __nsh_hv53);
						append(__nsh_hv52, __nsh_hv54);
						insert(__nsh_hv52, component(Button$1, {
							variant: "ghost",
							size: "sm",
							testID: "delegation-open-radar",
							onPress: () => {
								if (!railVisible()) toggleRadar();
							},
							get children() {
								return clone(__nsh_ht8$2);
							}
						}));
						append(__nsh_hv51, __nsh_hv52);
						insert(__nsh_hv51, each(() => rootActivities(), (activity) => (() => {
							const __nsh_hv55 = element("view");
							bindProp(__nsh_hv55, "testID", () => "delegation-" + activity().id);
							prop(__nsh_hv55, "role", "button");
							bindProp(__nsh_hv55, "accessibilityLabel", () => activity().title);
							prop(__nsh_hv55, "onPress", () => openActivityInSurface(activity().id));
							prop(__nsh_hv55, "class", "h-6 flex-row items-center gap-2 rounded px-1 hover:bg-card active:opacity-80");
							const __nsh_hv56 = element("view");
							bindProp(__nsh_hv56, "class", () => cn("h-1.5 w-1.5 shrink-0 rounded-full", activity().state === "running" ? "bg-verified" : activity().state === "waiting" ? "bg-warn" : activity().state === "failed" ? "bg-danger" : "bg-muted/50"));
							const __nsh_hv57 = element("text");
							prop(__nsh_hv57, "class", "min-w-0 flex-1 truncate text-[12px] text-ink");
							insert(__nsh_hv57, () => activity().title);
							const __nsh_hv58 = element("text");
							prop(__nsh_hv58, "class", "shrink-0 text-[10px] text-muted");
							insert(__nsh_hv58, () => activity().state);
							append(__nsh_hv55, __nsh_hv56);
							append(__nsh_hv55, __nsh_hv57);
							append(__nsh_hv55, __nsh_hv58);
							return __nsh_hv55;
						})(), (activity) => activity.id));
						return __nsh_hv51;
					})()),
					(() => {
						const __nsh_hv59 = element("view");
						prop(__nsh_hv59, "class", "mt-2");
						prop(__nsh_hv59, "testID", "turn-list");
						insert(__nsh_hv59, each(() => turns(), (turn) => {
							const index = () => turns().findIndex((candidate) => candidate.turn_id === turn().turn_id);
							return component(TurnCard, {
								get turn() {
									return turn();
								},
								get number() {
									return turnNumberLabel(turn(), index(), (turnPage() - 1) * 20);
								},
								get selected() {
									return isTurnSelected(selectionKey(props.threadId, selectionVersionId(), turn().turn_id));
								},
								onToggleSelection: () => toggleTurn(turn())
							});
						}, (turn) => turn.turn_id));
						return __nsh_hv59;
					})(),
					cond(() => turns().length === 0, () => component(EmptyState, {
						icon: "FileStack",
						title: "No Turns in this Version",
						description: "This Version has an empty Turn manifest."
					})),
					(() => {
						const __nsh_hv60 = element("view");
						prop(__nsh_hv60, "class", "flex-row items-center justify-between gap-3 border-t border-rule px-4 py-2.5");
						const __nsh_hv61 = element("text");
						prop(__nsh_hv61, "class", "text-[11px] tabular-nums text-muted");
						prop(__nsh_hv61, "testID", "turn-count");
						const __nsh_hv62 = text("Showing ");
						const __nsh_hv63 = text("–");
						const __nsh_hv64 = text(" of ");
						const __nsh_hv65 = text(" Turn(s)");
						append(__nsh_hv61, __nsh_hv62);
						append(__nsh_hv61, __nsh_hv63);
						append(__nsh_hv61, __nsh_hv64);
						append(__nsh_hv61, __nsh_hv65);
						insert(__nsh_hv61, () => turnPageStart(), __nsh_hv63);
						insert(__nsh_hv61, () => turnPageEnd(), __nsh_hv64);
						insert(__nsh_hv61, () => totalTurns(), __nsh_hv65);
						const __nsh_hv66 = element("view");
						prop(__nsh_hv66, "class", "flex-row items-center gap-1.5");
						const __nsh_hv68 = element("text");
						prop(__nsh_hv68, "class", "text-[11px] tabular-nums text-muted");
						prop(__nsh_hv68, "testID", "turn-page-info");
						const __nsh_hv69 = text("Page ");
						const __nsh_hv70 = text(" of ");
						append(__nsh_hv68, __nsh_hv69);
						append(__nsh_hv68, __nsh_hv70);
						insert(__nsh_hv68, () => turnPage(), __nsh_hv70);
						insert(__nsh_hv68, () => totalTurnPages());
						append(__nsh_hv66, __nsh_hv68);
						insert(__nsh_hv66, [component(Button$1, {
							variant: "ghost",
							size: "sm",
							testID: "turn-select-page",
							get disabled() {
								return turns().length === 0;
							},
							onPress: togglePageSelection,
							get children() {
								return (() => {
									const __nsh_hv67 = element("text");
									prop(__nsh_hv67, "class", "text-[11px] font-medium");
									insert(__nsh_hv67, () => pageAllSelected() ? "Clear page" : "Select page");
									return __nsh_hv67;
								})();
							}
						}), component(IconButton, {
							icon: "ChevronLeft",
							label: "Previous Turns page",
							testID: "turn-page-prev",
							class: "h-7 w-7",
							get disabled() {
								return turnPage() <= 1;
							},
							onPress: () => goToTurnPage(turnPage() - 1)
						})], __nsh_hv68);
						insert(__nsh_hv66, component(IconButton, {
							icon: "ChevronRight",
							label: "Next Turns page",
							testID: "turn-page-next",
							class: "h-7 w-7",
							get disabled() {
								return turnPage() >= totalTurnPages();
							},
							onPress: () => goToTurnPage(turnPage() + 1)
						}));
						append(__nsh_hv60, __nsh_hv61);
						append(__nsh_hv60, __nsh_hv66);
						return __nsh_hv60;
					})()
				];
			}
		});
	}
	function renderShare() {
		const preview = sharePreview();
		const created = shareCreated();
		return component(ScrollArea, {
			class: "h-[420px]",
			contentClass: "gap-4 p-4",
			testID: "thread-share",
			get children() {
				return [
					(() => {
						const __nsh_hv71 = element("view");
						prop(__nsh_hv71, "class", "gap-1.5 rounded-md border border-rule bg-surface px-3 py-2.5");
						const __nsh_hv72 = element("view");
						prop(__nsh_hv72, "class", "flex-row items-center gap-2");
						const __nsh_hv73 = clone(__nsh_ht9$2);
						append(__nsh_hv72, __nsh_hv73);
						insert(__nsh_hv72, component(Icon, {
							name: "ShieldCheck",
							size: 14,
							tone: "muted"
						}), __nsh_hv73);
						const __nsh_hv74 = clone(__nsh_ht10$2);
						append(__nsh_hv71, __nsh_hv72);
						append(__nsh_hv71, __nsh_hv74);
						return __nsh_hv71;
					})(),
					(() => {
						const __nsh_hv75 = element("view");
						prop(__nsh_hv75, "class", "gap-3 rounded-lg border border-rule bg-card p-3");
						const __nsh_hv76 = element("text");
						prop(__nsh_hv76, "class", "text-[13px] font-semibold text-ink");
						const __nsh_hv77 = text("Snapshot at ");
						append(__nsh_hv76, __nsh_hv77);
						insert(__nsh_hv76, () => shortHash(viewingVersion() ?? headVersion(), 12));
						const __nsh_hv78 = element("view");
						prop(__nsh_hv78, "class", "grid grid-cols-1 gap-2 sm:grid-cols-2");
						const __nsh_hv79 = element("view");
						prop(__nsh_hv79, "class", "gap-1");
						const __nsh_hv80 = clone(__nsh_ht11$2);
						append(__nsh_hv79, __nsh_hv80);
						insert(__nsh_hv79, component(TextInput, {
							testID: "share-expires",
							accessibilityLabel: "Share expiry",
							placeholder: "7d",
							get value() {
								return shareExpires();
							},
							get onChange() {
								return shareExpires.set;
							}
						}));
						const __nsh_hv81 = element("view");
						prop(__nsh_hv81, "class", "gap-1");
						const __nsh_hv82 = clone(__nsh_ht12$2);
						append(__nsh_hv81, __nsh_hv82);
						insert(__nsh_hv81, component(Segmented, {
							accessibilityLabel: "Share delivery",
							items: [{
								value: "hosted",
								label: "Hosted link"
							}, {
								value: "device",
								label: "Device"
							}],
							get value() {
								return shareMode();
							},
							onChange: (value) => shareMode.set(value === "device" ? "device" : "hosted")
						}));
						append(__nsh_hv78, __nsh_hv79);
						append(__nsh_hv78, __nsh_hv81);
						const __nsh_hv85 = element("view");
						prop(__nsh_hv85, "class", "flex-row flex-wrap items-center gap-2");
						insert(__nsh_hv85, [component(Button$1, {
							variant: "outline",
							size: "sm",
							testID: "share-preview",
							get disabled() {
								return shareBusy();
							},
							get busy() {
								return shareBusy() && !shareConfirm();
							},
							onPress: () => {
								previewShare();
							},
							get children() {
								return clone(__nsh_ht14$1);
							}
						}), component(Button$1, {
							variant: "primary",
							size: "sm",
							testID: "share-create",
							get disabled() {
								return shareBusy() || !preview?.digest || shareMode() === "device" && !shareRecipient().trim();
							},
							onPress: () => shareConfirm.set(true),
							get children() {
								return clone(__nsh_ht15$1);
							}
						})]);
						append(__nsh_hv75, __nsh_hv76);
						append(__nsh_hv75, __nsh_hv78);
						append(__nsh_hv75, __nsh_hv85);
						insert(__nsh_hv75, component(CheckRow, {
							testID: "share-include-attachments",
							get checked() {
								return shareIncludeAttachments();
							},
							get onChange() {
								return shareIncludeAttachments.set;
							},
							label: "Include attachments"
						}), __nsh_hv78);
						insert(__nsh_hv75, cond(() => shareMode() === "device", () => (() => {
							const __nsh_hv83 = element("view");
							prop(__nsh_hv83, "class", "gap-1");
							const __nsh_hv84 = clone(__nsh_ht13$1);
							append(__nsh_hv83, __nsh_hv84);
							insert(__nsh_hv83, component(TextInput, {
								testID: "share-recipient",
								accessibilityLabel: "Share recipient",
								placeholder: "recipient device id",
								get value() {
									return shareRecipient();
								},
								get onChange() {
									return shareRecipient.set;
								}
							}));
							return __nsh_hv83;
						})()), __nsh_hv85);
						return __nsh_hv75;
					})(),
					cond(() => preview !== null, () => (() => {
						const __nsh_hv86 = element("view");
						prop(__nsh_hv86, "class", "gap-2 rounded-lg border border-rule bg-card p-3");
						prop(__nsh_hv86, "testID", "share-preview-panel");
						const __nsh_hv87 = clone(__nsh_ht16$1);
						const __nsh_hv88 = element("view");
						prop(__nsh_hv88, "class", "flex-row flex-wrap items-center gap-2");
						insert(__nsh_hv88, [
							component(Badge, {
								variant: "verified",
								label: "Frozen snapshot"
							}),
							component(Badge, {
								variant: "default",
								get label() {
									return String(preview?.record_count ?? 0) + " record(s)";
								}
							}),
							component(Badge, {
								variant: "default",
								get label() {
									return String(preview?.attachment_count ?? 0) + " attachment(s)";
								}
							}),
							component(Badge, {
								variant: "warning",
								get label() {
									return String(preview?.redactions ?? 0) + " redaction(s)";
								}
							})
						]);
						const __nsh_hv89 = element("text");
						prop(__nsh_hv89, "class", "font-mono text-[11px] text-muted");
						const __nsh_hv90 = text("scope ");
						append(__nsh_hv89, __nsh_hv90);
						insert(__nsh_hv89, () => preview?.scope);
						const __nsh_hv91 = element("text");
						prop(__nsh_hv91, "class", "font-mono text-[10px] text-muted");
						const __nsh_hv92 = text("digest ");
						append(__nsh_hv91, __nsh_hv92);
						insert(__nsh_hv91, () => preview?.digest);
						const __nsh_hv93 = clone(__nsh_ht17$1);
						append(__nsh_hv86, __nsh_hv87);
						append(__nsh_hv86, __nsh_hv88);
						append(__nsh_hv86, __nsh_hv89);
						append(__nsh_hv86, __nsh_hv91);
						append(__nsh_hv86, __nsh_hv93);
						return __nsh_hv86;
					})()),
					cond(() => created !== null, () => (() => {
						const __nsh_hv94 = element("view");
						prop(__nsh_hv94, "class", "gap-2 rounded-lg border border-verified/30 bg-verified/10 p-3");
						prop(__nsh_hv94, "testID", "share-created-panel");
						const __nsh_hv95 = element("view");
						prop(__nsh_hv95, "class", "flex-row items-center gap-2");
						const __nsh_hv96 = clone(__nsh_ht18$1);
						append(__nsh_hv95, __nsh_hv96);
						insert(__nsh_hv95, component(Icon, {
							name: "CheckCircle2",
							size: 14,
							tone: "verified"
						}), __nsh_hv96);
						const __nsh_hv97 = element("text");
						prop(__nsh_hv97, "class", "font-mono text-[11px] text-ink");
						insert(__nsh_hv97, () => created?.url ?? created?.id ?? "");
						const __nsh_hv98 = element("text");
						prop(__nsh_hv98, "class", "font-mono text-[11px] text-muted");
						const __nsh_hv99 = text("id ");
						const __nsh_hv100 = text(" · scope ");
						const __nsh_hv101 = text(" · ");
						append(__nsh_hv98, __nsh_hv99);
						append(__nsh_hv98, __nsh_hv100);
						append(__nsh_hv98, __nsh_hv101);
						insert(__nsh_hv98, () => created?.id, __nsh_hv100);
						insert(__nsh_hv98, () => created?.scope, __nsh_hv101);
						insert(__nsh_hv98, () => created?.mode ?? "hosted");
						append(__nsh_hv94, __nsh_hv95);
						append(__nsh_hv94, __nsh_hv97);
						append(__nsh_hv94, __nsh_hv98);
						return __nsh_hv94;
					})())
				];
			}
		});
	}
	const showFailed = computed(() => showError() !== void 0 && showForThread() === void 0);
	const loadingFirst = computed(() => showForThread() === void 0 && showError() === void 0);
	const currentThread = computed(() => thread());
	const versionsErrorMessage = computed(() => versionsError() !== void 0 ? shortError$1(versionsError(), "Could not load Version history") : "");
	if (!props.threadId) return component(EmptyState, {
		icon: "FileStack",
		title: "Select a Thread",
		description: "Choose a Thread from the list."
	});
	return (() => {
		const __nsh_hv102 = element("view");
		prop(__nsh_hv102, "class", "relative flex-1 min-h-0 min-w-0 flex-col bg-background");
		prop(__nsh_hv102, "testID", "thread-detail");
		const __nsh_hv103 = element("view");
		prop(__nsh_hv103, "class", "shrink-0 border-b border-rule");
		const __nsh_hv104 = element("view");
		prop(__nsh_hv104, "class", "flex-row flex-wrap items-center gap-2 px-4 py-2.5");
		const __nsh_hv105 = element("view");
		prop(__nsh_hv105, "class", "min-w-0 flex-1 flex-row items-center gap-2");
		const __nsh_hv106 = element("text");
		prop(__nsh_hv106, "testID", "thread-title");
		prop(__nsh_hv106, "class", "min-w-0 max-w-[360px] shrink truncate text-[14px] font-semibold text-ink");
		insert(__nsh_hv106, () => currentThread()?.title ?? "Loading Thread…");
		const __nsh_hv107 = element("text");
		prop(__nsh_hv107, "class", "min-w-0 max-w-[200px] shrink truncate text-[11px] text-muted");
		insert(__nsh_hv107, () => currentThread()?.project?.trim() || currentThread()?.workspace_key?.trim() || "");
		append(__nsh_hv105, __nsh_hv106);
		append(__nsh_hv105, __nsh_hv107);
		insert(__nsh_hv105, [cond(() => archived() || deleted(), () => component(Badge, {
			get variant() {
				return deleted() ? "danger" : "warning";
			},
			get label() {
				return deleted() ? "Deleted" : "Archived";
			}
		})), cond(() => activeRun()?.status === "running", () => clone(__nsh_ht20$1))]);
		const __nsh_hv108 = element("text");
		prop(__nsh_hv108, "testID", "room-mode-badge");
		prop(__nsh_hv108, "class", "shrink-0 font-mono text-[10px] text-muted");
		insert(__nsh_hv108, () => roomModeLabel());
		append(__nsh_hv104, __nsh_hv105);
		append(__nsh_hv104, __nsh_hv108);
		insert(__nsh_hv104, component(IconButton, {
			icon: "ArrowLeft",
			label: "Back",
			testID: "thread-back",
			class: "h-7 w-7",
			iconSize: 14,
			onPress: () => returnStack().length ? returnToFocus() : goBack({ name: "threads" })
		}), __nsh_hv105);
		insert(__nsh_hv104, [
			cond(() => returnStack().length > 0, () => component(ReturnButton, {})),
			component(Button$1, {
				variant: "ghost",
				size: "sm",
				testID: "room-focus-toggle",
				onPress: toggleFocus,
				get children() {
					return [component(Icon, {
						get name() {
							return focusMode() ? "PanelLeftOpen" : "Focus";
						},
						size: 12,
						tone: "ink"
					}), (() => {
						const __nsh_hv109 = element("text");
						prop(__nsh_hv109, "class", "text-[12px] font-medium");
						insert(__nsh_hv109, () => focusMode() ? "Exit Focus" : "Focus");
						return __nsh_hv109;
					})()];
				}
			}),
			component(Button$1, {
				variant: "ghost",
				size: "sm",
				testID: "room-rail-toggle",
				onPress: toggleRailPanel,
				get children() {
					return [component(Icon, {
						name: "Activity",
						size: 12,
						tone: "ink"
					}), (() => {
						const __nsh_hv110 = element("text");
						prop(__nsh_hv110, "class", "text-[12px] font-medium");
						insert(__nsh_hv110, () => showRail() ? "Hide graph" : "Live graph");
						return __nsh_hv110;
					})()];
				}
			}),
			component(Button$1, {
				variant: "outline",
				size: "sm",
				testID: "room-more",
				onPress: () => moreModal.set(true),
				get children() {
					return clone(__nsh_ht21$1);
				}
			})
		]);
		append(__nsh_hv103, __nsh_hv104);
		insert(__nsh_hv103, cond(() => workSurface() !== "conversation", () => (() => {
			const __nsh_hv111 = element("view");
			prop(__nsh_hv111, "testID", "surface-focus");
			prop(__nsh_hv111, "class", "flex-row flex-wrap items-center gap-2 px-4 pb-2");
			const __nsh_hv112 = element("text");
			prop(__nsh_hv112, "testID", "surface-focus-title");
			prop(__nsh_hv112, "class", "min-w-0 max-w-[360px] shrink truncate text-[12px] font-semibold text-ink");
			insert(__nsh_hv112, () => focusedSurfaceTitle());
			const __nsh_hv113 = element("text");
			prop(__nsh_hv113, "class", "min-w-0 truncate text-[11px] text-muted");
			insert(__nsh_hv113, () => focusedSurfaceKind());
			const __nsh_hv114 = clone(__nsh_ht0$2);
			const __nsh_hv115 = clone(__nsh_ht23$1);
			append(__nsh_hv111, __nsh_hv112);
			append(__nsh_hv111, __nsh_hv113);
			append(__nsh_hv111, __nsh_hv114);
			append(__nsh_hv111, __nsh_hv115);
			insert(__nsh_hv111, [component(Button$1, {
				variant: "ghost",
				size: "sm",
				testID: "surface-back",
				onPress: () => showSurface("conversation"),
				get children() {
					return [component(Icon, {
						name: "ArrowLeft",
						size: 11,
						tone: "ink"
					}), clone(__nsh_ht22$1)];
				}
			}), component(Icon, {
				get name() {
					return workSurface() === "terminal" ? "Terminal" : workSurface() === "changes" ? "GitCompare" : workSurface() === "graph" ? "Layers3" : "Activity";
				},
				size: 12,
				tone: "muted"
			})], __nsh_hv112);
			return __nsh_hv111;
		})()));
		const __nsh_hv116 = element("view");
		prop(__nsh_hv116, "class", "flex-1 min-h-0 min-w-0 flex-row");
		insert(__nsh_hv116, [cond(() => !showRail() || windowSize().width >= 820, () => (() => {
			const __nsh_hv117 = element("view");
			prop(__nsh_hv117, "class", "flex-1 min-h-0 min-w-0 flex-col");
			insert(__nsh_hv117, [
				cond(() => showFailed(), () => component(ErrorState, {
					get message() {
						return shortError$1(showError(), "Could not load Thread");
					},
					onRetry: () => requestThreadRefresh()
				})),
				cond(() => loadingFirst(), () => (() => {
					const __nsh_hv118 = element("view");
					prop(__nsh_hv118, "class", "flex-1 gap-2 p-4");
					insert(__nsh_hv118, [
						component(Skeleton, { class: "h-6 w-1/3" }),
						component(Skeleton, { class: "h-24 w-full" }),
						component(Skeleton, { class: "h-24 w-full" })
					]);
					return __nsh_hv118;
				})()),
				cond(() => showForThread() !== void 0 && !showFailed(), () => [
					cond(() => workSurface() === "conversation", () => () => renderTimeline()),
					cond(() => workSurface() === "activity", () => component(ActivityDetail, {
						get threadId() {
							return props.threadId;
						},
						get activityId() {
							return surfaceActivityId();
						},
						get versions() {
							return versions();
						},
						get headVersion() {
							return headVersion();
						},
						onViewVersion: viewVersion
					})),
					cond(() => workSurface() === "graph", () => component(ActivityGraphSurface, { get threadId() {
						return props.threadId;
					} })),
					cond(() => workSurface() === "terminal", () => component(TerminalSurface, {
						get threadId() {
							return props.threadId;
						},
						get activityId() {
							return surfaceTerminalId();
						}
					})),
					cond(() => workSurface() === "changes", () => component(ChangesSurface, {
						get threadId() {
							return props.threadId;
						},
						get runs() {
							return showForThread()?.runs ?? [];
						}
					}))
				]),
				cond(() => workSurface() === "conversation" && threadJobs().length > 0, () => (() => {
					const __nsh_hv119 = element("view");
					prop(__nsh_hv119, "testID", "stream-panel");
					prop(__nsh_hv119, "class", "max-h-[190px] shrink-0 gap-1.5 overflow-hidden border-t border-rule bg-surface px-3 py-2");
					insert(__nsh_hv119, component(ScrollArea, {
						class: "max-h-[170px]",
						contentClass: "gap-1.5",
						get children() {
							return each(() => threadJobs(), (job) => component(StreamJobCard, {
								get job() {
									return job();
								},
								get primary() {
									return job().jobId === primaryJobId();
								}
							}), (job) => job.jobId);
						}
					}));
					return __nsh_hv119;
				})()),
				cond(() => workSurface() === "conversation", () => component(RoomComposer, {
					get threadId() {
						return props.threadId;
					},
					get viewingVersion() {
						return viewingVersion();
					},
					get versionId() {
						return selectionVersionId();
					},
					get headVersion() {
						return headVersion();
					},
					get versionTurnIds() {
						return showForThread()?.version.turns ?? [];
					},
					get activeRun() {
						return activeRun();
					},
					get canResume() {
						return canResume();
					},
					get focusRequest() {
						return composerFocusRequest();
					},
					get workspacePath() {
						return showForThread()?.workspace_path ?? "";
					}
				}))
			]);
			return __nsh_hv117;
		})()), cond(() => showRail(), () => component(RoomRail, {
			get runs() {
				return showForThread()?.runs ?? [];
			},
			get threadId() {
				return props.threadId;
			},
			get versions() {
				return versions();
			},
			get versionsLoading() {
				return versionsLoading();
			},
			get versionsError() {
				return versionsErrorMessage();
			},
			get headVersion() {
				return headVersion();
			},
			get viewingVersion() {
				return viewingVersion();
			},
			get actionBusy() {
				return actionBusy();
			},
			onRetryVersions: () => requestThreadRefresh(),
			onViewVersion: viewVersion,
			onRestoreVersion: (version) => restoreTarget.set(version),
			onForkVersion: (version) => {
				forkVersion(version);
			}
		}))]);
		append(__nsh_hv102, __nsh_hv103);
		append(__nsh_hv102, __nsh_hv116);
		insert(__nsh_hv102, cond(() => showLoading(), () => clone(__nsh_ht19$1)), __nsh_hv103);
		insert(__nsh_hv102, [
			component(Modal, {
				get open() {
					return moreModal();
				},
				title: "Thread actions",
				description: "Advanced work actions stay out of the default path.",
				onOpenChange: (open) => {
					if (!open) moreModal.set(false);
				},
				get footer() {
					return component(Button$1, {
						variant: "outline",
						onPress: () => moreModal.set(false),
						get children() {
							return clone(__nsh_ht24$1);
						}
					});
				},
				get children() {
					return component(ScrollArea, {
						class: "max-h-[420px]",
						contentClass: "gap-2 p-3",
						testID: "room-more-menu",
						get children() {
							return (() => {
								const __nsh_hv120 = element("view");
								prop(__nsh_hv120, "class", "grid grid-cols-1 gap-1.5 sm:grid-cols-2");
								insert(__nsh_hv120, [
									component(Button$1, {
										variant: "outline",
										testID: "thread-continue",
										onPress: () => {
											moreModal.set(false);
											requestComposerFocus();
										},
										get children() {
											return [component(Icon, {
												name: "Play",
												size: 12,
												tone: "ink"
											}), clone(__nsh_ht25$1)];
										}
									}),
									component(Button$1, {
										variant: "outline",
										testID: "thread-pin",
										get disabled() {
											return actionBusy() !== null || currentThread() === void 0;
										},
										onPress: () => {
											moreModal.set(false);
											const next = !currentThread()?.pinned;
											runAction("pin", {
												op: "thread_update",
												thread: props.threadId,
												pinned: next
											}, next ? "Thread pinned" : "Thread unpinned");
										},
										get children() {
											return [component(Icon, {
												name: "Pin",
												size: 12,
												tone: "ink"
											}), (() => {
												const __nsh_hv121 = element("text");
												prop(__nsh_hv121, "class", "text-[12px] font-medium");
												insert(__nsh_hv121, () => currentThread()?.pinned ? "Unpin" : "Pin");
												return __nsh_hv121;
											})()];
										}
									}),
									component(Button$1, {
										variant: "outline",
										testID: "thread-share-open",
										onPress: () => {
											moreModal.set(false);
											sharePreview.set(null);
											shareCreated.set(null);
											shareModal.set(true);
										},
										get children() {
											return [component(Icon, {
												name: "Share2",
												size: 12,
												tone: "ink"
											}), clone(__nsh_ht26$1)];
										}
									}),
									component(Button$1, {
										variant: "outline",
										testID: "thread-fork",
										get disabled() {
											return actionBusy() !== null || currentThread() === void 0;
										},
										onPress: () => {
											moreModal.set(false);
											forkTitle.set("");
											forkModal.set(true);
										},
										get children() {
											return [component(Icon, {
												name: "GitFork",
												size: 12,
												tone: "ink"
											}), clone(__nsh_ht27$1)];
										}
									}),
									component(Button$1, {
										variant: "outline",
										testID: "thread-merge",
										get disabled() {
											return actionBusy() !== null || currentThread() === void 0;
										},
										onPress: () => {
											moreModal.set(false);
											mergeSource.set("");
											mergeTurns.set("");
											mergeModal.set(true);
										},
										get children() {
											return [component(Icon, {
												name: "GitMerge",
												size: 12,
												tone: "ink"
											}), clone(__nsh_ht28)];
										}
									}),
									component(Button$1, {
										variant: "outline",
										testID: "thread-compose",
										onPress: () => {
											moreModal.set(false);
											composeSources.set(props.threadId);
											composeTitle.set("");
											composeModal.set(true);
										},
										get children() {
											return [component(Icon, {
												name: "Layers",
												size: 12,
												tone: "ink"
											}), clone(__nsh_ht29)];
										}
									}),
									component(Button$1, {
										variant: "outline",
										testID: "thread-split",
										onPress: () => {
											moreModal.set(false);
											splitTurns.set("");
											splitTitle.set("");
											splitModal.set(true);
										},
										get children() {
											return [component(Icon, {
												name: "Scissors",
												size: 12,
												tone: "ink"
											}), clone(__nsh_ht30)];
										}
									}),
									component(Button$1, {
										variant: "outline",
										testID: "thread-archive",
										get disabled() {
											return actionBusy() !== null;
										},
										onPress: () => {
											moreModal.set(false);
											archiveModal.set(true);
										},
										get children() {
											return [component(Icon, {
												name: "Bookmark",
												size: 12,
												tone: "ink"
											}), (() => {
												const __nsh_hv122 = element("text");
												prop(__nsh_hv122, "class", "text-[12px] font-medium");
												insert(__nsh_hv122, () => archived() ? "Unarchive" : "Archive");
												return __nsh_hv122;
											})()];
										}
									}),
									component(Button$1, {
										variant: "outline",
										testID: "thread-delete",
										get disabled() {
											return actionBusy() !== null;
										},
										onPress: () => {
											moreModal.set(false);
											deleteModal.set(true);
										},
										get children() {
											return [component(Icon, {
												name: "Trash2",
												size: 12,
												tone: "ink"
											}), (() => {
												const __nsh_hv123 = element("text");
												prop(__nsh_hv123, "class", "text-[12px] font-medium");
												insert(__nsh_hv123, () => deleted() ? "Undelete" : "Delete");
												return __nsh_hv123;
											})()];
										}
									}),
									component(Button$1, {
										variant: "outline",
										testID: "thread-versions-open",
										onPress: () => {
											moreModal.set(false);
											historyOpen.set(true);
										},
										get children() {
											return [component(Icon, {
												name: "History",
												size: 12,
												tone: "ink"
											}), clone(__nsh_ht31)];
										}
									})
								]);
								return __nsh_hv120;
							})();
						}
					});
				}
			}),
			component(Modal, {
				get open() {
					return historyOpen();
				},
				title: "Version history",
				description: "Immutable snapshots. Restoring or forking creates a new Version.",
				get onOpenChange() {
					return historyOpen.set;
				},
				get footer() {
					return component(Button$1, {
						variant: "outline",
						testID: "versions-close",
						onPress: () => historyOpen.set(false),
						get children() {
							return clone(__nsh_ht24$1);
						}
					});
				},
				get children() {
					return (() => {
						const __nsh_hv124 = element("view");
						prop(__nsh_hv124, "testID", "thread-versions-modal");
						prop(__nsh_hv124, "class", "h-[460px]");
						insert(__nsh_hv124, component(ScrollArea, {
							testID: "thread-versions",
							class: "h-[460px]",
							contentClass: "gap-0",
							get children() {
								return component(RoomVersionGraph, {
									get versions() {
										return versions();
									},
									get loading() {
										return versionsLoading();
									},
									get errorMessage() {
										return versionsErrorMessage();
									},
									get headVersion() {
										return headVersion();
									},
									get viewingVersion() {
										return viewingVersion();
									},
									get actionBusy() {
										return actionBusy();
									},
									onRetry: () => requestThreadRefresh(),
									onView: viewVersion,
									onRestore: (version) => restoreTarget.set(version),
									onFork: (version) => {
										forkVersion(version);
									}
								});
							}
						}));
						return __nsh_hv124;
					})();
				}
			}),
			component(Modal, {
				get open() {
					return shareModal();
				},
				title: "Share Version snapshot",
				description: "Frozen capability grant scoped to this exact immutable Version.",
				onOpenChange: (open) => {
					if (!open && !shareBusy()) shareModal.set(false);
				},
				get footer() {
					return component(Button$1, {
						variant: "outline",
						testID: "share-close",
						get disabled() {
							return shareBusy();
						},
						onPress: () => shareModal.set(false),
						get children() {
							return clone(__nsh_ht24$1);
						}
					});
				},
				get children() {
					return renderShare();
				}
			}),
			component(Modal, {
				get open() {
					return forkModal();
				},
				title: "Fork Thread",
				description: "A branch is a new Thread at the current Version. No body bytes are copied and the fork inherits no Runs.",
				get onOpenChange() {
					return forkModal.set;
				},
				get footer() {
					return (() => {
						const __nsh_hv125 = element("view");
						prop(__nsh_hv125, "class", "flex-row gap-2");
						insert(__nsh_hv125, [component(Button$1, {
							variant: "outline",
							onPress: () => forkModal.set(false),
							get children() {
								return clone(__nsh_ht32);
							}
						}), component(Button$1, {
							variant: "primary",
							testID: "fork-confirm",
							get disabled() {
								return actionBusy() !== null;
							},
							get busy() {
								return actionBusy() === "fork";
							},
							onPress: () => {
								submitFork();
							},
							get children() {
								return clone(__nsh_ht33);
							}
						})]);
						return __nsh_hv125;
					})();
				},
				get children() {
					return (() => {
						const __nsh_hv126 = element("view");
						prop(__nsh_hv126, "class", "gap-1");
						const __nsh_hv127 = clone(__nsh_ht34);
						append(__nsh_hv126, __nsh_hv127);
						insert(__nsh_hv126, component(TextInput, {
							testID: "fork-title",
							accessibilityLabel: "Fork title",
							get placeholder() {
								return currentThread()?.title ? `${currentThread()?.title} (fork)` : "Fork title";
							},
							get value() {
								return forkTitle();
							},
							get onChange() {
								return forkTitle.set;
							}
						}));
						return __nsh_hv126;
					})();
				}
			}),
			component(Modal, {
				get open() {
					return mergeModal();
				},
				title: "Merge / cherry-pick Turns",
				description: "Create a new Version with parents = current head + source Version(s).",
				get onOpenChange() {
					return mergeModal.set;
				},
				get footer() {
					return (() => {
						const __nsh_hv128 = element("view");
						prop(__nsh_hv128, "class", "flex-row gap-2");
						insert(__nsh_hv128, [component(Button$1, {
							variant: "outline",
							onPress: () => mergeModal.set(false),
							get children() {
								return clone(__nsh_ht32);
							}
						}), component(Button$1, {
							variant: "primary",
							testID: "merge-confirm",
							get disabled() {
								return actionBusy() !== null;
							},
							get busy() {
								return actionBusy() === "merge";
							},
							onPress: () => {
								submitMerge();
							},
							get children() {
								return clone(__nsh_ht35);
							}
						})]);
						return __nsh_hv128;
					})();
				},
				get children() {
					return (() => {
						const __nsh_hv129 = element("view");
						prop(__nsh_hv129, "class", "gap-2");
						const __nsh_hv130 = element("view");
						prop(__nsh_hv130, "class", "gap-1");
						const __nsh_hv131 = clone(__nsh_ht36);
						append(__nsh_hv130, __nsh_hv131);
						insert(__nsh_hv130, component(TextInput, {
							testID: "merge-source",
							accessibilityLabel: "Merge source",
							placeholder: "thread id, thread/<id>@<version>, or version:<id>",
							get value() {
								return mergeSource();
							},
							get onChange() {
								return mergeSource.set;
							}
						}));
						const __nsh_hv132 = element("view");
						prop(__nsh_hv132, "class", "gap-1");
						const __nsh_hv133 = clone(__nsh_ht37);
						append(__nsh_hv132, __nsh_hv133);
						insert(__nsh_hv132, component(TextInput, {
							testID: "merge-turns",
							accessibilityLabel: "Merge turns",
							placeholder: "turn-a, turn-b",
							get value() {
								return mergeTurns();
							},
							get onChange() {
								return mergeTurns.set;
							}
						}));
						append(__nsh_hv129, __nsh_hv130);
						append(__nsh_hv129, __nsh_hv132);
						return __nsh_hv129;
					})();
				}
			}),
			component(Modal, {
				get open() {
					return composeModal();
				},
				title: "Compose new Thread",
				description: "Create a new Thread with a multi-parent initial Version from selected Turns or Versions. Composed Threads have no inherited Runs.",
				get onOpenChange() {
					return composeModal.set;
				},
				get footer() {
					return (() => {
						const __nsh_hv134 = element("view");
						prop(__nsh_hv134, "class", "flex-row gap-2");
						insert(__nsh_hv134, [component(Button$1, {
							variant: "outline",
							onPress: () => composeModal.set(false),
							get children() {
								return clone(__nsh_ht32);
							}
						}), component(Button$1, {
							variant: "primary",
							testID: "compose-confirm",
							get disabled() {
								return actionBusy() !== null;
							},
							get busy() {
								return actionBusy() === "compose";
							},
							onPress: () => {
								submitCompose();
							},
							get children() {
								return clone(__nsh_ht38);
							}
						})]);
						return __nsh_hv134;
					})();
				},
				get children() {
					return (() => {
						const __nsh_hv135 = element("view");
						prop(__nsh_hv135, "class", "gap-2");
						const __nsh_hv136 = element("view");
						prop(__nsh_hv136, "class", "gap-1");
						const __nsh_hv137 = clone(__nsh_ht39);
						append(__nsh_hv136, __nsh_hv137);
						insert(__nsh_hv136, component(TextInput, {
							testID: "compose-sources",
							accessibilityLabel: "Compose sources",
							multiline: true,
							get placeholder() {
								return props.threadId;
							},
							get value() {
								return composeSources();
							},
							get onChange() {
								return composeSources.set;
							}
						}));
						const __nsh_hv138 = element("view");
						prop(__nsh_hv138, "class", "gap-1");
						const __nsh_hv139 = clone(__nsh_ht40);
						append(__nsh_hv138, __nsh_hv139);
						insert(__nsh_hv138, component(TextInput, {
							testID: "compose-title",
							accessibilityLabel: "Compose title",
							placeholder: "Composed Thread",
							get value() {
								return composeTitle();
							},
							get onChange() {
								return composeTitle.set;
							}
						}));
						append(__nsh_hv135, __nsh_hv136);
						append(__nsh_hv135, __nsh_hv138);
						return __nsh_hv135;
					})();
				}
			}),
			component(Modal, {
				get open() {
					return splitModal();
				},
				title: "Split Version into new Thread",
				description: "Create a new Thread whose head Version selects a subset of Turns. The original Thread stays unchanged.",
				get onOpenChange() {
					return splitModal.set;
				},
				get footer() {
					return (() => {
						const __nsh_hv140 = element("view");
						prop(__nsh_hv140, "class", "flex-row gap-2");
						insert(__nsh_hv140, [component(Button$1, {
							variant: "outline",
							onPress: () => splitModal.set(false),
							get children() {
								return clone(__nsh_ht32);
							}
						}), component(Button$1, {
							variant: "primary",
							testID: "split-confirm",
							get disabled() {
								return actionBusy() !== null;
							},
							get busy() {
								return actionBusy() === "split";
							},
							onPress: () => {
								submitSplit();
							},
							get children() {
								return clone(__nsh_ht41);
							}
						})]);
						return __nsh_hv140;
					})();
				},
				get children() {
					return (() => {
						const __nsh_hv141 = element("view");
						prop(__nsh_hv141, "class", "gap-2");
						const __nsh_hv142 = element("view");
						prop(__nsh_hv142, "class", "gap-1");
						const __nsh_hv143 = clone(__nsh_ht42);
						append(__nsh_hv142, __nsh_hv143);
						insert(__nsh_hv142, component(TextInput, {
							testID: "split-turns",
							accessibilityLabel: "Split turns",
							placeholder: "turn-a, turn-b",
							get value() {
								return splitTurns();
							},
							get onChange() {
								return splitTurns.set;
							}
						}));
						const __nsh_hv144 = element("view");
						prop(__nsh_hv144, "class", "gap-1");
						const __nsh_hv145 = clone(__nsh_ht40);
						append(__nsh_hv144, __nsh_hv145);
						insert(__nsh_hv144, component(TextInput, {
							testID: "split-title",
							accessibilityLabel: "Split title",
							get placeholder() {
								return `${currentThread()?.title ?? "Thread"} (split)`;
							},
							get value() {
								return splitTitle();
							},
							get onChange() {
								return splitTitle.set;
							}
						}));
						append(__nsh_hv141, __nsh_hv142);
						append(__nsh_hv141, __nsh_hv144);
						return __nsh_hv141;
					})();
				}
			}),
			component(ConfirmDialog, {
				get open() {
					return archiveModal();
				},
				get onOpenChange() {
					return archiveModal.set;
				},
				get title() {
					return archived() ? "Unarchive Thread?" : "Archive Thread?";
				},
				get description() {
					return archived() ? "Return this Thread to the active Thread list." : "Archive hides this Thread from the default list. Nothing is deleted and you can unarchive it later.";
				},
				get confirmLabel() {
					return archived() ? "Unarchive" : "Archive";
				},
				get pending() {
					return actionBusy() === "archive";
				},
				onConfirm: () => {
					const next = !archived();
					runAction("archive", {
						op: "thread_archive",
						thread: props.threadId,
						archived: next
					}, next ? "Thread archived (reversible)" : "Thread unarchived").then((result) => {
						if (result) archiveModal.set(false);
					});
				}
			}),
			component(ConfirmDialog, {
				get open() {
					return deleteModal();
				},
				get onOpenChange() {
					return deleteModal.set;
				},
				get title() {
					return deleted() ? "Undelete Thread?" : "Delete Thread tombstone?";
				},
				get description() {
					return deleted() ? "Restore this Thread from its reversible tombstone." : "Delete writes a reversible tombstone; content is retained until no Version, share or replica reference remains.";
				},
				get confirmLabel() {
					return deleted() ? "Undelete" : "Delete";
				},
				get destructive() {
					return !deleted();
				},
				get pending() {
					return actionBusy() === "delete";
				},
				onConfirm: () => {
					const next = !deleted();
					runAction("delete", {
						op: "thread_delete",
						thread: props.threadId,
						deleted: next
					}, next ? "Thread tombstoned (reversible)" : "Thread undeleted").then((result) => {
						if (result) deleteModal.set(false);
					});
				}
			}),
			component(ConfirmDialog, {
				get open() {
					return restoreTarget() !== null;
				},
				onOpenChange: (open) => {
					if (!open) restoreTarget.set(null);
				},
				title: "Restore earlier Version?",
				description: "Restore creates a new Version with the restored ordered Turns. History is never rewritten.",
				confirmLabel: "Restore Version",
				get pending() {
					return actionBusy() === "restore";
				},
				onConfirm: () => {
					const target = restoreTarget();
					if (target) restoreVersion(target);
				},
				get children() {
					return (() => {
						const __nsh_hv146 = element("view");
						prop(__nsh_hv146, "class", "rounded-md border border-rule bg-surface px-3 py-2");
						const __nsh_hv147 = element("text");
						prop(__nsh_hv147, "class", "font-mono text-[11px] text-ink");
						const __nsh_hv148 = text(" ·");
						const __nsh_hv149 = text(" Turn(s)");
						append(__nsh_hv147, __nsh_hv148);
						append(__nsh_hv147, __nsh_hv149);
						insert(__nsh_hv147, () => shortHash(restoreTarget()?.id, 16), __nsh_hv148);
						insert(__nsh_hv147, [" ", () => restoreTarget()?.turns.length ?? 0], __nsh_hv149);
						append(__nsh_hv146, __nsh_hv147);
						return __nsh_hv146;
					})();
				}
			}),
			component(ConfirmDialog, {
				get open() {
					return shareConfirm();
				},
				get onOpenChange() {
					return shareConfirm.set;
				},
				title: "Create fixed Version snapshot share?",
				description: "This publishes the exact redacted projection previewed below. It is frozen at this Version and remains an immutable capability grant until revoked or expired. Hosted links are decrypted server-side for preview; device capabilities are end-to-end encrypted to the recipient.",
				get confirmLabel() {
					return shareMode() === "device" ? "Create device share" : "Create hosted link";
				},
				get pending() {
					return shareBusy();
				},
				onConfirm: () => {
					confirmShare();
				},
				get children() {
					return (() => {
						const __nsh_hv150 = element("view");
						prop(__nsh_hv150, "class", "gap-1.5 rounded-md border border-rule bg-surface px-3 py-2");
						const __nsh_hv151 = element("text");
						prop(__nsh_hv151, "class", "font-mono text-[11px] text-ink");
						insert(__nsh_hv151, () => sharePreview()?.scope);
						const __nsh_hv152 = element("text");
						prop(__nsh_hv152, "class", "font-mono text-[10px] text-muted");
						const __nsh_hv153 = text("preview digest ");
						append(__nsh_hv152, __nsh_hv153);
						insert(__nsh_hv152, () => sharePreview()?.digest);
						const __nsh_hv154 = element("text");
						prop(__nsh_hv154, "class", "text-[11px] text-muted");
						const __nsh_hv155 = text(" record(s) ·");
						const __nsh_hv156 = text(" attachment(s) ·");
						const __nsh_hv157 = text(" redaction(s)");
						append(__nsh_hv154, __nsh_hv155);
						append(__nsh_hv154, __nsh_hv156);
						append(__nsh_hv154, __nsh_hv157);
						insert(__nsh_hv154, () => sharePreview()?.record_count ?? 0, __nsh_hv155);
						insert(__nsh_hv154, [" ", () => sharePreview()?.attachment_count ?? 0], __nsh_hv156);
						insert(__nsh_hv154, [" ", () => sharePreview()?.redactions ?? 0], __nsh_hv157);
						append(__nsh_hv150, __nsh_hv151);
						append(__nsh_hv150, __nsh_hv152);
						append(__nsh_hv150, __nsh_hv154);
						return __nsh_hv150;
					})();
				}
			})
		]);
		return __nsh_hv102;
	})();
}

//#endregion
//#region src/screens/threads.tsx
const __nsh_ht0$1 = template([
	"text",
	{ class: "text-[12px] font-medium" },
	"New Thread"
]);
const __nsh_ht1$1 = template([
	"text",
	{ class: "font-mono text-[10px] uppercase tracking-[0.08em] text-muted" },
	"Main"
]);
const __nsh_ht2$1 = template([
	"view",
	{
		class: "border-b border-rule px-3 py-2.5",
		testID: "no-live-thread"
	},
	[
		"text",
		{ class: "text-[11px] text-muted" },
		"No active Thread — pin one or start an agent Run"
	]
]);
const __nsh_ht3$1 = template([
	"text",
	{ class: "text-[13px] font-medium" },
	"Cancel"
]);
const __nsh_ht4$1 = template([
	"text",
	{ class: "text-[13px] font-medium" },
	"Create Thread"
]);
const __nsh_ht5$1 = template([
	"text",
	{ class: "text-[12px] font-medium text-ink" },
	"Title"
]);
const __nsh_ht6$1 = template([
	"text",
	{ class: "text-[12px] font-medium text-ink" },
	"Initial prompt / work"
]);
const __nsh_ht7$1 = template([
	"text",
	{ class: "text-[12px] font-medium text-ink" },
	"Project folder (optional)"
]);
const __nsh_ht8$1 = template([
	"text",
	{ class: "text-[10px] leading-4 text-muted" },
	"The absolute working directory a connected agent will use for this Thread."
]);
const __nsh_ht9$1 = template([
	"text",
	{ class: "text-[11px]" },
	"All workspaces"
]);
const __nsh_ht10$1 = template(["view", { class: "flex-1" }]);
const __nsh_ht11$1 = template([
	"view",
	{ class: "flex-row items-center justify-between" },
	[
		"text",
		{ class: "font-mono text-[10px] uppercase tracking-[0.08em] text-muted" },
		"In progress"
	],
	[
		"text",
		{ class: "text-[11px] text-muted" },
		"pinned · running"
	]
]);
const __nsh_ht12$1 = template([
	"view",
	{
		class: "rounded-lg border border-rule bg-surface px-4 py-6",
		testID: "home-shelf-empty"
	},
	[
		"text",
		{ class: "text-[12px] text-muted" },
		"No active Thread — pin one or start an agent Run."
	]
]);
const __nsh_ht13 = template([
	"text",
	{ class: "text-[11px] text-muted" },
	"Pinned"
]);
const __nsh_ht14 = template([
	"view",
	{ class: "flex-row items-center justify-between" },
	[
		"text",
		{ class: "font-mono text-[10px] uppercase tracking-[0.08em] text-muted" },
		"Pick up where you left off"
	],
	[
		"text",
		{ class: "text-[11px] text-muted" },
		"recent threads"
	]
]);
const __nsh_ht15 = template(["view", { class: "h-1.5 w-1.5 rounded-full bg-muted" }]);
const __nsh_ht16 = template([
	"text",
	{ class: "px-1 py-3 text-[11px] text-muted" },
	"No other Threads yet."
]);
const __nsh_ht17 = template([
	"text",
	{ class: "text-[13px] font-semibold text-ink" },
	"Replica state"
]);
const __nsh_ht18 = template([
	"text",
	{ class: "text-[12px] font-semibold text-ink" },
	"Cloud sync not configured"
]);
const __nsh_ht19 = template([
	"text",
	{ class: "text-[12px] leading-5 text-muted" },
	"Add a cloud remote and library key in Settings to enable replication. Until then Thread data stays local only."
]);
const __nsh_ht20 = template([
	"text",
	{ class: "text-[12px] font-medium" },
	"Open cloud settings"
]);
const __nsh_ht21 = template([
	"text",
	{ class: "text-[12px] font-medium" },
	"Sync now"
]);
const __nsh_ht22 = template([
	"text",
	{ class: "text-[12px] font-medium" },
	"Push local Versions"
]);
const __nsh_ht23 = template([
	"text",
	{ class: "text-[12px] font-medium" },
	"Pull remote graph"
]);
const __nsh_ht24 = template([
	"text",
	{ class: "text-[12px] font-semibold text-danger" },
	"Replica unavailable"
]);
const __nsh_ht25 = template([
	"text",
	{ class: "text-[11px] text-muted" },
	"Configure a cloud remote and library key in Settings. Threads marked local-only skip replication as an explicit privacy exception."
]);
const __nsh_ht26 = template([
	"text",
	{ class: "text-[13px] font-semibold text-ink" },
	"Last sync"
]);
const __nsh_ht27 = template([
	"text",
	{ class: "text-[13px] font-semibold text-ink" },
	"Replication rules"
]);
function shortError(error, fallback) {
	return errorTextOr(error, fallback).replace(/^Request failed \(\d+\):?\s*/, "");
}
function ThreadRow(props) {
	const thread = () => props.thread;
	return (() => {
		const __nsh_hv0 = element("view");
		bindProp(__nsh_hv0, "testID", () => `thread-row-${thread().id}`);
		prop(__nsh_hv0, "role", "button");
		bindProp(__nsh_hv0, "accessibilityLabel", () => thread().title);
		bindProp(__nsh_hv0, "accessibilityState", () => ({ selected: props.selected }));
		bindProp(__nsh_hv0, "onPress", () => props.onPress);
		bindProp(__nsh_hv0, "class", () => cn("gap-1 border-b border-rule px-3 py-2.5 active:opacity-85", props.selected ? "bg-selection" : "hover:bg-surface"));
		const __nsh_hv1 = element("view");
		prop(__nsh_hv1, "class", "flex-row items-center gap-2");
		const __nsh_hv3 = element("text");
		bindProp(__nsh_hv3, "class", () => cn("min-w-0 flex-1 shrink truncate text-[13px]", props.selected ? "font-semibold text-ink" : "font-medium text-ink"));
		insert(__nsh_hv3, () => thread().title || "Untitled Thread");
		append(__nsh_hv1, __nsh_hv3);
		insert(__nsh_hv1, cond(() => props.live, () => (() => {
			const __nsh_hv2 = element("view");
			bindProp(__nsh_hv2, "testID", () => props.streaming ? `thread-streaming-indicator-${thread().id}` : `thread-live-indicator-${thread().id}`);
			bindProp(__nsh_hv2, "accessibilityLabel", () => props.streaming ? "Working on this device" : "Active on this device");
			prop(__nsh_hv2, "class", "h-4 w-4 shrink-0 flex-row items-center justify-center");
			insert(__nsh_hv2, component(Icon, {
				get name() {
					return props.streaming ? "LoaderCircle" : props.pinned ? "Pin" : "Bot";
				},
				size: 12,
				tone: "muted",
				get class() {
					return props.streaming ? "animate-spin" : void 0;
				}
			}));
			return __nsh_hv2;
		})()), __nsh_hv3);
		insert(__nsh_hv1, [cond(() => thread().archived, () => component(Badge, {
			variant: "warning",
			label: "archived"
		})), cond(() => thread().deleted, () => component(Badge, {
			variant: "danger",
			label: "deleted"
		}))]);
		const __nsh_hv4 = element("view");
		prop(__nsh_hv4, "class", "flex-row flex-wrap items-center gap-2");
		const __nsh_hv5 = element("text");
		prop(__nsh_hv5, "class", "font-mono text-[10px] text-muted");
		insert(__nsh_hv5, () => shortHash(thread().head_version, 8));
		const __nsh_hv6 = element("text");
		prop(__nsh_hv6, "class", "text-[10px] text-muted");
		const __nsh_hv7 = text(" Turn(s)");
		append(__nsh_hv6, __nsh_hv7);
		insert(__nsh_hv6, () => thread().turn_count ?? 0, __nsh_hv7);
		const __nsh_hv8 = element("text");
		prop(__nsh_hv8, "class", "text-[10px] text-muted");
		insert(__nsh_hv8, () => effectiveThreadSyncLabel(thread().sync_state, thread().policy));
		append(__nsh_hv4, __nsh_hv5);
		append(__nsh_hv4, __nsh_hv6);
		append(__nsh_hv4, __nsh_hv8);
		insert(__nsh_hv4, [cond(() => props.showWorkspace !== false && Boolean(thread().project), () => (() => {
			const __nsh_hv9 = element("text");
			prop(__nsh_hv9, "class", "min-w-0 shrink truncate text-[10px] text-muted");
			insert(__nsh_hv9, () => thread().project);
			return __nsh_hv9;
		})()), cond(() => thread().labels.length > 0, () => (() => {
			const __nsh_hv10 = element("text");
			prop(__nsh_hv10, "class", "min-w-0 shrink truncate text-[10px] text-muted");
			insert(__nsh_hv10, () => thread().labels.join(" · "));
			return __nsh_hv10;
		})())]);
		append(__nsh_hv0, __nsh_hv1);
		append(__nsh_hv0, __nsh_hv4);
		return __nsh_hv0;
	})();
}
const THREAD_LIST_COLLAPSE_KEY = [
	"sivtr",
	"desktop",
	"thread-list-collapse"
].join(".");
function ThreadsListScreen(props) {
	let searchInput;
	let handledFocus = 0;
	const draftQuery = signal("");
	const query = signal("");
	const collapsedThreads = signal(false);
	const collapsedWorkspaces = signal([]);
	let collapseWrite = Promise.resolve();
	(async () => {
		try {
			const raw = await Storage.getItem(THREAD_LIST_COLLAPSE_KEY);
			if (!raw) return;
			const parsed = JSON.parse(raw);
			if (typeof parsed.threads === "boolean") collapsedThreads.set(parsed.threads);
			if (Array.isArray(parsed.workspaces)) collapsedWorkspaces.set(parsed.workspaces.filter((item) => typeof item === "string"));
		} catch (error) {
			console.warn("Could not restore Thread list collapse state", error);
		}
	})();
	function persistCollapse() {
		const payload = JSON.stringify({
			threads: collapsedThreads(),
			workspaces: collapsedWorkspaces()
		});
		collapseWrite = collapseWrite.then(async () => {
			try {
				await Storage.setItem(THREAD_LIST_COLLAPSE_KEY, payload);
			} catch (error) {
				console.warn("Could not save Thread list collapse state", error);
			}
		});
	}
	function toggleThreadsCollapsed() {
		collapsedThreads.set(!collapsedThreads());
		persistCollapse();
	}
	function toggleWorkspaceCollapsed(key) {
		const current = collapsedWorkspaces();
		const next = current.includes(key) ? current.filter((item) => item !== key) : [...current, key];
		collapsedWorkspaces.set(next);
		persistCollapse();
	}
	const searchActive = computed(() => query().trim().length > 0);
	const threadsExpanded = computed(() => searchActive() || !collapsedThreads());
	const collapsedWorkspaceSet = computed(() => new Set(collapsedWorkspaces()));
	function workspaceExpanded(key) {
		return searchActive() || !collapsedWorkspaceSet().has(key);
	}
	const workspaceMenuOpen = signal(false);
	const newModal = signal(false);
	const newTitle = signal("");
	const newText = signal("");
	const newCwd = signal("");
	const newBusy = signal(false);
	let handledNewRequest = 0;
	const liveResource = resource(() => threadRefreshVersion(), async () => listThreads({
		active: true,
		offset: 0,
		limit: 100
	}));
	const liveThreads = computed(() => {
		const list = liveResource()?.threads ?? [];
		const streams = threadStreams();
		const streaming = (id) => streams[id]?.status === "running" && Boolean(streams[id]);
		return [...list].sort((left, right) => Number(streaming(right.id)) - Number(streaming(left.id)));
	});
	const workspaceKey = computed(() => workspaceSelection() === null ? "*" : [...workspaceSelection() ?? []].sort().join(""));
	const filterKey = computed(() => `${workspaceKey()}:${query()}:${threadRefreshVersion()}`);
	const pageIndex = linkedSignal(() => {
		filterKey();
		return 1;
	});
	const listKey = computed(() => `${filterKey()}:${pageIndex()}`);
	const pageResource = resource(listKey, async () => listThreads({
		query: query().trim() || void 0,
		workspaces: workspaceSelection() === null ? void 0 : workspaceSelection() ?? [],
		active: props.archived ? void 0 : false,
		archived: props.archived ? true : void 0,
		include_archived: Boolean(props.archived),
		offset: (pageIndex() - 1) * 25,
		limit: 25
	}));
	const threads = computed(() => pageResource()?.threads ?? []);
	const total = computed(() => pageResource()?.total ?? 0);
	const totalPages = computed(() => Math.max(1, Math.ceil(total() / 25)));
	const pageStart = computed(() => threads().length === 0 ? 0 : (pageIndex() - 1) * 25 + 1);
	const pageEnd = computed(() => (pageIndex() - 1) * 25 + threads().length);
	const workspaceFacets = computed(() => pageResource()?.workspaces ?? []);
	const allWorkspaceKeys = computed(() => workspaceFacets().map((facet) => facet.key));
	const selectedWorkspaceKeys = computed(() => workspaceSelection() === null ? allWorkspaceKeys() : workspaceSelection() ?? []);
	const workspaceFilterLabel = computed(() => {
		const facets = workspaceFacets();
		const selection = workspaceSelection();
		if (selection === null) return facets.length > 0 ? "All workspaces" : "Workspaces";
		if (selection.length === 0) return "No workspaces";
		if (selection.length === 1) {
			const key = selection[0] ?? "";
			return facets.find((item) => item.key === key)?.label ?? (key || "No workspace");
		}
		return `${selection.length} workspaces`;
	});
	const workspaceGroups = computed(() => {
		const facets = new Map(workspaceFacets().map((facet) => [facet.key, facet]));
		const groups = /* @__PURE__ */ new Map();
		for (const thread of threads()) {
			const key = thread.workspace_key ?? "";
			const facet = facets.get(key);
			const label = facet?.label ?? (thread.project?.trim() || key.trim() || "No workspace");
			let group = groups.get(key);
			if (!group) {
				group = {
					key,
					label,
					total: facet?.count ?? 0,
					threads: []
				};
				groups.set(key, group);
			}
			group.threads.push(thread);
		}
		for (const group of groups.values()) if (group.total === 0) group.total = group.threads.length;
		return [...groups.values()].sort((left, right) => left.label.localeCompare(right.label));
	});
	function toggleWorkspace(key) {
		const all = allWorkspaceKeys();
		const current = workspaceSelection() === null ? [...all] : [...workspaceSelection() ?? []];
		const index = current.indexOf(key);
		if (index >= 0) current.splice(index, 1);
		else current.push(key);
		const allSelected = all.length > 0 && all.every((item) => current.includes(item));
		workspaceSelection.set(allSelected ? null : current);
	}
	function setAllWorkspaces(checked) {
		workspaceSelection.set(checked ? null : []);
	}
	effect(() => {
		const request = threadSearchFocusRequest();
		if (request === 0 || request === handledFocus) return;
		handledFocus = request;
		queueMicrotask(() => searchInput?.focus());
	});
	effect(() => {
		const request = newThreadRequested();
		if (request === 0 || request === handledNewRequest) return;
		handledNewRequest = request;
		newTitle.set("");
		newText.set("");
		newCwd.set("");
		newModal.set(true);
	});
	function submitSearch() {
		query.set(draftQuery());
	}
	function goToPage(next) {
		const target = Math.min(Math.max(1, next), totalPages());
		if (target === pageIndex()) return;
		pageIndex.set(target);
	}
	async function createThread() {
		const title = newTitle().trim();
		const text = newText().trim();
		if (!title && !text) {
			toast.info("Enter a title or initial prompt");
			return;
		}
		if (newBusy()) return;
		newBusy.set(true);
		try {
			const created = (await threadCall({
				op: "thread_create",
				title: title || void 0,
				text: text || void 0,
				cwd: newCwd().trim() || void 0
			})).thread;
			newModal.set(false);
			newTitle.set("");
			newText.set("");
			newCwd.set("");
			toast.success("Thread created with initial Version");
			requestThreadRefresh();
			if (created?.id) navigate({
				name: "threads",
				threadId: created.id,
				tab: "workline"
			});
		} catch (error) {
			toast.error(shortError(error, "Could not create Thread"));
		} finally {
			newBusy.set(false);
		}
	}
	function renderLiveThreadRow(thread) {
		return component(ThreadRow, {
			thread,
			selected: false,
			showWorkspace: true,
			live: true,
			get pinned() {
				return Boolean(thread.pinned);
			},
			get streaming() {
				return threadStreams()[thread.id]?.status === "running" || thread.active_run?.status === "running";
			},
			onPress: () => navigate({
				name: "threads",
				threadId: thread.id,
				tab: "workline"
			})
		});
	}
	function renderThreadRow(thread, showWorkspace) {
		return component(ThreadRow, {
			thread,
			selected: false,
			showWorkspace,
			onPress: () => navigate({
				name: "threads",
				threadId: thread.id,
				tab: "workline"
			})
		});
	}
	function renderListPane() {
		const loading = pageResource() === void 0 && pageResource.error() === void 0;
		return (() => {
			const __nsh_hv11 = element("view");
			prop(__nsh_hv11, "class", "flex-1 min-h-0 min-w-0 flex-col bg-background");
			prop(__nsh_hv11, "testID", "thread-list-pane");
			const __nsh_hv12 = element("view");
			prop(__nsh_hv12, "class", "shrink-0 gap-2 border-b border-rule px-3 py-2.5");
			const __nsh_hv13 = element("view");
			prop(__nsh_hv13, "class", "flex-row items-center justify-between gap-2");
			const __nsh_hv14 = element("view");
			prop(__nsh_hv14, "class", "min-w-0 flex-row items-baseline gap-2");
			const __nsh_hv15 = element("text");
			prop(__nsh_hv15, "class", "text-[13px] font-semibold text-ink");
			insert(__nsh_hv15, () => props.archived ? "Archive" : "Threads");
			const __nsh_hv16 = element("text");
			prop(__nsh_hv16, "class", "text-[11px] tabular-nums text-muted");
			prop(__nsh_hv16, "testID", "thread-list-total");
			insert(__nsh_hv16, () => total());
			append(__nsh_hv14, __nsh_hv15);
			append(__nsh_hv14, __nsh_hv16);
			append(__nsh_hv13, __nsh_hv14);
			insert(__nsh_hv13, component(Button$1, {
				variant: "primary",
				size: "sm",
				testID: "new-thread",
				onPress: () => {
					newTitle.set("");
					newText.set("");
					newModal.set(true);
				},
				get children() {
					return [component(Icon, {
						name: "Plus",
						size: 12,
						tone: "accent-ink"
					}), clone(__nsh_ht0$1)];
				}
			}));
			const __nsh_hv17 = element("view");
			prop(__nsh_hv17, "class", "relative");
			const __nsh_hv18 = element("view");
			prop(__nsh_hv18, "class", "pointer-events-none absolute left-2.5 top-0 h-8 flex-row items-center");
			insert(__nsh_hv18, component(Icon, {
				name: "Search",
				size: 14,
				tone: "muted"
			}));
			append(__nsh_hv17, __nsh_hv18);
			insert(__nsh_hv17, component(TextInput, {
				ref: (node) => {
					searchInput = node;
				},
				get value() {
					return draftQuery();
				},
				get onChange() {
					return draftQuery.set;
				},
				onSubmit: () => submitSearch(),
				placeholder: "Search Threads",
				accessibilityLabel: "Search Threads",
				testID: "thread-search",
				class: "pl-8 pr-8"
			}), __nsh_hv18);
			insert(__nsh_hv17, cond(() => draftQuery().length > 0 || query().length > 0, () => (() => {
				const __nsh_hv19 = element("view");
				prop(__nsh_hv19, "class", "absolute right-1 top-0 h-8 flex-row items-center");
				insert(__nsh_hv19, component(IconButton, {
					icon: "X",
					label: "Clear search",
					testID: "thread-search-clear",
					variant: "ghost",
					class: "h-7 w-7",
					onPress: () => {
						draftQuery.set("");
						query.set("");
					}
				}));
				return __nsh_hv19;
			})()));
			append(__nsh_hv12, __nsh_hv13);
			append(__nsh_hv12, __nsh_hv17);
			insert(__nsh_hv12, component(Popover, {
				get open() {
					return workspaceMenuOpen();
				},
				onOpenChange: (event) => workspaceMenuOpen.set(event.open),
				placement: "bottom",
				align: "start",
				offset: 4,
				popupClass: "w-72 rounded-md border border-rule bg-popover p-2 shadow-overlay",
				get trigger() {
					return (() => {
						const __nsh_hv20 = element("view");
						prop(__nsh_hv20, "testID", "workspace-filter");
						prop(__nsh_hv20, "role", "button");
						prop(__nsh_hv20, "accessibilityLabel", "Workspace filter");
						prop(__nsh_hv20, "class", "h-8 min-w-0 flex-row items-center justify-between gap-2 rounded-md border border-rule bg-card px-2.5 hover:bg-surface active:opacity-90");
						const __nsh_hv21 = element("view");
						prop(__nsh_hv21, "class", "min-w-0 flex-row items-center gap-1.5");
						const __nsh_hv22 = element("text");
						prop(__nsh_hv22, "class", "min-w-0 shrink truncate text-[12px] font-medium text-ink");
						insert(__nsh_hv22, () => workspaceFilterLabel());
						append(__nsh_hv21, __nsh_hv22);
						insert(__nsh_hv21, component(Icon, {
							name: "FolderGit2",
							size: 12,
							tone: "muted"
						}), __nsh_hv22);
						append(__nsh_hv20, __nsh_hv21);
						insert(__nsh_hv20, component(Icon, {
							name: "ChevronDown",
							size: 12,
							tone: "muted"
						}));
						return __nsh_hv20;
					})();
				},
				get children() {
					return (() => {
						const __nsh_hv23 = element("view");
						prop(__nsh_hv23, "class", "gap-1");
						const __nsh_hv24 = element("view");
						prop(__nsh_hv24, "class", "rounded-sm px-1 py-1 hover:bg-surface");
						insert(__nsh_hv24, component(CheckRow, {
							get checked() {
								return workspaceSelection() === null;
							},
							onChange: setAllWorkspaces,
							label: "All workspaces",
							get text() {
								return `All workspaces (${workspaceFacets().length})`;
							},
							testID: "workspace-all"
						}));
						append(__nsh_hv23, __nsh_hv24);
						insert(__nsh_hv23, component(ScrollArea, {
							class: "max-h-64",
							contentClass: "gap-0.5",
							get children() {
								return each(() => workspaceFacets(), (facet) => (() => {
									const __nsh_hv25 = element("view");
									prop(__nsh_hv25, "class", "rounded-sm px-1 py-1 hover:bg-surface");
									insert(__nsh_hv25, component(CheckRow, {
										get checked() {
											return selectedWorkspaceKeys().includes(facet().key);
										},
										onChange: () => toggleWorkspace(facet().key),
										get label() {
											return facet().label;
										},
										get text() {
											return `${facet().label} · ${facet().count}`;
										},
										get testID() {
											return `workspace-option-${facet().key || "none"}`;
										}
									}));
									return __nsh_hv25;
								})(), (facet) => facet.key || "__none__");
							}
						}));
						return __nsh_hv23;
					})();
				}
			}));
			append(__nsh_hv11, __nsh_hv12);
			insert(__nsh_hv11, [
				cond(() => loading, () => (() => {
					const __nsh_hv26 = element("view");
					prop(__nsh_hv26, "class", "gap-2 p-3");
					insert(__nsh_hv26, [
						component(Skeleton, { class: "h-12 w-full" }),
						component(Skeleton, { class: "h-12 w-full" }),
						component(Skeleton, { class: "h-12 w-full" })
					]);
					return __nsh_hv26;
				})()),
				cond(() => pageResource.error() !== void 0 && pageResource() === void 0, () => component(ErrorState, {
					get message() {
						return shortError(pageResource.error(), "Could not load Threads");
					},
					onRetry: () => requestThreadRefresh()
				})),
				cond(() => pageResource() !== void 0, () => component(ScrollArea, {
					class: "min-h-0 flex-1",
					contentClass: "gap-0",
					testID: "thread-list-scroll",
					get children() {
						return [
							(() => {
								const __nsh_hv27 = element("view");
								prop(__nsh_hv27, "role", "listbox");
								prop(__nsh_hv27, "accessibilityLabel", "Threads");
								prop(__nsh_hv27, "testID", "thread-list");
								const __nsh_hv31 = element("view");
								prop(__nsh_hv31, "testID", "threads-section-header");
								prop(__nsh_hv31, "class", "sticky top-0 z-20 w-full flex-row items-center justify-between gap-2 border-b border-rule bg-background px-3 py-1.5");
								const __nsh_hv32 = element("view");
								prop(__nsh_hv32, "testID", "threads-section-toggle");
								prop(__nsh_hv32, "role", "button");
								bindProp(__nsh_hv32, "accessibilityLabel", () => threadsExpanded() ? "Collapse Threads" : "Expand Threads");
								bindProp(__nsh_hv32, "accessibilityState", () => ({ expanded: threadsExpanded() }));
								prop(__nsh_hv32, "onPress", toggleThreadsCollapsed);
								prop(__nsh_hv32, "class", "min-w-0 flex-1 flex-row items-center gap-1.5 active:opacity-80");
								const __nsh_hv33 = element("text");
								prop(__nsh_hv33, "class", "font-mono text-[10px] uppercase tracking-[0.08em] text-muted");
								insert(__nsh_hv33, () => props.archived ? "Archived Threads" : "Threads");
								const __nsh_hv34 = element("text");
								prop(__nsh_hv34, "class", "text-[10px] tabular-nums text-muted");
								insert(__nsh_hv34, () => total());
								append(__nsh_hv32, __nsh_hv33);
								append(__nsh_hv32, __nsh_hv34);
								insert(__nsh_hv32, component(Icon, {
									get name() {
										return threadsExpanded() ? "ChevronDown" : "ChevronRight";
									},
									size: 11,
									tone: "muted"
								}), __nsh_hv33);
								append(__nsh_hv31, __nsh_hv32);
								append(__nsh_hv27, __nsh_hv31);
								insert(__nsh_hv27, cond(() => !props.archived, () => [(() => {
									const __nsh_hv28 = element("view");
									prop(__nsh_hv28, "testID", "main-section-header");
									prop(__nsh_hv28, "class", "sticky top-0 z-20 w-full flex-row items-center gap-2 border-b border-rule bg-background px-3 py-1.5");
									bindProp(__nsh_hv28, "tooltip", () => tooltipBubble("Main shows pinned Threads and Threads with a running agent Run. Thread data syncs across devices; Runs stay node-local.", "bottom"));
									const __nsh_hv29 = clone(__nsh_ht1$1);
									const __nsh_hv30 = element("text");
									prop(__nsh_hv30, "class", "text-[10px] tabular-nums text-muted");
									insert(__nsh_hv30, () => liveThreads().length);
									append(__nsh_hv28, __nsh_hv29);
									append(__nsh_hv28, __nsh_hv30);
									return __nsh_hv28;
								})(), cond(() => liveThreads().length > 0, () => each(() => liveThreads(), (thread) => renderLiveThreadRow(thread()), (thread) => thread.id), () => clone(__nsh_ht2$1))]), __nsh_hv31);
								insert(__nsh_hv27, cond(() => threadsExpanded(), () => each(() => workspaceGroups(), (group) => (() => {
									const __nsh_hv35 = element("view");
									bindProp(__nsh_hv35, "testID", () => `workspace-group-${group().key || "none"}`);
									const __nsh_hv36 = element("view");
									bindProp(__nsh_hv36, "testID", () => `workspace-toggle-${group().key || "none"}`);
									prop(__nsh_hv36, "role", "button");
									bindProp(__nsh_hv36, "accessibilityLabel", () => workspaceExpanded(group().key) ? `Collapse ${group().label}` : `Expand ${group().label}`);
									bindProp(__nsh_hv36, "accessibilityState", () => ({ expanded: workspaceExpanded(group().key) }));
									prop(__nsh_hv36, "onPress", () => toggleWorkspaceCollapsed(group().key));
									prop(__nsh_hv36, "class", "h-8 w-full flex-row items-center gap-1.5 border-b border-rule/50 bg-surface/30 px-3 hover:bg-surface active:opacity-80");
									const __nsh_hv37 = element("text");
									prop(__nsh_hv37, "class", "min-w-0 flex-1 shrink truncate text-[11px] font-medium text-muted");
									insert(__nsh_hv37, () => group().label);
									const __nsh_hv38 = element("text");
									prop(__nsh_hv38, "class", "text-[10px] tabular-nums text-muted");
									insert(__nsh_hv38, () => group().total);
									append(__nsh_hv36, __nsh_hv37);
									append(__nsh_hv36, __nsh_hv38);
									insert(__nsh_hv36, [component(Icon, {
										get name() {
											return workspaceExpanded(group().key) ? "ChevronDown" : "ChevronRight";
										},
										size: 11,
										tone: "muted"
									}), component(Icon, {
										name: "FolderGit2",
										size: 11,
										tone: "muted"
									})], __nsh_hv37);
									append(__nsh_hv35, __nsh_hv36);
									insert(__nsh_hv35, cond(() => workspaceExpanded(group().key), () => each(() => group().threads, (thread) => renderThreadRow(thread(), false), (thread) => thread.id)));
									return __nsh_hv35;
								})(), (group) => group.key || "__none__")));
								return __nsh_hv27;
							})(),
							cond(() => workspaceGroups().length === 0, () => component(EmptyState, {
								icon: "FileStack",
								get title() {
									return query().trim() ? "No Threads match" : workspaceSelection() !== null && workspaceSelection()?.length === 0 ? "No workspaces selected" : workspaceSelection() !== null ? "No Threads in selected workspaces" : "No Threads yet";
								},
								get description() {
									return query().trim() ? "Try a different search or clear the filter." : workspaceSelection() !== null && workspaceSelection()?.length === 0 ? "Pick at least one workspace from the filter." : workspaceSelection() !== null ? "Choose another workspace subset or reset to All workspaces." : "Create a Thread from a prompt or compose selected Turns across Threads.";
								}
							})),
							(() => {
								const __nsh_hv39 = element("view");
								prop(__nsh_hv39, "class", "flex-row items-center justify-between gap-3 border-t border-rule px-3 py-2.5");
								const __nsh_hv40 = element("text");
								prop(__nsh_hv40, "class", "text-[11px] tabular-nums text-muted");
								prop(__nsh_hv40, "testID", "thread-list-count");
								const __nsh_hv41 = text("Showing ");
								const __nsh_hv42 = text("–");
								const __nsh_hv43 = text(" of ");
								const __nsh_hv44 = text(" Thread(s)");
								append(__nsh_hv40, __nsh_hv41);
								append(__nsh_hv40, __nsh_hv42);
								append(__nsh_hv40, __nsh_hv43);
								append(__nsh_hv40, __nsh_hv44);
								insert(__nsh_hv40, () => pageStart(), __nsh_hv42);
								insert(__nsh_hv40, () => pageEnd(), __nsh_hv43);
								insert(__nsh_hv40, () => total(), __nsh_hv44);
								const __nsh_hv45 = element("view");
								prop(__nsh_hv45, "class", "flex-row items-center gap-1.5");
								const __nsh_hv46 = element("text");
								prop(__nsh_hv46, "class", "text-[11px] tabular-nums text-muted");
								prop(__nsh_hv46, "testID", "thread-page-info");
								const __nsh_hv47 = text("Page ");
								const __nsh_hv48 = text(" of ");
								append(__nsh_hv46, __nsh_hv47);
								append(__nsh_hv46, __nsh_hv48);
								insert(__nsh_hv46, () => pageIndex(), __nsh_hv48);
								insert(__nsh_hv46, () => totalPages());
								append(__nsh_hv45, __nsh_hv46);
								insert(__nsh_hv45, component(IconButton, {
									icon: "ChevronLeft",
									label: "Previous Threads page",
									testID: "thread-page-prev",
									class: "h-7 w-7",
									get disabled() {
										return pageIndex() <= 1;
									},
									onPress: () => goToPage(pageIndex() - 1)
								}), __nsh_hv46);
								insert(__nsh_hv45, component(IconButton, {
									icon: "ChevronRight",
									label: "Next Threads page",
									testID: "thread-page-next",
									class: "h-7 w-7",
									get disabled() {
										return pageIndex() >= totalPages();
									},
									onPress: () => goToPage(pageIndex() + 1)
								}));
								append(__nsh_hv39, __nsh_hv40);
								append(__nsh_hv39, __nsh_hv45);
								return __nsh_hv39;
							})()
						];
					}
				}))
			]);
			return __nsh_hv11;
		})();
	}
	return (() => {
		const __nsh_hv49 = element("view");
		prop(__nsh_hv49, "class", "flex-1 min-h-0 min-w-0 flex-col");
		prop(__nsh_hv49, "testID", "threads-workspace");
		insert(__nsh_hv49, [() => renderListPane(), component(Modal, {
			get open() {
				return newModal();
			},
			title: "New Thread",
			description: "Create a Thread with a first Turn and immutable initial Version.",
			get onOpenChange() {
				return newModal.set;
			},
			get footer() {
				return (() => {
					const __nsh_hv50 = element("view");
					prop(__nsh_hv50, "class", "flex-row gap-2");
					insert(__nsh_hv50, [component(Button$1, {
						variant: "outline",
						onPress: () => newModal.set(false),
						get children() {
							return clone(__nsh_ht3$1);
						}
					}), component(Button$1, {
						variant: "primary",
						testID: "new-thread-submit",
						get disabled() {
							return newBusy();
						},
						get busy() {
							return newBusy();
						},
						onPress: () => {
							createThread();
						},
						get children() {
							return clone(__nsh_ht4$1);
						}
					})]);
					return __nsh_hv50;
				})();
			},
			get children() {
				return (() => {
					const __nsh_hv51 = element("view");
					prop(__nsh_hv51, "class", "gap-2.5");
					const __nsh_hv52 = element("view");
					prop(__nsh_hv52, "class", "gap-1");
					const __nsh_hv53 = clone(__nsh_ht5$1);
					append(__nsh_hv52, __nsh_hv53);
					insert(__nsh_hv52, component(TextInput, {
						testID: "new-thread-title",
						accessibilityLabel: "New Thread title",
						placeholder: "Untitled Thread",
						get value() {
							return newTitle();
						},
						get onChange() {
							return newTitle.set;
						}
					}));
					const __nsh_hv54 = element("view");
					prop(__nsh_hv54, "class", "gap-1");
					const __nsh_hv55 = clone(__nsh_ht6$1);
					append(__nsh_hv54, __nsh_hv55);
					insert(__nsh_hv54, component(TextInput, {
						testID: "new-thread-text",
						accessibilityLabel: "Initial prompt",
						multiline: true,
						placeholder: "What is this Thread about?",
						get value() {
							return newText();
						},
						get onChange() {
							return newText.set;
						}
					}));
					const __nsh_hv56 = element("view");
					prop(__nsh_hv56, "class", "gap-1");
					const __nsh_hv57 = clone(__nsh_ht7$1);
					const __nsh_hv58 = clone(__nsh_ht8$1);
					append(__nsh_hv56, __nsh_hv57);
					append(__nsh_hv56, __nsh_hv58);
					insert(__nsh_hv56, component(TextInput, {
						testID: "new-thread-cwd",
						accessibilityLabel: "Project folder",
						placeholder: "C:\\path\\to\\project or /path/to/project",
						get value() {
							return newCwd();
						},
						get onChange() {
							return newCwd.set;
						}
					}), __nsh_hv58);
					append(__nsh_hv51, __nsh_hv52);
					append(__nsh_hv51, __nsh_hv54);
					append(__nsh_hv51, __nsh_hv56);
					return __nsh_hv51;
				})();
			}
		})]);
		return __nsh_hv49;
	})();
}
function workspaceLabel(thread) {
	return thread.project?.trim() || thread.workspace_key?.trim() || "No workspace";
}
function HomeScreen() {
	const workspaceKey = computed(() => workspaceSelection() === null ? "*" : [...workspaceSelection() ?? []].sort().join(""));
	const workspaces = () => workspaceSelection() ?? void 0;
	const pending = computed(() => desk().requests.filter((r) => desk().policies[r.thread] !== "quiet"));
	const activeResource = resource(() => `home-active:${workspaceKey()}:${threadRefreshVersion()}`, async () => listThreads({
		active: true,
		workspaces: workspaces(),
		offset: 0,
		limit: 12
	}));
	const recentResource = resource(() => `home-recent:${workspaceKey()}:${threadRefreshVersion()}`, async () => listThreads({
		active: false,
		workspaces: workspaces(),
		offset: 0,
		limit: 8
	}));
	const shelf = computed(() => activeResource()?.threads ?? []);
	const recent = computed(() => recentResource()?.threads ?? []);
	const chipSelected = (key) => {
		const selection = workspaceSelection();
		return selection === null || selection.includes(key);
	};
	function toggleChip(key) {
		const selection = workspaceSelection();
		if (selection === null) {
			const all = workspaceFacets().map((facet) => facet.key);
			workspaceSelection.set(all.filter((item) => item !== key));
		} else if (selection.includes(key)) workspaceSelection.set(selection.filter((item) => item !== key));
		else {
			const next = [...selection, key];
			workspaceSelection.set(next.length === workspaceFacets().length ? null : next);
		}
	}
	return (() => {
		const __nsh_hv59 = element("view");
		prop(__nsh_hv59, "class", "flex-1 min-h-0 min-w-0 flex-col bg-background");
		prop(__nsh_hv59, "testID", "home-screen");
		insert(__nsh_hv59, [component(PageToolbar, {
			title: "Now",
			subtitle: "Focus"
		}), component(ScrollArea, {
			class: "min-h-0 flex-1",
			contentClass: "gap-4 p-5",
			testID: "home-scroll",
			get children() {
				return [
					(() => {
						const __nsh_hv60 = element("view");
						prop(__nsh_hv60, "class", "flex-row items-center gap-3 pb-2");
						const __nsh_hv61 = element("view");
						prop(__nsh_hv61, "class", "flex-1 min-w-0 gap-1");
						const __nsh_hv62 = element("text");
						prop(__nsh_hv62, "class", "text-[19px] font-semibold text-ink");
						insert(__nsh_hv62, () => deskError() ? "Activity unavailable" : pending().length ? "Needs your attention" : "Continue your work");
						const __nsh_hv63 = element("text");
						prop(__nsh_hv63, "class", "text-[12px] text-muted");
						insert(__nsh_hv63, () => deskError() || (pending().length ? pending()[0]?.question : "No new decisions to make."));
						append(__nsh_hv61, __nsh_hv62);
						append(__nsh_hv61, __nsh_hv63);
						append(__nsh_hv60, __nsh_hv61);
						insert(__nsh_hv60, component(Button$1, {
							testID: "home-inbox",
							size: "sm",
							variant: "outline",
							onPress: () => interrupt({ name: "inbox" }),
							get children() {
								return (() => {
									const __nsh_hv64 = element("text");
									prop(__nsh_hv64, "class", "text-[12px]");
									const __nsh_hv65 = text("Inbox");
									append(__nsh_hv64, __nsh_hv65);
									insert(__nsh_hv64, () => pending().length ? " · " + pending().length : "");
									return __nsh_hv64;
								})();
							}
						}));
						return __nsh_hv60;
					})(),
					(() => {
						const __nsh_hv66 = element("view");
						prop(__nsh_hv66, "class", "flex-row flex-wrap items-center gap-1.5");
						const __nsh_hv67 = element("view");
						prop(__nsh_hv67, "testID", "home-filter-all");
						prop(__nsh_hv67, "role", "button");
						prop(__nsh_hv67, "accessibilityLabel", "All workspaces");
						prop(__nsh_hv67, "onPress", () => workspaceSelection.set(null));
						bindProp(__nsh_hv67, "class", () => cn("h-7 shrink-0 flex-row items-center rounded-full border px-2.5 text-[11px] active:opacity-80", workspaceSelection() === null ? "border-rule bg-selection text-ink" : "border-rule bg-card text-muted hover:bg-surface"));
						const __nsh_hv68 = clone(__nsh_ht9$1);
						append(__nsh_hv67, __nsh_hv68);
						const __nsh_hv71 = clone(__nsh_ht10$1);
						append(__nsh_hv66, __nsh_hv67);
						append(__nsh_hv66, __nsh_hv71);
						insert(__nsh_hv66, each(() => workspaceFacets(), (facet) => (() => {
							const __nsh_hv69 = element("view");
							bindProp(__nsh_hv69, "testID", () => `home-filter-${facet().key || "none"}`);
							prop(__nsh_hv69, "role", "button");
							bindProp(__nsh_hv69, "accessibilityLabel", () => facet().label);
							prop(__nsh_hv69, "onPress", () => toggleChip(facet().key));
							bindProp(__nsh_hv69, "class", () => cn("h-7 shrink-0 flex-row items-center gap-1 rounded-full border px-2.5 active:opacity-80", chipSelected(facet().key) ? "border-rule bg-selection text-ink" : "border-rule bg-card text-muted hover:bg-surface"));
							const __nsh_hv70 = element("text");
							prop(__nsh_hv70, "class", "text-[11px]");
							insert(__nsh_hv70, () => facet().label);
							append(__nsh_hv69, __nsh_hv70);
							return __nsh_hv69;
						})(), (facet) => facet.key || "__none__"), __nsh_hv71);
						insert(__nsh_hv66, component(Button$1, {
							variant: "primary",
							size: "sm",
							testID: "home-new-thread",
							onPress: requestNewThread,
							get children() {
								return [component(Icon, {
									name: "Plus",
									size: 12,
									tone: "accent-ink"
								}), clone(__nsh_ht0$1)];
							}
						}));
						return __nsh_hv66;
					})(),
					clone(__nsh_ht11$1),
					cond(() => shelf().length > 0, () => (() => {
						const __nsh_hv72 = element("view");
						prop(__nsh_hv72, "class", "gap-0.5");
						prop(__nsh_hv72, "testID", "home-shelf");
						insert(__nsh_hv72, each(() => shelf(), (thread) => (() => {
							const __nsh_hv73 = element("view");
							bindProp(__nsh_hv73, "testID", () => `home-thread-${thread().id}`);
							prop(__nsh_hv73, "role", "button");
							bindProp(__nsh_hv73, "accessibilityLabel", () => thread().title);
							prop(__nsh_hv73, "onPress", () => navigate({
								name: "threads",
								threadId: thread().id,
								tab: "workline"
							}));
							prop(__nsh_hv73, "class", "flex-row flex-wrap items-center gap-3 border-b border-rule py-3 hover:bg-surface active:opacity-90");
							const __nsh_hv74 = element("text");
							prop(__nsh_hv74, "class", "min-w-0 flex-1 shrink truncate text-[13px] font-semibold text-ink");
							insert(__nsh_hv74, () => thread().title || "Untitled Thread");
							const __nsh_hv75 = element("text");
							prop(__nsh_hv75, "class", "min-w-0 shrink truncate text-[11px] text-muted");
							insert(__nsh_hv75, () => workspaceLabel(thread()));
							const __nsh_hv76 = element("view");
							prop(__nsh_hv76, "class", "flex-row items-center gap-1.5");
							const __nsh_hv79 = clone(__nsh_ht10$1);
							const __nsh_hv80 = element("text");
							prop(__nsh_hv80, "class", "font-mono text-[10px] text-muted");
							insert(__nsh_hv80, () => shortHash(thread().head_version, 8));
							append(__nsh_hv76, __nsh_hv79);
							append(__nsh_hv76, __nsh_hv80);
							insert(__nsh_hv76, [cond(() => thread().active_run?.status === "running", () => [component(Icon, {
								name: "Activity",
								size: 12,
								tone: "muted"
							}), (() => {
								const __nsh_hv77 = element("text");
								prop(__nsh_hv77, "class", "text-[11px] text-ink");
								const __nsh_hv78 = text(" running");
								append(__nsh_hv77, __nsh_hv78);
								insert(__nsh_hv77, () => thread().active_run?.provider, __nsh_hv78);
								return __nsh_hv77;
							})()]), cond(() => thread().active_run?.status !== "running", () => [component(Icon, {
								name: "Pin",
								size: 12,
								tone: "muted"
							}), clone(__nsh_ht13)])], __nsh_hv79);
							append(__nsh_hv73, __nsh_hv74);
							append(__nsh_hv73, __nsh_hv75);
							append(__nsh_hv73, __nsh_hv76);
							return __nsh_hv73;
						})(), (thread) => thread.id));
						return __nsh_hv72;
					})(), () => clone(__nsh_ht12$1)),
					clone(__nsh_ht14),
					(() => {
						const __nsh_hv81 = element("view");
						prop(__nsh_hv81, "testID", "home-recent");
						insert(__nsh_hv81, [each(() => recent(), (thread) => (() => {
							const __nsh_hv82 = element("view");
							bindProp(__nsh_hv82, "testID", () => `home-recent-${thread().id}`);
							prop(__nsh_hv82, "role", "button");
							bindProp(__nsh_hv82, "accessibilityLabel", () => thread().title);
							prop(__nsh_hv82, "onPress", () => navigate({
								name: "threads",
								threadId: thread().id,
								tab: "workline"
							}));
							prop(__nsh_hv82, "class", "h-10 flex-row items-center gap-2 border-b border-rule px-1 hover:bg-surface active:opacity-80");
							const __nsh_hv83 = clone(__nsh_ht15);
							const __nsh_hv84 = element("text");
							prop(__nsh_hv84, "class", "min-w-0 flex-1 shrink truncate text-[12px] text-ink");
							insert(__nsh_hv84, () => thread().title || "Untitled Thread");
							const __nsh_hv85 = element("text");
							prop(__nsh_hv85, "class", "max-w-[180px] shrink truncate rounded-full border border-rule px-2 py-0.5 text-[10px] text-muted");
							insert(__nsh_hv85, () => workspaceLabel(thread()));
							const __nsh_hv86 = element("text");
							prop(__nsh_hv86, "class", "shrink-0 font-mono text-[10px] text-muted");
							const __nsh_hv87 = text("V");
							append(__nsh_hv86, __nsh_hv87);
							insert(__nsh_hv86, () => thread().version_count ?? 1);
							append(__nsh_hv82, __nsh_hv83);
							append(__nsh_hv82, __nsh_hv84);
							append(__nsh_hv82, __nsh_hv85);
							append(__nsh_hv82, __nsh_hv86);
							return __nsh_hv82;
						})(), (thread) => thread.id), cond(() => recent().length === 0, () => clone(__nsh_ht16))]);
						return __nsh_hv81;
					})()
				];
			}
		})]);
		return __nsh_hv59;
	})();
}
function replicaStateLabel() {
	if (cloudStatus() === void 0) return "checking cloud…";
	if (cloudStatus() === null) return "Local only — no cloud remote configured";
	return syncSummary();
}
function ReplicaPanel() {
	const result = () => syncResult();
	const error = () => syncError();
	const syncDisabled = () => syncBusy() || cloudStatus() === null;
	const threads = () => {
		const current = syncResult();
		return current?.threads ?? current?.pull?.threads ?? current?.push?.threads ?? [];
	};
	return component(ScrollArea, {
		class: "min-h-0 flex-1",
		contentClass: "gap-4 p-4",
		testID: "replica-panel",
		get children() {
			return [
				(() => {
					const __nsh_hv88 = element("view");
					prop(__nsh_hv88, "class", "gap-1.5 rounded-md border border-rule bg-surface px-3 py-2.5");
					const __nsh_hv89 = element("view");
					prop(__nsh_hv89, "class", "flex-row items-center gap-2");
					const __nsh_hv90 = clone(__nsh_ht17);
					append(__nsh_hv89, __nsh_hv90);
					insert(__nsh_hv89, component(Icon, {
						get name() {
							return cloudStatus() === null ? "CloudOff" : "Cloud";
						},
						size: 14,
						tone: "muted"
					}), __nsh_hv90);
					const __nsh_hv91 = element("text");
					prop(__nsh_hv91, "class", "text-[12px] leading-5 text-muted");
					insert(__nsh_hv91, () => cloudStatus() === null ? "Cloud sync is not configured. All Thread data stays local on this device; no Thread bytes are uploaded." : "Cloud-backed Threads replicate metadata, Version DAG manifests, Turn bodies, cells, blobs, labels and tombstones. Agent Runs, leases and local paths never sync. Offline divergence forks a Thread — it never uses last-writer-wins.");
					const __nsh_hv92 = element("text");
					prop(__nsh_hv92, "class", "text-[11px] text-muted");
					insert(__nsh_hv92, () => replicaStateLabel());
					append(__nsh_hv88, __nsh_hv89);
					append(__nsh_hv88, __nsh_hv91);
					append(__nsh_hv88, __nsh_hv92);
					return __nsh_hv88;
				})(),
				cond(() => cloudStatus() === null, () => (() => {
					const __nsh_hv93 = element("view");
					prop(__nsh_hv93, "class", "gap-1.5 rounded-md border border-rule bg-card px-3 py-2.5");
					prop(__nsh_hv93, "testID", "replica-no-cloud");
					const __nsh_hv94 = clone(__nsh_ht18);
					const __nsh_hv95 = clone(__nsh_ht19);
					const __nsh_hv96 = element("view");
					prop(__nsh_hv96, "class", "flex-row");
					insert(__nsh_hv96, component(Button$1, {
						variant: "outline",
						size: "sm",
						onPress: () => navigate({ name: "settings" }),
						get children() {
							return clone(__nsh_ht20);
						}
					}));
					append(__nsh_hv93, __nsh_hv94);
					append(__nsh_hv93, __nsh_hv95);
					append(__nsh_hv93, __nsh_hv96);
					return __nsh_hv93;
				})()),
				(() => {
					const __nsh_hv97 = element("view");
					prop(__nsh_hv97, "class", "flex-row flex-wrap items-center gap-2");
					insert(__nsh_hv97, [
						component(Button$1, {
							variant: "primary",
							size: "sm",
							testID: "replica-sync",
							get disabled() {
								return syncDisabled();
							},
							get busy() {
								return syncBusy();
							},
							onPress: () => {
								syncNow("both");
							},
							get children() {
								return [component(Icon, {
									name: "RefreshCw",
									size: 13,
									tone: "accent-ink"
								}), clone(__nsh_ht21)];
							}
						}),
						component(Button$1, {
							variant: "outline",
							size: "sm",
							testID: "replica-push",
							get disabled() {
								return syncDisabled();
							},
							onPress: () => {
								syncNow("push");
							},
							get children() {
								return [component(Icon, {
									name: "Upload",
									size: 13,
									tone: "ink"
								}), clone(__nsh_ht22)];
							}
						}),
						component(Button$1, {
							variant: "outline",
							size: "sm",
							testID: "replica-pull",
							get disabled() {
								return syncDisabled();
							},
							onPress: () => {
								syncNow("pull");
							},
							get children() {
								return [component(Icon, {
									name: "Download",
									size: 13,
									tone: "ink"
								}), clone(__nsh_ht23)];
							}
						})
					]);
					return __nsh_hv97;
				})(),
				cond(() => error() !== null, () => (() => {
					const __nsh_hv98 = element("view");
					prop(__nsh_hv98, "class", "gap-1.5 rounded-md border border-danger/30 bg-danger/10 px-3 py-2.5");
					prop(__nsh_hv98, "testID", "replica-error");
					const __nsh_hv99 = clone(__nsh_ht24);
					const __nsh_hv100 = element("text");
					prop(__nsh_hv100, "class", "text-[12px] leading-5 text-ink");
					insert(__nsh_hv100, () => error());
					const __nsh_hv101 = clone(__nsh_ht25);
					const __nsh_hv102 = element("view");
					prop(__nsh_hv102, "class", "flex-row");
					insert(__nsh_hv102, component(Button$1, {
						variant: "outline",
						size: "sm",
						onPress: () => navigate({ name: "settings" }),
						get children() {
							return clone(__nsh_ht20);
						}
					}));
					append(__nsh_hv98, __nsh_hv99);
					append(__nsh_hv98, __nsh_hv100);
					append(__nsh_hv98, __nsh_hv101);
					append(__nsh_hv98, __nsh_hv102);
					return __nsh_hv98;
				})()),
				cond(() => result() !== null, () => (() => {
					const __nsh_hv103 = element("view");
					prop(__nsh_hv103, "class", "gap-2 rounded-lg border border-rule bg-card p-3");
					prop(__nsh_hv103, "testID", "replica-result");
					const __nsh_hv104 = clone(__nsh_ht26);
					const __nsh_hv105 = element("view");
					prop(__nsh_hv105, "class", "flex-row flex-wrap items-center gap-2");
					insert(__nsh_hv105, [
						component(Badge, {
							variant: "default",
							get label() {
								return `generation ${result()?.push?.generation ?? result()?.generation ?? 0}`;
							}
						}),
						component(Badge, {
							variant: "verified",
							get label() {
								return `added ${result()?.pull?.added ?? result()?.added ?? 0}`;
							}
						}),
						component(Badge, {
							variant: "default",
							get label() {
								return `fast-forwarded ${result()?.pull?.fast_forwarded ?? result()?.fast_forwarded ?? 0}`;
							}
						}),
						component(Badge, {
							variant: "warning",
							get label() {
								return `forked ${result()?.pull?.forked ?? result()?.forked ?? 0}`;
							}
						})
					]);
					append(__nsh_hv103, __nsh_hv104);
					append(__nsh_hv103, __nsh_hv105);
					insert(__nsh_hv103, each(() => threads(), (entry) => (() => {
						const __nsh_hv106 = element("view");
						prop(__nsh_hv106, "class", "flex-row flex-wrap items-center gap-2 border-b border-rule/60 py-1.5 last:border-b-0");
						const __nsh_hv107 = element("text");
						prop(__nsh_hv107, "class", "font-mono text-[11px] text-ink");
						insert(__nsh_hv107, () => shortHash(entry().thread, 12));
						append(__nsh_hv106, __nsh_hv107);
						insert(__nsh_hv106, [
							component(Badge, {
								variant: "default",
								get label() {
									return entry().status;
								}
							}),
							cond(() => Boolean(entry().reason), () => (() => {
								const __nsh_hv108 = element("text");
								prop(__nsh_hv108, "class", "text-[11px] text-muted");
								insert(__nsh_hv108, () => entry().reason);
								return __nsh_hv108;
							})()),
							cond(() => Boolean(entry().fork_thread), () => (() => {
								const __nsh_hv109 = element("text");
								prop(__nsh_hv109, "class", "font-mono text-[10px] text-warn");
								const __nsh_hv110 = text("fork ");
								append(__nsh_hv109, __nsh_hv110);
								insert(__nsh_hv109, () => shortHash(entry().fork_thread, 10));
								return __nsh_hv109;
							})())
						]);
						return __nsh_hv106;
					})(), (entry) => `${entry.thread}-${entry.status}`));
					return __nsh_hv103;
				})()),
				(() => {
					const __nsh_hv111 = element("view");
					prop(__nsh_hv111, "class", "gap-2 rounded-lg border border-rule bg-card p-3");
					const __nsh_hv112 = clone(__nsh_ht27);
					append(__nsh_hv111, __nsh_hv112);
					insert(__nsh_hv111, [
						component(DetailRow, {
							label: "Payload",
							value: "Threads, Versions, Turns, cells, blobs, labels, tombstones"
						}),
						component(DetailRow, {
							label: "Excluded",
							value: "Runs, leases, cwd, local paths, process state"
						}),
						component(DetailRow, {
							label: "Head updates",
							value: "Compare-and-swap / fast-forward only"
						}),
						component(DetailRow, {
							label: "Divergence",
							value: "Fork Thread + merge candidate (no LWW)"
						}),
						component(DetailRow, {
							label: "Local-only",
							value: "Per-Thread policy; explicit privacy exception, never uploaded"
						})
					]);
					return __nsh_hv111;
				})()
			];
		}
	});
}
function PageToolbar(props) {
	const wide = () => windowSize().width >= 900;
	return (() => {
		const __nsh_hv113 = element("view");
		prop(__nsh_hv113, "class", "h-12 shrink-0 flex-row items-center gap-2 border-b border-rule bg-background px-3");
		const __nsh_hv114 = element("view");
		prop(__nsh_hv114, "class", "min-w-0 flex-1 shrink flex-row items-baseline gap-2");
		const __nsh_hv115 = element("text");
		prop(__nsh_hv115, "class", "min-w-0 shrink truncate text-[13px] font-semibold text-ink");
		prop(__nsh_hv115, "testID", "route-title");
		insert(__nsh_hv115, () => props.title);
		append(__nsh_hv114, __nsh_hv115);
		insert(__nsh_hv114, ((__nsh_hw) => cond(__nsh_hw, () => {
			let __nsh_hl;
			return ((subtitle) => (() => {
				const __nsh_hv116 = element("text");
				prop(__nsh_hv116, "class", "min-w-0 shrink truncate text-[11px] text-muted");
				insert(__nsh_hv116, () => subtitle());
				return __nsh_hv116;
			})())(() => {
				const __nsh_hx = __nsh_hw();
				return __nsh_hx ? __nsh_hl = __nsh_hx : __nsh_hl;
			});
		}))(() => props.subtitle));
		append(__nsh_hv113, __nsh_hv114);
		insert(__nsh_hv113, cond(() => wide(), () => component(SidebarToggle, {})), __nsh_hv114);
		insert(__nsh_hv113, cond(() => props.sync, () => (() => {
			const __nsh_hv117 = element("view");
			prop(__nsh_hv117, "class", "shrink-0 flex-row items-center gap-1.5");
			insert(__nsh_hv117, component(IconButton, {
				icon: "RefreshCw",
				label: "Sync Thread replica",
				testID: "threads-sync-chip",
				class: "h-8 w-8",
				iconSize: 14,
				get disabled() {
					return syncBusy() || cloudStatus() === null;
				},
				onPress: () => {
					syncNow("both");
				}
			}));
			return __nsh_hv117;
		})()));
		return __nsh_hv113;
	})();
}
function ThreadsScreen() {
	const current = route();
	if (current.name === "replica") return (() => {
		const __nsh_hv118 = element("view");
		prop(__nsh_hv118, "class", "flex-1 min-h-0 min-w-0 flex-col bg-background");
		prop(__nsh_hv118, "testID", "replica-screen");
		insert(__nsh_hv118, [component(PageToolbar, { title: "Replica" }), component(ReplicaPanel, {})]);
		return __nsh_hv118;
	})();
	if (current.name === "threads") {
		const threadId = current.threadId;
		if (threadId) return component(ThreadDetailScreen, { threadId });
		const archived = Boolean(current.archived);
		return (() => {
			const __nsh_hv119 = element("view");
			prop(__nsh_hv119, "class", "flex-1 min-h-0 min-w-0 flex-col bg-background");
			prop(__nsh_hv119, "testID", "threads-screen");
			insert(__nsh_hv119, [component(PageToolbar, {
				title: archived ? "Archive" : "All Threads",
				get subtitle() {
					return `${threadPoolTotal()} Threads`;
				},
				sync: true
			}), component(ThreadsListScreen, { archived })]);
			return __nsh_hv119;
		})();
	}
	return component(HomeScreen, {});
}

//#endregion
//#region src/console/settings-model.ts
const DEFAULT_CREDENTIAL_FORM = {
	profile: "default",
	accessKeyId: "",
	secretAccessKey: "",
	sessionToken: ""
};
const SETTINGS_SECTIONS = [
	{
		key: "cloud",
		label: "Cloud & sync"
	},
	{
		key: "capture",
		label: "Capture"
	},
	{
		key: "editor",
		label: "Editor & hotkey"
	},
	{
		key: "mcp",
		label: "MCP & embedding"
	},
	{
		key: "diagnostics",
		label: "Storage & diagnostics"
	}
];
function cloneConfig(config) {
	return {
		editor: { command: config.editor.command },
		sync: { maxAgeSecs: config.sync.maxAgeSecs },
		hotkey: { chord: config.hotkey.chord },
		theme: { mode: config.theme.mode },
		mcp: { idleExitSecs: config.mcp.idleExitSecs },
		embedding: {
			endpoint: config.embedding.endpoint,
			model: config.embedding.model,
			apiKeyEnv: config.embedding.apiKeyEnv,
			batchSize: config.embedding.batchSize
		},
		ptyProxy: { enabled: config.ptyProxy.enabled }
	};
}
function configsEqual(a, b) {
	return JSON.stringify(a) === JSON.stringify(b);
}
function s3Target(remote) {
	const value = remote ?? "";
	if (!value.startsWith("s3://")) return {
		isS3: false,
		bucket: "",
		prefix: ""
	};
	const parts = value.slice(5).split("/");
	return {
		isS3: true,
		bucket: parts[0] ?? "",
		prefix: parts.slice(1).join("/")
	};
}
function credentialSourceText(input) {
	if (!input.isS3) return "not required";
	if (input.effectiveProfile) {
		if (input.effectiveLoading) return "checking…";
		return input.effectiveConfigured ? "OS keychain" : "profile missing";
	}
	return input.hasAccessKey && input.hasSecretKey ? "environment" : "not configured";
}
function configStatusInfo(input) {
	if (input.error && !input.hasData) return {
		text: "Configuration could not load",
		className: "text-danger",
		tone: "danger"
	};
	if (input.loading && !input.hasData) return {
		text: "Loading configuration…",
		className: "text-muted",
		tone: "muted"
	};
	if (input.dirty) return {
		text: "Unsaved changes",
		className: "font-medium text-ink",
		tone: "ink"
	};
	return {
		text: "Configuration loaded",
		className: "text-muted",
		tone: "muted"
	};
}
function isValidIntegerText(raw, minimum = 0) {
	const trimmed = raw.trim();
	if (!/^\d+$/.test(trimmed)) return false;
	const value = Number(trimmed);
	return Number.isSafeInteger(value) && value >= minimum;
}
function confirmCopyFor(action) {
	if (action === "vacuum") return {
		title: "Vacuum archive database?",
		description: "Rebuilds the local archive database to reclaim unused space. Large archives may take a moment.",
		confirmLabel: "Vacuum archive",
		destructive: false
	};
	return {
		title: "Delete cache files?",
		description: "Deletes the listing and BM25 cache files. They are rebuilt as needed by later searches and syncs.",
		confirmLabel: "Prune caches",
		destructive: true
	};
}
function credentialStatusLabel(input) {
	if (input.error) return "status unavailable";
	if (input.loading) return "checking…";
	return input.configured ? "configured in OS keychain" : "not configured";
}
function credentialProfileOrDefault(profile) {
	return profile?.trim() || "default";
}

//#endregion
//#region src/lib/app-config.ts
function cloneDefaultConfig() {
	return JSON.parse(JSON.stringify(defaultAppConfig));
}
const defaultAppConfig = {
	editor: { command: "" },
	sync: { maxAgeSecs: 15 },
	hotkey: { chord: "alt+y" },
	theme: { mode: "auto" },
	mcp: { idleExitSecs: 60 },
	embedding: {
		endpoint: "",
		model: "text-embedding-3-small",
		apiKeyEnv: "OPENAI_API_KEY",
		batchSize: 64
	},
	ptyProxy: { enabled: true }
};
function sectionRange(text, name) {
	const header = new RegExp(`^[ \\t]*\\[${name}\\][ \\t]*(?:#.*)?$`, "m").exec(text);
	if (!header) return null;
	const start = header.index + header[0].length;
	const rest = text.slice(start);
	const next = /\n[ \t]*\[[^\]]+\][ \t]*(?:#.*)?$/m.exec(rest);
	return {
		start,
		end: next ? start + next.index : text.length
	};
}
function section(text, name) {
	const range = sectionRange(text, name);
	return range ? text.slice(range.start, range.end) : "";
}
function stringValue(body, key, fallback) {
	const match = new RegExp(`^\\s*${key}\\s*=\\s*("(?:[^"\\\\]|\\\\.)*"|'[^']*')`, "m").exec(body);
	if (!match) return fallback;
	const token = match[1];
	if (token.startsWith("'")) return token.slice(1, -1);
	try {
		return JSON.parse(token);
	} catch {
		return fallback;
	}
}
function numberValue(body, key, fallback) {
	const match = new RegExp(`^\\s*${key}\\s*=\\s*(\\d[\\d_]*)`, "m").exec(body);
	return match ? Number(match[1].replaceAll("_", "")) : fallback;
}
function boolValue(body, key, fallback) {
	const match = new RegExp(`^\\s*${key}\\s*=\\s*(true|false)`, "m").exec(body);
	return match ? match[1] === "true" : fallback;
}
async function readAppConfig() {
	const { text } = await daemonRequest("ConfigRead");
	if (!text) return cloneDefaultConfig();
	const editor = section(text, "editor");
	const sync = section(text, "sync");
	const hotkey = section(text, "hotkey");
	const theme = section(text, "theme");
	const mcp = section(text, "mcp");
	const embedding = section(text, "embedding");
	const ptyProxy = section(text, "pty_proxy");
	return {
		editor: { command: stringValue(editor, "command", defaultAppConfig.editor.command) },
		sync: { maxAgeSecs: numberValue(sync, "max_age_secs", defaultAppConfig.sync.maxAgeSecs) },
		hotkey: { chord: stringValue(hotkey, "chord", defaultAppConfig.hotkey.chord) },
		theme: { mode: stringValue(theme, "mode", defaultAppConfig.theme.mode) },
		mcp: { idleExitSecs: numberValue(mcp, "idle_exit_secs", defaultAppConfig.mcp.idleExitSecs) },
		embedding: {
			endpoint: stringValue(embedding, "endpoint", defaultAppConfig.embedding.endpoint),
			model: stringValue(embedding, "model", defaultAppConfig.embedding.model),
			apiKeyEnv: stringValue(embedding, "api_key_env", defaultAppConfig.embedding.apiKeyEnv),
			batchSize: numberValue(embedding, "batch_size", defaultAppConfig.embedding.batchSize)
		},
		ptyProxy: { enabled: boolValue(ptyProxy, "enabled", defaultAppConfig.ptyProxy.enabled) }
	};
}
function tomlString(value) {
	return JSON.stringify(value);
}
function integerText(value, fallback, minimum = 0) {
	const integer = Math.floor(value);
	return String(Number.isSafeInteger(integer) && integer >= minimum ? integer : fallback);
}
function replaceSection(text, name, values) {
	const range = sectionRange(text, name);
	if (!range) return `${text}${text.length === 0 ? "" : text.endsWith("\n") ? "\n" : "\n\n"}[${name}]\n${values.map(([key, value]) => `${key} = ${value}`).join("\n")}\n`;
	let body = text.slice(range.start, range.end);
	for (const [key, value] of values) {
		const line = new RegExp(`^(\\s*${key}\\s*=\\s*)(?:"(?:[^"\\\\]|\\\\.)*"|[^\\n#]*?)(\\s*(?:#.*)?)$`, "m");
		if (line.test(body)) body = body.replace(line, (_match, prefix, suffix) => `${prefix}${value}${suffix}`);
		else body = `${body}${body.length === 0 ? "\n" : body.endsWith("\n") ? "" : "\n"}${key} = ${value}\n`;
	}
	return text.slice(0, range.start) + body + text.slice(range.end);
}
async function writeAppConfig(config) {
	const { text: current } = await daemonRequest("ConfigRead");
	let text = current;
	text = replaceSection(text, "editor", [["command", tomlString(config.editor.command)]]);
	text = replaceSection(text, "sync", [["max_age_secs", integerText(config.sync.maxAgeSecs, defaultAppConfig.sync.maxAgeSecs)]]);
	text = replaceSection(text, "hotkey", [["chord", tomlString(config.hotkey.chord)]]);
	text = replaceSection(text, "theme", [["mode", tomlString(config.theme.mode)]]);
	text = replaceSection(text, "mcp", [["idle_exit_secs", integerText(config.mcp.idleExitSecs, defaultAppConfig.mcp.idleExitSecs)]]);
	text = replaceSection(text, "embedding", [
		["endpoint", tomlString(config.embedding.endpoint)],
		["model", tomlString(config.embedding.model)],
		["api_key_env", tomlString(config.embedding.apiKeyEnv)],
		["batch_size", integerText(config.embedding.batchSize, defaultAppConfig.embedding.batchSize, 1)]
	]);
	text = replaceSection(text, "pty_proxy", [["enabled", String(config.ptyProxy.enabled)]]);
	await daemonRequest({ ConfigWrite: { text } });
	return readAppConfig();
}

//#endregion
//#region src/ui/select.tsx
/** Single-value select with a native-styled trigger and native popup. */
function Select$1(props) {
	const selectedTitle = () => {
		const match = props.options.find((option) => option.value === props.value);
		return match ? match.title : props.placeholder ?? "Select";
	};
	return component(Select, {
		get items() {
			return props.options;
		},
		get value() {
			return props.value;
		},
		onChange: (event) => props.onChange(event.value),
		get disabled() {
			return props.disabled;
		},
		get searchable() {
			return props.searchable;
		},
		get accessibilityLabel() {
			return props.accessibilityLabel;
		},
		get testID() {
			return props.testID;
		},
		offset: 4,
		get popupClass() {
			return cn("rounded-md border border-rule bg-popover p-1 shadow-overlay", props.popupClass);
		},
		backdropClass: "bg-ink/20",
		get itemClass() {
			return cn("rounded-sm px-2 py-1.5 text-[13px] text-ink focus:bg-selection selected:font-medium disabled:opacity-50", props.itemClass);
		},
		listClass: "max-h-[280px]",
		get trigger() {
			return (() => {
				const __nsh_hv0 = element("view");
				bindProp(__nsh_hv0, "class", () => cn("h-8 min-w-0 flex-row items-center justify-between gap-2 rounded-md border border-rule bg-card px-2.5 text-[13px] text-ink hover:bg-surface active:opacity-90 disabled:opacity-50", props.class));
				const __nsh_hv1 = element("text");
				prop(__nsh_hv1, "class", "min-w-0 flex-1 truncate text-[13px] text-ink");
				insert(__nsh_hv1, () => selectedTitle());
				append(__nsh_hv0, __nsh_hv1);
				insert(__nsh_hv0, component(Icon, {
					name: "ChevronDown",
					size: 12,
					tone: "muted"
				}));
				return __nsh_hv0;
			})();
		}
	});
}

//#endregion
//#region src/screens/settings.tsx
const __nsh_ht0 = template([
	"text",
	{ class: "text-[13px] font-medium" },
	"Retry"
]);
const __nsh_ht1 = template([
	"text",
	{ class: "text-[12px] font-semibold text-ink" },
	"Connection"
]);
const __nsh_ht2 = template([
	"text",
	{ class: "text-[13px] font-medium" },
	"Test connection"
]);
const __nsh_ht3 = template([
	"text",
	{ class: "text-[13px] font-medium" },
	"Sync now"
]);
const __nsh_ht4 = template([
	"text",
	{ class: "text-[13px] font-medium" },
	"Open replica"
]);
const __nsh_ht5 = template([
	"text",
	{ class: "text-[12px] font-semibold text-ink" },
	"Library key"
]);
const __nsh_ht6 = template([
	"text",
	{ class: "text-[12px] leading-5 text-muted" },
	"Generate a key on this device, or import an existing 32-byte key file to share the same encrypted library across devices. Key bytes never return to this page."
]);
const __nsh_ht7 = template([
	"text",
	{ class: "text-[13px] font-medium" },
	"Generate key"
]);
const __nsh_ht8 = template([
	"text",
	{ class: "text-[13px] font-medium" },
	"Import key"
]);
const __nsh_ht9 = template([
	"text",
	{ class: "text-[12px] leading-5 text-muted" },
	"S3 credentials are stored in the OS keychain. Secrets are never returned to this page."
]);
const __nsh_ht10 = template([
	"text",
	{ class: "text-[13px] font-medium" },
	"Remove"
]);
const __nsh_ht11 = template([
	"text",
	{ class: "text-[13px] font-medium" },
	"Vacuum archive"
]);
const __nsh_ht12 = template([
	"text",
	{ class: "text-[13px] font-medium" },
	"Prune caches"
]);
const THEME_OPTIONS = [
	{
		value: "auto",
		title: "auto"
	},
	{
		value: "dark",
		title: "dark"
	},
	{
		value: "light",
		title: "light"
	}
];
const SECTION_CLASS = "border-b border-rule px-4 py-5 last:border-b-0 sm:px-5";
function LoadingRows(props) {
	return (() => {
		const __nsh_hv0 = element("view");
		bindProp(__nsh_hv0, "class", () => cn("gap-2 py-1", props.class));
		insert(__nsh_hv0, [component(Skeleton, { class: "h-3 w-full" }), component(Skeleton, { class: "h-3 w-full" })]);
		return __nsh_hv0;
	})();
}
function SectionHeading(props) {
	return (() => {
		const __nsh_hv1 = element("view");
		prop(__nsh_hv1, "class", "flex-row flex-wrap items-center justify-between gap-2");
		const __nsh_hv2 = element("view");
		prop(__nsh_hv2, "class", "flex-row items-center gap-2");
		const __nsh_hv3 = element("text");
		prop(__nsh_hv3, "class", "text-[13px] font-semibold text-ink");
		insert(__nsh_hv3, () => props.title);
		append(__nsh_hv2, __nsh_hv3);
		insert(__nsh_hv2, component(Icon, {
			get name() {
				return props.icon;
			},
			size: 14,
			tone: "muted"
		}), __nsh_hv3);
		insert(__nsh_hv2, ((__nsh_hw) => cond(__nsh_hw, () => {
			let __nsh_hl;
			return ((meta) => (() => {
				const __nsh_hv4 = element("text");
				prop(__nsh_hv4, "class", "text-[11px] tabular-nums text-muted");
				insert(__nsh_hv4, () => meta());
				return __nsh_hv4;
			})())(() => {
				const __nsh_hx = __nsh_hw();
				return __nsh_hx ? __nsh_hl = __nsh_hx : __nsh_hl;
			});
		}))(() => props.meta));
		append(__nsh_hv1, __nsh_hv2);
		insert(__nsh_hv1, () => props.actions);
		return __nsh_hv1;
	})();
}
function SettingsScreen() {
	const form = signal(cloneConfig(defaultAppConfig));
	const saved = signal(null);
	const maxAgeText = signal(String(defaultAppConfig.sync.maxAgeSecs));
	const mcpIdleText = signal(String(defaultAppConfig.mcp.idleExitSecs));
	const batchSizeText = signal(String(defaultAppConfig.embedding.batchSize));
	function applyConfigToForm(configValue) {
		form.set(configValue);
		maxAgeText.set(String(configValue.sync.maxAgeSecs));
		mcpIdleText.set(String(configValue.mcp.idleExitSecs));
		batchSizeText.set(String(configValue.embedding.batchSize));
	}
	const config = resource(async () => {
		const data = { config: await readAppConfig() };
		const currentForm = untracked(() => form());
		const currentSaved = untracked(() => saved());
		if (!(currentSaved ? !configsEqual(currentForm, currentSaved) : !configsEqual(currentForm, defaultAppConfig))) applyConfigToForm(data.config);
		saved.set(data.config);
		return data;
	});
	const system = resource(() => `settings-system:${threadRefreshVersion()}`, async () => getSystemInfo());
	const storage = resource(() => `settings-storage:${threadRefreshVersion()}`, async () => await storageStatus());
	const cloud = resource(() => `settings-cloud:${threadRefreshVersion()}`, async () => {
		const current = await getCloudStatus();
		cloudStatus.set(current);
		return { cloudStatus: current };
	});
	const cloudForm = signal({
		remote: "",
		credentialProfile: "",
		s3Region: "",
		s3Endpoint: "",
		includeAttachments: true
	});
	const cloudFormTouched = signal(false);
	const cloudImportPath = signal("");
	const cloudAction = signal(null);
	const cloudSetup = resource(() => `settings-cloud-setup:${threadRefreshVersion()}`, async () => {
		const data = await getCloudSetupStatus();
		if (!untracked(() => cloudFormTouched())) cloudForm.set({
			remote: data.remote ?? "",
			credentialProfile: data.credential_profile ?? "",
			s3Region: data.s3_region ?? "",
			s3Endpoint: data.s3_endpoint ?? "",
			includeAttachments: data.include_attachments
		});
		return data;
	});
	const credentialForm = signal({ ...DEFAULT_CREDENTIAL_FORM });
	const selectedProfile = computed(() => credentialProfileOrDefault(credentialForm().profile));
	const credentials = resource(selectedProfile, async (profile) => credentialStatus(profile));
	const effectiveProfile = computed(() => cloudSetup()?.credential_profile ?? system()?.cloudSettings.credentialProfile ?? null);
	const effectiveCredentials = resource(() => effectiveProfile(), async (profile) => credentialStatus(profile ?? "default"));
	const status = computed(() => cloud()?.cloudStatus ?? null);
	const remote = computed(() => cloudSetup()?.remote ?? status()?.remote ?? "");
	const s3 = computed(() => s3Target(remote()));
	const credentialSource = computed(() => credentialSourceText({
		isS3: s3().isS3,
		effectiveProfile: effectiveProfile(),
		effectiveLoading: effectiveCredentials.loading(),
		effectiveConfigured: effectiveCredentials()?.configured === true,
		hasAccessKey: system()?.s3.hasAccessKey === true,
		hasSecretKey: system()?.s3.hasSecretKey === true
	}));
	const dirty = computed(() => {
		const currentSaved = saved();
		return currentSaved ? !configsEqual(form(), currentSaved) : false;
	});
	const configStatus = computed(() => configStatusInfo({
		error: config.error() !== void 0,
		hasData: config() !== void 0,
		loading: config.loading(),
		dirty: dirty()
	}));
	const configErrorNoData = () => config.error() !== void 0 && config() === void 0;
	const credentialStatus$1 = computed(() => credentialStatusLabel({
		error: credentials.error() !== void 0,
		loading: credentials.loading(),
		configured: credentials()?.configured === true
	}));
	const scroller = signal(void 0);
	const sectionOffsets = signal({});
	const activeSection = signal("cloud");
	function recordSectionOffset(key, y) {
		if (sectionOffsets()[key] === y) return;
		sectionOffsets.update((map) => ({
			...map,
			[key]: y
		}));
	}
	function jumpToSection(key) {
		activeSection.set(key);
		const y = sectionOffsets()[key] ?? 0;
		scroller()?.scrollTo({
			y: Math.max(0, y - 56),
			animated: true
		});
	}
	const savePending = signal(false);
	const syncPending = signal(false);
	const saveCredPending = signal(false);
	const deleteCredPending = signal(false);
	const storagePending = signal(false);
	const confirmAction = signal(null);
	const confirmCopy = computed(() => confirmCopyFor(confirmAction() ?? "vacuum"));
	function updateForm(updater) {
		form.update(updater);
	}
	function setNumberText(kind, raw) {
		if (kind === "maxAge") {
			maxAgeText.set(raw);
			if (isValidIntegerText(raw, 0)) updateForm((current) => ({
				...current,
				sync: { maxAgeSecs: Number(raw.trim()) }
			}));
		} else if (kind === "mcpIdle") {
			mcpIdleText.set(raw);
			if (isValidIntegerText(raw, 0)) updateForm((current) => ({
				...current,
				mcp: { idleExitSecs: Number(raw.trim()) }
			}));
		} else {
			batchSizeText.set(raw);
			if (isValidIntegerText(raw, 1)) updateForm((current) => ({
				...current,
				embedding: {
					...current.embedding,
					batchSize: Number(raw.trim())
				}
			}));
		}
	}
	async function saveSettings() {
		if (savePending() || !dirty()) return;
		const submitted = form();
		savePending.set(true);
		try {
			const savedConfig = await writeAppConfig(submitted);
			saved.set(savedConfig);
			if (configsEqual(form(), submitted)) applyConfigToForm(savedConfig);
			config.mutate({ config: savedConfig });
			toast.success("Settings saved");
		} catch (error) {
			toast.error(errorTextOr(error, "Save failed"));
		} finally {
			savePending.set(false);
		}
	}
	async function runSync() {
		if (syncPending() || !status()) return;
		syncPending.set(true);
		try {
			await threadCall({
				op: "thread_sync",
				direction: "both"
			});
			toast.success("Sync complete");
			requestThreadRefresh();
		} catch (error) {
			toast.error(errorTextOr(error, "Sync failed"));
		} finally {
			syncPending.set(false);
		}
	}
	function updateCloudForm(updater) {
		cloudFormTouched.set(true);
		cloudForm.update(updater);
	}
	async function applyCloudForm() {
		if (cloudAction()) return;
		const input = cloudForm();
		if (!input.remote.trim()) {
			toast.info("Enter a cloud remote (file://path or s3://bucket/prefix)");
			return;
		}
		cloudAction.set("apply");
		try {
			const generatesKey = cloudSetup()?.key_configured !== true;
			const result = await applyCloudSetup({
				remote: input.remote,
				credentialProfile: input.credentialProfile,
				s3Region: input.s3Region,
				s3Endpoint: input.s3Endpoint,
				includeAttachments: input.includeAttachments,
				generateKeyIfMissing: generatesKey
			});
			cloudFormTouched.set(false);
			toast.success(generatesKey ? `Cloud initialized · library key generated (${result.key_fingerprint ?? ""})` : "Cloud connection saved");
			requestThreadRefresh();
			cloudSetup.refetch();
			cloud.refetch();
			system.refetch();
		} catch (error) {
			toast.error(errorTextOr(error, "Could not save cloud setup"));
		} finally {
			cloudAction.set(null);
		}
	}
	async function testCloudForm() {
		if (cloudAction()) return;
		const input = cloudForm();
		if (!input.remote.trim()) {
			toast.info("Enter a cloud remote first");
			return;
		}
		cloudAction.set("test");
		try {
			const probe = await testCloudConnection({
				remote: input.remote,
				credentialProfile: input.credentialProfile,
				s3Region: input.s3Region,
				s3Endpoint: input.s3Endpoint
			});
			toast.success(`Connection OK · ${probe.objects} object(s), ${formatBytes(probe.stored_bytes)}`);
		} catch (error) {
			toast.error(errorTextOr(error, "Cloud connection failed"));
		} finally {
			cloudAction.set(null);
		}
	}
	async function generateLibraryKey() {
		if (cloudAction()) return;
		cloudAction.set("generate");
		try {
			const result = await generateCloudLibraryKey();
			toast.success(`Library key generated · ${result.key_fingerprint ?? ""}`);
			requestThreadRefresh();
			cloudSetup.refetch();
		} catch (error) {
			toast.error(errorTextOr(error, "Could not generate library key"));
		} finally {
			cloudAction.set(null);
		}
	}
	async function importLibraryKey() {
		if (cloudAction()) return;
		const path = cloudImportPath().trim();
		if (!path) {
			toast.info("Enter the path to a 32-byte library key file");
			return;
		}
		cloudAction.set("import");
		try {
			const result = await importCloudLibraryKey(path);
			cloudImportPath.set("");
			toast.success(`Library key imported · ${result.key_fingerprint ?? ""}`);
			requestThreadRefresh();
			cloudSetup.refetch();
		} catch (error) {
			toast.error(errorTextOr(error, "Could not import library key"));
		} finally {
			cloudAction.set(null);
		}
	}
	async function saveCredentials() {
		const submitted = credentialForm();
		if (saveCredPending() || !submitted.accessKeyId.trim() || !submitted.secretAccessKey.trim()) return;
		saveCredPending.set(true);
		try {
			await saveCloudCredentials(submitted.profile, submitted.accessKeyId, submitted.secretAccessKey, submitted.sessionToken);
			toast.success("S3 credentials stored in the OS keychain");
			const current = credentialForm();
			if (current.profile === submitted.profile && current.accessKeyId === submitted.accessKeyId && current.secretAccessKey === submitted.secretAccessKey && current.sessionToken === submitted.sessionToken) credentialForm.set({
				...current,
				accessKeyId: "",
				secretAccessKey: "",
				sessionToken: ""
			});
			credentials.refetch();
			if (effectiveProfile()) effectiveCredentials.refetch();
		} catch (error) {
			toast.error(errorTextOr(error, "Could not save credentials"));
		} finally {
			saveCredPending.set(false);
		}
	}
	async function deleteCredentials() {
		if (deleteCredPending()) return;
		deleteCredPending.set(true);
		try {
			await deleteCloudCredentials(credentialForm().profile);
			toast.success("S3 credentials removed");
			credentials.refetch();
			if (effectiveProfile()) effectiveCredentials.refetch();
		} catch (error) {
			toast.error(errorTextOr(error, "Could not delete credentials"));
		} finally {
			deleteCredPending.set(false);
		}
	}
	async function runStorageAction(action) {
		if (storagePending()) return;
		storagePending.set(true);
		try {
			await storageAction(action);
			toast.success("Storage action complete");
			storage.refetch();
			system.refetch();
		} catch (error) {
			toast.error(errorTextOr(error, "Storage action failed"));
		} finally {
			storagePending.set(false);
			confirmAction.set(null);
		}
	}
	const remoteValue = () => {
		if (cloud.loading() && cloud() === void 0) return "checking…";
		if (cloud.error() !== void 0) return "unavailable";
		return status()?.remote ?? "not configured";
	};
	return [(() => {
		const __nsh_hv5 = element("view");
		prop(__nsh_hv5, "testID", "settings-screen");
		prop(__nsh_hv5, "class", "flex min-h-0 min-w-0 flex-1 flex-col-reverse bg-background lg:flex-row");
		const __nsh_hv6 = element("scroll");
		ref(scroller, __nsh_hv6, "scroller");
		prop(__nsh_hv6, "class", "min-h-0 flex-1");
		prop(__nsh_hv6, "contentClass", "grow");
		const __nsh_hv7 = element("view");
		prop(__nsh_hv7, "class", "mx-auto w-full max-w-[1040px]");
		const __nsh_hv8 = element("view");
		prop(__nsh_hv8, "class", "min-w-0");
		const __nsh_hv9 = element("view");
		prop(__nsh_hv9, "class", "sticky top-0 z-20 flex-row flex-wrap items-center justify-between gap-2 border-b border-rule bg-background px-4 py-2.5 sm:px-5");
		const __nsh_hv10 = element("text");
		prop(__nsh_hv10, "role", "status");
		bindProp(__nsh_hv10, "class", () => cn("text-[12px]", configStatus().className));
		insert(__nsh_hv10, () => configStatus().text);
		const __nsh_hv11 = element("view");
		prop(__nsh_hv11, "class", "flex-row items-center gap-2");
		insert(__nsh_hv11, [cond(() => configErrorNoData(), () => component(Button$1, {
			size: "sm",
			variant: "outline",
			get onPress() {
				return config.refetch;
			},
			get children() {
				return clone(__nsh_ht0);
			}
		})), component(Button$1, {
			size: "sm",
			variant: "primary",
			get disabled() {
				return !dirty() || savePending();
			},
			get busy() {
				return savePending();
			},
			onPress: () => {
				saveSettings();
			},
			testID: "settings-save",
			get children() {
				return (() => {
					const __nsh_hv12 = element("text");
					prop(__nsh_hv12, "class", "text-[13px] font-medium");
					insert(__nsh_hv12, () => savePending() ? "Saving…" : "Save settings");
					return __nsh_hv12;
				})();
			}
		})]);
		append(__nsh_hv9, __nsh_hv10);
		append(__nsh_hv9, __nsh_hv11);
		const __nsh_hv13 = element("view");
		const __nsh_hv14 = element("view");
		prop(__nsh_hv14, "class", SECTION_CLASS);
		prop(__nsh_hv14, "onLayout", ({ bounds }) => recordSectionOffset("cloud", bounds.origin.y));
		const __nsh_hv15 = element("view");
		prop(__nsh_hv15, "class", "gap-4");
		const __nsh_hv16 = element("view");
		insert(__nsh_hv16, [
			component(DetailRow, {
				label: "Remote",
				get value() {
					return remoteValue();
				}
			}),
			component(DetailRow, {
				label: "Backend",
				get value() {
					return s3().isS3 ? "S3-compatible" : remote() ? "Local folder" : "not configured";
				}
			}),
			component(DetailRow, {
				label: "Generation",
				get value() {
					return status() ? `#${status()?.generation}` : "—";
				}
			}),
			component(DetailRow, {
				label: "Device",
				get value() {
					return cloudSetup()?.device_id ?? status()?.deviceId ?? "—";
				}
			}),
			component(DetailRow, {
				label: "Config",
				get value() {
					return cloudSetup()?.config_path ?? system()?.cloudConfigPath ?? "—";
				}
			}),
			component(DetailRow, {
				label: "Credentials",
				get value() {
					return credentialSource();
				}
			})
		]);
		const __nsh_hv17 = element("view");
		prop(__nsh_hv17, "class", "gap-1");
		const __nsh_hv18 = clone(__nsh_ht1);
		append(__nsh_hv17, __nsh_hv18);
		insert(__nsh_hv17, [
			component(FieldRow, {
				label: "Remote",
				help: "file://path or s3://bucket/prefix",
				get children() {
					return component(TextInput, {
						get value() {
							return cloudForm().remote;
						},
						onChange: (value) => updateCloudForm((current) => ({
							...current,
							remote: value
						})),
						placeholder: "s3://bucket/prefix or file:///path",
						accessibilityLabel: "Cloud remote",
						testID: "cloud-remote"
					});
				}
			}),
			component(FieldRow, {
				label: "Credential profile",
				help: "OS keychain profile for S3 credentials; leave blank to use the environment.",
				get children() {
					return component(TextInput, {
						get value() {
							return cloudForm().credentialProfile;
						},
						onChange: (value) => updateCloudForm((current) => ({
							...current,
							credentialProfile: value
						})),
						placeholder: "default",
						accessibilityLabel: "Credential profile",
						testID: "cloud-credential-profile",
						class: "w-48"
					});
				}
			}),
			component(FieldRow, {
				label: "S3 region",
				help: "S3-compatible remotes only.",
				get children() {
					return component(TextInput, {
						get value() {
							return cloudForm().s3Region;
						},
						onChange: (value) => updateCloudForm((current) => ({
							...current,
							s3Region: value
						})),
						placeholder: "auto",
						accessibilityLabel: "S3 region",
						testID: "cloud-s3-region",
						class: "w-48"
					});
				}
			}),
			component(FieldRow, {
				label: "S3 endpoint",
				help: "S3-compatible remotes only.",
				get children() {
					return component(TextInput, {
						get value() {
							return cloudForm().s3Endpoint;
						},
						onChange: (value) => updateCloudForm((current) => ({
							...current,
							s3Endpoint: value
						})),
						placeholder: "AWS default",
						accessibilityLabel: "S3 endpoint",
						testID: "cloud-s3-endpoint"
					});
				}
			}),
			component(FieldRow, {
				label: "Attachments",
				help: "Include image and attachment payloads in the encrypted cloud copy and device snapshots.",
				get children() {
					return component(CheckRow, {
						get checked() {
							return cloudForm().includeAttachments;
						},
						onChange: (checked) => updateCloudForm((current) => ({
							...current,
							includeAttachments: checked
						})),
						label: "Include attachments",
						get text() {
							return cloudForm().includeAttachments ? "Enabled" : "Disabled";
						},
						testID: "cloud-include-attachments"
					});
				}
			})
		]);
		const __nsh_hv19 = element("view");
		prop(__nsh_hv19, "class", "flex-row flex-wrap gap-2");
		insert(__nsh_hv19, [
			component(Button$1, {
				size: "sm",
				variant: "primary",
				get disabled() {
					return cloudAction() !== null;
				},
				get busy() {
					return cloudAction() === "apply";
				},
				onPress: () => {
					applyCloudForm();
				},
				testID: "cloud-apply",
				get children() {
					return (() => {
						const __nsh_hv20 = element("text");
						prop(__nsh_hv20, "class", "text-[13px] font-medium");
						insert(__nsh_hv20, () => cloudAction() === "apply" ? "Saving…" : "Save & connect");
						return __nsh_hv20;
					})();
				}
			}),
			component(Button$1, {
				size: "sm",
				variant: "outline",
				get disabled() {
					return cloudAction() !== null;
				},
				get busy() {
					return cloudAction() === "test";
				},
				onPress: () => {
					testCloudForm();
				},
				testID: "cloud-test",
				get children() {
					return clone(__nsh_ht2);
				}
			}),
			component(Button$1, {
				size: "sm",
				variant: "outline",
				get disabled() {
					return syncPending() || !status();
				},
				onPress: () => {
					runSync();
				},
				get children() {
					return [component(Icon, {
						name: "RefreshCw",
						size: 13,
						tone: "ink",
						get class() {
							return syncPending() ? "animate-spin" : void 0;
						}
					}), clone(__nsh_ht3)];
				}
			}),
			component(Button$1, {
				size: "sm",
				variant: "outline",
				onPress: () => navigate({ name: "replica" }),
				get children() {
					return clone(__nsh_ht4);
				}
			})
		]);
		const __nsh_hv21 = element("view");
		prop(__nsh_hv21, "class", "gap-1");
		const __nsh_hv22 = clone(__nsh_ht5);
		const __nsh_hv23 = element("view");
		insert(__nsh_hv23, [component(DetailRow, {
			label: "Key",
			get value() {
				return cloudSetup()?.key_configured ? `configured · ${cloudSetup()?.key_fingerprint ?? ""}` : "not configured";
			}
		}), component(DetailRow, {
			label: "Key file",
			get value() {
				return cloudSetup()?.key_file ?? "—";
			}
		})]);
		const __nsh_hv24 = clone(__nsh_ht6);
		const __nsh_hv25 = element("view");
		prop(__nsh_hv25, "class", "flex-row flex-wrap items-center gap-2");
		insert(__nsh_hv25, [
			component(Button$1, {
				size: "sm",
				variant: "outline",
				get disabled() {
					return cloudAction() !== null || cloudSetup()?.key_configured === true;
				},
				get busy() {
					return cloudAction() === "generate";
				},
				onPress: () => {
					generateLibraryKey();
				},
				testID: "cloud-key-generate",
				get children() {
					return clone(__nsh_ht7);
				}
			}),
			component(TextInput, {
				get value() {
					return cloudImportPath();
				},
				get onChange() {
					return cloudImportPath.set;
				},
				placeholder: "path to existing key file",
				accessibilityLabel: "Library key file path",
				testID: "cloud-key-import-path",
				class: "min-w-0 flex-1"
			}),
			component(Button$1, {
				size: "sm",
				variant: "outline",
				get disabled() {
					return cloudAction() !== null || cloudSetup()?.key_configured === true || !cloudImportPath().trim();
				},
				get busy() {
					return cloudAction() === "import";
				},
				onPress: () => {
					importLibraryKey();
				},
				testID: "cloud-key-import",
				get children() {
					return clone(__nsh_ht8);
				}
			})
		]);
		append(__nsh_hv21, __nsh_hv22);
		append(__nsh_hv21, __nsh_hv23);
		append(__nsh_hv21, __nsh_hv24);
		append(__nsh_hv21, __nsh_hv25);
		append(__nsh_hv15, __nsh_hv16);
		append(__nsh_hv15, __nsh_hv17);
		append(__nsh_hv15, __nsh_hv19);
		append(__nsh_hv15, __nsh_hv21);
		insert(__nsh_hv15, component(SectionHeading, {
			icon: "Cloud",
			title: "Cloud & sync"
		}), __nsh_hv16);
		append(__nsh_hv14, __nsh_hv15);
		const __nsh_hv26 = element("view");
		prop(__nsh_hv26, "class", SECTION_CLASS);
		const __nsh_hv27 = element("view");
		prop(__nsh_hv27, "class", "gap-3");
		const __nsh_hv28 = clone(__nsh_ht9);
		const __nsh_hv29 = element("view");
		insert(__nsh_hv29, [
			component(FieldRow, {
				label: "Profile",
				get children() {
					return component(TextInput, {
						get value() {
							return credentialForm().profile;
						},
						onChange: (value) => credentialForm.update((current) => ({
							...current,
							profile: value
						})),
						get disabled() {
							return saveCredPending();
						},
						accessibilityLabel: "Profile",
						testID: "credential-profile",
						class: "w-40"
					});
				}
			}),
			component(FieldRow, {
				label: "Access key",
				get children() {
					return component(TextInput, {
						get value() {
							return credentialForm().accessKeyId;
						},
						onChange: (value) => credentialForm.update((current) => ({
							...current,
							accessKeyId: value
						})),
						get disabled() {
							return saveCredPending();
						},
						accessibilityLabel: "Access key",
						testID: "credential-access-key"
					});
				}
			}),
			component(FieldRow, {
				label: "Secret key",
				get children() {
					return component(MaskedInput, {
						get value() {
							return credentialForm().secretAccessKey;
						},
						onChange: (value) => credentialForm.update((current) => ({
							...current,
							secretAccessKey: value
						})),
						get disabled() {
							return saveCredPending();
						},
						accessibilityLabel: "Secret key",
						testID: "credential-secret-key"
					});
				}
			}),
			component(FieldRow, {
				label: "Session token",
				get children() {
					return component(TextInput, {
						get value() {
							return credentialForm().sessionToken;
						},
						onChange: (value) => credentialForm.update((current) => ({
							...current,
							sessionToken: value
						})),
						get disabled() {
							return saveCredPending();
						},
						placeholder: "optional",
						accessibilityLabel: "Session token",
						testID: "credential-session-token"
					});
				}
			})
		]);
		const __nsh_hv30 = element("view");
		prop(__nsh_hv30, "class", "flex-row flex-wrap items-center gap-2");
		const __nsh_hv32 = element("text");
		prop(__nsh_hv32, "class", "font-mono text-[11px] text-muted");
		insert(__nsh_hv32, () => credentialStatus$1());
		append(__nsh_hv30, __nsh_hv32);
		insert(__nsh_hv30, [component(Button$1, {
			size: "sm",
			variant: "primary",
			get disabled() {
				return saveCredPending() || !credentialForm().accessKeyId.trim() || !credentialForm().secretAccessKey.trim();
			},
			get busy() {
				return saveCredPending();
			},
			onPress: () => {
				saveCredentials();
			},
			testID: "credentials-save",
			get children() {
				return (() => {
					const __nsh_hv31 = element("text");
					prop(__nsh_hv31, "class", "text-[13px] font-medium");
					insert(__nsh_hv31, () => saveCredPending() ? "Saving…" : "Save credentials");
					return __nsh_hv31;
				})();
			}
		}), component(Button$1, {
			size: "sm",
			variant: "danger-outline",
			get disabled() {
				return deleteCredPending() || credentials()?.configured !== true;
			},
			onPress: () => {
				deleteCredentials();
			},
			testID: "credentials-delete",
			get children() {
				return [component(Icon, {
					name: "Trash2",
					size: 13,
					tone: "danger"
				}), clone(__nsh_ht10)];
			}
		})], __nsh_hv32);
		append(__nsh_hv27, __nsh_hv28);
		append(__nsh_hv27, __nsh_hv29);
		append(__nsh_hv27, __nsh_hv30);
		insert(__nsh_hv27, component(SectionHeading, {
			icon: "KeyRound",
			title: "S3 credentials"
		}), __nsh_hv28);
		append(__nsh_hv26, __nsh_hv27);
		const __nsh_hv33 = element("view");
		prop(__nsh_hv33, "class", SECTION_CLASS);
		prop(__nsh_hv33, "onLayout", ({ bounds }) => recordSectionOffset("capture", bounds.origin.y));
		const __nsh_hv34 = element("view");
		prop(__nsh_hv34, "class", "gap-1");
		const __nsh_hv35 = element("view");
		prop(__nsh_hv35, "class", "mt-2");
		insert(__nsh_hv35, [component(FieldRow, {
			label: "Terminal capture",
			help: "Routes shell sessions through the pty proxy so commands are recorded. Restart the shell after changing.",
			get children() {
				return component(CheckRow, {
					get checked() {
						return form().ptyProxy.enabled;
					},
					onChange: (checked) => updateForm((current) => ({
						...current,
						ptyProxy: { enabled: checked }
					})),
					label: "Terminal capture",
					get text() {
						return form().ptyProxy.enabled ? "Enabled" : "Disabled";
					},
					testID: "settings-capture"
				});
			}
		}), component(FieldRow, {
			label: "Max age",
			help: "Seconds a source sync stays fresh, so rapid successive searches skip re-scanning.",
			get children() {
				return component(TextInput, {
					get value() {
						return maxAgeText();
					},
					onChange: (value) => setNumberText("maxAge", value),
					accessibilityLabel: "Max age",
					testID: "settings-max-age",
					class: "w-28"
				});
			}
		})]);
		append(__nsh_hv34, __nsh_hv35);
		insert(__nsh_hv34, component(SectionHeading, {
			icon: "Terminal",
			title: "Capture & sync"
		}), __nsh_hv35);
		append(__nsh_hv33, __nsh_hv34);
		const __nsh_hv36 = element("view");
		prop(__nsh_hv36, "class", SECTION_CLASS);
		prop(__nsh_hv36, "onLayout", ({ bounds }) => recordSectionOffset("editor", bounds.origin.y));
		const __nsh_hv37 = element("view");
		prop(__nsh_hv37, "class", "gap-1");
		const __nsh_hv38 = element("view");
		prop(__nsh_hv38, "class", "mt-2");
		insert(__nsh_hv38, [
			component(FieldRow, {
				label: "Editor",
				help: "Editor command used when opening files; leave blank to auto-detect.",
				get children() {
					return component(TextInput, {
						get value() {
							return form().editor.command;
						},
						onChange: (value) => updateForm((current) => ({
							...current,
							editor: { command: value }
						})),
						placeholder: "auto-detect",
						accessibilityLabel: "Editor",
						testID: "settings-editor"
					});
				}
			}),
			component(FieldRow, {
				label: "Hotkey",
				get children() {
					return component(TextInput, {
						get value() {
							return form().hotkey.chord;
						},
						onChange: (value) => updateForm((current) => ({
							...current,
							hotkey: { chord: value }
						})),
						accessibilityLabel: "Hotkey",
						testID: "settings-hotkey",
						class: "w-48"
					});
				}
			}),
			component(FieldRow, {
				label: "TUI theme",
				get children() {
					return component(Select$1, {
						get value() {
							return form().theme.mode;
						},
						options: THEME_OPTIONS,
						onChange: (value) => {
							const mode = value === "dark" || value === "light" ? value : "auto";
							updateForm((current) => ({
								...current,
								theme: { mode }
							}));
						},
						accessibilityLabel: "TUI theme",
						testID: "settings-theme",
						class: "w-32"
					});
				}
			})
		]);
		append(__nsh_hv37, __nsh_hv38);
		insert(__nsh_hv37, component(SectionHeading, {
			icon: "Keyboard",
			title: "Editor & hotkey"
		}), __nsh_hv38);
		append(__nsh_hv36, __nsh_hv37);
		const __nsh_hv39 = element("view");
		prop(__nsh_hv39, "class", SECTION_CLASS);
		prop(__nsh_hv39, "onLayout", ({ bounds }) => recordSectionOffset("mcp", bounds.origin.y));
		const __nsh_hv40 = element("view");
		prop(__nsh_hv40, "class", "gap-1");
		const __nsh_hv41 = element("view");
		prop(__nsh_hv41, "class", "mt-2");
		insert(__nsh_hv41, [
			component(FieldRow, {
				label: "MCP idle",
				help: "Seconds without activity before the MCP server exits.",
				get children() {
					return component(TextInput, {
						get value() {
							return mcpIdleText();
						},
						onChange: (value) => setNumberText("mcpIdle", value),
						accessibilityLabel: "MCP idle",
						testID: "settings-mcp-idle",
						class: "w-28"
					});
				}
			}),
			component(FieldRow, {
				label: "Endpoint",
				get children() {
					return component(TextInput, {
						get value() {
							return form().embedding.endpoint;
						},
						onChange: (value) => updateForm((current) => ({
							...current,
							embedding: {
								...current.embedding,
								endpoint: value
							}
						})),
						placeholder: "OpenAI-compatible /embeddings endpoint",
						accessibilityLabel: "Endpoint",
						testID: "settings-embedding-endpoint"
					});
				}
			}),
			component(FieldRow, {
				label: "Model",
				get children() {
					return component(TextInput, {
						get value() {
							return form().embedding.model;
						},
						onChange: (value) => updateForm((current) => ({
							...current,
							embedding: {
								...current.embedding,
								model: value
							}
						})),
						accessibilityLabel: "Model",
						testID: "settings-embedding-model"
					});
				}
			}),
			component(FieldRow, {
				label: "Key env",
				help: "Environment variable that holds the embeddings API key.",
				get children() {
					return component(TextInput, {
						get value() {
							return form().embedding.apiKeyEnv;
						},
						onChange: (value) => updateForm((current) => ({
							...current,
							embedding: {
								...current.embedding,
								apiKeyEnv: value
							}
						})),
						accessibilityLabel: "Key env",
						testID: "settings-embedding-key-env"
					});
				}
			}),
			component(FieldRow, {
				label: "Batch",
				get children() {
					return component(TextInput, {
						get value() {
							return batchSizeText();
						},
						onChange: (value) => setNumberText("batch", value),
						accessibilityLabel: "Batch",
						testID: "settings-embedding-batch",
						class: "w-28"
					});
				}
			})
		]);
		append(__nsh_hv40, __nsh_hv41);
		insert(__nsh_hv40, component(SectionHeading, {
			icon: "Cpu",
			title: "MCP & embedding"
		}), __nsh_hv41);
		append(__nsh_hv39, __nsh_hv40);
		const __nsh_hv42 = element("view");
		prop(__nsh_hv42, "class", SECTION_CLASS);
		prop(__nsh_hv42, "onLayout", ({ bounds }) => recordSectionOffset("diagnostics", bounds.origin.y));
		const __nsh_hv43 = element("view");
		prop(__nsh_hv43, "class", "gap-3");
		const __nsh_hv45 = element("view");
		prop(__nsh_hv45, "class", "flex-row flex-wrap items-center gap-2");
		insert(__nsh_hv45, [component(Button$1, {
			size: "sm",
			variant: "outline",
			get disabled() {
				return storagePending();
			},
			onPress: () => confirmAction.set("vacuum"),
			testID: "storage-vacuum",
			get children() {
				return clone(__nsh_ht11);
			}
		}), component(Button$1, {
			size: "sm",
			variant: "outline",
			get disabled() {
				return storagePending();
			},
			onPress: () => confirmAction.set("prune-cache"),
			testID: "storage-prune",
			get children() {
				return [component(Icon, {
					name: "Trash2",
					size: 13,
					tone: "ink"
				}), clone(__nsh_ht12)];
			}
		})]);
		append(__nsh_hv43, __nsh_hv45);
		insert(__nsh_hv43, [component(SectionHeading, {
			icon: "Database",
			title: "Local archive",
			get meta() {
				return system() ? formatBytes(system()?.archiveBytes ?? 0) : void 0;
			}
		}), cond(() => system.loading() && system() === void 0, () => component(LoadingRows, {}), () => (() => {
			const __nsh_hv44 = element("view");
			insert(__nsh_hv44, [
				component(DetailRow, {
					label: "Archive",
					get value() {
						return system()?.archiveDb ?? "—";
					}
				}),
				component(DetailRow, {
					label: "Home",
					get value() {
						return system()?.home ?? "—";
					}
				}),
				component(DetailRow, {
					label: "Size",
					get value() {
						return system() ? formatBytes(system()?.archiveBytes ?? 0) : "—";
					}
				}),
				component(DetailRow, {
					label: "Records",
					get value() {
						return system() ? String(system()?.stats.records ?? 0) : "—";
					}
				}),
				component(DetailRow, {
					label: "Workspaces",
					get value() {
						return system() ? String(system()?.stats.workspaces ?? 0) : "—";
					}
				}),
				component(DetailRow, {
					label: "Reclaimable",
					get value() {
						return storage() ? formatBytes(storage()?.storage.reclaimable_bytes ?? 0) : "—";
					}
				})
			]);
			return __nsh_hv44;
		})())], __nsh_hv45);
		append(__nsh_hv42, __nsh_hv43);
		append(__nsh_hv13, __nsh_hv14);
		append(__nsh_hv13, __nsh_hv26);
		append(__nsh_hv13, __nsh_hv33);
		append(__nsh_hv13, __nsh_hv36);
		append(__nsh_hv13, __nsh_hv39);
		append(__nsh_hv13, __nsh_hv42);
		append(__nsh_hv8, __nsh_hv9);
		append(__nsh_hv8, __nsh_hv13);
		append(__nsh_hv7, __nsh_hv8);
		append(__nsh_hv6, __nsh_hv7);
		const __nsh_hv46 = element("view");
		prop(__nsh_hv46, "testID", "settings-nav");
		prop(__nsh_hv46, "class", "shrink-0 border-t border-rule bg-background lg:w-[200px] lg:border-l lg:border-t-0");
		const __nsh_hv47 = element("view");
		prop(__nsh_hv47, "role", "navigation");
		prop(__nsh_hv47, "accessibilityLabel", "Settings sections");
		prop(__nsh_hv47, "class", "flex-row flex-wrap gap-0.5 p-2 lg:flex-col");
		insert(__nsh_hv47, each(() => SETTINGS_SECTIONS, (item) => (() => {
			const __nsh_hv48 = element("view");
			prop(__nsh_hv48, "role", "button");
			bindProp(__nsh_hv48, "accessibilityLabel", () => item().label);
			bindProp(__nsh_hv48, "accessibilityState", () => ({ selected: activeSection() === item().key }));
			prop(__nsh_hv48, "onPress", () => jumpToSection(item().key));
			bindProp(__nsh_hv48, "class", () => cn("h-8 shrink-0 flex-row items-center whitespace-nowrap rounded-md px-2.5 transition-colors active:opacity-80", activeSection() === item().key ? "bg-selection text-ink" : "text-muted hover:bg-surface hover:text-ink"));
			const __nsh_hv49 = element("text");
			prop(__nsh_hv49, "class", "text-[13px]");
			insert(__nsh_hv49, () => item().label);
			append(__nsh_hv48, __nsh_hv49);
			return __nsh_hv48;
		})(), (item) => item.key));
		append(__nsh_hv46, __nsh_hv47);
		append(__nsh_hv5, __nsh_hv6);
		append(__nsh_hv5, __nsh_hv46);
		return __nsh_hv5;
	})(), component(ConfirmDialog, {
		get open() {
			return confirmAction() !== null;
		},
		onOpenChange: (open) => {
			if (!open && storagePending()) return;
			if (!open) confirmAction.set(null);
		},
		get title() {
			return confirmCopy().title;
		},
		get description() {
			return confirmCopy().description;
		},
		get confirmLabel() {
			return confirmCopy().confirmLabel;
		},
		pendingLabel: "Working…",
		get destructive() {
			return confirmCopy().destructive;
		},
		get pending() {
			return storagePending();
		},
		onConfirm: () => {
			const action = confirmAction();
			if (action) runStorageAction(action);
		}
	})];
}

//#endregion
//#region src/app/shell.tsx
const MOBILE_ITEMS = [
	{
		key: "home",
		label: "Work",
		icon: "Focus"
	},
	{
		key: "inbox",
		label: "Inbox",
		icon: "Activity"
	},
	{
		key: "threads",
		label: "History",
		icon: "History"
	},
	{
		key: "settings",
		label: "Settings",
		icon: "Settings"
	}
];
function MobileNav() {
	return (() => {
		const __nsh_hv0 = element("view");
		prop(__nsh_hv0, "class", "h-12 shrink-0 flex-row items-center gap-1 border-t border-rule bg-sidebar px-2");
		prop(__nsh_hv0, "accessibilityLabel", "Primary navigation");
		prop(__nsh_hv0, "role", "navigation");
		prop(__nsh_hv0, "testID", "mobile-nav");
		insert(__nsh_hv0, each(() => MOBILE_ITEMS, (item) => (() => {
			const __nsh_hv1 = element("view");
			bindProp(__nsh_hv1, "testID", () => `mobile-nav-${item().key}`);
			prop(__nsh_hv1, "role", "button");
			bindProp(__nsh_hv1, "accessibilityLabel", () => item().label);
			bindProp(__nsh_hv1, "accessibilityState", () => ({ selected: activeNav(route()) === item().key }));
			prop(__nsh_hv1, "onPress", () => item().key === "inbox" ? navigate({ name: "inbox" }) : navigate(navTarget(item().key)));
			bindProp(__nsh_hv1, "class", () => cn("h-10 flex-1 flex-row items-center justify-center gap-1.5 rounded-md active:opacity-70", activeNav(route()) === item().key ? "bg-selection text-ink" : "text-muted"));
			const __nsh_hv2 = element("text");
			bindProp(__nsh_hv2, "class", () => cn("text-[11px] font-medium", activeNav(route()) === item().key ? "text-ink" : "text-muted"));
			insert(__nsh_hv2, () => item().label);
			append(__nsh_hv1, __nsh_hv2);
			insert(__nsh_hv1, component(Icon, {
				get name() {
					return item().icon;
				},
				size: 16,
				get tone() {
					return activeNav(route()) === item().key ? "ink" : "muted";
				}
			}), __nsh_hv2);
			return __nsh_hv1;
		})(), (item) => item.key));
		return __nsh_hv0;
	})();
}
function ScreenRouter() {
	const screen = () => {
		const current = route();
		if (current.name === "home") return component(WorkHome, {});
		if (current.name === "settings") return (() => {
			const __nsh_hv3 = element("view");
			prop(__nsh_hv3, "class", "flex-1 min-h-0 min-w-0 flex-col bg-background");
			prop(__nsh_hv3, "testID", "settings-route");
			const __nsh_hv4 = element("view");
			prop(__nsh_hv4, "class", "flex-1 min-h-0 min-w-0");
			insert(__nsh_hv4, component(SettingsScreen, {}));
			append(__nsh_hv3, __nsh_hv4);
			insert(__nsh_hv3, component(RouteToolbar, {
				get title() {
					return routeTitle(current);
				},
				get subtitle() {
					return syncSummary();
				}
			}), __nsh_hv4);
			return __nsh_hv3;
		})();
		if (current.name === "terminal") return component(TerminalHistoryScreen, {});
		if (current.name === "inbox" || current.name === "tasks") return component(AttentionScreen, {});
		return component(ThreadsScreen, {});
	};
	return (() => {
		const __nsh_hv5 = element("view");
		prop(__nsh_hv5, "class", "flex-1 min-h-0 min-w-0 flex-col bg-background");
		insert(__nsh_hv5, () => screen());
		return __nsh_hv5;
	})();
}
/** Native attention shell: persistent work navigator, foreground Surface, quiet polling. */
function AppShell() {
	effect(() => {
		const thread = currentThreadId();
		let closed = false;
		let timer;
		async function tick() {
			await refreshDesk();
			if (!closed) {
				const busy = desk().activities.some((activity) => activity.thread === thread && activity.state === "running");
				timer = setTimeout(() => {
					tick();
				}, busy ? 750 : 2300);
			}
		}
		tick();
		return () => {
			closed = true;
			if (timer !== void 0) clearTimeout(timer);
		};
	});
	resource(async () => {
		await Promise.all([refreshCloudStatus(), refreshWorkspaceFacets()]);
		return true;
	});
	resource(() => threadRefreshVersion(), async () => {
		await refreshWorkspaceFacets();
		return true;
	});
	effect(() => {
		Menu.setApplicationMenu(applicationMenuItems());
	});
	effect(() => {
		return keymap.bind(APP_SHORTCUTS);
	});
	const wide = () => windowSize().width >= 900;
	return (() => {
		const __nsh_hv6 = element("view");
		prop(__nsh_hv6, "class", "flex-1 min-h-0 min-w-0 bg-background");
		prop(__nsh_hv6, "testID", "app-shell");
		const __nsh_hv7 = element("view");
		bindProp(__nsh_hv7, "class", () => cn("flex-1 min-h-0 min-w-0", wide() ? "flex-row" : "flex-col"));
		insert(__nsh_hv7, [cond(() => wide(), () => component(ResizablePanelGroup, {
			axis: "horizontal",
			class: "flex-1 min-h-0 min-w-0",
			handleClass: "bg-rule",
			handleThumbClass: "h-5 w-[3px] rounded-full bg-muted opacity-0 group-hover:opacity-40 transition",
			handleAccessibilityLabel: "Resize navigator",
			get children() {
				return [component(ResizablePanel, {
					get size() {
						return sidebarWidth();
					},
					minSize: 200,
					maxSize: 360,
					fixed: true,
					get visible() {
						return sidebarOpen() && !focusMode();
					},
					onResize: ({ size }) => sidebarWidth.set(size),
					get children() {
						return component(WorkSidebar, {});
					}
				}), component(ResizablePanel, {
					minSize: 520,
					get children() {
						return component(ScreenRouter, {});
					}
				})];
			}
		})), cond(() => !wide(), () => [component(ScreenRouter, {}), cond(() => !focusMode(), () => component(MobileNav, {}))])]);
		append(__nsh_hv6, __nsh_hv7);
		insert(__nsh_hv6, [
			component(ThreadSelectionBar, {}),
			component(ToastHost, {}),
			component(CommandPalette, {})
		]);
		return __nsh_hv6;
	})();
}

//#endregion
//#region App.tsx
function App() {
	return component(Window, {
		id: "main",
		title: "sivtr",
		get children() {
			return component(AppShell, {});
		}
	});
}
mount(() => component(App, {}));

//#endregion