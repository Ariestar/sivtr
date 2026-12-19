/**
 * Browser-safe attachment helpers for the desktop Studio workbench.
 *
 * Payloads are never rendered inline: downloads verify SHA-256 and size in the
 * browser, use sanitized single-component names, and are saved as opaque
 * `application/octet-stream` blobs so HTML and SVG cannot execute.
 */
import { mkdir, writeFile } from "fs/promises";
import type { StudioAttachmentRead, StudioRequestPayload } from "./studio";
import {
  attachmentNameError,
  base64ToBytes,
  bytesToBase64,
  mediaTypeError,
  sha256Hex,
  MAX_ATTACHMENT_BYTES,
  MAX_DOWNLOAD_FILES,
  MAX_DOWNLOAD_TOTAL_BYTES,
  MAX_WEB_ATTACHMENT_BATCH_BYTES,
  MAX_WEB_ATTACHMENT_BATCH_FILES,
} from "./studio-protection";

export type PreparedAttachmentUpload = {
  name: string;
  media_type: string;
  data: string;
  expected_hash: string;
  bytes: number;
};

export type DownloadAttachmentItem = {
  hash: string;
  bytes: number;
  name: string | null;
  media_type: string;
};

export type AttachmentDownloadPlan =
  | {
    ok: true;
    batches: DownloadAttachmentItem[][];
    unique: DownloadAttachmentItem[];
    totalBytes: number;
  }
  | { ok: false; error: string };

export type AttachmentDownloadFailure = {
  name: string;
  hash: string;
  error: string;
};

export type AttachmentDownloadOutcome = {
  downloaded: string[];
  failures: AttachmentDownloadFailure[];
};

function megabytes(bytes: number): string {
  return `${(bytes / (1024 * 1024)).toFixed(1)} MiB`;
}

export function normalizeAttachmentMediaType(raw: string | null | undefined): string {
  const trimmed = (raw ?? "").trim().toLowerCase();
  return trimmed || "application/octet-stream";
}

/** Validate a chosen file and prepare the attachment_attach payload fields. */
export async function prepareAttachmentUpload(input: {
  name: string;
  mediaType?: string | null;
  bytes: Uint8Array;
}): Promise<PreparedAttachmentUpload> {
  if (!Number.isSafeInteger(input.bytes.length) || input.bytes.length > MAX_ATTACHMENT_BYTES) {
    throw new Error(
      `File is ${megabytes(input.bytes.length)}; attachments are limited to ${megabytes(MAX_ATTACHMENT_BYTES)} each.`,
    );
  }
  const nameError = attachmentNameError(input.name);
  if (nameError) throw new Error(nameError);
  const mediaType = normalizeAttachmentMediaType(input.mediaType);
  const mediaError = mediaTypeError(mediaType);
  if (mediaError) throw new Error("This file's media type is not supported (expected type/subtype).");
  const data = bytesToBase64(input.bytes);
  const expectedHash = await sha256Hex(input.bytes);
  return {
    name: input.name,
    media_type: mediaType,
    data,
    expected_hash: expectedHash,
    bytes: input.bytes.length,
  };
}

/**
 * Split selected attachments into sequential transfer batches. Each batch is
 * bounded by file count and raw bytes so its base64 JSON response stays well
 * below the daemon wire limit.
 */
