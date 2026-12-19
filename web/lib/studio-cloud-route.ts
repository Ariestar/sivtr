import { NextResponse } from "next/server";
import { mutationRejection, readJsonObject, type JsonObject } from "@/lib/api-request";
import { studioCloudRequest } from "@/lib/daemon";
import {
  CLOUD_ATTACHMENT_MODES,
  CLOUD_PLACEMENTS,
  CLOUD_SYNC_MODES,
  expectationsEqual,
  orgEnableExpectation,
  orgPreviewExpectation,
  parseOrgEnableExpectation,
  parseOrgPreviewExpectation,
  parseReplicaListExpectation,
  parseReplicaPushExpectation,
  replicaPushExpectation,
  type OrgPreviewView,
  type ReplicaListItem,
  type ReplicaPushResult,
} from "@/lib/studio-cloud-contract";

/**
 * Restricted Studio cloud-drive and organization-sync bridge.
 *
 * This is intentionally separate from `/api/studio`: the generic interactive
 * Studio operation allowlist never exposes drive or replica operations. Every
 * request is rebuilt from validated fields and executed by the daemon against
 * the fixed configured cloud backend; clients cannot supply remote URLs,
 * credentials, filesystem paths, or commands. Every write requires
 * `confirm: true`, and confirmations re-read the backend preview/CAS head so a
 * stale preview is rejected with 409 instead of applying a changed target.
 *
 * Remote access is refused unless the request is loopback or arrived through
 * the configured multi-tenant middleware (validated token -> trusted marker).
 */
const SHA256 = /^[0-9a-f]{64}$/;
const RETAIN_DAYS = /^days:([1-9][0-9]{0,4})$/;
const CANDIDATE_OP = /^[A-Za-z0-9_-]{1,128}:[0-9]{1,20}$/;
const MAX_SESSION = 1_024;
const MAX_REVISIONS = 16;
const MAX_SESSIONS = 100;
const MAX_KEY = 1_024;
const MAX_VALUE_BYTES = 64 * 1024;
const MAX_POLICY_REVISION = 1_000_000_000;

class CloudRequestError extends Error {
  constructor(message: string, readonly status: number = 400) {
    super(message);
  }
}

class CloudResponseError extends Error {}

function fail(message: string, status = 400): never {
  throw new CloudRequestError(message, status);
}

function stale(message: string): never {
  fail(message, 409);
}

function badResponse(message: string): never {
  throw new CloudResponseError(message);
}

