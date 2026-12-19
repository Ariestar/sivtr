"use client";

import { useCallback, useEffect, useRef, useState } from "react";
import { GitMerge, RefreshCw, ShieldAlert } from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  conflictCandidateSummary,
  conflictKeyLabel,
  formatConflictValue,
  isNameCollisionCandidate,
  orgCommentLabel,
  orgEnableExpectation,
  orgPreviewExpectation,
  revisionLabel,
  studioCloudApi,
  type OrgBlocked,
  type OrgConflict,
  type OrgConflictCandidate,
  type OrgEnableExpectation,
  type OrgEnableResult,
  type OrgPreviewDirection,
  type OrgPreviewExpectation,
  type OrgPreviewView,
  type OrgResolveResult,
  type OrgStatusView,
  type OrgSyncResult,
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

function listSummary(items: string[], limit = 6): string {
  if (items.length === 0) return "none";
  const shown = items.slice(0, limit).map(revisionLabel).join(", ");
  return items.length > limit ? `${shown} (+${items.length - limit} more)` : shown;
}

function keyActions(rows: { key: string; action: string }[], limit = 6): string {
  if (rows.length === 0) return "none";
  const shown = rows.slice(0, limit).map((row) => `${row.key} (${row.action})`).join(", ");
  return rows.length > limit ? `${shown} (+${rows.length - limit} more)` : shown;
}

function blockedRows(blocked: OrgBlocked[]): string {
  if (blocked.length === 0) return "none";
  return blocked.map((entry) => `${entry.key}: ${entry.reason}`).join(" | ");
}

function ConflictCandidateRow({
  candidate,
  onChoose,
  onAction,
}: {
  candidate: OrgConflictCandidate;
  onChoose: (candidate: OrgConflictCandidate) => void;
  onAction: (candidate: OrgConflictCandidate, action: "set" | "delete") => void;
}) {
  const collision = isNameCollisionCandidate(candidate);
  return (
    <li className="space-y-1 px-2 py-1.5">
      <div className="flex flex-wrap items-center gap-1.5">
        <CloudChip tone={candidate.action === "delete" ? "danger" : "warn"}>{candidate.action}</CloudChip>
        <span className="min-w-0 flex-1 break-words text-[10px]">{conflictCandidateSummary(candidate)}</span>
        {candidate.op ? <code className="font-mono text-[9px] text-muted">{candidate.op}</code> : null}
      </div>
      {candidate.value !== undefined ? (
        <details className="text-[9px] text-muted">
          <summary className="cursor-pointer">Raw candidate value</summary>
          <pre className="mt-1 max-h-32 overflow-auto whitespace-pre-wrap break-words border border-rule bg-paper p-1.5 font-mono text-[9px]">
            {formatConflictValue(candidate.value)}
          </pre>
        </details>
      ) : null}
      <div className="flex flex-wrap gap-1">
        {candidate.op ? (
          <Button size="sm" variant="outline" onClick={() => onChoose(candidate)}>
            Choose this candidate…
          </Button>
        ) : null}
        {collision ? (
          <>
            <Button
              size="sm"
              variant="outline"
              onClick={() => onAction(candidate, "set")}
              disabled={candidate.value === null || typeof candidate.value !== "object" || Array.isArray(candidate.value)}
            >
              Rename this collection…
            </Button>
            <Button size="sm" variant="outline" onClick={() => onAction(candidate, "delete")}>
              Remove this collection…
            </Button>
          </>
        ) : null}
      </div>
    </li>
  );
}

export type StudioCloudOrgProps = {
  configured: boolean | null;
  refreshToken: number;
  onChanged: () => void;
};