export function planAttachmentDownloads(
  items: readonly DownloadAttachmentItem[],
): AttachmentDownloadPlan {
  if (items.length === 0) {
    return { ok: false, error: "Select at least one attachment to download." };
  }
  const uniqueByHash = new Map<string, DownloadAttachmentItem>();
  for (const item of items) {
    if (!/^[0-9a-f]{64}$/.test(item.hash)) {
      return { ok: false, error: "An attachment hash is invalid; refresh the attachment list." };
    }
    if (!Number.isSafeInteger(item.bytes) || item.bytes < 0 || item.bytes > MAX_ATTACHMENT_BYTES) {
      return {
        ok: false,
        error: `An attachment is outside the supported 0–${megabytes(MAX_ATTACHMENT_BYTES)} range.`,
      };
    }
    const existing = uniqueByHash.get(item.hash);
    if (existing) {
      if (existing.bytes !== item.bytes) {
        return { ok: false, error: `Conflicting sizes were reported for attachment ${item.hash.slice(0, 12)}.` };
      }
      continue;
    }
    uniqueByHash.set(item.hash, item);
  }
  const unique = [...uniqueByHash.values()];
  if (unique.length > MAX_DOWNLOAD_FILES) {
    return {
      ok: false,
      error: `Selected ${unique.length} attachments; download at most ${MAX_DOWNLOAD_FILES} at a time.`,
    };
  }
  const totalBytes = unique.reduce((sum, item) => sum + item.bytes, 0);
  if (totalBytes > MAX_DOWNLOAD_TOTAL_BYTES) {
    return {
      ok: false,
      error: `Selected attachments total ${megabytes(totalBytes)}; the download limit is ${megabytes(MAX_DOWNLOAD_TOTAL_BYTES)}.`,
    };
  }
  const batches: DownloadAttachmentItem[][] = [];
  let current: DownloadAttachmentItem[] = [];
  let currentBytes = 0;
  for (const item of unique) {
    const exceedsBatch = currentBytes + item.bytes > MAX_WEB_ATTACHMENT_BATCH_BYTES;
    if (current.length >= MAX_WEB_ATTACHMENT_BATCH_FILES || (current.length > 0 && exceedsBatch)) {
      batches.push(current);
      current = [];
      currentBytes = 0;
    }
    if (current.length === 0 && item.bytes > MAX_WEB_ATTACHMENT_BATCH_BYTES) {
      return {
        ok: false,
        error: `An attachment is larger than the ${megabytes(MAX_WEB_ATTACHMENT_BATCH_BYTES)} transfer batch limit.`,
      };
    }
    current.push(item);
    currentBytes += item.bytes;
  }
  if (current.length > 0) batches.push(current);
  return { ok: true, batches, unique, totalBytes };
}

const MEDIA_EXTENSIONS: Record<string, string> = {
  "image/png": ".png",
  "image/jpeg": ".jpg",
  "image/gif": ".gif",
  "image/webp": ".webp",
  "image/svg+xml": ".svg",
  "application/pdf": ".pdf",
  "application/json": ".json",
  "text/plain": ".txt",
  "text/html": ".html",
  "application/zip": ".zip",
};

