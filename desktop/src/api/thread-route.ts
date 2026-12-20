import { jsonResponse } from "./http";
import {
  RequestBodyTooLargeError,
  mutationRejection,
  readJsonObject,
  type JsonObject,
} from "./api-request";
import { threadRequest } from "../lib/daemon";

/**
 * Thread model endpoint for the native desktop console. Every request is
 * validated and rebuilt from allowlisted fields; cloud URL/key overrides,
 * arbitrary file paths and unknown fields are never forwarded. Binding is
 * node-local metadata only; ACP execution requires an explicit streaming
 * continuation start with node target, absolute cwd, consent and an argv
 * command (`thread_continue_stream_start`), and is polled via
 * `thread_stream_poll`.
 */
const THREAD_OPS = [
  "space_list",
  "space_set_policy",
  "space_create_team",
  "thread_list",
  "thread_show",
  "thread_versions",
  "thread_resolve",
  "thread_search",
  "thread_create",
  "thread_new",
  "thread_import",
  "thread_append",
  "thread_fork",
  "thread_merge",
  "thread_cherry_pick",
  "thread_compose",
  "thread_split",
  "thread_edit",
  "thread_mask",
  "thread_replace",
  "thread_exclude",
  "thread_reorder",
  "thread_undo",
  "thread_restore",
  "thread_label",
  "thread_update",
  "thread_archive",
  "thread_delete",
  "thread_share",
  "thread_sync",
  "thread_bind",
  "thread_unbind",
  "thread_continue_plan",
  "thread_continue_stream_start",
  "thread_continue_stream_cancel",
  "thread_stream_poll",
  "thread_migrate",
] as const;
type ThreadOp = (typeof THREAD_OPS)[number];

const FIELDS: Record<ThreadOp, readonly string[]> = {
  space_list: [],
  space_set_policy: ["space", "policy"],
  space_create_team: ["group", "name"],
  thread_list: [
    "space",
    "query",
    "origin",
    "workspaces",
    "bound",
    "offset",
    "limit",
    "include_archived",
    "include_deleted",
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
    "include_items",
  ],
  thread_versions: ["thread", "ref"],
  thread_resolve: ["ref"],
  thread_search: ["query", "provider", "space", "thread", "source_kind", "offset", "limit"],
  thread_create: ["source", "title", "text", "response", "space", "labels", "tags", "policy", "cwd"],
  thread_new: ["source", "title", "text", "response", "space", "labels", "tags", "policy", "cwd"],
  thread_import: ["source", "title"],
  thread_append: ["thread", "ref", "expected", "text", "response", "message", "provider", "session_id"],
  thread_fork: ["thread", "ref", "version", "title", "space", "labels", "tags", "policy"],
  thread_merge: ["thread", "base", "expected", "message", "sources"],
  thread_cherry_pick: ["thread", "base", "expected", "message", "sources"],
  thread_compose: ["sources", "title", "space", "message", "labels", "tags", "policy"],
  thread_split: ["thread", "ref", "version", "turns", "title", "message", "labels"],
  thread_edit: [
    "thread",
    "ref",
    "expected",
    "version",
    "turn",
    "turn_id",
    "position",
    "edits",
    "action",
    "index",
    "path",
    "value",
    "message",
  ],
  thread_mask: [
    "thread",
    "ref",
    "expected",
    "version",
    "turn",
    "turn_id",
    "position",
    "index",
    "path",
    "value",
    "message",
  ],
  thread_replace: [
    "thread",
    "ref",
    "expected",
    "version",
    "turn",
    "turn_id",
    "position",
    "index",
    "path",
    "value",
    "message",
  ],
  thread_exclude: ["thread", "ref", "expected", "turns", "message", "version"],
  thread_reorder: ["thread", "ref", "expected", "turns", "order", "message", "version"],
  thread_undo: ["thread", "ref", "expected"],
  thread_restore: ["thread", "ref", "version", "expected"],
  thread_label: ["thread", "ref", "version", "label", "remove"],
  thread_update: ["thread", "ref", "title", "labels", "tags", "policy"],
  thread_archive: ["thread", "ref", "archived"],
  thread_delete: ["thread", "ref", "deleted"],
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
    "id",
  ],
  thread_sync: ["direction"],
  thread_bind: [
    "thread",
    "ref",
    "provider",
    "session_id",
    "cwd",
    "transport",
    "capabilities",
    "lease_holder",
    "until",
    "expected",
    "replace",
  ],
  thread_unbind: ["thread", "ref", "expected", "lease_holder", "force"],
  thread_continue_plan: [
    "thread",
    "ref",
    "node",
    "cwd",
    "consent",
    "provider",
    "transport",
    "capabilities",
    "turns",
    "prompt",
  ],
  thread_continue_stream_start: [
    "thread",
    "ref",
    "node",
    "cwd",
    "consent",
    "provider",
    "transport",
    "capabilities",
    "turns",
    "prompt",
    "command",
    "lease_holder",
    "until",
  ],
  thread_continue_stream_cancel: ["job_id"],
  thread_stream_poll: ["job_id", "cursor"],
  thread_migrate: [],
};

