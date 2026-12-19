import { NextResponse } from "next/server";
import {
  RequestBodyTooLargeError,
  mutationRejection,
  readJsonObject,
  type JsonObject,
} from "@/lib/api-request";
import { studioRequest } from "@/lib/daemon";
import type { StudioEdit } from "@/lib/studio";
import {
  buildProtectionRequest,
  isProtectionOp,
  projectProtectionResult,
  PROTECTION_FIELDS,
  PROTECTION_OPS,
  redactProtectionSecret,
  STUDIO_MAX_JSON_BODY_BYTES,
} from "@/lib/studio-protection";
import {
  BranchRequestError,
  BranchResponseError,
  buildBranchRequest,
  isBranchConflictMessage,
  isBranchStudioOp,
  projectBranchResult,
  type BranchRequestPlan,
} from "@/lib/studio-branch-route";

/**
 * Session Studio endpoint.
 *
 * Only the operations listed below are accepted. Each request is rebuilt from
 * validated fields instead of forwarding the client body, and every request
 * requires a same-origin JSON call with an Origin header (see
 * mutationRejection). The browser may not pass commands, filesystem paths,
 * workspace filters, provider targets, or remote targets; the context preview
 * is always resolved from a fixed revision.
 */
const STUDIO_OPS = [
  "capture",
  "show",
  "edit",
  "views",
  "history",
  "undo",
  "redo",
  "compose",
  "fork",
  "disclose",
  "context",
  "inspect",
  "diff",
  "marks",
  "mark",
  "checkpoint",
  "checkpoints",
  "restore",
  "pinned",
  "library_list",
  "library_restore",
  "collection_list",
  "branch_graph",
  "branch_compare",
  "branch_merge",
  "branch_workspace",
  ...PROTECTION_OPS,
] as const;
type StudioOp = (typeof STUDIO_OPS)[number];

const EDIT_ACTIONS = ["keep", "exclude", "order", "mask", "replace"] as const;
type EditAction = (typeof EDIT_ACTIONS)[number];
const MARK_KINDS = ["pin", "comment", "bookmark", "fold"] as const;
type MarkKind = (typeof MARK_KINDS)[number];
const LIBRARY_STATES = ["active", "archived", "trashed", "all"] as const;

const FIELDS: Record<StudioOp, readonly string[]> = {
  capture: ["source", "name", "expected"],
  show: ["revision", "name", "expected"],
  edit: ["revision", "edits", "name", "expected"],
  views: [],
  history: ["name"],
  undo: ["name", "expected"],
  redo: ["name", "expected"],
  compose: ["revisions", "name", "expected"],
  fork: ["revision"],
  disclose: ["revision", "include_attachments", "export"],
  context: ["revision", "budget_tokens"],
  inspect: ["revision"],
  diff: ["left", "right"],
  marks: ["revision"],
  mark: ["revision", "index", "kind", "label"],
  checkpoint: ["name", "revision"],
  checkpoints: [],
  restore: ["checkpoint"],
  pinned: ["revision"],
  library_list: ["state", "query", "limit", "offset"],
  library_restore: ["sessions"],
  collection_list: [],
  branch_graph: ["branch", "revision"],
  branch_compare: ["left", "right"],
  branch_merge: ["base", "sources", "preview", "preview_revision"],
  branch_workspace: ["action", "checkpoint", "target"],
  ...PROTECTION_FIELDS,
};
const MAX_EDITS = 200;
const MAX_INDICES = 10_000;
const MAX_REVISIONS = 100;
const MAX_REPLACE_BYTES = 100_000;
const MAX_NAME = 256;
const MAX_LABEL_BYTES = 2_000;
const MAX_BUDGET_TOKENS = 1_000_000;
const MAX_QUERY = 512;
const MAX_LIBRARY_LIMIT = 1_000;
const MAX_LIBRARY_OFFSET = 1_000_000;
const MAX_SESSIONS = 500;
const JSON_POINTER = /^(?:\/(?:[^~/]|~[01])*)+$/;
const SHA256 = /^[0-9a-f]{64}$/;

class StudioRequestError extends Error {}
class StudioResponseError extends Error {}

function invalid(message: string) {
  return NextResponse.json({ error: message }, { status: 400 });
}

function fail(message: string): never {
  throw new StudioRequestError(message);
}

function badResponse(message: string): never {
  throw new StudioResponseError(message);
}

