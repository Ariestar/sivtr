"use client";

import { useCallback, useEffect, useState } from "react";
import { Cloud, Eye, RefreshCw, Upload } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Panel, PanelHeader } from "@/components/ui/panel";
import {
  studioApi,
  studioItemBody,
  studioItemTitle,
  type StudioItem,
  type StudioItems,
} from "@/lib/studio";
import { formatBytes } from "@/lib/utils";
import {
  frozenRevisionState,
  isFrozenPreviewCurrent,
  replicaListExpectation,
  replicaPushExpectation,
  revisionLabel,
  studioCloudApi,
  type ReplicaListItem,
  type ReplicaListView,
  type ReplicaPullResponse,
  type ReplicaPushExpectation,
  type ReplicaPushResponse,
} from "@/lib/studio-cloud";
import {
  CloudChip,
  CloudConfirmDialog,
  CloudDetails,
  CloudError,
  CloudNotice,
  cloudErrorMessage,
  type CloudConfirmSpec,
} from "@/components/studio/studio-cloud-ui";

const PREVIEW_ITEM_LIMIT = 6;
const PREVIEW_TEXT_LIMIT = 1_200;

function itemPreviewText(item: StudioItem) {
  const body = studioItemBody(item);
  if (!body) return "No text projection for this item.";
  return body.length > PREVIEW_TEXT_LIMIT ? `${body.slice(0, PREVIEW_TEXT_LIMIT)}\n… [truncated]` : body;
}

function sourceList(sources: unknown) {
  if (Array.isArray(sources)) {
    return sources.filter((entry): entry is string => typeof entry === "string").join(", ") || "—";
  }
  return typeof sources === "string" ? sources : "—";
}

export type StudioCloudFrozenProps = {
  draftRevision: string;
  configured: boolean | null;
  refreshToken: number;
  onChanged: () => void;
};