export function StudioCloudOrg({ configured, refreshToken, onChanged }: StudioCloudOrgProps) {
  const [status, setStatus] = useState<OrgStatusView | null>(null);
  const [direction, setDirection] = useState<OrgPreviewDirection>("sync");
  const [preview, setPreview] = useState<{
    direction: OrgPreviewDirection;
    view: OrgPreviewView;
    expectation: OrgPreviewExpectation;
  } | null>(null);
  const [enableComments, setEnableComments] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [confirm, setConfirm] = useState<CloudConfirmSpec | null>(null);
  const renameDraft = useRef("");

  const loadStatus = useCallback(async () => {
    if (configured !== true) {
      setStatus(null);
      return;
    }
    try {
      const view = await studioCloudApi<OrgStatusView>({ op: "replica_org_status" });
      setStatus(view);
      setError(null);
    } catch (cause) {
      setError(cloudErrorMessage(cause, "Could not load organization sync status"));
    }
  }, [configured]);

  useEffect(() => {
    void loadStatus();
  }, [loadStatus, refreshToken]);

  async function previewSync() {
    if (busy || configured !== true) return;
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      const requested = direction;
      const view = await studioCloudApi<OrgPreviewView>({
        op: "replica_org_preview",
        direction: requested,
      });
      if (view.preview !== true || view.writes !== false) {
        throw new Error("The daemon returned an unexpected organization sync preview.");
      }
      setPreview({ direction: requested, view, expectation: orgPreviewExpectation(view) });
      setNotice(
        `Previewed organization ${requested === "pull" ? "pull" : "sync"} for ${view.remote}. Preview only — nothing was written or uploaded.`,
      );
    } catch (cause) {
      setError(cloudErrorMessage(cause, "Could not preview organization sync"));
    } finally {
      setBusy(false);
    }
  }

  function requestToggle(enabled: boolean) {
    if (!status || busy) return;
    const expected = orgEnableExpectation(status);
    const includeComments = enabled ? enableComments : false;
    const remote = status.remote;
    setConfirm({
      title: enabled ? "Enable organization sync?" : "Disable organization sync?",
      description: enabled
        ? "Stores a local opt-in for cross-device organization metadata sync (views, checkpoints, annotations, library organization). Automatic cloud push/pull hooks then synchronize this metadata. Explicit push and pull still require a preview and confirmation. Local-only items and attachment-stripped revisions stay blocked."
        : "Disables organization sync on this device. Existing cloud organization objects and local copies are kept; automatic sync stops. Private comments stay local by default.",
      confirmLabel: enabled ? "Enable organization sync" : "Disable organization sync",
      details: [
        { label: "Target remote", value: remote },
        { label: "Device id", value: status.device_id },
        { label: "Current setting", value: `${status.enabled ? "enabled" : "disabled"} · comments ${status.include_comments ? "included" : "local only"}` },
        { label: "Requested setting", value: `${enabled ? "enabled" : "disabled"} · comments ${includeComments ? "included (opt-in)" : "not uploaded"}` },
        { label: "Withheld now", value: `${status.withheld.comments} comment(s) · ${status.withheld.local_only} local-only item(s)` },
      ],
      extra: enabled && includeComments ? (
        <p className="border border-warn/50 bg-warn/5 px-2 py-1 text-[10px] text-warn">
          Private comments are opted in for organization sync and may be uploaded after you confirm.
        </p>
      ) : (
        <p className="border border-verified/40 bg-verified/10 px-2 py-1 text-[10px] text-verified">
          Private comments are not uploaded by default. Leaving the opt-in unchecked keeps comments local.
        </p>
      ),
      onConfirm: () => {
        setConfirm(null);
        void setOrgEnabled(enabled, includeComments, expected);
      },
    });
  }

  async function setOrgEnabled(enabled: boolean, includeComments: boolean, expected: OrgEnableExpectation) {
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      const result = await studioCloudApi<OrgEnableResult>({
        op: "replica_org_enable",
        enabled,
        include_comments: includeComments,
        expected,
        confirm: true,
      });
      setNotice(
        `Organization sync ${result.enabled ? "enabled" : "disabled"}. Private comments: ${result.include_comments ? "included (opt-in)" : "not uploaded"}.`,
      );
      if (!result.enabled) setEnableComments(false);
      setPreview(null);
      await loadStatus();
      onChanged();
    } catch (cause) {
      setError(cloudErrorMessage(cause, "Could not update organization sync settings"));
      setPreview(null);
      await loadStatus();
    } finally {
      setBusy(false);
    }
  }

  function requestRun(push: boolean) {
    if (!preview || !status || busy) return;
    if (preview.direction !== (push ? "sync" : "pull")) return;
    const expected = preview.expectation;
    const view = preview.view;
    setConfirm({
      title: push ? "Push and merge organization sync?" : "Pull organization sync?",
      description: push
        ? "Writes this device's pending organization operations and referenced revisions to the configured cloud remote, then merges remote operations. The backend re-checks the preview before writing and rejects a stale preview. Local-only items and withheld comments are never uploaded."
        : "Merges remote organization operations into this device, applies them locally, and pulls referenced authorized revisions. Reserved local-only content and private comments stay protected. The backend re-checks the preview before writing.",
      confirmLabel: push ? "Confirm push and merge" : "Confirm pull",
      details: [
        { label: "Target remote", value: view.remote },
        { label: "Device id", value: view.device_id },
        { label: "Direction", value: push ? "push + merge" : "pull + merge" },
        { label: "Local pending / total ops", value: `${view.local_ops.pending} / ${view.local_ops.total}` },
        { label: "Remote ops new / loaded", value: `${view.remote_ops.new} / ${view.remote_ops.loaded}` },
        { label: "Would apply", value: String(view.would_apply_count) },
        { label: "Conflicts", value: String(view.conflicts.length) },
        { label: "Withheld", value: `${view.withheld.comments} comment(s) · ${view.withheld.local_only} local-only item(s)` },
        { label: "Revisions to upload", value: listSummary(view.revisions.to_upload) },
        { label: "Revisions to download", value: listSummary(view.revisions.to_download) },
      ],
      onConfirm: () => {
        setConfirm(null);
        void runOrgSync(push, expected);
      },
    });
  }

  async function runOrgSync(push: boolean, expected: OrgPreviewExpectation) {
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      const result = await studioCloudApi<OrgSyncResult>({
        op: push ? "replica_org_push" : "replica_org_pull",
        confirm: true,
        expected,
      });
      setNotice(
        `Organization ${push ? "push" : "pull"} finished: local ops created ${result.local_ops.created}, remote ops new ${result.remote_ops.new}, merged applied ${result.merged.applied}, conflicts ${result.conflicts.length}, revisions uploaded ${result.revisions.uploaded}, pulled ${result.revisions.pulled}, object written ${result.objects.written}.`,
      );
      setPreview(null);
      await loadStatus();
      onChanged();
    } catch (cause) {
      setError(cloudErrorMessage(cause, "Organization sync failed"));
      setPreview(null);
      await loadStatus();
    } finally {
      setBusy(false);
    }
  }

  function requestChoose(conflict: OrgConflict, candidate: OrgConflictCandidate) {
    if (!candidate.op || !status || busy) return;
    const key = conflict.key;
    const choose = candidate.op;
    setConfirm({
      title: "Resolve conflict with this candidate?",
      description:
        "Records a new organization operation that causally follows this conflict and applies the chosen candidate. Other conflicts stay unresolved until you handle them.",
      confirmLabel: "Choose candidate",
      details: [
        { label: "Conflict key", value: key },
        { label: "Conflict kind", value: conflict.kind },
        { label: "Chosen candidate", value: `${choose} · ${conflictCandidateSummary(candidate)}` },
        { label: "Target remote", value: status.remote },
        { label: "Device id", value: status.device_id },
      ],
      onConfirm: () => {
        setConfirm(null);
        void resolveChoose(key, choose);
      },
    });
  }

  function requestCollectionAction(candidate: OrgConflictCandidate, action: "set" | "delete") {
    if (!candidate.key || !status || busy) return;
    const key = candidate.key;
    const currentName = typeof candidate.name === "string" ? candidate.name : "";
    const id = typeof candidate.id === "string" ? candidate.id : key.replace(/^collection:/, "");
    renameDraft.current = currentName;
    const label = action === "set" ? "Rename this collection" : "Remove this collection";
    setConfirm({
      title: `${label}?`,
      description:
        action === "set"
          ? "Renames this conflicting collection. Its description and rules remain server-side; choose a name that does not collide."
          : "Deletes this conflicting collection so the surviving collection can sync.",
      confirmLabel: label,
      details: [
        { label: "Resolution key", value: key },
        { label: "Collection", value: typeof candidate.name === "string" ? candidate.name : (typeof candidate.id === "string" ? candidate.id : "—") },
        { label: "Action", value: action },
        { label: "Target remote", value: status.remote },
        { label: "Device id", value: status.device_id },
      ],
      extra: action === "set" ? (
        <label className="block space-y-1 text-[10px] text-muted">
          <span>New collection name</span>
          <input
            type="text"
            defaultValue={currentName}
            onChange={(event) => {
              renameDraft.current = event.target.value;
            }}
            className="h-7 w-full rounded-md border border-rule bg-card px-2 text-[10px] text-ink"
          />
        </label>
      ) : undefined,
      onConfirm: () => {
        if (action === "set") {
          const name = renameDraft.current.trim();
          if (!name) return;
          setConfirm(null);
          void resolveAction(key, "set", { id, name });
          return;
        }
        setConfirm(null);
        void resolveAction(key, "delete", undefined);
      },
    });
  }

  async function resolveChoose(key: string, choose: string) {
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      const result = await studioCloudApi<OrgResolveResult>({
        op: "replica_org_resolve",
        key,
        choose,
        confirm: true,
      });
      setNotice(`Resolved ${result.key} with ${result.action}; ${result.conflicts.length} conflict(s) remain.`);
      setPreview(null);
      await loadStatus();
      onChanged();
    } catch (cause) {
      const message = cloudErrorMessage(cause, "Could not resolve the conflict");
      setError(
        message.includes("not available locally")
          ? `${message} Pull the referenced frozen revision from Remote frozen replicas first, then resolve again.`
          : message,
      );
      setPreview(null);
      await loadStatus();
    } finally {
      setBusy(false);
    }
  }

  async function resolveAction(key: string, action: "set" | "delete", value: unknown) {
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      let result: OrgResolveResult;
      if (action === "set") {
        if (value === null || typeof value !== "object" || Array.isArray(value)) {
          throw new Error("Collection candidate value is not a JSON object.");
        }
        result = await studioCloudApi<OrgResolveResult>({
          op: "replica_org_resolve",
          key,
          action: "set",
          value: value as Record<string, unknown>,
          confirm: true,
        });
      } else {
        result = await studioCloudApi<OrgResolveResult>({
          op: "replica_org_resolve",
          key,
          action: "delete",
          confirm: true,
        });
      }
      setNotice(`Resolved ${result.key} with ${result.action}; ${result.conflicts.length} conflict(s) remain.`);
      setPreview(null);
      await loadStatus();
      onChanged();
    } catch (cause) {
      const message = cloudErrorMessage(cause, "Could not resolve the collection conflict");
      setError(
        message.includes("not available locally")
          ? `${message} Pull the referenced frozen revision from Remote frozen replicas first, then resolve again.`
          : message,
      );
      setPreview(null);
      await loadStatus();
    } finally {
      setBusy(false);
    }
  }

  if (configured === false) {
    return (
      <section className="border border-rule bg-card">
        <div className="flex h-10 items-center gap-2 border-b border-rule px-3">
          <GitMerge className="h-3.5 w-3.5 text-muted" />
          <h2 className="text-xs font-semibold">Organization sync</h2>
          <CloudChip tone="warn">Not configured</CloudChip>
        </div>
        <div className="p-3 text-[11px] text-muted">
          Cloud sync is not configured on this device, so organization sync cannot be previewed or toggled. Configure{" "}
          <code className="font-mono">cloud.toml</code> with <code className="font-mono">sivtr sync init</code>; nothing
          was enabled or uploaded.
        </div>
      </section>
    );
  }

  return (
    <section className="border border-rule bg-card">
      <div className="flex min-h-10 flex-wrap items-center gap-2 border-b border-rule px-3 py-1.5">
        <GitMerge className="h-3.5 w-3.5 text-muted" />
        <h2 className="text-xs font-semibold">Organization sync</h2>
        {status ? (
          <>
            <CloudChip tone={status.enabled ? "verified" : "muted"}>
              {status.enabled ? "Enabled" : "Disabled"}
            </CloudChip>
            <CloudChip tone={status.include_comments ? "danger" : "verified"}>
              {status.include_comments ? "Comments opted in" : "Comments local"}
            </CloudChip>
            {status.conflicts.length > 0 ? (
              <CloudChip tone="danger">{status.conflicts.length} conflict(s)</CloudChip>
            ) : null}
          </>
        ) : null}
        <Button
          size="sm"
          variant="ghost"
          className="ml-auto"
          onClick={() => void loadStatus()}
          disabled={busy || configured !== true}
        >
          <RefreshCw className="h-3 w-3" /> Refresh
        </Button>
      </div>
      <div className="space-y-2 p-3">
        <p className="text-[11px] text-muted">
          Opt-in cross-device sync of views, checkpoints, annotations, and library organization. Off by default;
          every push, pull, and resolution requires confirmation and re-validates the preview. Local-only sessions and
          attachment-stripped revisions are blocked, never uploaded.
        </p>

        {configured === null ? (
          <p className="text-[10px] text-muted">Checking cloud configuration…</p>
        ) : null}
        <CloudError message={error} />
        <CloudNotice message={notice} onDismiss={() => setNotice(null)} />

        {status ? (
          <>
            <div className="space-y-1.5 border border-rule bg-paper p-2">
              <div className="flex flex-wrap items-center gap-2 text-[10px]">
                <span className="font-medium">
                  {orgCommentLabel(status.enabled, status.include_comments)}
                </span>
                <span className="ml-auto font-mono text-muted">
                  withheld: {status.withheld.comments} comment(s) · {status.withheld.local_only} local-only item(s)
                </span>
              </div>
              <CloudDetails
                rows={[
                  { label: "remote", value: status.remote },
                  { label: "device id", value: status.device_id },
                  { label: "remote org objects", value: String(status.remote_objects) },
                  { label: "instance", value: status.instance_id ?? "not created yet" },
                  { label: "local ops / pending", value: `${status.local_ops} / ${status.pending_local}` },
                  { label: "last push", value: status.last_push_at ?? "—" },
                  { label: "last pull", value: status.last_pull_at ?? "—" },
                  { label: "counts", value: formatConflictValue(status.counts) },
                ]}
              />
              {status.blocked.length > 0 ? (
                <p className="border border-warn/50 bg-warn/5 px-2 py-1 text-[10px] text-warn">
                  Blocked from sync ({status.blocked.length}): {blockedRows(status.blocked)}
                </p>
              ) : null}
              <div className="flex flex-wrap items-center gap-1.5 border-t border-rule pt-2">
                {status.enabled ? (
                  <Button size="sm" variant="outline" onClick={() => requestToggle(false)} disabled={busy}>
                    Disable organization sync…
                  </Button>
                ) : (
                  <>
                    <label className="flex items-center gap-1.5 text-[10px] text-muted">
                      <input
                        type="checkbox"
                        checked={enableComments}
                        onChange={(event) => setEnableComments(event.target.checked)}
                      />
                      Also upload private comments (off by default)
                    </label>
                    <Button size="sm" variant="outline" onClick={() => requestToggle(true)} disabled={busy}>
                      Enable organization sync…
                    </Button>
                  </>
                )}
              </div>
            </div>

            <div className="space-y-1.5 border border-rule bg-paper p-2">
              <div className="flex flex-wrap items-center gap-2">
                <h3 className="text-[11px] font-semibold">Sync preview</h3>
                <select
                  aria-label="Preview direction"
                  value={direction}
                  onChange={(event) => {
                    setDirection(event.target.value as OrgPreviewDirection);
                    setPreview(null);
                  }}
                  className="h-7 rounded-md border border-rule bg-card px-2 text-[10px] text-ink"
                >
                  <option value="sync">Sync preview (merge + plan upload)</option>
                  <option value="pull">Pull preview (merge + download only)</option>
                </select>
                <Button
                  size="sm"
                  variant="outline"
                  className="ml-auto"
                  onClick={() => void previewSync()}
                  disabled={busy || configured !== true}
                >
                  Preview
                </Button>
              </div>
              {!preview ? (
                <p className="text-[10px] text-muted">
                  Preview reads local and remote organization metadata and reports what would change. It writes nothing
                  and uploads nothing.
                </p>
              ) : (
                <div className="space-y-1.5 border border-rule bg-card p-2">
                  <div className="flex flex-wrap items-center gap-2 text-[10px]">
                    <span className="font-medium">
                      {preview.direction === "pull" ? "Pull preview" : "Sync preview"}
                    </span>
                    <CloudChip tone="warn">Preview only · not written</CloudChip>
                    <span className="ml-auto font-mono text-muted">
                      {preview.direction} · enabled {preview.view.enabled ? "yes" : "no"}
                    </span>
                  </div>
                  <CloudDetails
                    rows={[
                      { label: "target remote", value: preview.view.remote },
                      { label: "local pending / total", value: `${preview.view.local_ops.pending} / ${preview.view.local_ops.total}` },
                      { label: "local changes", value: keyActions(preview.view.local_changes) },
                      { label: "remote ops loaded / new", value: `${preview.view.remote_ops.loaded} / ${preview.view.remote_ops.new}` },
                      { label: "ignored private comments", value: String(preview.view.remote_ops.ignored_private_comments) },
                      { label: "would apply", value: `${preview.view.would_apply_count}: ${keyActions(preview.view.would_apply)}` },
                      { label: "conflicts", value: String(preview.view.conflicts.length) },
                      { label: "blocked", value: preview.view.blocked.length === 0 ? "none" : blockedRows(preview.view.blocked) },
                      { label: "withheld comments / local-only", value: `${preview.view.withheld.comments} / ${preview.view.withheld.local_only}` },
                      { label: "revisions to upload", value: listSummary(preview.view.revisions.to_upload) },
                      { label: "revisions to download", value: listSummary(preview.view.revisions.to_download) },
                      { label: "revisions missing remote", value: listSummary(preview.view.revisions.missing_remote) },
                      { label: "revision upload blocks", value: preview.view.revisions.blocked.length === 0 ? "none" : preview.view.revisions.blocked.map((entry) => `${revisionLabel(entry.revision)}: ${entry.reason}`).join(" | ") },
                      { label: "document would write", value: preview.view.document.would_write ? "yes" : "no" },
                    ]}
                  />
                  {preview.direction === "sync" && !status.enabled ? (
                    <p className="border border-warn/50 bg-warn/5 px-2 py-1 text-[10px] text-warn">
                      Organization sync is disabled. Enable it before confirming a push.
                    </p>
                  ) : null}
                  <div className="flex flex-wrap items-center gap-1.5">
                    {preview.direction === "sync" ? (
                      <Button
                        size="sm"
                        variant="primary"
                        onClick={() => requestRun(true)}
                        disabled={busy || !status.enabled}
                        title={status.enabled ? "Confirm and push this previewed sync" : "Enable organization sync first"}
                      >
                        Confirm push &amp; merge…
                      </Button>
                    ) : (
                      <Button
                        size="sm"
                        variant="primary"
                        onClick={() => requestRun(false)}
                        disabled={busy || !status.enabled}
                        title={status.enabled ? "Confirm and pull this previewed sync" : "Enable organization sync first"}
                      >
                        Confirm pull…
                      </Button>
                    )}
                    <span className="text-[10px] text-muted">
                      Confirming re-checks this preview against the backend; a changed preview is rejected.
                    </span>
                  </div>
                </div>
              )}
            </div>

            <div className="space-y-1.5 border border-rule bg-paper p-2">
              <div className="flex flex-wrap items-center gap-2">
                <ShieldAlert className="h-3.5 w-3.5 text-muted" />
                <h3 className="text-[11px] font-semibold">Organization conflicts</h3>
                <CloudChip tone={status.conflicts.length > 0 ? "danger" : "verified"}>
                  {status.conflicts.length === 0 ? "No conflicts" : `${status.conflicts.length} unresolved`}
                </CloudChip>
              </div>
              {status.conflicts.length === 0 ? (
                <p className="text-[10px] text-muted">
                  No concurrent organization edits need a decision. New conflicts appear here after a preview or merge.
                </p>
              ) : (
                <ul className="space-y-2">
                  {status.conflicts.map((conflict) => (
                    <li key={conflict.key} className="border border-danger/40 bg-card">
                      <div className="space-y-1 border-b border-rule px-2 py-1.5">
                        <div className="flex flex-wrap items-center gap-1.5 text-[10px]">
                          <span className="font-medium">{conflictKeyLabel(conflict.key)}</span>
                          <CloudChip tone="danger">{conflict.kind}</CloudChip>
                          <span className="ml-auto font-mono text-[9px] text-muted">winner: {conflict.winner ?? "—"}</span>
                        </div>
                        <div className="break-all font-mono text-[9px] text-muted">{conflict.key}</div>
                        <div className="text-[10px] text-muted">
                          Effective: {conflict.effective.action}
                          {conflict.effective.action === "set" ? ` · ${formatConflictValue(conflict.effective.value)}` : ""}
                        </div>
                      </div>
                      <ul className="divide-y divide-rule">
                        {(Array.isArray(conflict.candidates) ? conflict.candidates : []).map((candidate, index) => (
                          <ConflictCandidateRow
                            key={candidate.op ?? candidate.key ?? `${conflict.key}-${index}`}
                            candidate={candidate}
                            onChoose={(entry) => requestChoose(conflict, entry)}
                            onAction={(entry, action) => requestCollectionAction(entry, action)}
                          />
                        ))}
                      </ul>
                    </li>
                  ))}
                </ul>
              )}
            </div>
          </>
        ) : configured === true && !error ? (
          <p className="text-[10px] text-muted">Loading organization sync status…</p>
        ) : null}
        {configured === true && error && !status ? (
          <div>
            <Button size="sm" variant="outline" onClick={() => void loadStatus()} disabled={busy}>
              Retry organization status
            </Button>
          </div>
        ) : null}
      </div>

      <CloudConfirmDialog spec={confirm} busy={busy} onCancel={() => setConfirm(null)} />
    </section>
  );
}