function isObject(value: unknown): value is JsonObject {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

function configuredTenantHomes(): string[] | null {
  const raw = process.env.SIVTR_WEB_TENANTS;
  if (raw === undefined || raw.trim() === "") return null;
  try {
    const parsed: unknown = JSON.parse(raw);
    if (!isObject(parsed)) return null;
    const values = Object.values(parsed);
    if (values.length === 0) return null;
    if (values.some((value) => typeof value !== "string" || value.trim() === "")) return null;
    return values as string[];
  } catch {
    return null;
  }
}

function isLoopbackHost(hostHeader: string): boolean {
  try {
    const hostname = new URL(`http://${hostHeader}`).hostname.toLowerCase().replace(/^\[|\]$/g, "");
    if (hostname === "localhost" || hostname === "::1") return true;
    const parts = hostname.split(".");
    return parts.length === 4
      && parts[0] === "127"
      && parts.every((part) => part !== "" && Number(part) >= 0 && Number(part) <= 255);
  } catch {
    return false;
  }
}

function accessRejection(request: Request): NextResponse | null {
  const host = request.headers.get("host");
  if (!host) {
    return NextResponse.json({ error: "Missing Host header" }, { status: 403 });
  }
  if (isLoopbackHost(host)) return null;
  // The middleware deletes any client-supplied marker and only sets it after
  // validating a tenant token against SIVTR_WEB_TENANTS.
  const authMarker = request.headers.get("x-sivtr-tenant-auth");
  const scopedHome = request.headers.get("x-sivtr-home");
  const homes = configuredTenantHomes();
  if (authMarker === "1" && scopedHome && homes?.includes(scopedHome)) return null;
  return NextResponse.json(
    { error: "Cloud drive operations require a local request or a configured tenant session" },
    { status: 403 },
  );
}

function requiredString(value: unknown, field: string, max = 4_096): string {
  if (typeof value !== "string") fail(`${field} must be a string`);
  const trimmed = value.trim();
  if (!trimmed) fail(`${field} must not be empty`);
  if (trimmed.length > max) fail(`${field} is too long`);
  if (/[\u0000-\u001f\u007f]/.test(trimmed)) fail(`${field} contains control characters`);
  return trimmed;
}

function sessionField(value: unknown, field = "session"): string {
  return requiredString(value, field, MAX_SESSION);
}

function sha256Field(value: unknown, field: string): string {
  const text = requiredString(value, field, 64);
  if (!SHA256.test(text)) fail(`${field} must be a 64-character lowercase hex SHA-256`);
  return text;
}

function expectedHeadField(value: unknown): string {
  const text = requiredString(value, "expected", 64);
  if (text !== "0" && !SHA256.test(text)) {
    fail("expected must be `0` or a 64-character lowercase hex SHA-256 head");
  }
  return text;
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

function requireConfirm(body: JsonObject): void {
  if (body.confirm !== true) {
    fail("This operation requires explicit confirmation: pass confirm: true after previewing the target");
  }
}

function checkFields(body: JsonObject, allowed: readonly string[]): void {
  const allowedSet = new Set(["op", ...allowed]);
  for (const key of Object.keys(body)) {
    if (!allowedSet.has(key)) fail(`Unsupported field "${key}" for ${String(body.op)}`);
  }
}

function parsePolicyFields(value: unknown): JsonObject {
  if (!isObject(value)) fail("policy must be an object");
  const allowedFields = ["sync", "placement", "auto_sync", "retention", "versioning", "attachments"];
  for (const key of Object.keys(value)) {
    if (!allowedFields.includes(key)) fail(`Unsupported field "${key}" for policy`);
  }
  const policy: JsonObject = {};
  if (value.sync !== undefined) {
    if (typeof value.sync !== "string" || !(CLOUD_SYNC_MODES as readonly string[]).includes(value.sync)) {
      fail(`policy.sync must be one of: ${CLOUD_SYNC_MODES.join(", ")}`);
    }
    policy.sync = value.sync;
  }
  if (value.placement !== undefined) {
    if (
      typeof value.placement !== "string"
      || !(CLOUD_PLACEMENTS as readonly string[]).includes(value.placement)
    ) {
      fail(`policy.placement must be one of: ${CLOUD_PLACEMENTS.join(", ")}`);
    }
    policy.placement = value.placement;
  }
  if (value.attachments !== undefined) {
    if (
      typeof value.attachments !== "string"
      || !(CLOUD_ATTACHMENT_MODES as readonly string[]).includes(value.attachments)
    ) {
      fail(`policy.attachments must be one of: ${CLOUD_ATTACHMENT_MODES.join(", ")}`);
    }
    policy.attachments = value.attachments;
  }
  if (value.auto_sync !== undefined) {
    policy.auto_sync = booleanField(value.auto_sync, "policy.auto_sync");
  }
  if (value.versioning !== undefined) {
    policy.versioning = booleanField(value.versioning, "policy.versioning");
  }
  if (value.retention !== undefined) {
    if (typeof value.retention !== "string") fail("policy.retention must be a string");
    if (value.retention !== "keep" && value.retention !== "forever") {
      const days = RETAIN_DAYS.exec(value.retention);
      if (!days) fail("policy.retention must be keep, forever, or days:<positive integer>");
      if (Number(days[1]) > 36_500) fail("policy.retention days must be at most 36500");
    }
    policy.retention = value.retention;
  }
  if (Object.keys(policy).length === 0) fail("policy must include at least one field");
  return policy;
}

function parseRevisions(value: unknown): string[] {
  if (!Array.isArray(value) || value.length === 0) fail("revisions must be a non-empty array");
  if (value.length > MAX_REVISIONS) fail(`revisions must contain at most ${MAX_REVISIONS} entries`);
  const revisions = value.map((entry, index) => sha256Field(entry, `revisions[${index}]`));
  if (new Set(revisions).size !== revisions.length) fail("revisions must not contain duplicates");
  return revisions;
}

function parseSessions(value: unknown): string[] {
  if (!Array.isArray(value) || value.length === 0) {
    fail("sessions must be a non-empty list; full-library pulls are not available from the web bridge");
  }
  if (value.length > MAX_SESSIONS) fail(`sessions must contain at most ${MAX_SESSIONS} entries`);
  const sessions = value.map((entry, index) => sessionField(entry, `sessions[${index}]`));
  const unique = new Set(sessions);
  if (unique.size !== sessions.length) fail("sessions must not contain duplicates");
  return sessions;
}

type CloudCall = (request: Record<string, unknown>) => Promise<unknown>;

async function daemonObject(callDaemon: CloudCall, payload: JsonObject): Promise<JsonObject> {
  const result: unknown = await callDaemon(payload);
  if (!isObject(result)) badResponse("The daemon returned an unexpected cloud bridge payload");
  return result;
}

function replicaPushResult(result: JsonObject): ReplicaPushResult {
  const results = result.results;
  if (!Array.isArray(results) || results.length !== 1 || !isObject(results[0])) {
    badResponse("The daemon returned an unexpected replica push plan");
  }
  const entry = results[0];
  if (
    typeof entry.revision !== "string"
    || typeof entry.status !== "string"
    || typeof entry.object !== "string"
    || typeof entry.bytes !== "number"
    || typeof entry.package_bytes !== "number"
    || typeof entry.item_count !== "number"
    || typeof entry.attachment_count !== "number"
  ) {
    badResponse("The daemon returned an incomplete replica push plan");
  }
  return entry as unknown as ReplicaPushResult;
}

function replicaListRows(result: JsonObject): ReplicaListItem[] {
  if (!Array.isArray(result.replicas)) badResponse("The daemon returned an unexpected replica list");
  return result.replicas.map((entry) => {
    if (
      !isObject(entry)
      || typeof entry.revision !== "string"
      || typeof entry.object !== "string"
      || typeof entry.bytes !== "number"
    ) {
      badResponse("The daemon returned an incomplete replica list entry");
    }
    return entry as unknown as ReplicaListItem;
  });
}

function conflictsFromStatus(result: JsonObject): JsonObject[] {
  if (!Array.isArray(result.conflicts)) badResponse("The daemon returned an unexpected organization status");
  return result.conflicts.filter(isObject);
}

function isCommentConflictKey(key: unknown): boolean {
  return typeof key === "string" && /^mark:[^:]+:[0-9]+:comment$/.test(key);
}

async function confirmReplicaPush(
  callDaemon: CloudCall,
  body: JsonObject,
  revision: string,
): Promise<JsonObject> {
  if (!Object.prototype.hasOwnProperty.call(body, "expected")) {
    fail("replica_push confirmation requires the exact preview `expected` metadata");
  }
  const expected = parseReplicaPushExpectation(body.expected);
  if (!expected) fail("expected must match the replica push preview metadata");
  const plan = await daemonObject(callDaemon, {
    op: "replica_push",
    revisions: [revision],
    confirm: false,
  });
  const freshResult = replicaPushResult(plan);
  if (freshResult.status !== "pending-confirmation") {
    badResponse("The daemon returned an unexpected replica push plan status");
  }
  const fresh = replicaPushExpectation(freshResult);
  if (!expectationsEqual(expected, fresh)) {
    stale("The frozen revision preview changed since it was shown; preview the upload again before confirming");
  }
  return daemonObject(callDaemon, { op: "replica_push", revisions: [revision], confirm: true });
}

async function confirmReplicaPull(
  callDaemon: CloudCall,
  body: JsonObject,
  revisions: string[],
): Promise<JsonObject> {
  if (!Object.prototype.hasOwnProperty.call(body, "expected")) {
    fail("replica_pull confirmation requires the exact `expected` replica metadata from the listing");
  }
  const expected = parseReplicaListExpectation(body.expected);
  if (!expected) fail("expected must be a non-empty array of replica { revision, object, bytes }");
  const expectedByRevision = new Map(expected.map((entry) => [entry.revision, entry]));
  if (expectedByRevision.size !== expected.length) fail("expected must not repeat revisions");
  if (expectedByRevision.size !== revisions.length || revisions.some((revision) => !expectedByRevision.has(revision))) {
    fail("expected must describe exactly the requested revisions");
  }
  const fresh = replicaListRows(await daemonObject(callDaemon, { op: "replica_list" }));
  for (const revision of revisions) {
    const want = expectedByRevision.get(revision);
    const row = fresh.find((entry) => entry.revision === revision);
    if (!want || !row || row.object !== want.object || row.bytes !== want.bytes) {
      stale("The remote replica list changed since it was previewed; refresh remote replicas before pulling");
    }
  }
  return daemonObject(callDaemon, { op: "replica_pull", revisions });
}

async function confirmEnable(
  callDaemon: CloudCall,
  body: JsonObject,
  enabled: boolean,
  includeComments: boolean,
): Promise<JsonObject> {
  const expected = parseOrgEnableExpectation(body.expected);
  if (!expected) fail("expected must carry the current { enabled, include_comments } organization settings");
  const plan = await daemonObject(callDaemon, {
    op: "replica_org_enable",
    enabled,
    include_comments: includeComments,
    confirm: false,
  });
  if (
    typeof plan.enabled !== "boolean"
    || typeof plan.include_comments !== "boolean"
    || plan.confirmed !== false
  ) {
    badResponse("The daemon returned an unexpected organization enable plan");
  }
  const fresh = orgEnableExpectation({
    enabled: plan.enabled,
    include_comments: plan.include_comments,
  });
  if (!expectationsEqual(expected, fresh)) {
    stale("Organization sync settings changed since the status was read; refresh before confirming");
  }
  return daemonObject(callDaemon, {
    op: "replica_org_enable",
    enabled,
    include_comments: includeComments,
    confirm: true,
  });
}

async function confirmOrgSync(
  callDaemon: CloudCall,
  body: JsonObject,
  push: boolean,
): Promise<JsonObject> {
  const expected = parseOrgPreviewExpectation(body.expected);
  if (!expected) fail("expected must be the compact preview expectation from replica_org_preview");
  const direction = push ? "push" : "pull";
  const preview = await daemonObject(callDaemon, { op: "replica_org_preview", direction });
  if (preview.preview !== true || preview.writes !== false) {
    badResponse("The daemon returned an unexpected organization sync preview");
  }
  if (preview.enabled !== true) {
    stale("Organization sync is disabled; enable it before pushing or pulling");
  }
  const fresh = orgPreviewExpectation(preview as unknown as OrgPreviewView);
  if (!expectationsEqual(expected, fresh)) {
    stale("The organization sync preview changed since it was shown; preview again before confirming");
  }
  return daemonObject(callDaemon, { op: push ? "replica_org_push" : "replica_org_pull", confirm: true });
}

async function confirmResolve(callDaemon: CloudCall, body: JsonObject): Promise<JsonObject> {
  const key = requiredString(body.key, "key", MAX_KEY);
  const hasChoose = body.choose !== undefined;
  const hasAction = body.action !== undefined;
  if (hasChoose === hasAction) fail("replica_org_resolve requires exactly one of `choose` or `action`");
  let choose: string | null = null;
  let action: "set" | "delete" | null = null;
  if (hasChoose) {
    if (body.value !== undefined) fail("choose resolutions must not include `value`");
    choose = requiredString(body.choose, "choose", 256);
    if (!CANDIDATE_OP.test(choose)) {
      fail("choose must be a conflict candidate operation id such as `instance:3`");
    }
  } else {
    if (body.action !== "set" && body.action !== "delete") {
      fail("action must be `set` or `delete`");
    }
    action = body.action;
    if (action === "delete" && body.value !== undefined) {
      fail("delete resolutions must not include `value`");
    }
    if (action === "set" && !isObject(body.value)) {
      fail("set resolutions require a JSON object `value`");
    }
    if (action === "set") {
      const encoded = JSON.stringify(body.value);
      if (encoded.length > MAX_VALUE_BYTES) fail("resolution value is too large");
    }
  }

  const status = await daemonObject(callDaemon, { op: "replica_org_status" });
  if (status.enabled !== true) {
    stale("Organization sync is disabled; enable it before resolving conflicts");
  }
  const commentsVisible = status.include_comments === true;
  const conflicts = conflictsFromStatus(status).filter(
    (entry) => commentsVisible || !isCommentConflictKey(entry.key),
  );

  if (choose !== null) {
    const conflict = conflicts.find((entry) => entry.key === key);
    if (!conflict) {
      stale("This conflict no longer exists; refresh organization sync status before resolving");
    }
    if (choose === "delete") {
      fail("choose must name a real conflict candidate operation id; select a delete candidate instead");
    }
    const candidates = Array.isArray(conflict.candidates) ? conflict.candidates : [];
    if (!candidates.some((candidate) => isObject(candidate) && candidate.op === choose)) {
      stale("The conflict candidates changed since they were shown; refresh before resolving");
    }
    return daemonObject(callDaemon, { op: "replica_org_resolve", key, choose });
  }

  // The web bridge accepts no arbitrary key/value writes. The only `action`
  // path is resolving a `collection_name` collision by deleting one of the
  // conflicting collections or renaming one of them (server keeps its rules).
  const directConflict = conflicts.find((entry) => entry.key === key);
  const collision = conflicts.find((entry) => {
    if (entry.kind !== "name_collision") return false;
    if (typeof entry.key !== "string" || !entry.key.startsWith("collection_name:")) return false;
    if (entry.key === key) return true;
    return Array.isArray(entry.candidates)
      && entry.candidates.some((candidate) => isObject(candidate) && candidate.key === key);
  });
  if (directConflict && !collision) {
    fail(
      "the web bridge only accepts `choose` with a real conflict candidate; arbitrary resolution writes are not available",
    );
  }
  if (!collision) {
    stale("The conflict or collection candidate no longer exists; refresh organization sync status before resolving");
  }
  const candidates = Array.isArray(collision.candidates) ? collision.candidates : [];
  const value = body.value;
  let targetKey = key;
  let candidate = candidates.find(
    (entry): entry is JsonObject => isObject(entry) && entry.key === key,
  );
  if (!candidate) {
    const requestedId = isObject(value) && typeof value.id === "string" ? value.id : "";
    if (action !== "set" || !requestedId) {
      stale("The name-collision candidate changed since it was shown; refresh before resolving");
    }
    candidate = candidates.find(
      (entry): entry is JsonObject => isObject(entry)
        && (entry.id === requestedId || entry.key === `collection:${requestedId}`),
    );
    if (!candidate || typeof candidate.key !== "string") {
      stale("The name-collision candidate changed since it was shown; refresh before resolving");
    }
    targetKey = candidate.key;
  }
  if (!candidate) {
    stale("The name-collision candidate changed since it was shown; refresh before resolving");
  }
  const candidateId = typeof candidate.id === "string" && candidate.id.length > 0
    ? candidate.id
    : targetKey.startsWith("collection:")
      ? targetKey.slice("collection:".length)
      : "";
  if (!candidateId || targetKey !== `collection:${candidateId}`) {
    stale("The name-collision candidate does not match the requested collection key");
  }
  if (action === "delete") {
    return daemonObject(callDaemon, { op: "replica_org_resolve", key: targetKey, action: "delete" });
  }
  if (!isObject(value)) fail("set resolutions require a JSON object `value`");
  for (const field of Object.keys(value)) {
    if (!["id", "name", "description", "rules"].includes(field)) {
      fail(`Unsupported field "${field}" for collection rename resolution`);
    }
  }
  if (value.id !== undefined && value.id !== candidateId) {
    stale("The collection rename target changed since it was shown; refresh before resolving");
  }
  const name = requiredString(value.name, "value.name", 64);
  const otherNames = candidates
    .filter((entry): entry is JsonObject => isObject(entry) && entry.key !== targetKey)
    .map((entry) => (typeof entry.name === "string" ? entry.name.toLowerCase() : ""))
    .filter(Boolean);
  if (otherNames.includes(name.toLowerCase())) {
    stale("That collection name still collides with another candidate; choose a different name");
  }
  // Rebuild the forwarded value from the conflict candidate identity and the
  // requested name only. The daemon retains description and rules server-side.
  return daemonObject(callDaemon, {
    op: "replica_org_resolve",
    key: targetKey,
    action: "set",
    value: { id: candidateId, name },
  });
}
async function buildAndRun(
  body: JsonObject,
  callDaemon: CloudCall = studioCloudRequest,
): Promise<JsonObject> {
  const op = body.op;
  if (typeof op !== "string") fail("`op` must be a string");

  switch (op) {
    case "drive_status": {
      checkFields(body, ["session"]);
      const request: JsonObject = { op };
      if (body.session !== undefined) request.session = sessionField(body.session);
      return daemonObject(callDaemon, request);
    }
    case "drive_policy":
    case "drive_versions": {
      checkFields(body, ["session"]);
      return daemonObject(callDaemon, { op, session: sessionField(body.session) });
    }
    case "drive_policies": {
      checkFields(body, ["limit"]);
      const request: JsonObject = { op };
      if (body.limit !== undefined) request.limit = boundedInteger(body.limit, "limit", 1, 1_000);
      return daemonObject(callDaemon, request);
    }
    case "drive_policy_set": {
      checkFields(body, ["session", "expected", "policy", "confirm"]);
      requireConfirm(body);
      const session = sessionField(body.session);
      const expected = boundedInteger(body.expected, "expected", 0, MAX_POLICY_REVISION);
      const policy = parsePolicyFields(body.policy);
      const fresh = await daemonObject(callDaemon, { op: "drive_policy", session });
      if (fresh.revision !== expected) {
        stale(
          `Policy revision changed for ${session}: expected ${expected}, current ${String(fresh.revision)}; refresh before saving`,
        );
      }
      return daemonObject(callDaemon, { op, session, expected, policy });
    }
    case "drive_pull": {
      checkFields(body, ["sessions", "mode", "confirm"]);
      requireConfirm(body);
      const sessions = parseSessions(body.sessions);
      let mode = "auto";
      if (body.mode !== undefined) {
        if (body.mode !== "auto" && body.mode !== "all") fail("mode must be `auto` or `all`");
        mode = body.mode;
      }
      return daemonObject(callDaemon, { op, mode, sessions });
    }
    case "drive_restore_version": {
      checkFields(body, ["session", "version", "expected", "confirm"]);
      requireConfirm(body);
      const session = sessionField(body.session);
      const version = sha256Field(body.version, "version");
      const expected = expectedHeadField(body.expected);
      const fresh = await daemonObject(callDaemon, { op: "drive_versions", session });
      if (typeof fresh.cas_head !== "string" || !Array.isArray(fresh.versions)) {
        badResponse("The daemon returned an unexpected version history payload");
      }
      if (fresh.cas_head !== expected) {
        stale(
          `Cloud version head changed for ${session}: expected ${expected}, current ${fresh.cas_head}; refresh history before restoring`,
        );
      }
      if (!fresh.versions.some((entry) => isObject(entry) && entry.content_hash === version)) {
        stale("The selected frozen version is no longer in the cloud history; refresh history");
      }
      return daemonObject(callDaemon, { op, session, version, expected });
    }
    case "replica_status":
    case "replica_list":
    case "replica_org_status": {
      checkFields(body, []);
      return daemonObject(callDaemon, { op });
    }
    case "replica_push": {
      checkFields(body, ["revision", "confirm", "expected"]);
      const revision = sha256Field(body.revision, "revision");
      const confirm = booleanField(body.confirm, "confirm");
      if (confirm) return confirmReplicaPush(callDaemon, body, revision);
      if (body.expected !== undefined) fail("expected is only valid when confirm is true");
      return daemonObject(callDaemon, { op, revisions: [revision], confirm: false });
    }
    case "replica_pull": {
      checkFields(body, ["revisions", "expected", "confirm"]);
      requireConfirm(body);
      const revisions = parseRevisions(body.revisions);
      return confirmReplicaPull(callDaemon, body, revisions);
    }
    case "replica_org_preview": {
      checkFields(body, ["direction"]);
      let direction = "sync";
      if (body.direction !== undefined) {
        if (body.direction !== "sync" && body.direction !== "pull") {
          fail("direction must be `sync` or `pull`");
        }
        direction = body.direction;
      }
      return daemonObject(callDaemon, { op, direction });
    }
    case "replica_org_enable": {
      checkFields(body, ["enabled", "include_comments", "expected", "confirm"]);
      requireConfirm(body);
      const enabled = booleanField(body.enabled, "enabled");
      const includeComments = body.include_comments === undefined
        ? false
        : booleanField(body.include_comments, "include_comments");
      return confirmEnable(callDaemon, body, enabled, includeComments);
    }
    case "replica_org_push":
      checkFields(body, ["expected", "confirm"]);
      requireConfirm(body);
      return confirmOrgSync(callDaemon, body, true);
    case "replica_org_pull":
      checkFields(body, ["expected", "confirm"]);
      requireConfirm(body);
      return confirmOrgSync(callDaemon, body, false);
    case "replica_org_resolve":
      checkFields(body, ["key", "choose", "action", "value", "confirm"]);
      requireConfirm(body);
      return confirmResolve(callDaemon, body);
    default:
      fail(`Unsupported cloud bridge operation "${op}"`);
  }
}

export async function handleStudioCloudPost(
  request: Request,
  callDaemon: (request: Record<string, unknown>) => Promise<unknown> = studioCloudRequest,
): Promise<Response> {
  const access = accessRejection(request);
  if (access) return access;
  const rejection = mutationRejection(request, { requireOrigin: true });
  if (rejection) return rejection;

  const body = await readJsonObject(request);
  if (!body) return NextResponse.json({ error: "Expected a JSON object body" }, { status: 400 });

  let payload: JsonObject;
  try {
    payload = await buildAndRun(body, callDaemon);
  } catch (error) {
    if (error instanceof CloudRequestError) {
      return NextResponse.json({ error: error.message }, { status: error.status });
    }
    if (error instanceof CloudResponseError) {
      return NextResponse.json({ error: error.message }, { status: 502 });
    }
    return NextResponse.json({ error: (error as Error).message }, { status: 500 });
  }
  return NextResponse.json(payload);
}