function isObject(value: unknown): value is JsonObject {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

function isStudioOp(value: unknown): value is StudioOp {
  return typeof value === "string" && (STUDIO_OPS as readonly string[]).includes(value);
}

function isEditAction(value: unknown): value is EditAction {
  return typeof value === "string" && (EDIT_ACTIONS as readonly string[]).includes(value);
}

function isMarkKind(value: unknown): value is MarkKind {
  return typeof value === "string" && (MARK_KINDS as readonly string[]).includes(value);
}

function isLibraryState(value: unknown): value is (typeof LIBRARY_STATES)[number] {
  return typeof value === "string" && (LIBRARY_STATES as readonly string[]).includes(value);
}

function requiredString(value: unknown, field: string, max = 4_096): string {
  if (typeof value !== "string") fail(`${field} must be a string`);
  const trimmed = value.trim();
  if (!trimmed) fail(`${field} must not be empty`);
  if (trimmed.length > max) fail(`${field} is too long`);
  if (/[\u0000-\u001f\u007f]/.test(trimmed)) fail(`${field} contains control characters`);
  return trimmed;
}

function revisionField(value: unknown, field = "revision"): string {
  const revision = requiredString(value, field, 64);
  if (!SHA256.test(revision)) {
    fail(`${field} must be a 64-character lowercase hex revision`);
  }
  return revision;
}

function booleanField(value: unknown, field: string): boolean {
  if (typeof value !== "boolean") fail(`${field} must be a boolean`);
  return value;
}

function boundedInteger(value: unknown, field: string, min: number, max: number): number {
  if (typeof value !== "number" || !Number.isSafeInteger(value) || value < min || value > max) {
    fail(`${field} must be an integer between ${min} and ${max}`);
  }
  return value;
}

function positiveIndex(value: unknown, field: string): number {
  if (typeof value !== "number" || !Number.isSafeInteger(value) || value < 1) {
    fail(`${field} must be a positive safe integer (1-based display position)`);
  }
  return value;
}

function parseIndices(value: unknown): number[] {
  if (!Array.isArray(value) || value.length === 0) {
    fail("indices must be a non-empty array");
  }
  if (value.length > MAX_INDICES) fail("indices is too long");
  const indices = value.map((entry) => positiveIndex(entry, "Edit indices"));
  if (new Set(indices).size !== indices.length) fail("indices must not contain duplicates");
  return indices;
}

function parsePath(value: unknown): string {
  if (typeof value !== "string") fail("path must be a JSON Pointer string");
  const path = value.trim();
  if (!JSON_POINTER.test(path)) {
    fail("path must be a non-empty JSON Pointer such as /text");
  }
  if (path.length > 1_024) fail("path is too long");
  return path;
}

function parseEdit(value: unknown): StudioEdit {
  if (!isObject(value)) fail("Each edit must be an object");
  const action = value.action;
  if (!isEditAction(action)) {
    fail(`Unsupported edit action. Allowed: ${EDIT_ACTIONS.join(", ")}`);
  }
  const allowed = action === "mask"
    ? ["action", "index", "path"]
    : action === "replace"
      ? ["action", "index", "path", "value"]
      : ["action", "indices"];
  for (const key of Object.keys(value)) {
    if (!allowed.includes(key)) fail(`Unsupported field "${key}" for edit ${action}`);
  }
  if (action === "keep" || action === "exclude" || action === "order") {
    return { action, indices: parseIndices(value.indices) };
  }
  const index = positiveIndex(value.index, "index");
  const path = parsePath(value.path);
  if (action === "mask") return { action, index, path };
  if (!Object.prototype.hasOwnProperty.call(value, "value")) {
    fail("replace edits require a value field");
  }
  let serialized: string;
  try {
    serialized = JSON.stringify(value.value) ?? "null";
  } catch {
    fail("replace value must be JSON serializable");
  }
  if (serialized.length > MAX_REPLACE_BYTES) fail("replace value is too large");
  return { action, index, path, value: value.value };
}

function parseEdits(value: unknown): StudioEdit[] {
  if (!Array.isArray(value) || value.length === 0) {
    fail("edits must be a non-empty array");
  }
  if (value.length > MAX_EDITS) fail("edits is too long");
  return value.map(parseEdit);
}

function parseRevisions(value: unknown): string[] {
  if (!Array.isArray(value) || value.length === 0) {
    fail("revisions must be a non-empty array");
  }
  if (value.length > MAX_REVISIONS) fail("revisions is too long");
  return value.map((revision, index) => revisionField(revision, `revisions[${index}]`));
}

function parseSessionRefs(value: unknown): string[] {
  if (!Array.isArray(value) || value.length === 0) {
    fail("sessions must be a non-empty array");
  }
  if (value.length > MAX_SESSIONS) fail(`sessions is too long; expected at most ${MAX_SESSIONS}`);
  return value.map((entry, index) => requiredString(entry, `sessions[${index}]`, 1_024));
}

function parseLabel(value: unknown): string {
  if (typeof value !== "string") fail("label must be a string");
  if (value.length > MAX_LABEL_BYTES) fail("label is too long");
  if (/[\u0000-\u001f\u007f]/.test(value)) fail("label contains control characters");
  return value;
}

function buildRequest(body: JsonObject): JsonObject {
  const op = body.op;
  if (!isStudioOp(op)) {
    fail(`Unsupported studio operation. Allowed: ${STUDIO_OPS.join(", ")}`);
  }
  if (isProtectionOp(op)) {
    const built = buildProtectionRequest(op, body);
    if (!built.ok) fail(built.error);
    return built.value;
  }
  const operation = op;
  const allowed = new Set<string>(["op", ...FIELDS[operation]]);
  for (const key of Object.keys(body)) {
    if (!allowed.has(key)) fail(`Unsupported field "${key}" for ${operation}`);
  }

  const request: JsonObject = { op: operation };
  if (operation === "capture") {
    request.source = requiredString(body.source, "source");
  }
  if (operation === "show" || operation === "edit") {
    request.revision = revisionField(body.revision);
  }
  if (operation === "edit") {
    request.edits = parseEdits(body.edits);
  }
  if (operation === "history") {
    request.name = requiredString(body.name, "name", MAX_NAME);
  }
  if (operation === "undo" || operation === "redo") {
    request.name = requiredString(body.name, "name", MAX_NAME);
    request.expected = revisionField(body.expected, "expected");
  }
  if (operation === "compose") {
    request.revisions = parseRevisions(body.revisions);
  }
  if (operation === "capture" || operation === "show" || operation === "edit" || operation === "compose") {
    if (body.name !== undefined) request.name = requiredString(body.name, "name", MAX_NAME);
    if (body.expected !== undefined) request.expected = revisionField(body.expected, "expected");
  }
  if (operation === "fork" || operation === "inspect" || operation === "marks" || operation === "pinned") {
    request.revision = revisionField(body.revision);
  }
  if (operation === "disclose") {
    request.revision = revisionField(body.revision);
    if (body.export !== undefined && body.export !== true) {
      fail("disclose previews require export: true");
    }
    request.export = true;
    if (body.include_attachments !== undefined) {
      request.include_attachments = booleanField(body.include_attachments, "include_attachments");
    }
  }
  if (operation === "context") {
    // The browser previews a rebuild only; native/cross-provider launches are
    // never reachable from this route.
    request.revision = revisionField(body.revision);
    request.runtime = "rebuild";
    if (body.budget_tokens !== undefined) {
      request.budget_tokens = boundedInteger(
        body.budget_tokens,
        "budget_tokens",
        1,
        MAX_BUDGET_TOKENS,
      );
    }
  }
  if (operation === "diff") {
    request.left = revisionField(body.left, "left");
    request.right = revisionField(body.right, "right");
  }
  if (operation === "mark") {
    request.revision = revisionField(body.revision);
    request.index = positiveIndex(body.index, "index");
    if (!isMarkKind(body.kind)) {
      fail(`Unsupported mark kind. Allowed: ${MARK_KINDS.join(", ")}`);
    }
    request.kind = body.kind;
    if (body.label !== undefined && body.label !== null) {
      // An empty label adds the mark without text; omitting `label` removes it.
      const label = parseLabel(body.label);
      if (body.kind === "comment" && !label.trim()) {
        fail("comment labels must not be empty");
      }
      request.label = label;
    }
  }
  if (operation === "checkpoint") {
    request.name = requiredString(body.name, "name", MAX_NAME);
    request.revision = revisionField(body.revision);
  }
  if (operation === "restore") {
    request.checkpoint = requiredString(body.checkpoint, "checkpoint", MAX_NAME);
  }
  if (operation === "library_list") {
    if (body.state !== undefined && body.state !== null) {
      if (!isLibraryState(body.state)) {
        fail(`Unsupported library state. Allowed: ${LIBRARY_STATES.join(", ")}`);
      }
      request.state = body.state;
    }
    if (body.query !== undefined && body.query !== null) {
      if (typeof body.query !== "string") fail("query must be a string");
      const query = body.query.trim();
      if (query.length > MAX_QUERY) fail("query is too long");
      if (/[\u0000-\u001f\u007f]/.test(query)) fail("query contains control characters");
      // An empty query clears the text filter; omit it from the daemon request.
      if (query) request.query = query;
    }
    if (body.limit !== undefined) {
      request.limit = boundedInteger(body.limit, "limit", 1, MAX_LIBRARY_LIMIT);
    }
    if (body.offset !== undefined) {
      request.offset = boundedInteger(body.offset, "offset", 0, MAX_LIBRARY_OFFSET);
    }
  }
  if (operation === "library_restore") {
    request.sessions = parseSessionRefs(body.sessions);
  }
  return request;
}

function expectedStudioItems(operation: string, result: unknown): string | null {
  if (!isObject(result)) return `The daemon returned an unexpected ${operation} payload`;
  if (typeof result.revision !== "string" || !result.revision.trim()) {
    return "The daemon Studio response is missing its revision";
  }
  if (!Array.isArray(result.items)) return "The daemon Studio response is missing its items";
  return null;
}

function projectLibraryList(result: JsonObject): JsonObject {
  const rawItems = Array.isArray(result.items) ? result.items : [];
  // `cwd`, `workspace_key`, and `project` stay out of the browser payload.
  const items = rawItems.map((item) => {
    if (!isObject(item) || typeof item.session !== "string" || typeof item.provider !== "string") {
      badResponse("The daemon returned an unexpected library item");
    }
    return {
      session: stringOrEmpty(item.session),
      global_id: stringOrEmpty(item.global_id),
      provider: stringOrEmpty(item.provider),
      session_id: stringOrEmpty(item.session_id),
      title: typeof item.title === "string" ? item.title : null,
      record_count: numberOrZero(item.record_count),
      started_at: typeof item.started_at === "string" ? item.started_at : null,
      ended_at: typeof item.ended_at === "string" ? item.ended_at : null,
      state: stringOrEmpty(item.state) || "active",
      tags: stringArray(item.tags),
      collections: stringArray(item.collections),
    };
  });
  const counts: Record<string, number> = {};
  if (isObject(result.counts)) {
    for (const [key, value] of Object.entries(result.counts)) {
      if (typeof value === "number" && Number.isFinite(value)) counts[key] = value;
    }
  }
  return {
    op: "library_list",
    state: stringOrEmpty(result.state) || "all",
    total: numberOrZero(result.total),
    count: items.length,
    offset: numberOrZero(result.offset),
    limit: numberOrZero(result.limit),
    items,
    counts,
  };
}

function projectLibraryRestore(result: JsonObject): JsonObject {
  const changed = Array.isArray(result.changed) ? result.changed : [];
  const unchanged = Array.isArray(result.unchanged) ? result.unchanged : [];
  const items = (entries: unknown[]) => entries.map((entry) => {
    if (!isObject(entry) || typeof entry.session !== "string" || typeof entry.global_id !== "string") {
      badResponse("The daemon returned an unexpected library restore item");
    }
    return {
      session: stringOrEmpty(entry.session),
      global_id: stringOrEmpty(entry.global_id),
      ...(typeof entry.state === "string" ? { state: entry.state } : {}),
      ...(typeof entry.before === "string" ? { before: entry.before } : {}),
      ...(typeof entry.after === "string" ? { after: entry.after } : {}),
    };
  });
  return {
    op: "library_restore",
    state: stringOrEmpty(result.state) || "active",
    audit: typeof result.audit === "number" ? result.audit : null,
    changed: items(changed),
    unchanged: items(unchanged),
  };
}

function projectCollectionList(result: JsonObject): JsonObject {
  const rawCollections = Array.isArray(result.collections) ? result.collections : [];
  // Rules are omitted: workspace rules may embed workspace paths.
  const collections = rawCollections.map((collection) => {
    if (!isObject(collection) || typeof collection.id !== "string" || typeof collection.name !== "string") {
      badResponse("The daemon returned an unexpected collection item");
    }
    return {
      id: stringOrEmpty(collection.id),
      name: stringOrEmpty(collection.name),
      description: stringOrEmpty(collection.description),
      created_at: stringOrEmpty(collection.created_at),
      updated_at: stringOrEmpty(collection.updated_at),
      explicit_members: numberOrZero(collection.explicit_members),
      members: typeof collection.members === "number" ? collection.members : null,
      members_truncated: collection.members_truncated === true,
    };
  });
  return {
    op: "collection_list",
    collections,
    members_truncated: result.members_truncated === true,
  };
}

function stringOrEmpty(value: unknown): string {
  return typeof value === "string" ? value : "";
}

function numberOrZero(value: unknown): number {
  return typeof value === "number" && Number.isFinite(value) ? value : 0;
}

function stringArray(value: unknown): string[] {
  return Array.isArray(value)
    ? value.filter((entry): entry is string => typeof entry === "string")
    : [];
}

function isMark(value: unknown): boolean {
  return isObject(value)
    && typeof value.index === "number"
    && Number.isSafeInteger(value.index)
    && value.index >= 1
    && typeof value.kind === "string"
    && typeof value.label === "string";
}

function isCheckpoint(value: unknown): boolean {
  return isObject(value)
    && typeof value.name === "string"
    && typeof value.revision === "string";
}

function normalizeResult(operation: StudioOp, result: unknown, request?: JsonObject): unknown {
  if (isProtectionOp(operation)) {
    if (!request) badResponse(`Missing request context for ${operation}`);
    const projected = projectProtectionResult(operation, result, request);
    if (!projected.ok) badResponse(projected.error);
    return projected.value;
  }
  if (operation === "marks" || operation === "mark") {
    if (!Array.isArray(result) || !result.every(isMark)) {
      badResponse(`The daemon returned an unexpected ${operation} payload`);
    }
    return result;
  }
  if (operation === "checkpoints") {
    if (!Array.isArray(result) || !result.every(isCheckpoint)) {
      badResponse("The daemon returned an unexpected checkpoints payload");
    }
    return result;
  }
  if (operation === "views" || operation === "history") {
    if (!Array.isArray(result)) {
      badResponse(`The daemon returned an unexpected ${operation} payload`);
    }
    return result;
  }
  if (operation === "restore" || operation === "pinned") {
    const problem = expectedStudioItems(operation, result);
    if (problem) badResponse(problem);
    return result;
  }
  if (!isObject(result)) badResponse(`The daemon returned an unexpected ${operation} payload`);
  switch (operation) {
    case "fork":
      if (
        typeof result.session_id !== "string"
        || !result.session_id.trim()
        || typeof result.revision !== "string"
      ) {
        badResponse("The daemon fork response is missing its session id or revision");
      }
      return result;
    case "disclose": {
      const records = result.records;
      const attachments = result.attachments;
      if (typeof result.digest !== "string" || !result.digest.trim()) {
        badResponse("The daemon disclosure response is missing its digest");
      }
      if (
        !Array.isArray(records)
        || !Array.isArray(attachments)
        || !Array.isArray(result.warnings)
        || !records.every((record) => isObject(record)
          && typeof record.ref === "string"
          && typeof record.title === "string"
          && typeof record.parts === "number"
          && typeof record.bytes === "number")
        || !attachments.every((attachment) => isObject(attachment)
          && typeof attachment.hash === "string"
          && typeof attachment.media_type === "string"
          && typeof attachment.bytes === "number")
      ) {
        badResponse("The daemon disclosure response is missing its projection details");
      }
      return result;
    }
    case "context":
      if (
        typeof result.revision !== "string"
        || !isObject(result.runtime)
        || !isObject(result.budget)
        || !isObject(result.selection)
        || !isObject(result.cost)
        || !Array.isArray(result.items)
        || !Array.isArray(result.loss)
      ) {
        badResponse("The daemon context response is missing its revision or projection details");
      }
      return result;
    case "inspect":
      if (
        typeof result.revision !== "string"
        || !Array.isArray(result.references)
        || !Array.isArray(result.origins)
      ) {
        badResponse("The daemon inspect response is missing its revision or references");
      }
      return result;
    case "diff": {
      const changes = result.changes;
      if (
        !Array.isArray(changes)
        || !changes.every((change) => isObject(change) && typeof change.index === "number")
      ) {
        badResponse("The daemon diff response is missing its changes");
      }
      return result;
    }
    case "checkpoint":
      if (typeof result.checkpoint !== "string" || typeof result.revision !== "string") {
        badResponse("The daemon checkpoint response is missing its name or revision");
      }
      return result;
    case "library_list":
      if (!Array.isArray(result.items)) {
        badResponse("The daemon library response is missing its items");
      }
      return projectLibraryList(result);
    case "library_restore":
      if (!Array.isArray(result.changed) || !Array.isArray(result.unchanged)) {
        badResponse("The daemon library restore response is missing its changes");
      }
      return projectLibraryRestore(result);
    case "collection_list":
      if (!Array.isArray(result.collections)) {
        badResponse("The daemon collection response is missing its collections");
      }
      return projectCollectionList(result);
    default: {
      const problem = expectedStudioItems(operation, result);
      if (problem) badResponse(problem);
      return result;
    }
  }
}

function daemonErrorStatus(message: string): number {
  const text = message.toLowerCase();
  if (text.includes("operation not available on this interface")) return 403;
  if (
    text.includes("view conflict")
    || text.includes("already undone")
    || text.includes("cannot be undone")
    || text.includes("checkpoint already exists")
  ) {
    return 409;
  }
  if (
    text.includes("invalid `")
    || text.includes("unknown ")
    || text.includes("not found")
    || text.includes("must not")
    || text.includes("must be")
    || text.includes("requires ")
    || text.includes("too many")
    || text.includes("is too long")
  ) {
    return 400;
  }
  return 500;
}

export async function handleStudioPost(
  request: Request,
  callDaemon: (payload: JsonObject) => Promise<unknown> = studioRequest,
): Promise<Response> {
  const rejection = mutationRejection(request, { requireOrigin: true });
  if (rejection) return rejection;

  let body: JsonObject | null;
  try {
    body = await readJsonObject(request, { maxBytes: STUDIO_MAX_JSON_BODY_BYTES });
  } catch (error) {
    if (error instanceof RequestBodyTooLargeError) {
      return NextResponse.json({ error: error.message }, { status: 413 });
    }
    throw error;
  }
  if (!body) return invalid("Expected a JSON object body");

  let payload: JsonObject;
  let branchPlan: BranchRequestPlan | null = null;
  try {
    if (isBranchStudioOp(body.op)) {
      branchPlan = buildBranchRequest(body.op, body);
      payload = branchPlan.request;
    } else {
      payload = buildRequest(body);
    }
  } catch (error) {
    if (error instanceof StudioRequestError || error instanceof BranchRequestError) {
      return invalid(error.message);
    }
    throw error;
  }

  const operation = payload.op as StudioOp;
  const branchOp = isBranchStudioOp(operation) ? operation : null;
  let result: unknown;
  try {
    if (branchPlan?.verification) {
      const verification = branchPlan.verification;
      const preview = await callDaemon(verification.preview);
      const projectedPreview = projectBranchResult("branch_merge", preview);
      if (projectedPreview.revision !== verification.expected_revision) {
        return NextResponse.json(
          {
            error:
              "The preview is stale: inputs or the named head changed before apply. Run Preview merge again; the draft was not changed.",
          },
          { status: 409 },
        );
      }
    }
    result = await callDaemon(payload);
  } catch (error) {
    if (error instanceof BranchResponseError) {
      return NextResponse.json({ error: error.message }, { status: 502 });
    }
    const message = (error as Error).message;
    if (branchOp && isBranchConflictMessage(message)) {
      return NextResponse.json({ error: message }, { status: 409 });
    }
    return NextResponse.json(
      { error: redactProtectionSecret(message, payload) },
      { status: daemonErrorStatus(message) },
    );
  }

  try {
    if (branchOp) {
      return NextResponse.json(projectBranchResult(branchOp, result, payload));
    }
    return NextResponse.json(normalizeResult(operation, result, payload));
  } catch (error) {
    if (error instanceof StudioResponseError || error instanceof BranchResponseError) {
      return NextResponse.json({ error: error.message }, { status: 502 });
    }
    throw error;
  }
}

export async function POST(request: Request) {
  return handleStudioPost(request);
}
