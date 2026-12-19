/**
 * Field protection and attachment schema for the Web Studio adapter.
 *
 * Shared by the Next API route (strict request building and response
 * projection) and the browser (field classification, validation, batching).
 * This module has no runtime imports from other app modules so both server
 * and client code can depend on it without cycles.
 *
 * The field key is only accepted for `field_encrypt` and `field_decrypt`,
 * validated before anything is forwarded, and never included in an error or
 * response. Encryption itself stays in `sivtr-core` (`studio::field`).
 */

export const PROTECTION_OPS = [
  "field_hide",
  "field_encrypt",
  "field_decrypt",
  "attachment_list",
  "attachment_read",
  "attachment_verify",
  "attachment_refs",
  "attachment_attach",
  "attachment_detach",
] as const;

export type StudioProtectionOp = (typeof PROTECTION_OPS)[number];

export const PROTECTION_FIELDS: Record<StudioProtectionOp, readonly string[]> = {
  field_hide: ["revision", "fields"],
  field_encrypt: ["revision", "fields", "key"],
  field_decrypt: ["revision", "fields", "key"],
  attachment_list: ["revision"],
  attachment_read: ["hashes"],
  attachment_verify: ["hashes"],
  attachment_refs: ["hash"],
  attachment_attach: ["revision", "media_type", "data", "name", "expected_hash", "source"],
  attachment_detach: ["revision", "index", "source"],
};

export const FIELD_MASKED = "[masked]";
export const FIELD_HIDDEN = "[hidden]";
export const FIELD_ENVELOPE_PREFIX = "sivtr-field-v1:";

/**
 * Raw attachment limits. The backend allows 48 MiB across a read batch, but a
 * base64 JSON response at that size would cross the 64 MiB remote wire limit
 * (`MAX_MESSAGE_SIZE`). Web batches therefore stay at 16 MiB raw (~21.3 MiB
 * base64) and the adapter rejects larger responses instead of forwarding them.
 */
export const MAX_ATTACHMENT_BYTES = 16 * 1024 * 1024;
export const MAX_ATTACHMENT_BASE64_CHARS = Math.ceil(MAX_ATTACHMENT_BYTES / 3) * 4;
export const MAX_WEB_ATTACHMENT_BATCH_FILES = 16;
export const MAX_WEB_ATTACHMENT_BATCH_BYTES = 16 * 1024 * 1024;
export const MAX_DOWNLOAD_FILES = 64;
export const MAX_DOWNLOAD_TOTAL_BYTES = 48 * 1024 * 1024;
/** Fits one 16 MiB attachment encoded as base64 plus JSON fields. */
export const STUDIO_MAX_JSON_BODY_BYTES = 24 * 1024 * 1024;

