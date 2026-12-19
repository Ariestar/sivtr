"use client";

import { useCallback, useEffect, useMemo, useState } from "react";
import { Cloud, History, RefreshCw, Settings2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { formatBytes } from "@/lib/utils";
import {
  describePolicyFields,
  driveStateCounts,
  driveStateInfo,
  driveToneClass,
  policyDraftFromEffective,
  policyFieldSummary,
  policyFieldsFromDraft,
  revisionLabel,
  studioCloudApi,
  type CloudPolicyFields,
  type CloudSessionStatus,
  type DrivePolicySetResponse,
  type DrivePolicyView,
  type DrivePullView,
  type DriveRestoredBranch,
  type DriveStatusReport,
  type DriveVersionsView,
  type PolicyDraft,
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

const SESSION_LIMIT = 60;

function pullSummary(result: DrivePullView): string {
  const pull = result.pull as Record<string, unknown> | null | undefined;
  const added = typeof pull?.sessions_added === "number" ? pull.sessions_added : 0;
  const records = typeof pull?.records_added === "number" ? pull.records_added : 0;
  const conflicts = Array.isArray(pull?.conflicts) ? pull.conflicts.length : 0;
  return `added ${added} session(s), ${records} record(s), heads updated ${result.heads_updated}, skipped ${result.skipped.length}, conflicts ${conflicts}`;
}

export type StudioCloudDriveProps = {
  source: string;
  configured: boolean | null;
  refreshToken: number;
  onChanged: () => void;
};

export function StudioCloudDrive({
  source,
  configured,
  refreshToken,
  onChanged,
}: StudioCloudDriveProps) {
  const [report, setReport] = useState<DriveStatusReport | null>(null);
  const [policyEdit, setPolicyEdit] = useState<{ view: DrivePolicyView; draft: PolicyDraft } | null>(null);
  const [policyError, setPolicyError] = useState<string | null>(null);
  const [history, setHistory] = useState<{ view: DriveVersionsView; sessionRef: string } | null>(null);
  const [selectedVersion, setSelectedVersion] = useState<string | null>(null);
  const [restoredBranch, setRestoredBranch] = useState<DriveRestoredBranch | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [confirm, setConfirm] = useState<CloudConfirmSpec | null>(null);

  const loadStatus = useCallback(async () => {
    try {
      const status = await studioCloudApi<DriveStatusReport>({ op: "drive_status" });
      setReport(status);
      setError(null);
    } catch (cause) {
      setError(cloudErrorMessage(cause, "Could not load cloud drive status"));
    }
  }, []);

  useEffect(() => {
    void loadStatus();
  }, [loadStatus, refreshToken]);

  const cloudConfigured = report?.cloud.configured === true;
  const cloudRemote = report?.cloud.remote ?? null;
  const counts = useMemo(() => driveStateCounts(report?.counts ?? {}), [report]);

  const sortedSessions = useMemo(() => {
    const rows = [...(report?.sessions ?? [])];
    const match = (row: CloudSessionStatus) =>
      row.canonical_id === source || `${row.provider}/${row.session_id}` === source;
    return rows.sort((left, right) => {
      const leftMatch = match(left) ? 0 : 1;
      const rightMatch = match(right) ? 0 : 1;
      if (leftMatch !== rightMatch) return leftMatch - rightMatch;
      return left.provider.localeCompare(right.provider) || left.session_id.localeCompare(right.session_id);
    });
  }, [report, source]);

  async function refreshAll() {
    await loadStatus();
  }

  async function openPolicy(sessionRef: string) {
    if (busy) return;
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      const view = await studioCloudApi<DrivePolicyView>({ op: "drive_policy", session: sessionRef });
      setPolicyEdit({ view, draft: policyDraftFromEffective(view.policy) });
      setPolicyError(null);
    } catch (cause) {
      setError(cloudErrorMessage(cause, "Could not load the session policy"));
    } finally {
      setBusy(false);
    }
  }

  function patchDraft(patch: Partial<PolicyDraft>) {
    setPolicyEdit((current) => (current ? { ...current, draft: { ...current.draft, ...patch } } : current));
  }

  function requestPolicySave() {
    if (!policyEdit || busy) return;
    const { view, draft } = policyEdit;
    const { fields, error: validation } = policyFieldsFromDraft(draft);
    if (!fields) {
      setPolicyError(validation ?? "Policy is invalid.");
      return;
    }
    setPolicyError(null);
    const sessionLabel = `${view.provider}/${view.session_id}`;
    setConfirm({
      title: "Change this session's cloud policy?",
      description:
        "This is a local replication-policy change only. Switching to local-only stops future uploads but does not delete an existing cloud copy. An account attachment-strip floor still wins over a session include setting.",
      confirmLabel: "Save policy",
      details: [
        { label: "Session", value: `${sessionLabel} (${view.canonical_id})` },
        { label: "Expected policy revision", value: String(view.revision) },
        { label: "Before (effective)", value: policyFieldSummary(view.policy) },
        { label: "After", value: describePolicyFields(fields) },
        ...(configured === true ? [{ label: "Cloud remote (unchanged)", value: cloudRemote ?? "configured remote" }] : []),
      ],
      extra: view.policy.reasons.length > 0 ? (
        <p className="border border-warn/50 bg-warn/5 px-2 py-1 text-[10px] text-warn">
          Account restrictions: {view.policy.reasons.join("; ")}
        </p>
      ) : undefined,
      onConfirm: () => {
        setConfirm(null);
        void savePolicy(view, fields);
      },
    });
  }

  async function savePolicy(view: DrivePolicyView, fields: CloudPolicyFields) {
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      const result = await studioCloudApi<DrivePolicySetResponse>({
        op: "drive_policy_set",
        session: view.canonical_id,
        expected: view.revision,
        policy: fields,
        confirm: true,
      });
      setNotice(
        `Saved policy revision ${result.revision} for ${result.provider}/${result.session_id}: ${policyFieldSummary(result.policy)}.`,
      );
      setPolicyEdit(null);
      await refreshAll();
      onChanged();
    } catch (cause) {
      setError(cloudErrorMessage(cause, "Could not save the session policy"));
      try {
        const fresh = await studioCloudApi<DrivePolicyView>({ op: "drive_policy", session: view.canonical_id });
        setPolicyEdit({ view: fresh, draft: policyDraftFromEffective(fresh.policy) });
      } catch {
        // The original error already explains the failed save; keep the draft.
      }
      await refreshAll();
    } finally {
      setBusy(false);
    }
  }

  function requestPullSession(row: CloudSessionStatus) {
    if (busy || !cloudConfigured) return;
    const sessionRef = row.canonical_id;
    setConfirm({
      title: "Pull this session from the cloud?",
      description:
        "Pulls only this explicitly selected session through its drive policy. This never falls back to a full-library pull. A diverged local copy is reported as a conflict and is not overwritten.",
      confirmLabel: "Pull session",
      details: [
        { label: "Session", value: `${row.provider}/${row.session_id}` },
        { label: "Canonical id", value: sessionRef },
        { label: "Target remote", value: cloudRemote ?? "configured remote" },
        { label: "Current state", value: driveStateInfo(row.state).label },
      ],
      onConfirm: () => {
        setConfirm(null);
        void pullSession(sessionRef);
      },
    });
  }

  async function pullSession(sessionRef: string) {
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      const result = await studioCloudApi<DrivePullView>({
        op: "drive_pull",
        sessions: [sessionRef],
        mode: "auto",
        confirm: true,
      });
      setNotice(`Pulled ${sessionRef}: ${pullSummary(result)}.`);
      await refreshAll();
      onChanged();
    } catch (cause) {
      setError(cloudErrorMessage(cause, "Could not pull the session"));
      await refreshAll();
    } finally {
      setBusy(false);
    }
  }

  async function openHistory(sessionRef: string) {
    if (busy) return;
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      const view = await studioCloudApi<DriveVersionsView>({ op: "drive_versions", session: sessionRef });
      setHistory({ view, sessionRef });
      const initial = view.remote_current
        ?? (view.versions.length > 0 ? view.versions[view.versions.length - 1].content_hash : null);
      setSelectedVersion(initial);
      setRestoredBranch(null);
    } catch (cause) {
      setError(cloudErrorMessage(cause, "Could not load cloud version history"));
    } finally {
      setBusy(false);
    }
  }

  function requestRestore() {
    if (!history || !selectedVersion || busy) return;
    const version = history.view.versions.find((entry) => entry.content_hash === selectedVersion);
    if (!version) {
      setError("Select a frozen version from the history list.");
      return;
    }
    const sessionRef = history.sessionRef;
    const expected = history.view.cas_head;
    setConfirm({
      title: "Restore this version as a local-only branch?",
      description:
        "Materializes a new local session branch from the selected frozen cloud version and reserves it as local-only. The current session head, other branches, and the cloud catalog are not modified.",
      confirmLabel: "Restore local-only branch",
      details: [
        { label: "Source session", value: `${history.view.provider}/${history.view.session_id} (${history.view.canonical_id})` },
        { label: "Selected frozen version", value: version.content_hash },
        { label: "Expected cloud head", value: expected },
        { label: "Version details", value: `${version.record_count} record(s) · ${formatBytes(version.bytes)} · generation ${version.generation}` },
        { label: "Saved", value: version.saved_at || "—" },
      ],
      onConfirm: () => {
        setConfirm(null);
        void restoreVersion(sessionRef, version.content_hash, expected);
      },
    });
  }

  async function restoreVersion(sessionRef: string, version: string, expected: string) {
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      const branch = await studioCloudApi<DriveRestoredBranch>({
        op: "drive_restore_version",
        session: sessionRef,
        version,
        expected,
        confirm: true,
      });
      setRestoredBranch(branch);
      setNotice(
        `Restored ${revisionLabel(branch.content_hash)} as a new local-only branch session ${branch.provider}/${branch.session_id}.`,
      );
      setHistory(null);
      await refreshAll();
      onChanged();
    } catch (cause) {
      setError(cloudErrorMessage(cause, "Could not restore the cloud version"));
      await openHistory(sessionRef);
      await refreshAll();
    } finally {
      setBusy(false);
    }
  }

  const sessionTotal = report?.sessions.length ?? 0;
  const visibleSessions = sortedSessions.slice(0, SESSION_LIMIT);

  return (
    <section className="border border-rule bg-card">
      <div className="flex min-h-10 flex-wrap items-center gap-2 border-b border-rule px-3 py-1.5">
        <Cloud className="h-3.5 w-3.5 text-muted" />
        <h2 className="text-xs font-semibold">Session cloud drive</h2>
        <CloudChip tone={configured === false ? "warn" : cloudConfigured ? "verified" : "muted"}>
          {configured === false ? "Not configured" : cloudConfigured ? "Cloud configured" : "Local policy only"}
        </CloudChip>
        <Button size="sm" variant="ghost" className="ml-auto" onClick={() => void refreshAll()} disabled={busy}>
          <RefreshCw className="h-3 w-3" /> Refresh status
        </Button>
      </div>
      <div className="space-y-2 p-3">
        <p className="text-[11px] text-muted">
          Per-session states come from the drive policy decision point. Local-only sessions never upload; switching an
          existing synced session to local-only does not delete the cloud copy.
        </p>

        {report ? (
          <div className="space-y-1.5">
            <div className="flex flex-wrap items-center gap-1.5">
              {counts.length === 0 ? (
                <CloudChip tone="muted">No sessions</CloudChip>
              ) : counts.map((row) => (
                <span
                  key={row.key}
                  title={driveStateInfo(row.key).description}
                  className={`inline-flex items-center gap-1 border px-1.5 py-0.5 font-mono text-[9px] ${driveToneClass(row.tone)}`}
                >
                  {row.label}: {row.count}
                </span>
              ))}
            </div>
            {report.cloud.configured ? (
              <div className="border border-rule bg-paper px-2 py-1.5">
                <CloudDetails
                  rows={[
                    { label: "remote", value: report.cloud.remote ?? "—" },
                    { label: "generation", value: report.cloud.generation == null ? "—" : String(report.cloud.generation) },
                    { label: "device id", value: report.cloud.device_id ?? "—" },
                    { label: "created", value: report.cloud.created_at ?? "—" },
                  ]}
                />
              </div>
            ) : (
              <p role="status" className="border border-warn/50 bg-warn/5 px-2 py-1.5 text-[10px] text-warn">
                Cloud sync is not configured on this device. Session policies remain editable locally, but pull,
                version history, and restore are disabled until <code className="font-mono">cloud.toml</code> is
                configured with <code className="font-mono">sivtr sync init</code>.
              </p>
            )}
          </div>
        ) : !error ? (
          <p className="text-[10px] text-muted">Loading session drive status…</p>
        ) : null}

        <CloudError message={error} />
        <CloudNotice message={notice} onDismiss={() => setNotice(null)} />

        {restoredBranch ? (
          <div className="flex flex-wrap items-center gap-2 border border-verified/40 bg-verified/10 px-2 py-1.5 text-[10px]">
            <span className="min-w-0 flex-1 break-words">
              Local-only branch <code className="font-mono">{restoredBranch.canonical_id}</code> created from{" "}
              <code className="font-mono">{revisionLabel(restoredBranch.content_hash)}</code>.
            </span>
            <a
              href={`/studio?source=${encodeURIComponent(restoredBranch.canonical_id)}`}
              className="shrink-0 font-medium text-accent underline underline-offset-2"
            >
              Open branch
            </a>
          </div>
        ) : null}

        {policyEdit ? (
          <div className="space-y-2 border border-rule bg-paper p-2">
            <div className="flex flex-wrap items-center gap-2">
              <Settings2 className="h-3.5 w-3.5 text-muted" />
              <h3 className="text-[11px] font-semibold">
                Policy · {policyEdit.view.provider}/{policyEdit.view.session_id}
              </h3>
              <CloudChip tone="muted">expected revision {policyEdit.view.revision}</CloudChip>
              <Button
                size="sm"
                variant="ghost"
                className="ml-auto"
                onClick={() => { setPolicyEdit(null); setPolicyError(null); }}
                disabled={busy}
              >
                Close
              </Button>
            </div>
            <p className="break-all font-mono text-[9px] text-muted">{policyEdit.view.canonical_id}</p>
            {policyEdit.view.policy.sync !== "local-only" && policyEdit.view.policy.sync !== "encrypted-cloud" ? (
              <p role="alert" className="border border-warn/50 bg-warn/5 px-2 py-1 text-[10px] text-warn">
                Current effective sync mode is <code className="font-mono">{policyEdit.view.policy.sync}</code>, which is
                managed outside this web bridge. Saving a policy here replaces it with the mode selected below.
              </p>
            ) : null}
            <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
              <label className="flex flex-col gap-1 text-[10px] text-muted">
                Sync mode
                <select
                  aria-label="Sync mode"
                  value={policyEdit.draft.sync}
                  onChange={(event) => patchDraft({ sync: event.target.value as PolicyDraft["sync"] })}
                  className="h-8 rounded-md border border-rule bg-card px-2 text-[11px] text-ink"
                >
                  <option value="encrypted-cloud">Encrypted cloud</option>
                  <option value="local-only">Local only (never upload)</option>
                </select>
              </label>
              <label className="flex flex-col gap-1 text-[10px] text-muted">
                Local placement
                <select
                  aria-label="Placement"
                  value={policyEdit.draft.placement}
                  onChange={(event) => patchDraft({ placement: event.target.value as PolicyDraft["placement"] })}
                  className="h-8 rounded-md border border-rule bg-card px-2 text-[11px] text-ink"
                >
                  <option value="keep">Keep local copy</option>
                  <option value="evictable">Evictable (retention may offload)</option>
                  <option value="pinned">Offline pinned</option>
                </select>
              </label>
              <label className="flex flex-col gap-1 text-[10px] text-muted">
                Attachments
                <select
                  aria-label="Attachments policy"
                  value={policyEdit.draft.attachments}
                  onChange={(event) => patchDraft({ attachments: event.target.value as PolicyDraft["attachments"] })}
                  className="h-8 rounded-md border border-rule bg-card px-2 text-[11px] text-ink"
                >
                  <option value="include">Include payloads</option>
                  <option value="strip">Strip payloads (privacy floor)</option>
                </select>
              </label>
              <label className="flex flex-col gap-1 text-[10px] text-muted">
                Retention
                <select
                  aria-label="Retention policy"
                  value={policyEdit.draft.retentionMode}
                  onChange={(event) => patchDraft({ retentionMode: event.target.value as PolicyDraft["retentionMode"] })}
                  className="h-8 rounded-md border border-rule bg-card px-2 text-[11px] text-ink"
                >
                  <option value="keep">Keep local</option>
                  <option value="forever">Keep local + keep cloud forever</option>
                  <option value="days">Allow offload after N days</option>
                </select>
              </label>
              {policyEdit.draft.retentionMode === "days" ? (
                <label className="flex flex-col gap-1 text-[10px] text-muted">
                  Retention days (1–36500)
                  <Input
                    aria-label="Retention days"
                    type="number"
                    min={1}
                    max={36500}
                    value={policyEdit.draft.retentionDays}
                    onChange={(event) => patchDraft({ retentionDays: event.target.value })}
                  />
                </label>
              ) : null}
              <label className="flex items-center gap-2 pt-5 text-[10px] text-muted">
                <input
                  type="checkbox"
                  checked={policyEdit.draft.auto_sync}
                  onChange={(event) => patchDraft({ auto_sync: event.target.checked })}
                />
                Automatic sync includes this session
              </label>
              <label className="flex items-center gap-2 pt-5 text-[10px] text-muted">
                <input
                  type="checkbox"
                  checked={policyEdit.draft.versioning}
                  onChange={(event) => patchDraft({ versioning: event.target.checked })}
                />
                Keep version history when pushing
              </label>
            </div>
            {policyEdit.view.policy.reasons.length > 0 ? (
              <p className="border border-warn/50 bg-warn/5 px-2 py-1 text-[10px] text-warn">
                Effective policy restrictions: {policyEdit.view.policy.reasons.join("; ")}
              </p>
            ) : null}
            <CloudError message={policyError} />
            <div className="flex flex-wrap items-center gap-1">
              <Button size="sm" variant="primary" onClick={requestPolicySave} disabled={busy}>
                Review policy change…
              </Button>
              <span className="text-[10px] text-muted">Nothing changes until you confirm the reviewed diff.</span>
            </div>
          </div>
        ) : null}

        {history ? (
          <div className="space-y-2 border border-rule bg-paper p-2">
            <div className="flex flex-wrap items-center gap-2">
              <History className="h-3.5 w-3.5 text-muted" />
              <h3 className="text-[11px] font-semibold">
                Cloud history · {history.view.provider}/{history.view.session_id}
              </h3>
              <Button
                size="sm"
                variant="ghost"
                className="ml-auto"
                onClick={() => void openHistory(history.sessionRef)}
                disabled={busy}
              >
                <RefreshCw className="h-3 w-3" /> Refresh history
              </Button>
              <Button size="sm" variant="ghost" onClick={() => setHistory(null)} disabled={busy}>
                Close
              </Button>
            </div>
            <CloudDetails
              rows={[
                { label: "canonical session", value: history.view.canonical_id },
                { label: "recorded local head", value: history.view.head ?? "—" },
                { label: "remote current (catalog)", value: history.view.remote_current ?? "none" },
                { label: "expected head for restore", value: history.view.cas_head },
              ]}
            />
            {history.view.versions.length === 0 ? (
              <p className="border border-rule px-2 py-3 text-[10px] text-muted">
                No frozen cloud versions exist for this session yet. Version history is published by trusted CLI
                pushes when the session policy enables versioning.
              </p>
            ) : (
              <ul className="divide-y divide-rule border border-rule">
                {history.view.versions.map((version) => {
                  const current = version.content_hash === history.view.remote_current;
                  const selected = selectedVersion === version.content_hash;
                  return (
                    <li key={version.content_hash} className="px-2 py-1.5">
                      <label className="flex flex-wrap items-start gap-2">
                        <input
                          type="radio"
                          name="cloud-restore-version"
                          checked={selected}
                          onChange={() => setSelectedVersion(version.content_hash)}
                          className="mt-0.5"
                        />
                        <span className="min-w-0 flex-1">
                          <span className="flex flex-wrap items-center gap-1.5">
                            <code className="break-all font-mono text-[10px]" title={version.content_hash}>
                              {revisionLabel(version.content_hash)}
                            </code>
                            {current ? <CloudChip tone="verified">Remote current</CloudChip> : null}
                            <span className="font-mono text-[9px] text-muted">generation {version.generation}</span>
                          </span>
                          <span className="mt-0.5 block font-mono text-[9px] text-muted">
                            {version.record_count} record(s) · {formatBytes(version.bytes)} · {version.saved_at || "—"} ·{" "}
                            {version.device_id || "—"}
                          </span>
                        </span>
                      </label>
                    </li>
                  );
                })}
              </ul>
            )}
            <div className="flex flex-wrap items-center gap-1.5">
              <Button
                size="sm"
                variant="outline"
                onClick={requestRestore}
                disabled={busy || !selectedVersion || !cloudConfigured}
                title={
                  !cloudConfigured
                    ? "Cloud sync is not configured"
                    : !selectedVersion
                      ? "Select a frozen version first"
                      : "Restore the selected frozen version as a new local-only branch"
                }
              >
                Restore selected as local-only branch…
              </Button>
              <span className="text-[10px] text-muted">
                Restores create a new local-only branch; the current head and cloud catalog stay unchanged.
              </span>
            </div>
          </div>
        ) : null}

        {report && visibleSessions.length === 0 ? (
          <p className="border border-rule px-2 py-3 text-[10px] text-muted">
            No sessions are tracked by the drive policy yet.
          </p>
        ) : null}

        {visibleSessions.length > 0 ? (
          <div>
            <div className="mb-1 flex items-center justify-between text-[10px] text-muted">
              <span>Sessions</span>
              <span className="font-mono">
                showing {visibleSessions.length} of {sessionTotal}
              </span>
            </div>
            <ul className="divide-y divide-rule border border-rule">
              {visibleSessions.map((row) => {
                const stateInfo = driveStateInfo(row.state);
                const isSource = row.canonical_id === source || `${row.provider}/${row.session_id}` === source;
                const canPull = cloudConfigured && row.remote && row.state !== "synced" && row.policy.sync !== "local-only";
                return (
                  <li key={row.canonical_id} className={`space-y-1 px-2 py-1.5 ${isSource ? "bg-surface" : ""}`}>
                    <div className="flex flex-wrap items-center gap-1.5">
                      <span className="min-w-0 break-all text-[11px] font-medium">
                        {row.provider}/{row.session_id}
                      </span>
                      {isSource ? <CloudChip tone="muted">active source</CloudChip> : null}
                      <span
                        title={stateInfo.description}
                        className={`inline-flex items-center border px-1.5 py-0.5 font-mono text-[9px] ${driveToneClass(stateInfo.tone)}`}
                      >
                        {stateInfo.label}
                      </span>
                      <span className="ml-auto flex flex-wrap items-center gap-1">
                        <Button size="sm" variant="outline" onClick={() => void openPolicy(row.canonical_id)} disabled={busy}>
                          Policy
                        </Button>
                        <Button
                          size="sm"
                          variant="outline"
                          onClick={() => void openHistory(row.canonical_id)}
                          disabled={busy || !cloudConfigured}
                          title={cloudConfigured ? "Browse frozen cloud versions and restore a local-only branch" : "Cloud sync is not configured"}
                        >
                          History
                        </Button>
                        {canPull ? (
                          <Button size="sm" variant="outline" onClick={() => requestPullSession(row)} disabled={busy}>
                            Pull…
                          </Button>
                        ) : null}
                      </span>
                    </div>
                    <div className="flex flex-wrap items-center gap-x-2 gap-y-0.5 font-mono text-[9px] text-muted">
                      <span>{row.local ? "local" : row.offloaded ? "local offloaded" : "no local row"}</span>
                      <span>·</span>
                      <span>{row.remote ? "cloud copy present" : "no cloud copy"}</span>
                      <span>·</span>
                      <span>{policyFieldSummary(row.policy)}</span>
                    </div>
                    <div className="break-all font-mono text-[9px] text-muted">
                      stored revision {row.stored_revision ?? "—"} · head {revisionLabel(row.head)} · {row.canonical_id}
                    </div>
                  </li>
                );
              })}
            </ul>
          </div>
        ) : null}
      </div>

      <CloudConfirmDialog spec={confirm} busy={busy} onCancel={() => setConfirm(null)} />
    </section>
  );
}
