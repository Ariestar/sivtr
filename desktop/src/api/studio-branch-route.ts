/**
 * Server-side request validation and response projection for the local branch
 * management operations: `branch_graph`, `branch_compare`, `branch_merge`
 * and `branch_workspace`.
 *
 * The local route never forwards a client body. Requests are rebuilt from an
 * operation-specific field allowlist with strict bounds; selectors are limited
 * to immutable `revision:<64 hex>` and `branch:<id>` forms, and merge bases and
 * donors are always immutable revision hashes. Responses are projected onto an
 * explicit field whitelist so daemon-only data (for example the workspace
 * checkpoint repository path) never reaches the browser.
 */
import type { JsonObject } from "./api-request";

export const BRANCH_STUDIO_OPS = [
  "branch_graph",
  "branch_compare",
  "branch_merge",
  "branch_workspace",
] as const;

export type BranchStudioOp = (typeof BRANCH_STUDIO_OPS)[number];

export class BranchRequestError extends Error {}
export class BranchResponseError extends Error {}

const SHA256 = /^[0-9a-f]{64}$/;
const CONTROL = /[\u0000-\u001f\u007f]/;
const MAX_NAME = 256;
const MAX_CHECKPOINT = 256;
const MAX_ID = 1_024;
const MAX_MERGE_SOURCES = 128;
const MAX_INDICES = 10_000;
const MAX_MERGE_INDEX = 100_000;
const MAX_MERGE_AT = 100_001;
const RELATIONSHIPS = new Set([
  "same",
  "left_is_ancestor",
  "right_is_ancestor",
  "diverged",
  "unrelated",
]);

export type BranchRequestPlan = {
  request: JsonObject;
  verification: { preview: JsonObject; expected_revision: string } | null;
};

export function isBranchStudioOp(value: unknown): value is BranchStudioOp {
  return typeof value === "string" && (BRANCH_STUDIO_OPS as readonly string[]).includes(value);
}

export function isBranchConflictMessage(message: string): boolean {
  return /conflict/i.test(message);
}

function failRequest(message: string): never {
  throw new BranchRequestError(message);
}

function badResponse(message: string): never {
  throw new BranchResponseError(message);
}