const MAX_BODY = 1_000_000;
const MAX_STRING = 4_096;
const MAX_TEXT = 200_000;
const SHA256 = /^[0-9a-f]{64}$/;
const CONTROL = /[\u0000-\u001f\u007f]/;
const ABSOLUTE_PATH = /^(?:[/\\]|[A-Za-z]:[/\\]|~[/\\])/;

class ThreadRequestError extends Error {}
class ThreadResponseError extends Error {}

function fail(message: string): never {
  throw new ThreadRequestError(message);
}

function isObject(value: unknown): value is JsonObject {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

function isThreadOp(value: unknown): value is ThreadOp {
  return typeof value === "string" && (THREAD_OPS as readonly string[]).includes(value);
}

function boundedString(value: unknown, field: string, max = MAX_STRING): string {
  if (typeof value !== "string") fail(`${field} must be a string`);
  const trimmed = value.trim();
  if (!trimmed) fail(`${field} must not be empty`);
  if (trimmed.length > max) fail(`${field} is too long`);
  if (CONTROL.test(trimmed)) fail(`${field} contains control characters`);
  return trimmed;
}

function optionalBounded(value: unknown, field: string, max = MAX_STRING): string | undefined {
  if (value === undefined || value === null) return undefined;
  return boundedString(value, field, max);
}

function optionalText(value: unknown, field: string): string | undefined {
  if (value === undefined || value === null) return undefined;
  if (typeof value !== "string") fail(`${field} must be a string`);
  if (value.length > MAX_TEXT) fail(`${field} is too long`);
  if (CONTROL.test(value.replace(/[\n\r\t]/g, ""))) {
    fail(`${field} contains control characters`);
  }
  return value;
}

function optionalBoolean(value: unknown, field: string): boolean | undefined {
  if (value === undefined || value === null) return undefined;
  if (typeof value !== "boolean") fail(`${field} must be a boolean`);
  return value;
}

function optionalInteger(
  value: unknown,
  field: string,
  min: number,
  max: number,
): number | undefined {
  if (value === undefined || value === null) return undefined;
  if (typeof value !== "number" || !Number.isSafeInteger(value) || value < min || value > max) {
    fail(`${field} must be an integer between ${min} and ${max}`);
  }
  return value;
}

function stringArray(
  value: unknown,
  field: string,
  maxItems = 200,
  maxLength = 512,
): string[] | undefined {
  if (value === undefined || value === null) return undefined;
  if (!Array.isArray(value) || value.length > maxItems) {
    fail(`${field} must be an array of at most ${maxItems} strings`);
  }
  return value.map((item, index) => {
    if (typeof item === "number" && Number.isSafeInteger(item) && item > 0) {
      return String(item);
    }
    if (typeof item !== "string") fail(`${field}[${index}] must be a string`);
    const trimmed = item.trim();
    if (!trimmed || trimmed.length > maxLength || CONTROL.test(trimmed)) {
      fail(`${field}[${index}] is invalid`);
    }
    return trimmed;
  });
}

function enumField(value: unknown, field: string, allowed: readonly string[]): string | undefined {
  if (value === undefined || value === null) return undefined;
  if (typeof value !== "string" || !allowed.includes(value)) {
    fail(`${field} must be one of ${allowed.join(", ")}`);
  }
  return value;
}

function validateSourceEntry(value: unknown, index: number): JsonObject {
  if (!isObject(value)) fail(`sources[${index}] must be an object`);
  const allowed = new Set(["thread", "ref", "version", "turns", "indices", "at", "from"]);
  const out: JsonObject = {};
  for (const key of Object.keys(value)) {
    if (!allowed.has(key)) fail(`sources[${index}] has unknown field \`${key}\``);
  }
  const thread = optionalBounded(value.thread, `sources[${index}].thread`, 256)
    ?? optionalBounded(value.from, `sources[${index}].from`, 256);
  if (thread) out.thread = thread;
  const ref = optionalBounded(value.ref, `sources[${index}].ref`, 512);
  if (ref) out.ref = ref;
  const version = optionalBounded(value.version, `sources[${index}].version`, 256);
  if (version) out.version = version;
  const turns = stringArray(value.turns, `sources[${index}].turns`, 512, 256);
  if (turns) out.turns = turns;
  if (value.indices !== undefined) {
    if (!Array.isArray(value.indices) || value.indices.length > 512) {
      fail(`sources[${index}].indices must be an array`);
    }
    out.indices = value.indices.map((item, offset) => {
      const position = optionalInteger(item, `sources[${index}].indices[${offset}]`, 1, 1_000_000);
      if (position === undefined) fail(`sources[${index}].indices[${offset}] is required`);
      return position;
    });
  }
  const at = optionalInteger(value.at, `sources[${index}].at`, 1, 1_000_000);
  if (at !== undefined) out.at = at;
  if (Object.keys(out).length === 0) fail(`sources[${index}] requires thread, version, or ref`);
  return out;
}

function validateEditEntry(value: unknown, index: number): JsonObject {
  if (!isObject(value)) fail(`edits[${index}] must be an object`);
  const action = typeof value.action === "string" ? value.action : "";
  if (!["keep", "exclude", "order", "mask", "replace"].includes(action)) {
    fail(`edits[${index}].action must be keep, exclude, order, mask, or replace`);
  }
  const allowed =
    action === "keep" || action === "exclude" || action === "order"
      ? new Set(["action", "indices"])
      : action === "mask"
        ? new Set(["action", "index", "path"])
        : new Set(["action", "index", "path", "value"]);
  for (const key of Object.keys(value)) {
    if (!allowed.has(key)) fail(`edits[${index}] has unknown field \`${key}\``);
  }
  const out: JsonObject = { action };
  if (action === "keep" || action === "exclude" || action === "order") {
    if (!Array.isArray(value.indices) || value.indices.length > 10_000) {
      fail(`edits[${index}].indices must be an array`);
    }
    out.indices = value.indices.map((item, offset) => {
      const position = optionalInteger(item, `edits[${index}].indices[${offset}]`, 1, 100_000);
      if (position === undefined) fail(`edits[${index}].indices[${offset}] is required`);
      return position;
    });
  } else {
    const position = optionalInteger(value.index, `edits[${index}].index`, 1, 100_000) ?? 1;
    out.index = position;
    const path = boundedString(value.path, `edits[${index}].path`, 512);
    if (!path.startsWith("/")) fail(`edits[${index}].path must be a JSON pointer`);
    out.path = path;
    if (action === "replace") {
      if (value.value === undefined) fail(`edits[${index}].value is required for replace`);
      out.value = value.value;
    }
  }
  return out;
}

function sanitizeRequest(op: ThreadOp, body: JsonObject): JsonObject {
  const allowed = new Set(FIELDS[op]);
  for (const key of Object.keys(body)) {
    if (key === "op") continue;
    if (!allowed.has(key)) fail(`unknown field \`${key}\` for ${op}`);
  }
  const out: JsonObject = { op };
  const putString = (key: string, max = MAX_STRING) => {
    const value = optionalBounded(body[key], key, max);
    if (value !== undefined) out[key] = value;
  };
  const putText = (key: string) => {
    const value = optionalText(body[key], key);
    if (value !== undefined) out[key] = value;
  };
  const putBool = (key: string) => {
    const value = optionalBoolean(body[key], key);
    if (value !== undefined) out[key] = value;
  };
  const putInt = (key: string, min: number, max: number) => {
    const value = optionalInteger(body[key], key, min, max);
    if (value !== undefined) out[key] = value;
  };
  const putArray = (key: string, maxItems = 200, maxLength = 512) => {
    const value = stringArray(body[key], key, maxItems, maxLength);
    if (value !== undefined) out[key] = value;
  };

  switch (op) {
    case "space_list":
    case "thread_migrate":
      break;
    case "space_set_policy":
      out.policy = enumField(body.policy, "policy", ["cloud-backed", "local-only", "cloud", "local"]);
      if (!out.policy) fail("space_set_policy requires policy");
      putString("space", 128);
      break;
    case "space_create_team":
      out.group = boundedString(body.group ?? body.name, "group", 128);
      break;
    case "thread_list":
      putString("space", 128);
      putString("query", 512);
      if (body.origin !== undefined) {
        out.origin = enumField(body.origin, "origin", ["authored", "imported", "all"]);
      }
      if (body.workspaces !== undefined) {
        if (!Array.isArray(body.workspaces) || body.workspaces.length > 256) {
          fail("workspaces must be an array of at most 256 workspace keys");
        }
        out.workspaces = body.workspaces.map((item, index) => {
          if (typeof item !== "string" || item.length > 1_024 || CONTROL.test(item)) {
            fail(`workspaces[${index}] is invalid`);
          }
          return item.trim();
        });
      }
      putBool("bound");
      putInt("offset", 0, 1_000_000);
      putInt("limit", 1, 200);
      putBool("include_archived");
      putBool("include_deleted");
      break;
    case "thread_show":
      putString("ref", 512);
      putString("thread", 256);
      putString("version", 256);
      putString("turn_id", 256);
      putInt("turn_offset", 0, 1_000_000);
      putInt("turn_limit", 1, 500);
      putInt("offset", 0, 1_000_000);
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
      putString("space", 128);
      putString("thread", 256);
      putString("source_kind", 64);
      putInt("offset", 0, 1_000_000);
      putInt("limit", 1, 200);
      break;
    case "thread_create":
    case "thread_new":
      putString("source", 512);
      putString("title", 512);
      putText("text");
      putText("response");
      putString("space", 128);
      putArray("labels", 100, 128);
      putArray("tags", 100, 128);
      out.policy = enumField(body.policy, "policy", ["inherit", "cloud-backed", "local-only"]);
      if (out.policy === undefined) delete out.policy;
      putString("cwd", 1_024);
      if (!out.source && !out.title && !out.text && !out.response) {
        fail("thread_create requires source, title, or text");
      }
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
      putString("space", 128);
      putArray("labels", 100, 128);
      putArray("tags", 100, 128);
      out.policy = enumField(body.policy, "policy", ["inherit", "cloud-backed", "local-only"]);
      if (out.policy === undefined) delete out.policy;
      break;
    case "thread_merge":
    case "thread_cherry_pick":
      putString("thread", 256);
      putString("base", 256);
      if (!out.thread && !out.base) fail(`${op} requires thread`);
      putString("expected", 128);
      putString("message", 512);
      if (!Array.isArray(body.sources) || body.sources.length === 0 || body.sources.length > 128) {
        fail("sources must be a non-empty array of at most 128 entries");
      }
      out.sources = body.sources.map(validateSourceEntry);
      break;
    case "thread_compose":
      if (!Array.isArray(body.sources) || body.sources.length === 0 || body.sources.length > 128) {
        fail("sources must be a non-empty array of at most 128 entries");
      }
      out.sources = body.sources.map(validateSourceEntry);
      putString("title", 512);
      putString("space", 128);
      putString("message", 512);
      putArray("labels", 100, 128);
      putArray("tags", 100, 128);
      out.policy = enumField(body.policy, "policy", ["inherit", "cloud-backed", "local-only"]);
      if (out.policy === undefined) delete out.policy;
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
    case "thread_edit":
    case "thread_mask":
    case "thread_replace":
      putString("thread", 256);
      putString("ref", 512);
      if (!out.thread && !out.ref) fail(`${op} requires thread or ref`);
      putString("expected", 128);
      putString("version", 256);
      putString("turn", 256);
      putString("turn_id", 256);
      putInt("position", 1, 1_000_000);
      putString("action", 64);
      putInt("index", 1, 100_000);
      putString("path", 512);
      putString("message", 512);
      if (body.value !== undefined) {
        if (JSON.stringify(body.value).length > MAX_TEXT) fail("value is too large");
        out.value = body.value;
      }
      if (op === "thread_edit") {
        if (!Array.isArray(body.edits) || body.edits.length === 0 || body.edits.length > 200) {
          fail("edits must be a non-empty array of at most 200 entries");
        }
        out.edits = body.edits.map(validateEditEntry);
      } else if (!out.path) {
        fail(`${op} requires path`);
      }
      break;
    case "thread_exclude":
      putString("thread", 256);
      putString("ref", 512);
      if (!out.thread && !out.ref) fail("thread_exclude requires thread or ref");
      putString("expected", 128);
      putString("version", 256);
      putArray("turns", 512, 256);
      if (!out.turns) fail("thread_exclude requires turns");
      putString("message", 512);
      break;
    case "thread_reorder":
      putString("thread", 256);
      putString("ref", 512);
      if (!out.thread && !out.ref) fail("thread_reorder requires thread or ref");
      putString("expected", 128);
      putString("version", 256);
      putArray("turns", 512, 256);
      if (!out.turns) fail("thread_reorder requires turns");
      putString("message", 512);
      break;
    case "thread_undo":
      putString("thread", 256);
      putString("ref", 512);
      if (!out.thread && !out.ref) fail("thread_undo requires thread or ref");
      putString("expected", 128);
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
      if (body.policy !== undefined) {
        out.policy = enumField(body.policy, "policy", ["inherit", "cloud-backed", "local-only"]);
      }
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
      if (out.preview !== undefined && !SHA256.test(String(out.preview))) {
        fail("preview must be a 64-character lowercase hex digest");
      }
      if (body.mode !== undefined) {
        out.mode = enumField(body.mode, "mode", ["hosted", "device"]);
      }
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
        "status",
      ]) ?? "both";
      break;
    case "thread_bind":
      putString("thread", 256);
      putString("ref", 512);
      if (!out.thread && !out.ref) fail("thread_bind requires thread or ref");
      out.provider = boundedString(body.provider, "provider", 128);
      out.session_id = boundedString(body.session_id, "session_id", 256);
      out.cwd = boundedString(body.cwd, "cwd", 1_024);
      if (!ABSOLUTE_PATH.test(String(out.cwd))) fail("cwd must be an absolute path");
      if (body.transport !== undefined) {
        out.transport = enumField(body.transport, "transport", ["acp", "native"]);
      }
      putArray("capabilities", 32, 64);
      putString("lease_holder", 128);
      putString("until", 64);
      putString("expected", 128);
      putBool("replace");
      break;
    case "thread_unbind":
      putString("thread", 256);
      putString("ref", 512);
      if (!out.thread && !out.ref) fail("thread_unbind requires thread or ref");
      putString("expected", 128);
      putString("lease_holder", 128);
      putBool("force");
      break;
    case "thread_continue_plan":
      putString("thread", 256);
      putString("ref", 512);
      if (!out.thread && !out.ref) fail("thread_continue_plan requires thread or ref");
      out.node = boundedString(body.node, "node", 128);
      out.cwd = boundedString(body.cwd, "cwd", 1_024);
      if (!ABSOLUTE_PATH.test(String(out.cwd))) fail("cwd must be an absolute path");
      if (body.consent !== true) fail("consent: true is required for execution planning");
      out.consent = true;
      putString("provider", 128);
      if (body.transport !== undefined) {
        out.transport = enumField(body.transport, "transport", ["acp", "native"]);
      }
      putArray("capabilities", 32, 64);
      putArray("turns", 512, 256);
      putText("prompt");
      break;
    case "thread_continue_stream_start":
      putString("thread", 256);
      putString("ref", 512);
      if (!out.thread && !out.ref) {
        fail("thread_continue_stream_start requires thread or ref");
      }
      out.node = boundedString(body.node, "node", 128);
      out.cwd = boundedString(body.cwd, "cwd", 1_024);
      if (!ABSOLUTE_PATH.test(String(out.cwd))) fail("cwd must be an absolute path");
      if (body.consent !== true) fail("consent: true is required for ACP execution");
      out.consent = true;
      putString("provider", 128);
      if (body.transport !== undefined) {
        out.transport = enumField(body.transport, "transport", ["acp", "native"]);
      }
      putArray("capabilities", 32, 64);
      putArray("turns", 512, 256);
      putText("prompt");
      putArray("command", 128, 512);
      if (!Array.isArray(out.command) || out.command.length === 0) {
        fail("command must be a non-empty argv array");
      }
      putString("lease_holder", 128);
      putString("until", 64);
      break;
    case "thread_stream_poll":
      out.job_id = boundedString(body.job_id, "job_id", 128);
      putInt("cursor", 0, 10_000_000);
      break;
    case "thread_continue_stream_cancel":
      out.job_id = boundedString(body.job_id, "job_id", 128);
      break;
  }
  return out;
}