export function StudioCloudFrozen({
  draftRevision,
  configured,
  refreshToken,
  onChanged,
}: StudioCloudFrozenProps) {
  const [localPreview, setLocalPreview] = useState<{ revision: string; items: StudioItem[] } | null>(null);
  const [plan, setPlan] = useState<{
    revision: string;
    response: ReplicaPushResponse;
    expectation: ReplicaPushExpectation;
  } | null>(null);
  const [replicas, setReplicas] = useState<ReplicaListItem[] | null>(null);
  const [replicaRemote, setReplicaRemote] = useState<string | null>(null);
  const [listError, setListError] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [confirm, setConfirm] = useState<CloudConfirmSpec | null>(null);

  const loadReplicas = useCallback(async () => {
    if (configured !== true) {
      setReplicas(null);
      setListError(null);
      return;
    }
    try {
      const list = await studioCloudApi<ReplicaListView>({ op: "replica_list" });
      setReplicas(Array.isArray(list.replicas) ? list.replicas : []);
      setReplicaRemote(typeof list.remote === "string" ? list.remote : null);
      setListError(null);
    } catch (cause) {
      setReplicas(null);
      setListError(cloudErrorMessage(cause, "Could not list remote replicas"));
    }
  }, [configured]);

  useEffect(() => {
    void loadReplicas();
  }, [loadReplicas, refreshToken]);

  useEffect(() => {
    setError(null);
    setNotice(null);
  }, [draftRevision]);

  const previewCurrent = isFrozenPreviewCurrent(localPreview, draftRevision);
  const planCurrent = plan !== null && plan.revision === draftRevision;
  const frozenState = frozenRevisionState(replicas ?? [], draftRevision);
  const stale = Boolean(
    (localPreview && localPreview.revision !== draftRevision)
    || (plan && plan.revision !== draftRevision),
  );

  async function previewRevision() {
    if (busy) return;
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      const requested = draftRevision;
      const result = await studioApi<StudioItems>({ op: "show", revision: requested });
      if (result.revision !== requested) {
        throw new Error("The daemon returned a different revision than the frozen draft requested.");
      }
      setLocalPreview({ revision: result.revision, items: result.items });
      if (plan && plan.revision !== result.revision) setPlan(null);
      setNotice(
        `Previewed the exact frozen revision ${revisionLabel(result.revision)} (${result.items.length} item(s)). Nothing was uploaded.`,
      );
    } catch (cause) {
      setError(cloudErrorMessage(cause, "Could not preview the frozen revision"));
    } finally {
      setBusy(false);
    }
  }

  async function previewUploadPlan() {
    if (busy || !previewCurrent) return;
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      const revision = draftRevision;
      const response = await studioCloudApi<ReplicaPushResponse>({
        op: "replica_push",
        revision,
        confirm: false,
      });
      const result = Array.isArray(response.results) ? response.results[0] : undefined;
      if (!result || result.revision !== revision || result.status !== "pending-confirmation") {
        throw new Error("The daemon returned an unexpected replica upload plan for this revision.");
      }
      setPlan({ revision, response, expectation: replicaPushExpectation(result) });
      setNotice(
        `Planned an encrypted upload of frozen revision ${revisionLabel(revision)}. This is a preview only; nothing was uploaded.`,
      );
    } catch (cause) {
      setError(cloudErrorMessage(cause, "Could not preview the replica upload plan"));
    } finally {
      setBusy(false);
    }
  }

  async function uploadFrozen(revision: string, expected: ReplicaPushExpectation) {
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      const result = await studioCloudApi<ReplicaPushResponse>({
        op: "replica_push",
        revision,
        confirm: true,
        expected,
      });
      const row = Array.isArray(result.results) ? result.results[0] : undefined;
      setNotice(
        `Frozen revision ${revisionLabel(revision)} is in cloud storage (${row?.status ?? "done"}). Uploaded ${result.uploaded}, already present ${result.present}.`,
      );
      setPlan(null);
      await loadReplicas();
      onChanged();
    } catch (cause) {
      setError(cloudErrorMessage(cause, "Could not upload the frozen replica"));
      setPlan(null);
      await loadReplicas();
    } finally {
      setBusy(false);
    }
  }

  function requestUpload() {
    if (!planCurrent || !plan) return;
    const result = plan.response.results[0];
    const revision = plan.revision;
    const expected = plan.expectation;
    setConfirm({
      title: "Upload this frozen revision?",
      description:
        "Uploads exactly this frozen Studio revision as an encrypted replica object on the configured cloud remote. Local-only sessions and attachment-strip policies are refused by the backend. Nothing else is uploaded.",
      confirmLabel: "Upload replica",
      details: [
        { label: "Frozen revision (source version)", value: revision },
        { label: "Target remote", value: plan.response.remote },
        { label: "Object key", value: result.object },
        { label: "Package / ciphertext bytes", value: `${formatBytes(result.package_bytes)} / ${formatBytes(result.bytes)}` },
        { label: "Items / attachments", value: `${result.item_count} / ${result.attachment_count}` },
        { label: "Sources", value: sourceList(result.sources) },
      ],
      onConfirm: () => {
        setConfirm(null);
        void uploadFrozen(revision, expected);
      },
    });
  }

  function requestPull(row: ReplicaListItem) {
    const remote = replicaRemote ?? "the configured cloud remote";
    setConfirm({
      title: "Pull this frozen revision?",
      description:
        "Downloads and verifies this exact encrypted revision into the local Studio store. Existing local revisions are never replaced or overwritten; a corrupt or mismatched package aborts the pull.",
      confirmLabel: "Pull revision",
      details: [
        { label: "Frozen revision", value: row.revision },
        { label: "Target remote", value: remote },
        { label: "Object key", value: row.object },
        { label: "Ciphertext bytes", value: formatBytes(row.bytes) },
        { label: "Items / attachments", value: `${row.item_count} / ${row.attachment_count}` },
      ],
      onConfirm: () => {
        setConfirm(null);
        void pullReplica(row);
      },
    });
  }

  async function pullReplica(row: ReplicaListItem) {
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      const result = await studioCloudApi<ReplicaPullResponse>({
        op: "replica_pull",
        revisions: [row.revision],
        expected: [replicaListExpectation(row)],
        confirm: true,
      });
      setNotice(
        `Pulled frozen revision ${revisionLabel(row.revision)}: imported ${result.imported}, already local ${result.already_local}.`,
      );
      await loadReplicas();
      onChanged();
    } catch (cause) {
      setError(cloudErrorMessage(cause, "Could not pull the replica"));
      await loadReplicas();
    } finally {
      setBusy(false);
    }
  }
  return (
    <Panel>
      <PanelHeader
        icon={Cloud}
        title="Frozen Cloud draft"
        actions={
          <>
            <CloudChip tone={frozenState.tone}>{frozenState.label}</CloudChip>
            <Button
              size="sm"
              variant="ghost"
              className="h-7"
              onClick={() => void loadReplicas()}
              disabled={busy || configured !== true}
            >
              <RefreshCw className="h-3 w-3" aria-hidden="true" /> Remote replicas
            </Button>
          </>
        }
      />
      <div className="space-y-3 p-4">
        <p className="text-xs leading-5 text-muted">
          The Cloud destination draft is an immutable content-addressed Studio revision. Uploading sends only the
          exact frozen revision you preview here; saving a view or editing the draft never uploads anything.
        </p>
        <div className="flex flex-wrap items-center gap-2 rounded-sm bg-surface px-3 py-2">
          <span className="text-[11px] text-muted">Active Cloud draft</span>
          <code className="min-w-0 break-all font-mono text-[11px] text-ink">{draftRevision || "—"}</code>
          <Button
            size="sm"
            variant="outline"
            className="ml-auto h-7"
            onClick={() => void previewRevision()}
            disabled={busy || !draftRevision}
          >
            <Eye className="h-3.5 w-3.5" aria-hidden="true" /> Preview exact frozen revision
          </Button>
        </div>
        {stale ? (
          <p role="alert" className="border-l-2 border-warn bg-warn/5 px-2.5 py-1.5 text-[11px] leading-5 text-warn">
            {localPreview && localPreview.revision !== draftRevision
              ? `The revision preview belongs to ${revisionLabel(localPreview.revision)}; the active Cloud draft is now ${revisionLabel(draftRevision)}.`
              : `The upload plan belongs to ${revisionLabel(plan?.revision)}; the active Cloud draft changed to ${revisionLabel(draftRevision)}.`}{" "}
            Preview the exact revision again before planning or uploading.
          </p>
        ) : null}
        <CloudError message={error} />
        <CloudNotice message={notice} onDismiss={() => setNotice(null)} />

        {localPreview ? (
          <div className="space-y-2 border-t border-rule pt-3">
            <div className="flex flex-wrap items-center gap-2 text-[11px]">
              <span className="text-xs font-medium text-ink">Exact frozen version preview</span>
              <CloudChip tone={previewCurrent ? "verified" : "warn"}>
                {previewCurrent ? "Current draft revision" : "Stale preview"}
              </CloudChip>
              <span className="ml-auto font-mono text-[11px] tabular text-muted">
                sha256 {localPreview.revision.slice(0, 16)}… · {localPreview.items.length} item(s)
              </span>
            </div>
            <div className="text-[11px] leading-5 text-muted">
              Built from the local studio store with manifest integrity verification at revision{" "}
              <code className="font-mono">{localPreview.revision}</code>. This preview is the exact frozen bytes the
              replica would carry (no provider command runs and nothing has been uploaded).
            </div>
            {localPreview.items.length === 0 ? (
              <p className="text-[11px] text-muted">This revision has no items.</p>
            ) : (
              <ul className="divide-y divide-rule border-y border-rule">
                {localPreview.items.slice(0, PREVIEW_ITEM_LIMIT).map((item, index) => (
                  <li key={`${item.revision}-${item.index}-${index}`} className="py-2">
                    <div className="flex flex-wrap items-center gap-1.5 text-[11px]">
                      <span className="font-mono text-[11px] tabular text-muted">#{index + 1}</span>
                      <span className="min-w-0 truncate text-xs font-medium text-ink">{studioItemTitle(item)}</span>
                      <span className="ml-auto shrink-0 font-mono text-[11px] text-muted">{item.kind}</span>
                    </div>
                    <pre className="mt-1.5 max-h-28 overflow-auto whitespace-pre-wrap break-words rounded-sm bg-surface p-2 font-mono text-[11px] leading-5 text-ink/85">
                      {itemPreviewText(item)}
                    </pre>
                  </li>
                ))}
              </ul>
            )}
            {localPreview.items.length > PREVIEW_ITEM_LIMIT ? (
              <p className="text-[11px] text-muted">
                Showing the first {PREVIEW_ITEM_LIMIT} of {localPreview.items.length} items in the frozen preview.
              </p>
            ) : null}
          </div>
        ) : (
          <p className="border-y border-rule px-2 py-5 text-center text-xs text-muted">
            Preview the exact frozen revision before planning an upload. The preview comes from the local studio
            store; it does not contact the cloud.
          </p>
        )}

        <div className="flex flex-wrap items-center gap-1.5 border-t border-rule pt-3">
          <Button
            size="sm"
            variant="outline"
            onClick={() => void previewUploadPlan()}
            disabled={busy || !previewCurrent || configured !== true}
            title={
              configured === false
                ? "Cloud sync is not configured on this device"
                : !previewCurrent
                  ? "Preview the exact frozen revision first"
                  : "Build the encrypted upload plan without uploading"
            }
          >
            <Upload className="h-3.5 w-3.5" aria-hidden="true" /> Preview upload plan
          </Button>
          {planCurrent && plan ? (
            <Button size="sm" variant="primary" onClick={requestUpload} disabled={busy || configured !== true}>
              <Upload className="h-3.5 w-3.5" aria-hidden="true" /> Upload frozen revision…
            </Button>
          ) : null}
          {configured === false ? (
            <span className="text-[11px] leading-5 text-warn">
              Cloud sync is not configured on this device. Configure cloud.toml with <code className="font-mono">sivtr sync init</code>;
              uploads and pulls are disabled.
            </span>
          ) : null}
        </div>

        {planCurrent && plan ? (
          <div className="space-y-2 border-t border-rule pt-3">
            <div className="flex flex-wrap items-center gap-2 text-[11px]">
              <span className="text-xs font-medium text-ink">Upload plan preview</span>
              <CloudChip tone="warn">Not uploaded</CloudChip>
              <span className="ml-auto font-mono text-[11px] tabular text-muted">{revisionLabel(plan.revision)}</span>
            </div>
            <CloudDetails
              rows={[
                { label: "target remote", value: plan.response.remote },
                { label: "object", value: plan.response.results[0].object },
                { label: "package bytes", value: formatBytes(plan.response.results[0].package_bytes) },
                { label: "ciphertext bytes", value: formatBytes(plan.response.results[0].bytes) },
                { label: "items", value: String(plan.response.results[0].item_count) },
                { label: "attachments", value: String(plan.response.results[0].attachment_count) },
                { label: "sources", value: sourceList(plan.response.results[0].sources) },
                { label: "status", value: plan.response.results[0].status },
              ]}
            />
            <p className="text-[11px] leading-5 text-muted">
              Confirming re-checks this exact plan against the backend before writing; a changed preview is rejected.
            </p>
          </div>
        ) : null}

        <div className="space-y-2 border-t border-rule pt-3">
          <div className="flex flex-wrap items-center gap-2 text-[11px]">
            <span className="text-xs font-medium text-ink">Remote frozen replicas</span>
            {configured === true && replicaRemote ? (
              <code className="min-w-0 break-all font-mono text-[11px] text-muted">{replicaRemote}</code>
            ) : null}
          </div>
          <CloudError message={listError} />
          {configured === false ? (
            <p className="text-[11px] text-muted">Cloud sync is not configured; remote replicas are unavailable.</p>
          ) : configured === null ? (
            <p className="text-[11px] text-muted">Checking cloud configuration…</p>
          ) : replicas === null ? (
            !listError ? <p className="text-[11px] text-muted">Loading remote replicas…</p> : null
          ) : replicas.length === 0 ? (
            <p className="text-[11px] text-muted">
              No frozen replicas on the configured remote yet. Upload a frozen revision to create one.
            </p>
          ) : (
            <ul className="divide-y divide-rule border-y border-rule">
              {replicas.map((row) => (
                <li key={row.revision} className="flex flex-wrap items-center gap-2 py-2">
                  <div className="min-w-0 flex-1">
                    <div className="break-all font-mono text-[11px] text-ink" title={row.revision}>
                      {revisionLabel(row.revision)}
                    </div>
                    <div className="font-mono text-[11px] text-muted">
                      {row.item_count} item(s) · {row.attachment_count} attachment(s) · {formatBytes(row.bytes)}
                    </div>
                  </div>
                  <CloudChip tone={row.local ? "verified" : "warn"}>{row.local ? "Local" : "Cloud only"}</CloudChip>
                  {!row.local ? (
                    <Button size="sm" variant="outline" className="h-7" onClick={() => requestPull(row)} disabled={busy}>
                      Pull…
                    </Button>
                  ) : null}
                  {row.revision === draftRevision ? (
                    <span className="font-mono text-[11px] text-muted">active draft</span>
                  ) : null}
                </li>
              ))}
            </ul>
          )}
        </div>
      </div>

      <CloudConfirmDialog spec={confirm} busy={busy} onCancel={() => setConfirm(null)} />
    </Panel>
  );
}