function isObject(value: unknown): value is JsonObject {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

function assertFields(
  body: JsonObject,
  allowed: readonly string[],
  label: string,
): void {
  const allowedKeys = new Set(allowed);
  for (const key of Object.keys(body)) {
    if (!allowedKeys.has(key)) failRequest(`Unsupported field "${key}" for ${label}`);
  }
}

function requiredString(value: unknown, field: string, max: number): string {
  if (typeof value !== "string") failRequest(`${field} must be a string`);
  const trimmed = value.trim();
  if (!trimmed) failRequest(`${field} must not be empty`);
  if (trimmed.length > max) failRequest(`${field} is too long`);
  if (CONTROL.test(trimmed)) failRequest(`${field} contains control characters`);
  return trimmed;
}

/**
 * Accept an immutable revision as either a bare 64-hex hash or
 * `revision:<64 hex>`. Returns the validated input for forwarding and the bare
 * hash for local comparisons.
 */
function revisionInputField(value: unknown, field: string): { input: string; hash: string } {
  if (typeof value !== "string") {
    failRequest(`${field} must be a 64-character lowercase hex revision`);
  }
  const input = value.trim();
  const hash = input.startsWith("revision:") ? input.slice("revision:".length) : input;
  if (!SHA256.test(hash)) {
    failRequest(`${field} must be a 64-character lowercase hex revision`);
  }
  return { input, hash };
}

function boundedInteger(value: unknown, field: string, min: number, max: number): number {
  if (typeof value !== "number" || !Number.isSafeInteger(value) || value < min || value > max) {
    failRequest(`${field} must be an integer between ${min} and ${max}`);
  }
  return value;
}

/**
 * Version selectors accepted from the browser: immutable revision hashes,
 * branch ids, and named local Studio views/checkpoints (which the daemon
 * freezes to a revision for workspace links). Source/session selectors, bare
 * names and paths are rejected.
 */
function selectorField(value: unknown, field: string): string {
  if (typeof value !== "string") {
    failRequest(`${field} must be a version selector`);
  }
  const selector = value.trim();
  if (!selector || selector.length > MAX_ID) failRequest(`${field} is invalid or too long`);
  if (CONTROL.test(selector)) failRequest(`${field} contains control characters`);
  if (selector.startsWith("revision:")) {
    const hash = selector.slice("revision:".length);
    if (!SHA256.test(hash)) {
      failRequest(`${field} revision selector must be revision:<64 lowercase hex>`);
    }
    return selector;
  }
  if (selector.startsWith("branch:")) {
    const branch = selector.slice("branch:".length);
    if (!branch || branch.length > MAX_ID) failRequest(`${field} branch id must not be empty`);
    return selector;
  }
  if (selector.startsWith("view:") || selector.startsWith("checkpoint:")) {
    const prefix = selector.startsWith("view:") ? "view:" : "checkpoint:";
    const name = selector.slice(prefix.length);
    if (!name || name.length > MAX_NAME) failRequest(`${field} ${prefix} name must not be empty`);
    return selector;
  }
  if (SHA256.test(selector)) return selector;
  failRequest(
    `${field} must be revision:<64 hex>, branch:<id>, view:<name>, checkpoint:<name>, or a 64-hex revision hash`,
  );
}

function branchFocusField(value: unknown): string {
  const branch = requiredString(value, "branch", MAX_ID);
  if (branch.startsWith("revision:")) {
    failRequest("branch must be a branch id, not a revision selector");
  }
  return branch;
}

function parseMergeIndices(value: unknown, field: string): number[] {
  if (!Array.isArray(value) || value.length === 0) {
    failRequest(`${field} must be a non-empty array of 1-based donor positions`);
  }
  if (value.length > MAX_INDICES) failRequest(`${field} is too long`);
  const indices = value.map((entry) => boundedInteger(entry, field, 1, MAX_MERGE_INDEX));
  if (new Set(indices).size !== indices.length) {
    failRequest(`${field} must not contain duplicates`);
  }
  return indices;
}

function buildGraphRequest(body: JsonObject): JsonObject {
  assertFields(body, ["op", "branch", "revision"], "branch_graph");
  const branch = body.branch !== undefined ? branchFocusField(body.branch) : undefined;
  const revision = body.revision !== undefined
    ? revisionInputField(body.revision, "revision").input
    : undefined;
  if (branch !== undefined && revision !== undefined) {
    failRequest("branch_graph accepts at most one focus selector");
  }
  const request: JsonObject = { op: "branch_graph" };
  if (branch !== undefined) request.branch = branch;
  if (revision !== undefined) request.revision = revision;
  return request;
}

function buildCompareRequest(body: JsonObject): JsonObject {
  assertFields(body, ["op", "left", "right"], "branch_compare");
  return {
    op: "branch_compare",
    left: selectorField(body.left, "left"),
    right: selectorField(body.right, "right"),
  };
}

function buildMergeRequest(body: JsonObject): BranchRequestPlan {
  assertFields(
    body,
    ["op", "base", "sources", "preview", "preview_revision"],
    "branch_merge",
  );
  const base = revisionInputField(body.base, "base");
  if (!Array.isArray(body.sources) || body.sources.length === 0) {
    failRequest("sources must be a non-empty array");
  }
  if (body.sources.length > MAX_MERGE_SOURCES) {
    failRequest(`sources is too long; expected at most ${MAX_MERGE_SOURCES}`);
  }
  const sources = body.sources.map((entry, index) => {
    if (!isObject(entry)) failRequest(`sources[${index}] must be an object`);
    assertFields(entry, ["revision", "indices", "at"], `sources[${index}]`);
    const revision = revisionInputField(entry.revision, `sources[${index}].revision`);
    const source: JsonObject = {
      revision: revision.input,
      indices: parseMergeIndices(entry.indices, `sources[${index}].indices`),
    };
    if (entry.at !== undefined) {
      source.at = boundedInteger(entry.at, `sources[${index}].at`, 1, MAX_MERGE_AT);
    }
    return source;
  });
  if (typeof body.preview !== "boolean") {
    failRequest("preview must be a boolean; preview first, then apply explicitly");
  }
  const preview = body.preview;
  const request: JsonObject = {
    op: "branch_merge",
    base: base.input,
    sources,
    preview,
  };
  if (preview) {
    if (body.preview_revision !== undefined) {
      failRequest("preview_revision is only accepted when applying a verified preview");
    }
    return { request, verification: null };
  }
  if (body.preview_revision === undefined) {
    failRequest("branch_merge apply requires preview_revision from a prior preview; run preview first");
  }
  const expectedRevision = revisionInputField(body.preview_revision, "preview_revision").hash;
  return {
    request: { ...request, preview_revision: expectedRevision },
    verification: {
      preview: { ...request, preview: true },
      expected_revision: expectedRevision,
    },
  };
}

function buildWorkspaceRequest(body: JsonObject): JsonObject {
  const action = body.action;
  if (action === "restore") {
    failRequest("Workspace restore is not available in the desktop console");
  }
  if (action !== "link" && action !== "unlink" && action !== "list") {
    failRequest("Unsupported branch_workspace action. Allowed: link, list, unlink");
  }
  assertFields(body, ["op", "action", "checkpoint", "target"], "branch_workspace");
  if (action === "link" || action === "unlink") {
    return {
      op: "branch_workspace",
      action,
      checkpoint: requiredString(body.checkpoint, "checkpoint", MAX_CHECKPOINT),
      target: selectorField(body.target, "target"),
    };
  }
  const request: JsonObject = { op: "branch_workspace", action: "list" };
  if (body.checkpoint !== undefined && body.checkpoint !== null) {
    request.checkpoint = requiredString(body.checkpoint, "checkpoint", MAX_CHECKPOINT);
  }
  if (body.target !== undefined && body.target !== null) {
    request.target = selectorField(body.target, "target");
  }
  return request;
}

export function buildBranchRequest(op: BranchStudioOp, body: JsonObject): BranchRequestPlan {
  switch (op) {
    case "branch_graph":
      return { request: buildGraphRequest(body), verification: null };
    case "branch_compare":
      return { request: buildCompareRequest(body), verification: null };
    case "branch_merge":
      return buildMergeRequest(body);
    case "branch_workspace":
      return { request: buildWorkspaceRequest(body), verification: null };
  }
}

// ---------------------------------------------------------------------------
// Response projection
// ---------------------------------------------------------------------------

function requireObject(value: unknown, label: string): JsonObject {
  if (!isObject(value)) badResponse(`The daemon returned an unexpected ${label} payload`);
  return value;
}

function requireArray(value: unknown, field: string, label: string): unknown[] {
  if (!Array.isArray(value)) badResponse(`The daemon ${label} response is missing its ${field}`);
  return value;
}

function requireString(value: unknown, field: string, label: string): string {
  if (typeof value !== "string") badResponse(`The daemon ${label} response has an invalid ${field}`);
  return value;
}

function requireNonEmptyString(value: unknown, field: string, label: string): string {
  const text = requireString(value, field, label);
  if (!text.trim()) badResponse(`The daemon ${label} response has an empty ${field}`);
  return text;
}

function requireBoolean(value: unknown, field: string, label: string): boolean {
  if (typeof value !== "boolean") badResponse(`The daemon ${label} response has an invalid ${field}`);
  return value;
}

function requireInteger(value: unknown, field: string, label: string, min = 0): number {
  if (typeof value !== "number" || !Number.isSafeInteger(value) || value < min) {
    badResponse(`The daemon ${label} response has an invalid ${field}`);
  }
  return value;
}

function nullableString(value: unknown, field: string, label: string): string | null {
  if (value === null || value === undefined) return null;
  if (typeof value !== "string") badResponse(`The daemon ${label} response has an invalid ${field}`);
  return value;
}

function stringArray(value: unknown, field: string, label: string): string[] {
  const entries = requireArray(value, field, label);
  return entries.map((entry) => requireString(entry, field, label));
}

function projectWorkItem(value: unknown, label: string): JsonObject {
  const raw = requireObject(value, label);
  const out: JsonObject = {
    source: requireString(raw.source, "item source", label),
    revision: requireString(raw.revision, "item revision", label),
    index: requireInteger(raw.index, "item index", label, 1),
    kind: requireString(raw.kind, "item kind", label),
  };
  if (raw.record_ref !== undefined) {
    out.record_ref = requireString(raw.record_ref, "item record_ref", label);
  }
  if (!Object.prototype.hasOwnProperty.call(raw, "value")) {
    badResponse(`The daemon ${label} payload is missing an item value`);
  }
  out.value = raw.value;
  return out;
}

function nullableWorkItem(value: unknown, label: string): JsonObject | null {
  if (value === null || value === undefined) return null;
  return projectWorkItem(value, label);
}

function projectDiffChanges(value: unknown, label: string): JsonObject[] {
  return requireArray(value, "diff changes", label).map((entry) => {
    const change = requireObject(entry, label);
    return {
      index: requireInteger(change.index, "diff change index", label, 1),
      before: nullableWorkItem(change.before, label),
      after: nullableWorkItem(change.after, label),
    };
  });
}

function projectDiffReport(
  value: unknown,
  label: string,
  options: { sides: boolean; changes: boolean },
): JsonObject {
  const raw = requireObject(value, label);
  const out: JsonObject = {};
  if (options.sides) {
    out.left = requireString(raw.left, "diff left", label);
    out.right = requireString(raw.right, "diff right", label);
  }
  out.changed = requireInteger(raw.changed, "diff changed", label, 0);
  out.added = requireInteger(raw.added, "diff added", label, 0);
  out.removed = requireInteger(raw.removed, "diff removed", label, 0);
  out.unchanged = requireInteger(raw.unchanged, "diff unchanged", label, 0);
  if (options.changes) {
    out.changes = projectDiffChanges(raw.changes, label);
  } else if (raw.changes !== undefined) {
    out.changes = projectDiffChanges(raw.changes, label);
  }
  return out;
}

function projectSourceRef(value: unknown, label: string): JsonObject {
  const raw = requireObject(value, label);
  return {
    source: requireString(raw.source, "source", label),
    revision: requireString(raw.revision, "source revision", label),
    items: requireInteger(raw.items, "source items", label, 0),
  };
}

function projectWorkspaceRef(value: unknown, label: string): JsonObject {
  const raw = requireObject(value, label);
  const out: JsonObject = {
    checkpoint: requireString(raw.checkpoint, "workspace checkpoint", label),
    label: nullableString(raw.label, "workspace label", label),
    target_kind: requireString(raw.target_kind, "workspace target_kind", label),
    target_id: requireString(raw.target_id, "workspace target_id", label),
    source: requireString(raw.source, "workspace source", label),
  };
  if (raw.revision !== undefined) {
    out.revision = nullableString(raw.revision, "workspace revision", label);
  }
  if (raw.created_at !== undefined) {
    out.created_at = nullableString(raw.created_at, "workspace created_at", label);
  }
  return out;
}

function projectGraphNode(value: unknown, label: string): JsonObject {
  const raw = requireObject(value, label);
  const out: JsonObject = {
    id: requireNonEmptyString(raw.id, "node id", label),
    kind: requireNonEmptyString(raw.kind, "node kind", label),
  };
  if (raw.canonical_id !== undefined) {
    out.canonical_id = requireString(raw.canonical_id, "node canonical_id", label);
  }
  if (raw.revision !== undefined) {
    out.revision = requireString(raw.revision, "node revision", label);
  }
  if (raw.snapshot_revision !== undefined) {
    out.snapshot_revision = requireString(raw.snapshot_revision, "node snapshot_revision", label);
  }
  if (raw.available !== undefined) {
    out.available = requireBoolean(raw.available, "node available", label);
  }
  if (raw.item_count !== undefined) {
    out.item_count = requireInteger(raw.item_count, "node item_count", label, 0);
  }
  if (raw.local_only !== undefined) {
    out.local_only = requireBoolean(raw.local_only, "node local_only", label);
  }
  if (raw.sources !== undefined) {
    out.sources = requireArray(raw.sources, "node sources", label)
      .map((entry) => projectSourceRef(entry, label));
  }
  if (raw.views !== undefined) out.views = stringArray(raw.views, "node views", label);
  if (raw.checkpoints !== undefined) {
    out.checkpoints = stringArray(raw.checkpoints, "node checkpoints", label);
  }
  if (raw.workspace_checkpoints !== undefined) {
    out.workspace_checkpoints = requireArray(
      raw.workspace_checkpoints,
      "node workspace_checkpoints",
      label,
    ).map((entry) => projectWorkspaceRef(entry, label));
  }
  out.parents = stringArray(raw.parents, "node parents", label);
  out.children = stringArray(raw.children, "node children", label);
  return out;
}

function projectGraphEdge(value: unknown, label: string): JsonObject {
  const raw = requireObject(value, label);
  const out: JsonObject = {
    from: requireNonEmptyString(raw.from, "edge from", label),
    to: requireNonEmptyString(raw.to, "edge to", label),
    relation: requireNonEmptyString(raw.relation, "edge relation", label),
  };
  if (raw.parent_revision !== undefined) {
    out.parent_revision = requireString(raw.parent_revision, "edge parent_revision", label);
  }
  if (raw.provenance !== undefined) out.provenance = raw.provenance;
  out.diff = raw.diff === undefined || raw.diff === null
    ? null
    : projectDiffReport(raw.diff, label, { sides: false, changes: false });
  return out;
}

function projectCycles(value: unknown, label: string): JsonObject[] {
  return requireArray(value, "cycles", label).map((entry) => {
    const cycle = requireObject(entry, label);
    return {
      nodes: stringArray(cycle.nodes, "cycle nodes", label),
      edges: requireArray(cycle.edges, "cycle edges", label).map((edgeEntry) => {
        const edge = requireObject(edgeEntry, label);
        return {
          from: requireString(edge.from, "cycle edge from", label),
          to: requireString(edge.to, "cycle edge to", label),
          relation: requireString(edge.relation, "cycle edge relation", label),
        };
      }),
    };
  });
}

function projectDuplicates(value: unknown, label: string): JsonObject[] {
  return requireArray(value, "duplicates", label).map((entry) => {
    const duplicate = requireObject(entry, label);
    const out: JsonObject = {
      from: requireString(duplicate.from, "duplicate from", label),
      to: requireString(duplicate.to, "duplicate to", label),
      relation: requireString(duplicate.relation, "duplicate relation", label),
      count: requireInteger(duplicate.count, "duplicate count", label, 1),
    };
    if (duplicate.parent_revision !== undefined) {
      out.parent_revision = nullableString(
        duplicate.parent_revision,
        "duplicate parent_revision",
        label,
      );
    }
    return out;
  });
}

function projectGraph(result: unknown): JsonObject {
  const label = "branch_graph";
  const raw = requireObject(result, label);
  const out: JsonObject = {
    nodes: requireArray(raw.nodes, "nodes", label)
      .map((entry) => projectGraphNode(entry, label)),
    edges: requireArray(raw.edges, "edges", label)
      .map((entry) => projectGraphEdge(entry, label)),
    cycles: projectCycles(raw.cycles, label),
    duplicates: projectDuplicates(raw.duplicates, label),
    warnings: stringArray(raw.warnings, "warnings", label),
    node_count: requireInteger(raw.node_count, "node_count", label, 0),
    edge_count: requireInteger(raw.edge_count, "edge_count", label, 0),
  };
  if (raw.focus !== undefined) out.focus = requireString(raw.focus, "focus", label);
  return out;
}

function projectResolvedSelector(value: unknown, label: string): JsonObject {
  const raw = requireObject(value, label);
  return {
    selector: requireString(raw.selector, "selector", label),
    resolved_as: requireString(raw.resolved_as, "resolved_as", label),
    node: requireString(raw.node, "node", label),
    kind: requireString(raw.kind, "kind", label),
    canonical_id: nullableString(raw.canonical_id, "canonical_id", label),
    branch: nullableString(raw.branch, "branch", label),
    revision: nullableString(raw.revision, "revision", label),
  };
}

function projectRelationship(value: unknown, label: string): string {
  const relationship = requireString(value, "relationship", label);
  if (!RELATIONSHIPS.has(relationship)) {
    badResponse(`The daemon ${label} response has an unsupported relationship`);
  }
  return relationship;
}

function projectCompareDiff(value: unknown, label: string): JsonObject {
  return projectDiffReport(value, label, { sides: true, changes: true });
}

function projectCompare(result: unknown): JsonObject {
  const label = "branch_compare";
  const raw = requireObject(result, label);
  return {
    left: projectResolvedSelector(raw.left, label),
    right: projectResolvedSelector(raw.right, label),
    relationship: projectRelationship(raw.relationship, label),
    first_fork_point: nullableString(raw.first_fork_point, "first_fork_point", label),
    first_fork_points: stringArray(raw.first_fork_points, "first_fork_points", label),
    common_ancestors: stringArray(raw.common_ancestors, "common_ancestors", label),
    left_upstream: stringArray(raw.left_upstream, "left_upstream", label),
    right_upstream: stringArray(raw.right_upstream, "right_upstream", label),
    left_revision: nullableString(raw.left_revision, "left_revision", label),
    right_revision: nullableString(raw.right_revision, "right_revision", label),
    common_sources: requireArray(raw.common_sources, "common_sources", label).map((entry) => {
      const source = requireObject(entry, label);
      return {
        source: requireString(source.source, "source", label),
        left_snapshots: stringArray(source.left_snapshots, "left_snapshots", label),
        right_snapshots: stringArray(source.right_snapshots, "right_snapshots", label),
        snapshots_match: requireBoolean(source.snapshots_match, "snapshots_match", label),
      };
    }),
    source_changed: requireBoolean(raw.source_changed, "source_changed", label),
    diff: raw.diff === null || raw.diff === undefined
      ? null
      : projectCompareDiff(raw.diff, label),
    cycles: projectCycles(raw.cycles, label),
    duplicates: projectDuplicates(raw.duplicates, label),
    warnings: stringArray(raw.warnings, "warnings", label),
  };
}

function projectMergeSummaryItem(value: unknown, label: string): JsonObject {
  const raw = requireObject(value, label);
  return {
    source: requireString(raw.source, "source item source", label),
    revision: requireString(raw.revision, "source item revision", label),
    index: requireInteger(raw.index, "source item index", label, 1),
    kind: requireString(raw.kind, "source item kind", label),
    record_ref: nullableString(raw.record_ref, "source item record_ref", label),
  };
}

function projectMergeSource(value: unknown, label: string): JsonObject {
  const raw = requireObject(value, label);
  return {
    selector: requireString(raw.selector, "source selector", label),
    resolved_as: requireString(raw.resolved_as, "source resolved_as", label),
    revision: requireString(raw.revision, "source revision", label),
    branch: nullableString(raw.branch, "source branch", label),
    indices: requireArray(raw.indices, "source indices", label)
      .map((entry) => requireInteger(entry, "source index", label, 1)),
    at: requireInteger(raw.at, "source at", label, 1),
    count: requireInteger(raw.count, "source count", label, 0),
    items: requireArray(raw.items, "source items", label)
      .map((entry) => projectMergeSummaryItem(entry, label)),
  };
}

function projectMergeLineage(value: unknown, label: string): JsonObject {
  const raw = requireObject(value, label);
  return {
    parents: requireArray(raw.parents, "lineage parents", label).map((entry) => {
      const parent = requireObject(entry, label);
      if (!Object.prototype.hasOwnProperty.call(parent, "provenance")) {
        badResponse(`The daemon ${label} response is missing parent provenance`);
      }
      return {
        kind: requireString(parent.kind, "parent kind", label),
        id: requireString(parent.id, "parent id", label),
        revision: requireString(parent.revision, "parent revision", label),
        relation: requireString(parent.relation, "parent relation", label),
        provenance: parent.provenance,
      };
    }),
    sources: requireArray(raw.sources, "lineage sources", label)
      .map((entry) => projectSourceRef(entry, label)),
    recorded: requireBoolean(raw.recorded, "lineage recorded", label),
  };
}

function projectMergeHead(value: unknown, label: string): JsonObject | null {
  if (value === null || value === undefined) return null;
  const raw = requireObject(value, label);
  const out: JsonObject = {
    name: requireString(raw.name, "head name", label),
    expected: nullableString(raw.expected, "head expected", label),
    previous: nullableString(raw.previous, "head previous", label),
    revision: requireString(raw.revision, "head revision", label),
    moved: requireBoolean(raw.moved, "head moved", label),
    applied: requireBoolean(raw.applied, "head applied", label),
  };
  if (raw.would_move !== undefined) {
    out.would_move = requireBoolean(raw.would_move, "head would_move", label);
  }
  return out;
}

function projectMerge(result: unknown): JsonObject {
  const label = "branch_merge";
  const raw = requireObject(result, label);
  const base = requireObject(raw.base, label);
  const out: JsonObject = {
    preview: requireBoolean(raw.preview, "preview", label),
    applied: requireBoolean(raw.applied, "applied", label),
    created: requireBoolean(raw.created, "created", label),
    revision: requireNonEmptyString(raw.revision, "revision", label),
    revision_preexisting: requireBoolean(raw.revision_preexisting, "revision_preexisting", label),
    item_count: requireInteger(raw.item_count, "item_count", label, 0),
    items: requireArray(raw.items, "items", label)
      .map((entry) => projectWorkItem(entry, label)),
    base: {
      selector: requireString(base.selector, "base selector", label),
      resolved_as: requireString(base.resolved_as, "base resolved_as", label),
      revision: requireString(base.revision, "base revision", label),
      branch: nullableString(base.branch, "base branch", label),
    },
    sources: requireArray(raw.sources, "sources", label)
      .map((entry) => projectMergeSource(entry, label)),
    lineage: projectMergeLineage(raw.lineage, label),
    head: projectMergeHead(raw.head, label),
    diff: projectCompareDiff(raw.diff, label),
  };
  if (raw.would_create_revision !== undefined) {
    out.would_create_revision = requireBoolean(
      raw.would_create_revision,
      "would_create_revision",
      label,
    );
  }
  return out;
}

function projectWorkspaceTarget(value: unknown, label: string, includeRevision: boolean): JsonObject {
  const raw = requireObject(value, label);
  const out: JsonObject = {
    kind: requireString(raw.kind, "target kind", label),
    id: requireString(raw.id, "target id", label),
  };
  if (includeRevision) {
    out.revision = nullableString(raw.revision, "target revision", label);
  }
  return out;
}

function projectWorkspaceLinkResult(raw: JsonObject, label: string): JsonObject {
  return {
    linked: requireBoolean(raw.linked, "linked", label),
    created: requireBoolean(raw.created, "created", label),
    target: projectWorkspaceTarget(raw.target, label, true),
    checkpoint: requireString(raw.checkpoint, "checkpoint", label),
    checkpoint_revision: nullableString(raw.checkpoint_revision, "checkpoint_revision", label),
  };
}

function projectWorkspaceUnlinkResult(raw: JsonObject, label: string): JsonObject {
  return {
    unlinked: requireBoolean(raw.unlinked, "unlinked", label),
    target: projectWorkspaceTarget(raw.target, label, true),
    checkpoint: requireString(raw.checkpoint, "checkpoint", label),
    removed: requireInteger(raw.removed, "removed", label, 0),
    explicit_removed: requireInteger(raw.explicit_removed, "explicit_removed", label, 0),
    implicit_removed: requireInteger(raw.implicit_removed, "implicit_removed", label, 0),
  };
}

function projectWorkspaceList(raw: JsonObject, label: string): JsonObject {
  const links = requireArray(raw.links, "links", label).map((entry) => {
    const link = requireObject(entry, label);
    const target = requireObject(link.target, label);
    // `repo` and any other daemon-only fields stay out of the browser payload.
    return {
      checkpoint: requireString(link.checkpoint, "link checkpoint", label),
      target: {
        kind: requireString(target.kind, "link target kind", label),
        id: requireString(target.id, "link target id", label),
      },
      revision: nullableString(link.revision, "link revision", label),
      label: nullableString(link.label, "link label", label),
      head: nullableString(link.head, "link head", label),
      branch: nullableString(link.branch, "link branch", label),
      created_at: nullableString(link.created_at, "link created_at", label),
      source: requireString(link.source, "link source", label),
    };
  });
  return {
    links,
    count: requireInteger(raw.count, "count", label, 0),
  };
}

function projectWorkspace(result: unknown, request: JsonObject | undefined): JsonObject {
  const label = "branch_workspace";
  const raw = requireObject(result, label);
  const action = typeof request?.action === "string" ? request.action : undefined;
  if (action === "link") return projectWorkspaceLinkResult(raw, label);
  if (action === "unlink") return projectWorkspaceUnlinkResult(raw, label);
  if (action === "list") return projectWorkspaceList(raw, label);
  if ("links" in raw) return projectWorkspaceList(raw, label);
  if ("linked" in raw) return projectWorkspaceLinkResult(raw, label);
  if ("unlinked" in raw) return projectWorkspaceUnlinkResult(raw, label);
  badResponse(`The daemon returned an unexpected ${label} payload`);
}

export function projectBranchResult(
  op: BranchStudioOp,
  result: unknown,
  request?: JsonObject,
): JsonObject {
  switch (op) {
    case "branch_graph":
      return projectGraph(result);
    case "branch_compare":
      return projectCompare(result);
    case "branch_merge":
      return projectMerge(result);
    case "branch_workspace":
      return projectWorkspace(result, request);
  }
}
