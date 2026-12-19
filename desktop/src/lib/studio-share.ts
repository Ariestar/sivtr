/**
 * Framework-free helpers for the desktop Share draft: verification keys,
 * digest-bound trusted CLI handoff, and human-readable projections of the
 * disclosure preview. Pure helpers so the panel cannot drift from the CLI
 * contract and so the publish command can be tested without a browser.
 */
import { targetText, valueText } from "./conversation";
import type { StudioDisclosure } from "./studio";

export const SHARE_EXPIRY_OPTIONS = [
  { value: "2h", label: "2 hours" },
  { value: "1d", label: "1 day" },
  { value: "3d", label: "3 days" },
  { value: "7d", label: "7 days" },
  { value: "30d", label: "30 days" },
] as const;

export type ShareExpiry = (typeof SHARE_EXPIRY_OPTIONS)[number]["value"];

export type ShareHandoffInput = {
  revision: string;
  digest: string;
  includeAttachments: boolean;
  expires: string;
};

const SHA256 = /^[0-9a-f]{64}$/;
const EXPIRY = /^[1-9][0-9]*(?:s|m|h|d|w)$/;
const PART_TEXT_LIMIT = 900;

function asRecord(value: unknown): Record<string, unknown> | null {
  return value !== null && typeof value === "object" && !Array.isArray(value)
    ? value as Record<string, unknown>
    : null;
}

function clip(text: string, limit = PART_TEXT_LIMIT): string {
  return text.length > limit ? `${text.slice(0, limit)}… [truncated for review]` : text;
}

export function isShareDigest(value: string): boolean {
  return SHA256.test(value);
}

export function shareExpiryLabel(value: string): string {
  return SHARE_EXPIRY_OPTIONS.find((option) => option.value === value)?.label ?? value;
}

/**
 * Identity of one exact confirmation: any revision, digest, attachment choice,
 * or lifetime change produces a different key and requires confirming again.
 */
export function shareConfirmationKey(input: ShareHandoffInput): string | null {
  if (!SHA256.test(input.revision) || !SHA256.test(input.digest) || !EXPIRY.test(input.expires)) {
    return null;
  }
  return [
    input.revision,
    input.digest,
    input.includeAttachments ? "attachments" : "no-attachments",
    input.expires,
  ].join(":");
}

/**
 * Build the trusted CLI handoff. The command reuses the existing safe
 * `share_snapshot` entry and carries the reviewed digest; the desktop console itself
 * never uploads or creates a link. Inputs are restricted to 64-hex hashes and
 * a plain duration so no shell metacharacters can enter the command.
 */
export function buildShareSnapshotCommand(input: ShareHandoffInput): string {
  if (shareConfirmationKey(input) === null) {
    throw new Error(
      "A publish command requires a 64-character revision and digest and a simple share lifetime such as 7d.",
    );
  }
  const args = [
    "sivtr",
    "studio",
    "share_snapshot",
    input.revision,
    "--confirm",
    "--preview",
    input.digest,
    "--expires",
    input.expires,
  ];
  if (!input.includeAttachments) args.push("--no-attachments");
  return args.join(" ");
}

export type SharePreviewPart = {
  label: string;
  input: string;
  output: string;
};

export type SharePreviewRecord = {
  ref: string;
  title: string;
  parts: SharePreviewPart[];
};

function projectedPart(value: unknown): SharePreviewPart | null {
  const part = asRecord(value);
  if (!part) return null;
  const kind = typeof part.kind === "string" ? part.kind : "";
  if (kind === "message") {
    const role = typeof part.role === "string" ? part.role : "message";
    const text = valueText(part.content ?? part.text).trim();
    return text ? { label: role, input: clip(text), output: "" } : null;
  }
  if (kind === "action") {
    const target = targetText(part.target);
    const title = typeof part.title === "string" && part.title.trim() ? ` · ${part.title.trim()}` : "";
    const input = valueText(part.input).trim();
    const output = valueText(part.output).trim();
    if (!input && !output) return null;
    return {
      label: `${target}${title}`,
      input: input ? clip(input) : "",
      output: output ? clip(output) : "",
    };
  }
  return null;
}

/** Project the exported WorkRecord payloads into readable review rows. */
export function projectedShareRecords(disclosure: StudioDisclosure | null): SharePreviewRecord[] {
  const exported = disclosure?.export?.records;
  if (!Array.isArray(exported)) return [];
  return exported.map((entry, index) => {
    const record = asRecord(entry);
    const rawParts = Array.isArray(record?.parts) ? record.parts : [];
    const parts = rawParts
      .map(projectedPart)
      .filter((part): part is SharePreviewPart => part !== null);
    return {
      ref: typeof record?.work_ref === "string" ? record.work_ref : `record ${index + 1}`,
      title: typeof record?.title === "string" && record.title.trim()
        ? record.title.trim()
        : "Projected record",
      parts,
    };
  });
}
