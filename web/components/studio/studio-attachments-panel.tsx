"use client";

import { useEffect, useMemo, useRef, useState, type ChangeEvent } from "react";
import {
  Download,
  Link2,
  Loader2,
  Paperclip,
  Plus,
  RefreshCw,
  ShieldCheck,
  Trash2,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import {
  revisionLabel,
  studioApi,
  type StudioAttachment,
  type StudioAttachmentAttachInput,
  type StudioAttachmentDetachInput,
  type StudioAttachmentList,
  type StudioAttachmentRead,
  type StudioAttachmentRefs,
  type StudioAttachmentVerify,
  type StudioItem,
} from "@/lib/studio";
import {
  executeAttachmentDownloads,
  planAttachmentDownloads,
  prepareAttachmentUpload,
  saveOpaqueDownload,
  type PreparedAttachmentUpload,
} from "@/lib/studio-attachments";
import {
  MAX_ATTACHMENT_BYTES,
  MAX_DOWNLOAD_FILES,
  MAX_DOWNLOAD_TOTAL_BYTES,
  MAX_WEB_ATTACHMENT_BATCH_BYTES,
} from "@/lib/studio-protection";
import { formatBytes } from "@/lib/utils";

export type StudioAttachmentsPanelProps = {
  revision: string;
  items: StudioItem[];
  source: string;
  busy: boolean;
  onAttach: (input: Omit<StudioAttachmentAttachInput, "revision">) => Promise<boolean>;
  onDetach: (input: Omit<StudioAttachmentDetachInput, "revision">) => Promise<boolean>;
};

type VerifyState =
  | { state: "loading" }
  | { state: "ok"; bytes: number }
  | { state: "error"; error: string };

type RefsState =
  | { state: "loading" }
  | { state: "ok"; result: StudioAttachmentRefs }
  | { state: "error"; error: string };

type AttachConfirm = {
  prepared: PreparedAttachmentUpload;
  source: string;
};

function errorMessage(cause: unknown, fallback: string): string {
  return cause instanceof Error && cause.message ? cause.message : fallback;
}

function attachmentKey(attachment: Pick<StudioAttachment, "source" | "index" | "hash" | "origin_revision">): string {
  return `${attachment.source}\u0000${attachment.index}\u0000${attachment.hash}\u0000${attachment.origin_revision}`;
}

function shortHash(hash: string): string {
  return hash.length > 12 ? `${hash.slice(0, 12)}…` : hash;
}

function attachmentLabel(attachment: Pick<StudioAttachment, "name" | "hash">): string {
  return attachment.name || `attachment ${shortHash(attachment.hash)}`;
}

export function StudioAttachmentsPanel({
  revision,
  items,
  source,
  busy,
  onAttach,
  onDetach,
}: StudioAttachmentsPanelProps) {
  const [attachments, setAttachments] = useState<StudioAttachment[]>([]);
  const [totalBytes, setTotalBytes] = useState(0);
  const [listLoading, setListLoading] = useState(false);
  const [listError, setListError] = useState<string | null>(null);
  const [refreshTick, setRefreshTick] = useState(0);
  const [selectedKeys, setSelectedKeys] = useState<Set<string>>(() => new Set());
  const [focusedKey, setFocusedKey] = useState<string | null>(null);
  const [verifyByHash, setVerifyByHash] = useState<Record<string, VerifyState>>({});
  const [refsByHash, setRefsByHash] = useState<Record<string, RefsState>>({});
  const [pendingAction, setPendingAction] = useState<string | null>(null);
  const [localError, setLocalError] = useState<string | null>(null);
  const [localNotice, setLocalNotice] = useState<string | null>(null);
  const [chosenFile, setChosenFile] = useState<File | null>(null);
  const [attachConfirm, setAttachConfirm] = useState<AttachConfirm | null>(null);
  const [detachTarget, setDetachTarget] = useState<StudioAttachment | null>(null);
  const [mutating, setMutating] = useState(false);
  const [sourceChoice, setSourceChoice] = useState("");
  const fileInputRef = useRef<HTMLInputElement | null>(null);

  const sourceOptions = useMemo(
    () => Array.from(new Set(items.map((item) => item.source).filter((entry) => entry.length > 0))).sort(),
    [items],
  );

  useEffect(() => {
    if (sourceOptions.length === 0) {
      setSourceChoice(source);
    } else if (sourceOptions.length === 1) {
      setSourceChoice(sourceOptions[0]);
    } else if (!sourceOptions.includes(sourceChoice)) {
      setSourceChoice("");
    }
  }, [sourceOptions, source, sourceChoice]);

  useEffect(() => {
    if (!revision) {
      setAttachments([]);
      setTotalBytes(0);
      return;
    }
    let cancelled = false;
    setListLoading(true);
    setListError(null);
    setLocalError(null);
    setLocalNotice(null);
    setSelectedKeys(new Set());
    setFocusedKey(null);
    setVerifyByHash({});
    setRefsByHash({});
    setChosenFile(null);
    setAttachConfirm(null);
    setDetachTarget(null);
    if (fileInputRef.current) fileInputRef.current.value = "";
    void (async () => {
      try {
        const result = await studioApi<StudioAttachmentList>({ op: "attachment_list", revision });
        if (cancelled) return;
        setAttachments(result.attachments);
        setTotalBytes(result.total_bytes);
        setFocusedKey(result.attachments.length > 0 ? attachmentKey(result.attachments[0]) : null);
      } catch (cause) {
        if (cancelled) return;
        setAttachments([]);
        setTotalBytes(0);
        setListError(errorMessage(cause, "Could not load attachments for this revision."));
      } finally {
        if (!cancelled) setListLoading(false);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [revision, refreshTick]);

  const selectedAttachments = useMemo(
    () => attachments.filter((attachment) => selectedKeys.has(attachmentKey(attachment))),
    [attachments, selectedKeys],
  );
  const focusedAttachment = useMemo(
    () => attachments.find((attachment) => attachmentKey(attachment) === focusedKey) ?? null,
    [attachments, focusedKey],
  );
  const downloadPlan = useMemo(
    () => (selectedAttachments.length > 0 ? planAttachmentDownloads(selectedAttachments) : null),
    [selectedAttachments],
  );
  const focusedVerify = focusedAttachment ? verifyByHash[focusedAttachment.hash] : undefined;
  const focusedRefs = focusedAttachment ? refsByHash[focusedAttachment.hash] : undefined;
  const resolvedSource = sourceOptions.length > 1
    ? sourceChoice
    : (sourceOptions[0] ?? source);
  const disabled = busy || mutating || pendingAction !== null;

  async function runLocal(label: string, work: () => Promise<void>) {
    if (pendingAction !== null) return;
    setPendingAction(label);
    setLocalError(null);
    setLocalNotice(null);
    try {
      await work();
    } catch (cause) {
      setLocalError(errorMessage(cause, `${label} failed.`));
    } finally {
      setPendingAction(null);
    }
  }

  function toggleSelected(key: string) {
    setSelectedKeys((current) => {
      const next = new Set(current);
      if (next.has(key)) next.delete(key);
      else next.add(key);
      return next;
    });
  }

  function toggleAll() {
    if (selectedAttachments.length === attachments.length) {
      setSelectedKeys(new Set());
    } else {
      setSelectedKeys(new Set(attachments.map(attachmentKey)));
    }
  }

  function verifyAttachment(attachment: StudioAttachment) {
    void runLocal(`Verifying ${shortHash(attachment.hash)}`, async () => {
      setVerifyByHash((current) => ({ ...current, [attachment.hash]: { state: "loading" } }));
      try {
        const result = await studioApi<StudioAttachmentVerify>({
          op: "attachment_verify",
          hashes: [attachment.hash],
        });
        const entry = result.attachments.find((candidate) => candidate.hash === attachment.hash);
        if (!entry || entry.verified !== true) {
          throw new Error("The daemon did not verify this attachment.");
        }
        setVerifyByHash((current) => ({
          ...current,
          [attachment.hash]: { state: "ok", bytes: entry.bytes },
        }));
      } catch (cause) {
        setVerifyByHash((current) => ({
          ...current,
          [attachment.hash]: {
            state: "error",
            error: errorMessage(cause, "Attachment verification failed."),
          },
        }));
      }
    });
  }

  function loadReferences(attachment: StudioAttachment) {
    void runLocal(`Loading references for ${shortHash(attachment.hash)}`, async () => {
      setRefsByHash((current) => ({ ...current, [attachment.hash]: { state: "loading" } }));
      try {
        const result = await studioApi<StudioAttachmentRefs>({
          op: "attachment_refs",
          hash: attachment.hash,
        });
        setRefsByHash((current) => ({
          ...current,
          [attachment.hash]: { state: "ok", result },
        }));
      } catch (cause) {
        setRefsByHash((current) => ({
          ...current,
          [attachment.hash]: {
            state: "error",
            error: errorMessage(cause, "Could not load attachment references."),
          },
        }));
      }
    });
  }

  function downloadSelected() {
    if (selectedAttachments.length === 0) {
      setLocalError("Select at least one attachment to download.");
      return;
    }
    void runLocal("Downloading selected attachments", async () => {
      const outcome = await executeAttachmentDownloads(
        (payload) => studioApi<StudioAttachmentRead>(payload),
        selectedAttachments,
        saveOpaqueDownload,
      );
      if (outcome.failures.length > 0) {
        const details = outcome.failures
          .slice(0, 3)
          .map((failure) => `${failure.name}: ${failure.error}`)
          .join(" · ");
        const extra = outcome.failures.length > 3 ? ` (+${outcome.failures.length - 3} more)` : "";
        setLocalError(
          `Downloaded ${outcome.downloaded.length} file(s); ${outcome.failures.length} failed: ${details}${extra}`,
        );
      } else {
        setLocalNotice(
          `Downloaded ${outcome.downloaded.length} file(s) after verifying size and SHA-256. Your browser may ask permission before saving multiple files.`,
        );
      }
    });
  }

  function onFileChange(event: ChangeEvent<HTMLInputElement>) {
    const file = event.target.files?.[0] ?? null;
    setLocalError(null);
    setLocalNotice(null);
    if (!file) {
      setChosenFile(null);
      return;
    }
    if (file.size > MAX_ATTACHMENT_BYTES) {
      setChosenFile(null);
      event.target.value = "";
      setLocalError(
        `File is ${formatBytes(file.size)}; Web attachments are limited to ${formatBytes(MAX_ATTACHMENT_BYTES)} each.`,
      );
      return;
    }
    setChosenFile(file);
  }

  function prepareChosenFile() {
    if (!chosenFile) {
      setLocalError("Choose a file from this device first.");
      return;
    }
    if (!resolvedSource) {
      setLocalError("This draft has no source for the attachment; capture a session with items first.");
      return;
    }
    const file = chosenFile;
    const targetSource = resolvedSource;
    void runLocal("Preparing attachment", async () => {
      const buffer = await file.arrayBuffer();
      if (buffer.byteLength > MAX_ATTACHMENT_BYTES) {
        throw new Error(
          `File is ${formatBytes(buffer.byteLength)}; Web attachments are limited to ${formatBytes(MAX_ATTACHMENT_BYTES)} each.`,
        );
      }
      const prepared = await prepareAttachmentUpload({
        name: file.name,
        mediaType: file.type,
        bytes: new Uint8Array(buffer),
      });
      setAttachConfirm({ prepared, source: targetSource });
    });
  }

  async function confirmAttach() {
    const pending = attachConfirm;
    if (!pending || mutating) return;
    setMutating(true);
    setLocalError(null);
    try {
      const ok = await onAttach({
        media_type: pending.prepared.media_type,
        name: pending.prepared.name,
        data: pending.prepared.data,
        expected_hash: pending.prepared.expected_hash,
        source: pending.source,
      });
      if (ok) {
        setAttachConfirm(null);
        setChosenFile(null);
        if (fileInputRef.current) fileInputRef.current.value = "";
        setLocalNotice("Attachment added as a derived revision; the original revision remains stored.");
      } else {
        // The workbench header shows the daemon/validation error.
        setAttachConfirm(null);
      }
    } finally {
      setMutating(false);
    }
  }

  async function confirmDetach() {
    const target = detachTarget;
    if (!target || mutating) return;
    setMutating(true);
    setLocalError(null);
    try {
      const ok = await onDetach({ index: target.index, source: target.source });
      if (ok) {
        setDetachTarget(null);
        setLocalNotice("Attachment reference removed in a derived revision; the original revision remains stored.");
      } else {
        setDetachTarget(null);
      }
    } finally {
      setMutating(false);
    }
  }

  return (
    <section className="border border-rule bg-card">
      <div className="flex h-10 flex-wrap items-center gap-2 border-b border-rule px-3">
        <Paperclip className="h-3.5 w-3.5 text-muted" />
        <h2 className="text-xs font-semibold">Attachments</h2>
        <span className="font-mono text-[10px] text-muted">
          {attachments.length} ref(s) · {formatBytes(totalBytes)}
        </span>
        <Button
          size="sm"
          variant="ghost"
          className="ml-auto"
          onClick={() => setRefreshTick((value) => value + 1)}
          disabled={disabled || listLoading}
        >
          <RefreshCw className="h-3 w-3" /> Refresh
        </Button>
      </div>
      <div className="space-y-3 p-3">
        <p className="text-[10px] text-muted">
          Real attachment references on revision <span className="font-mono">{revisionLabel(revision)}</span>. Adding or
          removing writes a new derived revision; this revision, earlier revisions, and the captured source stay stored.
          Payloads are never rendered inline (HTML and SVG included): downloads verify size and SHA-256 and save as opaque
          files with sanitized names.
        </p>

        {listError ? (
          <p role="alert" className="border border-danger/40 bg-danger/5 px-2 py-1 text-[10px] text-danger">{listError}</p>
        ) : null}
        {localError ? (
          <p role="alert" className="border border-danger/40 bg-danger/5 px-2 py-1 text-[10px] text-danger">{localError}</p>
        ) : null}
        {localNotice ? (
          <p role="status" className="border border-verified/40 bg-verified/5 px-2 py-1 text-[10px] text-ink">{localNotice}</p>
        ) : null}

        <div className="border border-rule bg-paper p-2">
          <div className="text-[10px] font-medium">Add attachment from this device</div>
          <p className="mt-0.5 text-[10px] text-muted">
            No path is typed or sent: pick a file (max {formatBytes(MAX_ATTACHMENT_BYTES)}). The browser reads it locally,
            computes its SHA-256, and submits base64 data; the daemon stores it as one new attachment reference.
          </p>
          <div className="mt-1.5 flex flex-wrap items-end gap-2">
            <label className="min-w-0 flex-1 text-[10px] text-muted">
              File
              <input
                ref={fileInputRef}
                type="file"
                onChange={onFileChange}
                disabled={disabled || listLoading}
                aria-label="Choose an attachment file from this device"
                className="mt-0.5 block w-full text-[10px] text-ink file:mr-2 file:rounded-md file:border file:border-rule file:bg-card file:px-2 file:py-1 file:text-[10px] file:text-ink"
              />
            </label>
            {sourceOptions.length > 1 ? (
              <label className="text-[10px] text-muted">
                Source
                <select
                  value={sourceChoice}
                  onChange={(event) => setSourceChoice(event.target.value)}
                  disabled={disabled || listLoading}
                  aria-label="Source for the new attachment"
                  className="mt-0.5 block h-7 max-w-48 rounded-md border border-rule bg-card px-2 text-[10px] text-ink"
                >
                  <option value="">Choose source…</option>
                  {sourceOptions.map((entry) => (
                    <option key={entry} value={entry}>{entry}</option>
                  ))}
                </select>
              </label>
            ) : null}
            <Button
              type="button"
              size="sm"
              variant="outline"
              onClick={prepareChosenFile}
              disabled={disabled || listLoading || !chosenFile || !resolvedSource}
              title={!resolvedSource ? "This draft needs a source before attaching" : "Validate the file and open the confirmation"}
            >
              <Plus className="h-3.5 w-3.5" /> Add attachment
            </Button>
          </div>
          {chosenFile ? (
            <p className="mt-1 break-all font-mono text-[9px] text-muted">
              Picked: {chosenFile.name} · {chosenFile.type || "application/octet-stream"} · {formatBytes(chosenFile.size)}
            </p>
          ) : null}
          {pendingAction === "Preparing attachment" ? (
            <p className="mt-1 inline-flex items-center gap-1 text-[10px] text-muted">
              <Loader2 className="h-3 w-3 animate-spin" /> Reading and hashing the file locally…
            </p>
          ) : null}
        </div>

        <div className="flex flex-wrap items-center gap-1">
          <div className="text-[10px] font-medium text-muted">
            Attachment references
          </div>
          {attachments.length > 0 ? (
            <>
              <label className="ml-auto flex items-center gap-1 text-[10px] text-muted">
                <input
                  type="checkbox"
                  checked={selectedAttachments.length === attachments.length && attachments.length > 0}
                  onChange={toggleAll}
                  disabled={disabled || listLoading}
                  aria-label="Select all attachments"
                />
                Select all
              </label>
              <Button
                type="button"
                size="sm"
                variant="outline"
                onClick={downloadSelected}
                disabled={
                  disabled
                  || listLoading
                  || selectedAttachments.length === 0
                  || (downloadPlan !== null && !downloadPlan.ok)
                }
                title={
                  downloadPlan && !downloadPlan.ok
                    ? downloadPlan.error
                    : `Download ${selectedAttachments.length} selected attachment(s); files are verified and saved as opaque files`
                }
              >
                {pendingAction === "Downloading selected attachments" ? (
                  <Loader2 className="h-3.5 w-3.5 animate-spin" />
                ) : (
                  <Download className="h-3.5 w-3.5" />
                )}
                Download selected ({selectedAttachments.length})
              </Button>
            </>
          ) : null}
        </div>
        {downloadPlan && !downloadPlan.ok ? (
          <p role="alert" className="text-[10px] text-danger">{downloadPlan.error}</p>
        ) : null}
        {downloadPlan && downloadPlan.ok && selectedAttachments.length > 0 ? (
          <p className="text-[10px] text-muted">
            {downloadPlan.unique.length} unique payload(s), {formatBytes(downloadPlan.totalBytes)} total, transferred in{" "}
            {downloadPlan.batches.length} sequential batch(es) of at most {formatBytes(MAX_WEB_ATTACHMENT_BATCH_BYTES)} and
            {" "}{MAX_DOWNLOAD_FILES} files.
          </p>
        ) : null}

        {pendingAction && pendingAction !== "Preparing attachment" ? (
          <p role="status" className="inline-flex items-center gap-1 text-[10px] text-muted">
            <Loader2 className="h-3 w-3 animate-spin" /> {pendingAction}…
          </p>
        ) : null}
        {listLoading ? (
          <p className="inline-flex items-center gap-1 text-[10px] text-muted">
            <Loader2 className="h-3 w-3 animate-spin" /> Loading attachment references…
          </p>
        ) : attachments.length === 0 ? (
          <p className="border border-rule px-3 py-4 text-xs text-muted">
            No attachment references in this revision.
          </p>
        ) : (
          <ul className="max-h-64 divide-y divide-rule overflow-y-auto border border-rule">
            {attachments.map((attachment) => {
              const key = attachmentKey(attachment);
              const isSelected = selectedKeys.has(key);
              const isFocused = focusedKey === key;
              const verified = verifyByHash[attachment.hash];
              return (
                <li
                  key={key}
                  className={`flex items-start gap-2 px-2 py-1.5 ${isFocused ? "bg-surface" : ""}`}
                >
                  <input
                    type="checkbox"
                    checked={isSelected}
                    onChange={() => toggleSelected(key)}
                    aria-label={`Select attachment ${attachmentLabel(attachment)}`}
                    className="mt-0.5"
                  />
                  <button
                    type="button"
                    onClick={() => setFocusedKey(key)}
                    aria-pressed={isFocused}
                    className="min-w-0 flex-1 text-left"
                  >
                    <span className="flex flex-wrap items-center gap-1.5">
                      <span className="truncate text-[10px] font-medium text-ink">{attachmentLabel(attachment)}</span>
                      <span className="border border-rule px-1 font-mono text-[9px] text-muted">{attachment.media_type}</span>
                      {verified?.state === "ok" ? (
                        <span className="border border-verified/30 bg-verified/5 px-1 text-[9px] text-verified">verified</span>
                      ) : verified?.state === "error" ? (
                        <span className="border border-danger/30 bg-danger/5 px-1 text-[9px] text-danger">verify failed</span>
                      ) : null}
                    </span>
                    <span className="block truncate font-mono text-[9px] text-muted">
                      {formatBytes(attachment.bytes)} · {attachment.source} #{attachment.index} · {shortHash(attachment.hash)}
                    </span>
                  </button>
                </li>
              );
            })}
          </ul>
        )}

        {focusedAttachment ? (
          <div className="border border-rule bg-paper p-2">
            <div className="flex flex-wrap items-center gap-1.5">
              <div className="text-[10px] font-medium">Preview metadata · {attachmentLabel(focusedAttachment)}</div>
              <div className="ml-auto flex flex-wrap gap-1">
                <Button
                  type="button"
                  size="sm"
                  variant="outline"
                  onClick={() => verifyAttachment(focusedAttachment)}
                  disabled={disabled}
                >
                  <ShieldCheck className="h-3.5 w-3.5" /> Verify payload
                </Button>
                <Button
                  type="button"
                  size="sm"
                  variant="outline"
                  onClick={() => loadReferences(focusedAttachment)}
                  disabled={disabled}
                >
                  <Link2 className="h-3.5 w-3.5" /> References
                </Button>
                <Button
                  type="button"
                  size="sm"
                  variant="outline"
                  onClick={() => setDetachTarget(focusedAttachment)}
                  disabled={disabled}
                >
                  <Trash2 className="h-3.5 w-3.5" /> Remove by reference
                </Button>
              </div>
            </div>
            <dl className="mt-2 grid grid-cols-1 gap-x-3 gap-y-1 text-[10px] sm:grid-cols-2">
              <div><dt className="text-muted">name</dt><dd className="break-all">{focusedAttachment.name ?? "—"}</dd></div>
              <div><dt className="text-muted">media type</dt><dd className="break-all font-mono">{focusedAttachment.media_type}</dd></div>
              <div><dt className="text-muted">size</dt><dd className="font-mono">{focusedAttachment.bytes} bytes ({formatBytes(focusedAttachment.bytes)})</dd></div>
              <div><dt className="text-muted">reference</dt><dd className="break-all font-mono">{focusedAttachment.source} #{focusedAttachment.index}</dd></div>
              <div><dt className="text-muted">origin revision</dt><dd className="break-all font-mono">{focusedAttachment.origin_revision}</dd></div>
              <div><dt className="text-muted">time</dt><dd className="break-all font-mono">{focusedAttachment.at ?? "—"}</dd></div>
              <div className="sm:col-span-2"><dt className="text-muted">SHA-256</dt><dd className="break-all font-mono">{focusedAttachment.hash}</dd></div>
            </dl>
            {focusedVerify ? (
              <p
                role={focusedVerify.state === "error" ? "alert" : "status"}
                className={`mt-2 break-words border px-2 py-1 text-[10px] ${
                  focusedVerify.state === "ok"
                    ? "border-verified/40 bg-verified/5 text-ink"
                    : focusedVerify.state === "error"
                      ? "border-danger/40 bg-danger/5 text-danger"
                      : "border-rule text-muted"
                }`}
              >
                {focusedVerify.state === "loading"
                  ? "Verifying stored payload size and SHA-256…"
                  : focusedVerify.state === "ok"
                    ? `Verified: stored payload matches its SHA-256 and ${focusedVerify.bytes} byte size.`
                    : `Verification failed: ${focusedVerify.error}`}
              </p>
            ) : null}
            {focusedRefs ? (
              <div className="mt-2 border border-rule bg-card p-2 text-[10px]">
                {focusedRefs.state === "loading" ? (
                  <span className="inline-flex items-center gap-1 text-muted">
                    <Loader2 className="h-3 w-3 animate-spin" /> Loading references…
                  </span>
                ) : focusedRefs.state === "error" ? (
                  <p role="alert" className="text-danger">{focusedRefs.error}</p>
                ) : (
                  <>
                    <div className="font-medium text-muted">
                      References: {focusedRefs.result.count}
                      {focusedRefs.result.truncated ? " (truncated; showing the first results)" : ""}
                    </div>
                    {focusedRefs.result.refs.length === 0 ? (
                      <p className="mt-1 text-muted">No stored revision references this payload.</p>
                    ) : (
                      <ul className="mt-1 max-h-40 divide-y divide-rule overflow-y-auto border border-rule">
                        {focusedRefs.result.refs.slice(0, 30).map((ref, index) => (
                          <li key={`${ref.revision}-${ref.source}-${ref.index}-${index}`} className="px-2 py-1">
                            <span className="font-mono">{revisionLabel(ref.revision)}</span> · {ref.source} #{ref.index} ·{" "}
                            {ref.media_type} · {formatBytes(ref.bytes)}
                            {ref.name ? ` · ${ref.name}` : ""}
                          </li>
                        ))}
                      </ul>
                    )}
                    {focusedRefs.result.refs.length > 30 ? (
                      <p className="mt-1 text-muted">
                        Showing 30 of {focusedRefs.result.refs.length} references returned.
                      </p>
                    ) : null}
                  </>
                )}
              </div>
            ) : null}
          </div>
        ) : null}
        <p className="text-[10px] text-muted">
          Verification re-hashes the stored payload and rejects corruption. Downloading is limited to{" "}
          {MAX_DOWNLOAD_FILES} files, {formatBytes(MAX_DOWNLOAD_TOTAL_BYTES)} total, in sequential{" "}
          {formatBytes(MAX_WEB_ATTACHMENT_BATCH_BYTES)} batches; inline HTML/SVG preview is intentionally unsupported.
        </p>
      </div>

      {attachConfirm ? (
        <Dialog open onOpenChange={(open) => { if (!open && !mutating) setAttachConfirm(null); }}>
          <DialogContent>
            <DialogHeader>
              <DialogTitle>Add attachment as a derived revision?</DialogTitle>
              <DialogDescription>
                Adds one attachment reference to revision {revisionLabel(revision)} and writes a new derived revision. The
                current revision, earlier revisions, and the captured source stay stored and unchanged.
              </DialogDescription>
            </DialogHeader>
            <dl className="grid grid-cols-1 gap-x-3 gap-y-1 text-[10px] sm:grid-cols-2">
              <div><dt className="text-muted">file name</dt><dd className="break-all">{attachConfirm.prepared.name}</dd></div>
              <div><dt className="text-muted">media type</dt><dd className="break-all font-mono">{attachConfirm.prepared.media_type}</dd></div>
              <div><dt className="text-muted">size</dt><dd className="font-mono">{formatBytes(attachConfirm.prepared.bytes)}</dd></div>
              <div><dt className="text-muted">source</dt><dd className="break-all font-mono">{attachConfirm.source}</dd></div>
              <div className="sm:col-span-2">
                <dt className="text-muted">SHA-256 check</dt>
                <dd className="break-all font-mono">{attachConfirm.prepared.expected_hash}</dd>
              </div>
            </dl>
            <p className="mt-2 text-[10px] text-muted">
              The payload is stored locally as base64-decoded bytes; no file path is sent and nothing is uploaded or shared.
            </p>
            <div className="mt-4 flex justify-end gap-1">
              <Button variant="outline" onClick={() => setAttachConfirm(null)} disabled={mutating}>Cancel</Button>
              <Button variant="primary" onClick={() => void confirmAttach()} disabled={mutating}>
                {mutating ? <Loader2 className="h-3.5 w-3.5 animate-spin" /> : <Plus className="h-3.5 w-3.5" />}
                Add attachment
              </Button>
            </div>
          </DialogContent>
        </Dialog>
      ) : null}

      {detachTarget ? (
        <Dialog open onOpenChange={(open) => { if (!open && !mutating) setDetachTarget(null); }}>
          <DialogContent>
            <DialogHeader>
              <DialogTitle>Remove attachment reference?</DialogTitle>
              <DialogDescription>
                Removes the reference at {detachTarget.source} #{detachTarget.index} ({attachmentLabel(detachTarget)}) by
                writing a new derived revision. Other references to the same payload are kept, and this revision, earlier
                revisions, and the captured source stay stored and addressable.
              </DialogDescription>
            </DialogHeader>
            <dl className="grid grid-cols-1 gap-x-3 gap-y-1 text-[10px] sm:grid-cols-2">
              <div><dt className="text-muted">name</dt><dd className="break-all">{detachTarget.name ?? "—"}</dd></div>
              <div><dt className="text-muted">media type</dt><dd className="break-all font-mono">{detachTarget.media_type}</dd></div>
              <div><dt className="text-muted">size</dt><dd className="font-mono">{formatBytes(detachTarget.bytes)}</dd></div>
              <div><dt className="text-muted">reference</dt><dd className="break-all font-mono">{detachTarget.source} #{detachTarget.index}</dd></div>
              <div className="sm:col-span-2"><dt className="text-muted">SHA-256</dt><dd className="break-all font-mono">{detachTarget.hash}</dd></div>
            </dl>
            <div className="mt-4 flex justify-end gap-1">
              <Button variant="outline" onClick={() => setDetachTarget(null)} disabled={mutating}>Cancel</Button>
              <Button variant="primary" onClick={() => void confirmDetach()} disabled={mutating}>
                {mutating ? <Loader2 className="h-3.5 w-3.5 animate-spin" /> : <Trash2 className="h-3.5 w-3.5" />}
                Remove reference
              </Button>
            </div>
          </DialogContent>
        </Dialog>
      ) : null}
    </section>
  );
}