export async function handleThreadPost(
  request: Request,
  requester: (request: Record<string, unknown>) => Promise<unknown> = threadRequest as (
    request: Record<string, unknown>,
  ) => Promise<unknown>,
): Promise<Response> {
  const rejection = mutationRejection(request);
  if (rejection) return rejection;
  let body: JsonObject | null;
  try {
    body = await readJsonObject(request, { maxBytes: MAX_BODY });
  } catch (error) {
    if (error instanceof RequestBodyTooLargeError) {
      return jsonResponse({ error: error.message }, 413);
    }
    throw error;
  }
  if (!body) return jsonResponse({ error: "Expected a JSON object body" }, 400);
  const opValue = body.op;
  if (!isThreadOp(opValue)) {
    return jsonResponse({ error: "A supported thread `op` is required" }, 400);
  }
  let payload: JsonObject;
  try {
    payload = sanitizeRequest(opValue, body);
  } catch (error) {
    if (error instanceof ThreadRequestError) {
      return jsonResponse({ error: error.message }, 400);
    }
    throw error;
  }
  try {
    const result = await requester(payload);
    return jsonResponse(result);
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error);
    const code = /^([a-z_]+):\s/.exec(message)?.[1] ?? "";
    if (code === "head_conflict") return jsonResponse({ error: message, code }, 409);
    if (code === "not_found") return jsonResponse({ error: message, code }, 404);
    if (code === "forbidden_scope" || code === "read_only") {
      return jsonResponse({ error: message, code }, 403);
    }
    if (code.startsWith("invalid_") || code === "execution_rejected" || code === "binding_missing") {
      return jsonResponse({ error: message, code }, 400);
    }
    return jsonResponse({ error: message, code }, 500);
  }
}