const MAX_FIELD_TARGETS = 200;
const MAX_FIELD_PATH_CHARS = 1_024;
const MAX_MEDIA_TYPE_CHARS = 128;
const MAX_ATTACHMENT_NAME_BYTES = 255;
const MAX_SOURCE_BYTES = 512;
const SHA256 = /^[0-9a-f]{64}$/;
const HEX_KEY = /^[0-9a-fA-F]{64}$/;
const JSON_POINTER = /^(?:\/(?:[^~/]|~[01])*)+$/;
const MEDIA_TYPE = /^[A-Za-z0-9][A-Za-z0-9!#$&^_.+-]*\/[A-Za-z0-9][A-Za-z0-9!#$&^_.+-]*$/;
const CONTROL_CHARS = /[\u0000-\u001f\u007f]/;
const UTF8 = new TextEncoder();

type JsonObject = Record<string, unknown>;

export type ProtectionResult<T = unknown> =
  | { ok: true; value: T }
  | { ok: false; error: string };

export type StudioFieldClassification = "plain" | "masked" | "hidden" | "encrypted";

/** Minimum envelope size: header 21 bytes + AES-GCM tag 16 bytes = 37 bytes. */
const MIN_ENVELOPE_HEX_CHARS = 74;

export function classifyFieldValue(text: string): StudioFieldClassification {
  if (text === FIELD_MASKED) return "masked";
  if (text === FIELD_HIDDEN) return "hidden";
  if (text.startsWith(FIELD_ENVELOPE_PREFIX)) {
    const hex = text.slice(FIELD_ENVELOPE_PREFIX.length);
    if (
      hex.length >= MIN_ENVELOPE_HEX_CHARS
      && hex.length % 2 === 0
      && /^[0-9a-fA-F]+$/.test(hex)
    ) {
      return "encrypted";
    }
  }
  return "plain";
}

export function isProtectionOp(value: unknown): value is StudioProtectionOp {
  return (
    typeof value === "string"
    && (PROTECTION_OPS as readonly string[]).includes(value)
  );
}

function isObject(value: unknown): value is JsonObject {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

function isSafeInt(value: unknown, min: number, max = Number.MAX_SAFE_INTEGER): value is number {
  return (
    typeof value === "number"
    && Number.isSafeInteger(value)
    && value >= min
    && value <= max
  );
}

function fail<T>(error: string): ProtectionResult<T> {
  return { ok: false, error };
}

function isSha256(value: unknown): value is string {
  return typeof value === "string" && SHA256.test(value);
}

function isRevision(value: unknown): value is string {
  return typeof value === "string" && SHA256.test(value);
}

function validateSource(value: unknown): string | null {
  if (typeof value !== "string") return "source must be a string";
  if (!value.trim()) return "source must not be empty";
  if (CONTROL_CHARS.test(value)) return "source contains control characters";
  if (UTF8.encode(value).length > MAX_SOURCE_BYTES) return "source is too long";
  return null;
}

/** Returns null when `name` is a single safe path component. */
export function attachmentNameError(name: unknown): string | null {
  if (typeof name !== "string") return "attachment name must be a string";
  if (!name.trim()) return "attachment name must not be empty";
  if (CONTROL_CHARS.test(name)) return "attachment name contains control characters";
  if (UTF8.encode(name).length > MAX_ATTACHMENT_NAME_BYTES) {
    return `attachment name is too long (over ${MAX_ATTACHMENT_NAME_BYTES} bytes)`;
  }
  if (name.includes("/") || name.includes("\\")) {
    return "attachment name must be a single file name, not a path";
  }
  if (name === "." || name === "..") return "attachment name must not be a relative path";
  if (name.includes(":")) return "attachment name must not contain a colon";
  return null;
}

/** Returns null when `mediaType` has a simple `type/subtype` form. */
export function mediaTypeError(mediaType: unknown): string | null {
  if (typeof mediaType !== "string" || !mediaType) return "media_type must be a non-empty string";
  if (CONTROL_CHARS.test(mediaType)) return "media_type contains control characters";
  if (UTF8.encode(mediaType).length > MAX_MEDIA_TYPE_CHARS) return "media_type is too long";
  if (!MEDIA_TYPE.test(mediaType)) return "media_type must look like type/subtype";
  return null;
}

function base64CharValue(code: number): number {
  if (code >= 65 && code <= 90) return code - 65;
  if (code >= 97 && code <= 122) return code - 71;
  if (code >= 48 && code <= 57) return code + 4;
  if (code === 43) return 62;
  return 63;
}

/** Returns null when `data` is canonical base64 and within the attachment limit. */
export function base64DataError(data: unknown): string | null {
  if (typeof data !== "string") return "attachment data must be a base64 string";
  if (data.length > MAX_ATTACHMENT_BASE64_CHARS) {
    return `attachment data is too large; the ${MAX_ATTACHMENT_BYTES / (1024 * 1024)} MiB limit encodes to ${MAX_ATTACHMENT_BASE64_CHARS} characters`;
  }
  if (data.length % 4 !== 0) return "attachment data must be valid base64";
  let padding = 0;
  for (let index = data.length - 1; index >= 0; index -= 1) {
    if (data.charCodeAt(index) === 61) padding += 1;
    else break;
  }
  if (padding > 2) return "attachment data must be valid base64";
  const dataEnd = data.length - padding;
  if (padding > 0 && dataEnd === 0) return "attachment data must be valid base64";
  let lastValue = 0;
  for (let index = 0; index < dataEnd; index += 1) {
    const code = data.charCodeAt(index);
    const valid = (code >= 65 && code <= 90)
      || (code >= 97 && code <= 122)
      || (code >= 48 && code <= 57)
      || code === 43
      || code === 47;
    if (!valid) return "attachment data must be valid base64";
    lastValue = base64CharValue(code);
  }
  if (padding === 1 && (lastValue & 0x03) !== 0) return "attachment data must be valid base64";
  if (padding === 2 && (lastValue & 0x0f) !== 0) return "attachment data must be valid base64";
  return null;
}

function unexpectedField(body: JsonObject, allowed: readonly string[]): string | null {
  const key = Object.keys(body).find((entry) => !allowed.includes(entry));
  return key === undefined ? null : `Unsupported field "${key}" for this operation`;
}

function parseFieldTargets(value: unknown): ProtectionResult<{ index: number; path: string }[]> {
  if (!Array.isArray(value) || value.length === 0) {
    return fail("fields must be a non-empty array");
  }
  if (value.length > MAX_FIELD_TARGETS) {
    return fail(`fields is too long; expected at most ${MAX_FIELD_TARGETS}`);
  }
  const targets: { index: number; path: string }[] = [];
  const seen = new Set<string>();
  for (let position = 0; position < value.length; position += 1) {
    const raw = value[position];
    if (!isObject(raw)) return fail(`fields[${position}] must be an object`);
    if (Object.keys(raw).some((key) => key !== "index" && key !== "path")) {
      return fail(`fields[${position}] only accepts index and path`);
    }
    const index = raw.index;
    if (!isSafeInt(index, 1)) {
      return fail(`fields[${position}].index must be a positive safe integer`);
    }
    const path = raw.path;
    if (
      typeof path !== "string"
      || !path
      || path.length > MAX_FIELD_PATH_CHARS
      || !JSON_POINTER.test(path)
      || CONTROL_CHARS.test(path)
    ) {
      return fail(`fields[${position}].path must be a JSON Pointer such as /text`);
    }
    const dedupe = `${index}\u0000${path}`;
    if (seen.has(dedupe)) {
      return fail(`duplicate field target at index ${index} path "${path}"`);
    }
    seen.add(dedupe);
    targets.push({ index, path });
  }
  return { ok: true, value: targets };
}

function buildFieldRequest(op: StudioProtectionOp, body: JsonObject): ProtectionResult<JsonObject> {
  const allowed = ["op", ...PROTECTION_FIELDS[op]];
  const extra = unexpectedField(body, allowed);
  if (extra) return fail(extra);
  const revision = body.revision;
  if (!isRevision(revision)) {
    return fail("revision must be a 64-character lowercase hex revision");
  }
  const targets = parseFieldTargets(body.fields);
  if (!targets.ok) return targets;
  const request: JsonObject = { op, revision, fields: targets.value };
  if (op !== "field_hide") {
    const key = body.key;
    if (typeof key !== "string" || !HEX_KEY.test(key)) {
      return fail("key must be 64 hexadecimal characters (32 raw bytes)");
    }
    request.key = key;
  }
  return { ok: true, value: request };
}

function parseHashes(value: unknown): ProtectionResult<string[]> {
  if (!Array.isArray(value) || value.length === 0) {
    return fail("hashes must be a non-empty array");
  }
  if (value.length > MAX_WEB_ATTACHMENT_BATCH_FILES) {
    return fail(
      `hashes is too long; Web attachment batches allow at most ${MAX_WEB_ATTACHMENT_BATCH_FILES} files`,
    );
  }
  const hashes: string[] = [];
  const seen = new Set<string>();
  for (let index = 0; index < value.length; index += 1) {
    const hash = value[index];
    if (!isSha256(hash)) {
      return fail(`hashes[${index}] must be a 64-character lowercase hex SHA-256 hash`);
    }
    if (seen.has(hash)) return fail(`hashes[${index}] repeats an attachment hash`);
    seen.add(hash);
    hashes.push(hash);
  }
  return { ok: true, value: hashes };
}

function buildAttachmentAttachRequest(body: JsonObject): ProtectionResult<JsonObject> {
  const extra = unexpectedField(body, ["op", ...PROTECTION_FIELDS.attachment_attach]);
  if (extra) return fail(extra);
  const revision = body.revision;
  if (!isRevision(revision)) {
    return fail("revision must be a 64-character lowercase hex revision");
  }
  const mediaError = mediaTypeError(body.media_type);
  if (mediaError) return fail(mediaError);
  const dataError = base64DataError(body.data);
  if (dataError) return fail(dataError);
  const request: JsonObject = {
    op: "attachment_attach",
    revision,
    media_type: body.media_type,
    data: body.data,
  };
  if (body.name !== undefined) {
    const nameError = attachmentNameError(body.name);
    if (nameError) return fail(nameError);
    request.name = body.name;
  }
  if (body.expected_hash !== undefined) {
    if (!isSha256(body.expected_hash)) {
      return fail("expected_hash must be a 64-character lowercase hex SHA-256 hash");
    }
    request.expected_hash = body.expected_hash;
  }
  if (body.source !== undefined) {
    const sourceError = validateSource(body.source);
    if (sourceError) return fail(sourceError);
    request.source = body.source;
  }
  return { ok: true, value: request };
}

function buildAttachmentRequest(op: StudioProtectionOp, body: JsonObject): ProtectionResult<JsonObject> {
  const extra = unexpectedField(body, ["op", ...PROTECTION_FIELDS[op]]);
  if (extra) return fail(extra);
  if (op === "attachment_attach") return buildAttachmentAttachRequest(body);
  if (op === "attachment_list" || op === "attachment_detach") {
    const revision = body.revision;
    if (!isRevision(revision)) {
      return fail("revision must be a 64-character lowercase hex revision");
    }
    if (op === "attachment_list") return { ok: true, value: { op, revision } };
    const index = body.index;
    if (!isSafeInt(index, 1)) return fail("index must be a positive safe integer");
    const request: JsonObject = { op, revision, index };
    if (body.source !== undefined) {
      const sourceError = validateSource(body.source);
      if (sourceError) return fail(sourceError);
      request.source = body.source;
    }
    return { ok: true, value: request };
  }
  if (op === "attachment_refs") {
    if (!isSha256(body.hash)) {
      return fail("hash must be a 64-character lowercase hex SHA-256 hash");
    }
    return { ok: true, value: { op, hash: body.hash } };
  }
  const hashes = parseHashes(body.hashes);
  if (!hashes.ok) return hashes;
  return { ok: true, value: { op, hashes: hashes.value } };
}

/**
 * Validate and rebuild one protection/attachment request from trusted fields.
 * The raw client body is never forwarded, and any `key` is only copied for
 * `field_encrypt` / `field_decrypt`.
 */
export function buildProtectionRequest(
  op: StudioProtectionOp,
  body: JsonObject,
): ProtectionResult<JsonObject> {
  if (!isProtectionOp(op)) return fail("Unsupported protection operation");
  if (op.startsWith("field_")) return buildFieldRequest(op, body);
  return buildAttachmentRequest(op, body);
}

/** Remove an echoed field key from any error message before it reaches the browser. */
export function redactProtectionSecret(message: string, request: unknown): string {
  if (!message || !isObject(request)) return message;
  const key = request.key;
  if (typeof key !== "string" || key.length < 8) return message;
  let redacted = message;
  for (const variant of new Set([key, key.toLowerCase(), key.toUpperCase()])) {
    if (variant.length >= 8) redacted = redacted.split(variant).join("[redacted]");
  }
  return redacted;
}

function isStudioItem(value: unknown): boolean {
  return (
    isObject(value)
    && typeof value.source === "string"
    && typeof value.revision === "string"
    && isSafeInt(value.index, 0)
    && (value.kind === "event" || value.kind === "record")
  );
}

function isStudioItems(value: unknown): value is JsonObject & { revision: string; items: unknown[] } {
  return (
    isObject(value)
    && typeof value.revision === "string"
    && value.revision.length > 0
    && Array.isArray(value.items)
    && value.items.every(isStudioItem)
  );
}

function projectFieldResult(result: unknown): ProtectionResult {
  if (!isStudioItems(result)) {
    return fail("The daemon returned an unexpected field operation payload");
  }
  return { ok: true, value: { revision: result.revision, items: result.items } };
}

function projectAttachment(result: unknown, context: string): ProtectionResult<JsonObject> {
  if (!isObject(result)) return fail(`The daemon returned an unexpected ${context} attachment`);
  if (!isSafeInt(result.index, 1)) return fail(`The daemon returned an invalid ${context} attachment index`);
  if (!isSha256(result.hash)) return fail(`The daemon returned an invalid ${context} attachment hash`);
  if (mediaTypeError(result.media_type)) {
    return fail(`The daemon returned an invalid ${context} attachment media type`);
  }
  if (result.name !== null && typeof result.name !== "string") {
    return fail(`The daemon returned an invalid ${context} attachment name`);
  }
  if (result.at !== null && typeof result.at !== "string") {
    return fail(`The daemon returned an invalid ${context} attachment time`);
  }
  if (!isSafeInt(result.bytes, 0, MAX_ATTACHMENT_BYTES)) {
    return fail(`The daemon returned an invalid ${context} attachment size`);
  }
  return {
    ok: true,
    value: {
      index: result.index,
      hash: result.hash,
      media_type: result.media_type,
      name: result.name,
      at: result.at,
      bytes: result.bytes,
    },
  };
}

function projectAttachmentRefFields(
  result: unknown,
  context: string,
  requireRevision: boolean,
  requireHash: boolean,
): ProtectionResult<JsonObject> {
  if (!isObject(result)) return fail(`The daemon returned an unexpected ${context} attachment reference`);
  if (requireRevision && (typeof result.revision !== "string" || !result.revision)) {
    return fail(`The daemon returned an invalid ${context} attachment revision`);
  }
  if (typeof result.source !== "string" || !result.source) {
    return fail(`The daemon returned an invalid ${context} attachment source`);
  }
  if (requireHash && !isSha256(result.hash)) {
    return fail(`The daemon returned an invalid ${context} attachment hash`);
  }
  if (typeof result.origin_revision !== "string") {
    return fail(`The daemon returned an invalid ${context} attachment origin revision`);
  }
  if (!isSafeInt(result.index, 1)) {
    return fail(`The daemon returned an invalid ${context} attachment index`);
  }
  if (mediaTypeError(result.media_type)) {
    return fail(`The daemon returned an invalid ${context} attachment media type`);
  }
  if (result.name !== null && typeof result.name !== "string") {
    return fail(`The daemon returned an invalid ${context} attachment name`);
  }
  if (result.at !== null && typeof result.at !== "string") {
    return fail(`The daemon returned an invalid ${context} attachment time`);
  }
  if (!isSafeInt(result.bytes, 0, MAX_ATTACHMENT_BYTES)) {
    return fail(`The daemon returned an invalid ${context} attachment size`);
  }
  return {
    ok: true,
    value: {
      ...(requireRevision ? { revision: result.revision } : {}),
      ...(requireHash ? { hash: result.hash } : {}),
      source: result.source,
      origin_revision: result.origin_revision,
      index: result.index,
      media_type: result.media_type,
      name: result.name,
      at: result.at,
      bytes: result.bytes,
    },
  };
}

function sameHashSet(returned: readonly string[], requested: readonly string[]): boolean {
  if (returned.length !== requested.length) return false;
  const set = new Set(requested);
  const seen = new Set<string>();
  for (const hash of returned) {
    if (!set.has(hash) || seen.has(hash)) return false;
    seen.add(hash);
  }
  return seen.size === set.size;
}

function projectAttachmentList(
  result: unknown,
  request: JsonObject,
): ProtectionResult {
  if (!isObject(result)) return fail("The daemon returned an unexpected attachment list payload");
  if (typeof result.revision !== "string" || result.revision !== request.revision) {
    return fail("The daemon attachment list does not match the requested revision");
  }
  if (!Array.isArray(result.attachments)) {
    return fail("The daemon attachment list is missing its attachments");
  }
  const attachments: JsonObject[] = [];
  let total = 0;
  for (const raw of result.attachments) {
    const projected = projectAttachmentRefFields(raw, "listed", false, true);
    if (!projected.ok) return projected;
    attachments.push(projected.value);
    total += projected.value.bytes as number;
  }
  if (!isSafeInt(result.total_bytes, 0) || result.total_bytes !== total) {
    return fail("The daemon attachment list has an inconsistent total size");
  }
  return {
    ok: true,
    value: {
      revision: result.revision,
      attachments,
      total_bytes: total,
    },
  };
}

function projectAttachmentVerify(
  result: unknown,
  request: JsonObject,
): ProtectionResult {
  if (!isObject(result)) return fail("The daemon returned an unexpected attachment verify payload");
  if (!Array.isArray(result.attachments)) {
    return fail("The daemon attachment verify response is missing its attachments");
  }
  const verified: { hash: string; bytes: number; verified: true }[] = [];
  let total = 0;
  for (const entry of result.attachments) {
    if (!isObject(entry) || !isSha256(entry.hash)) {
      return fail("The daemon returned an invalid verified attachment");
    }
    if (!isSafeInt(entry.bytes, 0, MAX_ATTACHMENT_BYTES) || entry.verified !== true) {
      return fail("The daemon returned an invalid verified attachment");
    }
    verified.push({ hash: entry.hash, bytes: entry.bytes, verified: true });
    total += entry.bytes;
  }
  const requested = request.hashes as string[];
  if (!sameHashSet(verified.map((entry) => entry.hash), requested)) {
    return fail("The daemon verified different attachments than requested");
  }
  if (!isSafeInt(result.total_bytes, 0) || result.total_bytes !== total) {
    return fail("The daemon attachment verify response has an inconsistent total size");
  }
  return { ok: true, value: { attachments: verified, total_bytes: total } };
}

function projectAttachmentRefs(
  result: unknown,
  request: JsonObject,
): ProtectionResult {
  if (!isObject(result)) return fail("The daemon returned an unexpected attachment refs payload");
  if (result.hash !== request.hash) {
    return fail("The daemon attachment refs response does not match the requested hash");
  }
  if (!Array.isArray(result.refs)) {
    return fail("The daemon attachment refs response is missing its references");
  }
  const refs: JsonObject[] = [];
  for (const raw of result.refs) {
    const projected = projectAttachmentRefFields(raw, "referenced", true, false);
    if (!projected.ok) return projected;
    refs.push(projected.value);
  }
  if (!isSafeInt(result.count, 0) || result.count !== refs.length || typeof result.truncated !== "boolean") {
    return fail("The daemon attachment refs response has inconsistent counts");
  }
  return {
    ok: true,
    value: { hash: result.hash, refs, count: refs.length, truncated: result.truncated },
  };
}

function projectAttachmentRead(
  result: unknown,
  request: JsonObject,
): ProtectionResult {
  if (!isObject(result)) return fail("The daemon returned an unexpected attachment read payload");
  if (!Array.isArray(result.attachments)) {
    return fail("The daemon attachment read response is missing its attachments");
  }
  const payloads: { hash: string; bytes: number; data: string }[] = [];
  let total = 0;
  for (const entry of result.attachments) {
    if (!isObject(entry) || !isSha256(entry.hash)) {
      return fail("The daemon returned an invalid attachment payload");
    }
    if (!isSafeInt(entry.bytes, 0, MAX_ATTACHMENT_BYTES)) {
      return fail("The daemon returned an invalid attachment payload size");
    }
    const sizeError = base64DataError(entry.data);
    if (sizeError || typeof entry.data !== "string") {
      return fail(sizeError ?? "The daemon returned invalid attachment data");
    }
    if (entry.data.length !== Math.ceil(entry.bytes / 3) * 4) {
      return fail("The daemon attachment payload length does not match its size");
    }
    payloads.push({ hash: entry.hash, bytes: entry.bytes, data: entry.data });
    total += entry.bytes;
  }
  const requested = request.hashes as string[];
  if (!sameHashSet(payloads.map((entry) => entry.hash), requested)) {
    return fail("The daemon read different attachments than requested");
  }
  if (!isSafeInt(result.total_bytes, 0) || result.total_bytes !== total) {
    return fail("The daemon attachment read response has an inconsistent total size");
  }
  if (total > MAX_WEB_ATTACHMENT_BATCH_BYTES) {
    return fail(
      `Attachment batch is ${total} bytes, over the ${MAX_WEB_ATTACHMENT_BATCH_BYTES} byte Web transfer limit; select fewer attachments`,
    );
  }
  return { ok: true, value: { attachments: payloads, total_bytes: total } };
}

function projectAttachResult(result: unknown): ProtectionResult {
  if (!isObject(result) || !isStudioItems(result)) {
    return fail("The daemon returned an unexpected attachment attach payload");
  }
  const attachment = projectAttachment(result.attachment, "attached");
  if (!attachment.ok) return attachment;
  return {
    ok: true,
    value: {
      revision: result.revision,
      items: result.items,
      attachment: attachment.value,
    },
  };
}

function projectDetachResult(result: unknown): ProtectionResult {
  if (!isObject(result) || !isStudioItems(result)) {
    return fail("The daemon returned an unexpected attachment detach payload");
  }
  const removed = projectAttachment(result.removed, "removed");
  if (!removed.ok) return removed;
  if (!isSafeInt(result.remaining_refs, 0)) {
    return fail("The daemon returned an invalid remaining reference count");
  }
  return {
    ok: true,
    value: {
      revision: result.revision,
      items: result.items,
      removed: removed.value,
      remaining_refs: result.remaining_refs,
    },
  };
}

/** Validate and whitelist one daemon result for a protection/attachment op. */
export function projectProtectionResult(
  op: StudioProtectionOp,
  result: unknown,
  request: JsonObject,
): ProtectionResult {
  if (op.startsWith("field_")) return projectFieldResult(result);
  switch (op) {
    case "attachment_list":
      return projectAttachmentList(result, request);
    case "attachment_verify":
      return projectAttachmentVerify(result, request);
    case "attachment_refs":
      return projectAttachmentRefs(result, request);
    case "attachment_read":
      return projectAttachmentRead(result, request);
    case "attachment_attach":
      return projectAttachResult(result);
    case "attachment_detach":
      return projectDetachResult(result);
    default:
      return fail("Unsupported protection operation");
  }
}

/** Encode raw bytes as standard base64 in chunks (no spread/stack limits). */
export function bytesToBase64(bytes: Uint8Array): string {
  let binary = "";
  const chunk = 0x4000;
  for (let offset = 0; offset < bytes.length; offset += chunk) {
    binary += String.fromCharCode(...bytes.subarray(offset, offset + chunk));
  }
  return btoa(binary);
}

/** Decode standard base64; throws on malformed input. */
export function base64ToBytes(data: string): Uint8Array {
  const binary = atob(data);
  const bytes = new Uint8Array(binary.length);
  for (let index = 0; index < binary.length; index += 1) {
    bytes[index] = binary.charCodeAt(index);
  }
  return bytes;
}

/** Lowercase hex SHA-256 of raw bytes via Web Crypto. */
export async function sha256Hex(bytes: Uint8Array): Promise<string> {
  if (typeof crypto === "undefined" || !crypto.subtle) {
    throw new Error("Web Crypto is unavailable; attachment hashing requires localhost or HTTPS.");
  }
  const digest = await crypto.subtle.digest("SHA-256", bytes.slice());
  return Array.from(new Uint8Array(digest), (byte) => byte.toString(16).padStart(2, "0")).join("");
}
