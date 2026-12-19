"use client";

import { useState } from "react";
import { Check, Copy, Eye, ShieldCheck, Terminal } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Panel, PanelHeader } from "@/components/ui/panel";
import { Select } from "@/components/ui/select";
import { revisionLabel, type StudioDisclosure } from "@/lib/studio";
import {
  SHARE_EXPIRY_OPTIONS,
  buildShareSnapshotCommand,
  projectedShareRecords,
  shareConfirmationKey,
  shareExpiryLabel,
  type ShareExpiry,
} from "@/lib/studio-share";
import { formatBytes } from "@/lib/utils";

const DISCLOSURE_RECORD_LIMIT = 12;

export type StudioSharePanelProps = {
  draftRevision: string;
  disclosure: { revision: string; result: StudioDisclosure } | null;
  stale: boolean;
  includeAttachments: boolean;
  onIncludeAttachmentsChange: (value: boolean) => void;
  onPreview: () => void;
  busy: boolean;
};

export function StudioSharePanel({
  draftRevision,
  disclosure,
  stale,
  includeAttachments,
  onIncludeAttachmentsChange,
  onPreview,
  busy,
}: StudioSharePanelProps) {
  const [expires, setExpires] = useState<ShareExpiry>("7d");
  const [confirmedKey, setConfirmedKey] = useState<string | null>(null);
  const [copiedKey, setCopiedKey] = useState<string | null>(null);
  const [copyError, setCopyError] = useState<string | null>(null);

  const previewed = Boolean(
    disclosure
      && !stale
      && disclosure.revision === draftRevision
      && disclosure.result.include_attachments === includeAttachments,
  );
  const handoff = disclosure && previewed
    ? {
        revision: disclosure.revision,
        digest: disclosure.result.digest,
        includeAttachments: disclosure.result.include_attachments,
        expires,
      }
    : null;
  const confirmationKey = handoff ? shareConfirmationKey(handoff) : null;
  const confirmed = confirmationKey !== null && confirmedKey === confirmationKey;
  const command = confirmationKey !== null && handoff
    ? buildShareSnapshotCommand(handoff)
    : null;
  const copied = confirmationKey !== null && copiedKey === confirmationKey;
  const projected = projectedShareRecords(disclosure?.result ?? null);
  const previewRevision = disclosure?.revision;
  const previewAttachments = disclosure?.result.include_attachments;

  function resetHandoff() {
    setConfirmedKey(null);
    setCopiedKey(null);
    setCopyError(null);
  }

  function changeExpiry(next: ShareExpiry) {
    setExpires(next);
    resetHandoff();
  }

  function changeAttachments(value: boolean) {
    onIncludeAttachmentsChange(value);
    resetHandoff();
  }

  function previewAgain() {
    onPreview();
    resetHandoff();
  }

  function changeConfirmation(checked: boolean) {
    setConfirmedKey(checked && confirmationKey ? confirmationKey : null);
    setCopiedKey(null);
    setCopyError(null);
  }

  async function copyCommand() {
    if (!command || confirmationKey === null) return;
    setCopyError(null);
    try {
      await navigator.clipboard.writeText(command);
      setCopiedKey(confirmationKey);
    } catch {
      setCopyError("Clipboard unavailable; select the command and copy it manually.");
    }
  }
  return (
    <Panel aria-label="Share draft">
      <PanelHeader
        icon={ShieldCheck}
        title="Share disclosure"
        actions={
          <>
            <Badge variant="warning">Preview only</Badge>
            <Button size="sm" variant="outline" onClick={previewAgain} disabled={busy}>
              <Eye className="h-3.5 w-3.5" aria-hidden="true" /> Preview disclosure
            </Button>
          </>
        }
      />
      <div className="space-y-3 p-4">
        <p className="text-xs leading-5 text-muted">
          Builds the redacted projection a fixed snapshot share would publish from this draft revision, with{" "}
          <code className="font-mono">export:true</code> so the projected records can be reviewed here. The digest
          identifies those exact bytes. No link is created and nothing is uploaded; publishing uses the trusted CLI
          handoff below, never a browser upload.
        </p>
        <label className="flex items-center gap-2 text-[11px] leading-5 text-muted">
          <input
            type="checkbox"
            checked={includeAttachments}
            onChange={(event) => changeAttachments(event.target.checked)}
          />
          Include attachment payloads (matches the default share policy)
        </label>
        {stale ? (
          <p role="alert" className="border-l-2 border-warn bg-warn/5 px-2.5 py-1.5 text-[11px] leading-5 text-warn">
            {disclosure && disclosure.revision !== draftRevision
              ? `This preview belongs to revision ${revisionLabel(disclosure.revision)}; the active draft has changed.`
              : "The attachment setting changed."}{" "}
            Preview again and confirm the new digest before publishing.
          </p>
        ) : null}
        {!disclosure ? (
          <p className="border-y border-rule px-3 py-6 text-center text-xs text-muted">
            No disclosure preview yet. Previewing reads the local revision only.
          </p>
        ) : (
          <div className="space-y-3">
            <div className="rounded-sm bg-surface px-3 py-2">
              <div className="font-mono text-[10px] uppercase tracking-[0.08em] text-muted">Preview digest</div>
              <div className="mt-0.5 break-all font-mono text-[11px] text-ink">{disclosure.result.digest}</div>
            </div>
            <dl className="grid grid-cols-2 gap-x-3 gap-y-1.5 text-[11px] leading-5 sm:grid-cols-3">
              <div className="min-w-0"><dt className="text-muted">revision</dt><dd className="break-all font-mono text-ink">{disclosure.revision}</dd></div>
              <div className="min-w-0"><dt className="text-muted">scope</dt><dd className="break-all font-mono text-ink">{disclosure.result.scope}</dd></div>
              <div className="min-w-0"><dt className="text-muted">records</dt><dd className="font-mono text-ink">{disclosure.result.record_count}</dd></div>
              <div className="min-w-0"><dt className="text-muted">attachments</dt><dd className="font-mono text-ink">{disclosure.result.attachment_count} · {formatBytes(disclosure.result.attachment_bytes)}</dd></div>
              <div className="min-w-0"><dt className="text-muted">record bytes</dt><dd className="font-mono text-ink">{formatBytes(disclosure.result.record_bytes)}</dd></div>
              <div className="min-w-0"><dt className="text-muted">redactions</dt><dd className="font-mono text-ink">{disclosure.result.redactions}</dd></div>
              <div className="min-w-0"><dt className="text-muted">attachments included</dt><dd className="font-mono text-ink">{disclosure.result.include_attachments ? "yes" : "no"}</dd></div>
            </dl>
            {disclosure.result.warnings.length > 0 ? (
              <p className="border-l-2 border-warn bg-warn/5 px-2.5 py-1.5 text-[11px] leading-5 text-warn">
                Warnings: {disclosure.result.warnings.join(", ")}
              </p>
            ) : null}
            <div className="space-y-2 border-t border-rule pt-3">
              <div className="text-[13px] font-semibold text-ink">Projected records and content</div>
              {disclosure.result.records.length === 0 ? (
                <p className="text-xs text-muted">The projection has no records.</p>
              ) : (
                <ul className="divide-y divide-rule border-y border-rule">
                  {disclosure.result.records.slice(0, DISCLOSURE_RECORD_LIMIT).map((record, index) => {
                    const detail = projected[index];
                    return (
                      <li key={`${record.ref}-${index}`} className="py-2">
                        <details>
                          <summary className="cursor-pointer list-none">
                            <div className="truncate text-xs text-ink">{record.title}</div>
                            <div className="truncate font-mono text-[11px] text-muted">
                              {record.ref} · {record.parts} part(s) · {formatBytes(record.bytes)}
                            </div>
                          </summary>
                          <div className="mt-2 space-y-2 border-t border-rule/60 pt-2">
                            {detail && detail.parts.length > 0 ? detail.parts.map((part, partIndex) => (
                              <div key={partIndex} className="space-y-1">
                                <div className="font-mono text-[10px] uppercase tracking-[0.08em] text-muted">{part.label}</div>
                                {part.input ? (
                                  <pre className="max-h-40 overflow-auto whitespace-pre-wrap break-words rounded-sm bg-surface p-2 font-mono text-[11px] leading-5 text-ink/85">{part.input}</pre>
                                ) : null}
                                {part.output ? (
                                  <pre className="max-h-40 overflow-auto whitespace-pre-wrap break-words rounded-sm bg-surface p-2 font-mono text-[11px] leading-5 text-ink/85">{part.output}</pre>
                                ) : null}
                              </div>
                            )) : (
                              <p className="text-[11px] text-muted">This record has no disclosable text parts.</p>
                            )}
                          </div>
                        </details>
                      </li>
                    );
                  })}
                </ul>
              )}
              {disclosure.result.records.length > DISCLOSURE_RECORD_LIMIT ? (
                <p className="text-[11px] text-muted">
                  Showing {DISCLOSURE_RECORD_LIMIT} of {disclosure.result.records.length} projected records.
                </p>
              ) : null}
            </div>
            {disclosure.result.attachments.length > 0 ? (
              <div className="space-y-2 border-t border-rule pt-3">
                <div className="text-[13px] font-semibold text-ink">Attachments</div>
                <ul className="divide-y divide-rule border-y border-rule">
                  {disclosure.result.attachments.slice(0, DISCLOSURE_RECORD_LIMIT).map((attachment, index) => (
                    <li key={`${attachment.hash}-${index}`} className="py-2">
                      <div className="truncate text-xs text-ink">{attachment.name || attachment.hash}</div>
                      <div className="truncate font-mono text-[11px] text-muted">
                        {attachment.media_type} · {formatBytes(attachment.bytes)} · {attachment.included ? "included" : "reference only"}
                      </div>
                    </li>
                  ))}
                </ul>
                {disclosure.result.attachments.length > DISCLOSURE_RECORD_LIMIT ? (
                  <p className="text-[11px] text-muted">
                    Showing {DISCLOSURE_RECORD_LIMIT} of {disclosure.result.attachments.length} attachments.
                  </p>
                ) : null}
              </div>
            ) : (
              <p className="text-[11px] leading-5 text-muted">
                No attachment references are part of this projection. Excluded attachment payloads and metadata are
                absent from the published bytes.
              </p>
            )}

            <div className="space-y-3 border-t border-rule pt-4">
              <div className="flex flex-wrap items-center gap-2">
                <Terminal className="h-3.5 w-3.5 text-muted" aria-hidden="true" />
                <h3 className="text-sm font-semibold text-ink">Publish fixed snapshot</h3>
                <Badge>Trusted CLI handoff</Badge>
              </div>
              <p className="text-[11px] leading-5 text-muted">
                This page cannot upload or create a link. Confirm the exact target revision, digest, attachment
                choice, and lifetime to get a CLI command bound to this preview. Keep preview and real send
                separate: running that command in your terminal is the publish action.
              </p>
              <label className="flex items-center gap-2 text-[11px] leading-5 text-muted">
                Lifetime
                <Select
                  aria-label="Share lifetime"
                  value={expires}
                  onChange={(event) => changeExpiry(event.target.value as ShareExpiry)}
                  className="w-40"
                >
                  {SHARE_EXPIRY_OPTIONS.map((option) => (
                    <option key={option.value} value={option.value}>{option.label}</option>
                  ))}
                </Select>
              </label>
              <label className="flex items-start gap-2 text-xs leading-5 text-ink">
                <input
                  type="checkbox"
                  className="mt-0.5"
                  checked={confirmed}
                  disabled={confirmationKey === null}
                  onChange={(event) => changeConfirmation(event.target.checked)}
                />
                <span>
                  I reviewed revision <code className="break-all font-mono text-[11px]">{disclosure.revision}</code> and digest{" "}
                  <code className="break-all font-mono text-[11px]">{disclosure.result.digest}</code>, with{" "}
                  {previewAttachments ? "attachment payloads included" : "attachments excluded"}, for a{" "}
                  {shareExpiryLabel(expires)} fixed snapshot.
                </span>
              </label>
              {confirmationKey === null ? (
                <p role="alert" className="border-l-2 border-warn bg-warn/5 px-2.5 py-1.5 text-[11px] leading-5 text-warn">
                  {previewed
                    ? "The preview digest is incomplete; run the preview again."
                    : `Preview revision ${revisionLabel(previewRevision)} with the current attachment setting before publishing.`}
                </p>
              ) : !confirmed || !command ? (
                <p className="rounded-sm bg-surface px-2.5 py-1.5 text-[11px] leading-5 text-muted">
                  Confirm the exact revision and digest above to reveal the publish command. Nothing is sent from
                  this page.
                </p>
              ) : (
                <>
                  <div className="rounded-sm bg-surface px-3 py-2">
                    <div className="font-mono text-[10px] uppercase tracking-[0.08em] text-muted">Run in a trusted terminal</div>
                    <pre className="mt-1 overflow-x-auto whitespace-pre-wrap break-all font-mono text-[11px] leading-5 text-ink">{command}</pre>
                  </div>
                  <div className="flex flex-wrap items-center gap-2">
                    <Button size="sm" variant="outline" onClick={() => void copyCommand()}>
                      {copied ? <Check className="h-3.5 w-3.5" aria-hidden="true" /> : <Copy className="h-3.5 w-3.5" aria-hidden="true" />}
                      {copied ? "Copied command" : "Copy command"}
                    </Button>
                    <span className="text-[11px] leading-5 text-muted">Not sent by this page.</span>
                  </div>
                  {copyError ? <p role="alert" className="text-[11px] leading-5 text-danger">{copyError}</p> : null}
                  <p className="text-[11px] leading-5 text-muted">
                    The command re-checks this preview digest before uploading. The link is fixed to this snapshot;
                    revoke it with <code className="font-mono">sivtr share revoke &lt;id&gt;</code> and inspect local
                    records plus server-observed page views with{" "}
                    <code className="font-mono">sivtr share audit &lt;id&gt;</code>.
                  </p>
                </>
              )}
            </div>

            <p className="text-[11px] leading-5 text-muted">
              Preview details are kept in this page only. No share record, link, or upload exists yet.
            </p>
          </div>
        )}
      </div>
    </Panel>
  );
}