/** Turn an attachment name into one safe path component; never accepts paths. */
export function safeDownloadName(
  name: string | null | undefined,
  hash: string,
  mediaType: string,
): string {
  const cleaned = typeof name === "string"
    ? name
      .replace(/[\u0000-\u001f\u007f]/g, "")
      .replace(/[\\/:*?"<>|]/g, "_")
      .trim()
      .replace(/^\.+/, "")
      .trim()
    : "";
  if (cleaned && cleaned !== "." && cleaned !== ".." && cleaned.length <= 180) return cleaned;
  const extension = MEDIA_EXTENSIONS[mediaType.toLowerCase()] ?? ".bin";
  return `attachment-${hash.slice(0, 12)}${extension}`;
}

/** Assign unique, case-insensitively distinct download names per hash. */
export function uniqueDownloadNames(
  items: readonly DownloadAttachmentItem[],
): Map<string, string> {
  const used = new Set<string>();
  const names = new Map<string, string>();
  for (const item of items) {
    const base = safeDownloadName(item.name, item.hash, item.media_type);
    let candidate = base;
    if (used.has(candidate.toLowerCase())) {
      const dot = base.lastIndexOf(".");
      const stem = dot > 0 ? base.slice(0, dot) : base;
      const extension = dot > 0 ? base.slice(dot) : "";
      let counter = 2;
      do {
        candidate = `${stem}-${counter}${extension}`;
        counter += 1;
      } while (used.has(candidate.toLowerCase()));
    }
    used.add(candidate.toLowerCase());
    names.set(item.hash, candidate);
  }
  return names;
}

/** Decode and verify a returned attachment payload against its hash and size. */
export async function verifyDownloadedPayload(
  expected: Pick<DownloadAttachmentItem, "hash" | "bytes">,
  payload: { hash: string; bytes: number; data: string },
): Promise<{ ok: true; bytes: Uint8Array } | { ok: false; error: string }> {
  const label = `${expected.hash.slice(0, 12)}…`;
  if (payload.hash !== expected.hash) {
    return { ok: false, error: "The daemon returned a different attachment than requested." };
  }
  let bytes: Uint8Array;
  try {
    bytes = base64ToBytes(payload.data);
  } catch {
    return { ok: false, error: `Attachment ${label} is not valid base64; it was not saved.` };
  }
  if (bytes.length !== expected.bytes || bytes.length !== payload.bytes) {
    return {
      ok: false,
      error: `Attachment ${label} size mismatch: expected ${expected.bytes} bytes, decoded ${bytes.length}; it was not saved.`,
    };
  }
  const actual = await sha256Hex(bytes);
  if (actual !== expected.hash) {
    return { ok: false, error: `Attachment ${label} SHA-256 mismatch; it was not saved.` };
  }
  return { ok: true, bytes };
}

/**
 * Save bytes as opaque `application/octet-stream` data under the app's data
 * directory. NSH has no browser download anchor or save dialog, so the file is
 * written to `<dataDir>/downloads/<filename>` and never rendered inline.
 */
export async function saveOpaqueDownload(filename: string, bytes: Uint8Array): Promise<void> {
  if (
    typeof filename !== "string"
    || !filename
    || filename === "."
    || filename === ".."
    || /[\\/:*?"<>|]/.test(filename)
    || /[\u0000-\u001f\u007f]/.test(filename)
  ) {
    throw new Error("Invalid download file name.");
  }
  const dataDir = process.dataDir;
  if (!dataDir) {
    throw new Error("No application data directory is available for saved attachments.");
  }
  const directory = `${dataDir.replace(/[\\/]+$/, "")}/downloads`;
  await mkdir(directory, { recursive: true });
  await writeFile(`${directory}/${filename}`, bytes);
}

/**
 * Download selected attachments sequentially, one bounded batch at a time.
 * Every payload is verified in the browser before it is handed to `save`.
 */
export async function executeAttachmentDownloads(
  request: (payload: StudioRequestPayload) => Promise<StudioAttachmentRead>,
  items: readonly DownloadAttachmentItem[],
  save: (filename: string, bytes: Uint8Array) => void | Promise<void>,
): Promise<AttachmentDownloadOutcome> {
  const planned = planAttachmentDownloads(items);
  if (!planned.ok) throw new Error(planned.error);
  const names = uniqueDownloadNames(planned.unique);
  const downloaded: string[] = [];
  const failures: AttachmentDownloadFailure[] = [];
  for (const batch of planned.batches) {
    const hashes = batch.map((item) => item.hash);
    let response: StudioAttachmentRead;
    try {
      response = await request({ op: "attachment_read", hashes });
    } catch (cause) {
      const message = cause instanceof Error && cause.message
        ? cause.message
        : "Attachment download request failed.";
      for (const item of batch) {
        failures.push({
          name: names.get(item.hash) ?? item.hash.slice(0, 12),
          hash: item.hash,
          error: message,
        });
      }
      continue;
    }
    const byHash = new Map(response.attachments.map((entry) => [entry.hash, entry]));
    for (const item of batch) {
      const name = names.get(item.hash) ?? item.hash.slice(0, 12);
      const payload = byHash.get(item.hash);
      if (!payload) {
        failures.push({
          name,
          hash: item.hash,
          error: "The daemon did not return this attachment.",
        });
        continue;
      }
      const verified = await verifyDownloadedPayload(
        { hash: item.hash, bytes: item.bytes },
        payload,
      );
      if (!verified.ok) {
        failures.push({ name, hash: item.hash, error: verified.error });
        continue;
      }
      try {
        await save(name, verified.bytes);
        downloaded.push(name);
      } catch (cause) {
        failures.push({
          name,
          hash: item.hash,
          error: cause instanceof Error ? cause.message : "Could not save the downloaded file.",
        });
      }
    }
  }
  return { downloaded, failures };
}
