import { resource, signal, Text, View } from "nsh";
import { navigate } from "../../app/router";
import {
  describePolicyFields,
  driveStateCounts,
  driveStateInfo,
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
} from "../../lib/studio-cloud";
import { cn, formatBytes } from "../../lib/utils";
import { Button } from "../../ui/button";
import { Icon } from "../../ui/icon";
import { TextInput } from "../../ui/input";
import { Panel, PanelHeader, PanelLabel } from "../../ui/panel";
import { Select, type SelectOption } from "../../ui/select";
import {
  SESSION_LIMIT,
  canPullSession,
  pullSummary,
  sessionMatchesSource,
  sortDriveSessions,
} from "./model";
import {
  CloudBanner,
  CloudCheck,
  CloudChip,
  CloudConfirmDialog,
  CloudDetails,
  CloudError,
  CloudNotice,
  Tip,
  cloudErrorMessage,
  type CloudConfirmSpec,
  type CloudDetailRow,
} from "./ui";

const SYNC_OPTIONS: SelectOption[] = [
  { value: "encrypted-cloud", title: "Encrypted cloud" },
  { value: "local-only", title: "Local only (never upload)" },
];

const PLACEMENT_OPTIONS: SelectOption[] = [
  { value: "keep", title: "Keep local copy" },
  { value: "evictable", title: "Evictable (retention may offload)" },
  { value: "pinned", title: "Offline pinned" },
];

const ATTACHMENT_OPTIONS: SelectOption[] = [
  { value: "include", title: "Include payloads" },
  { value: "strip", title: "Strip payloads (privacy floor)" },
];

const RETENTION_OPTIONS: SelectOption[] = [
  { value: "keep", title: "Keep local" },
  { value: "forever", title: "Keep local + keep cloud forever" },
  { value: "days", title: "Allow offload after N days" },
];

type PolicyEdit = { view: DrivePolicyView; draft: PolicyDraft };
type HistoryState = { view: DriveVersionsView; sessionRef: string };

export function StudioCloudDrive(props: {
  source: string;
  configured: boolean | null;
  refreshToken: number;
  onChanged: () => void;
}) {
  const report = signal<DriveStatusReport | null>(null);
  const policyEdit = signal<PolicyEdit | null>(null);
  const policyError = signal<string | null>(null);
  const history = signal<HistoryState | null>(null);
  const selectedVersion = signal<string | null>(null);
  const restoredBranch = signal<DriveRestoredBranch | null>(null);
  const error = signal<string | null>(null);
  const notice = signal<string | null>(null);
  const busy = signal(false);
  const confirm = signal<CloudConfirmSpec | null>(null);

  async function loadStatus() {
    try {
      const status = await studioCloudApi<DriveStatusReport>({ op: "drive_status" });
      report.set(status);
      error.set(null);
    } catch (cause) {
      error.set(cloudErrorMessage(cause, "Could not load cloud drive status"));
    }
  }

  resource(
    () => props.refreshToken,
    async () => {
      await loadStatus();
      return true;
    },
  );

  const cloudConfigured = () => report()?.cloud.configured === true;
  const cloudRemote = () => report()?.cloud.remote ?? null;
  const counts = () => driveStateCounts(report()?.counts ?? {});
  const sortedSessions = () => sortDriveSessions(report()?.sessions ?? [], props.source);
  const sessionTotal = () => report()?.sessions.length ?? 0;
  const visibleSessions = () => sortedSessions().slice(0, SESSION_LIMIT);
  const restoreHint = () => {
    if (!cloudConfigured()) return "Cloud sync is not configured";
    if (!selectedVersion()) return "Select a frozen version first";
    return "Restore the selected frozen version as a new local-only branch";
  };

  async function refreshAll() {
    await loadStatus();
  }

  async function openPolicy(sessionRef: string) {
    if (busy()) return;
    busy.set(true);
    error.set(null);
    notice.set(null);
    try {
      const view = await studioCloudApi<DrivePolicyView>({ op: "drive_policy", session: sessionRef });
      policyEdit.set({ view, draft: policyDraftFromEffective(view.policy) });
      policyError.set(null);
    } catch (cause) {
      error.set(cloudErrorMessage(cause, "Could not load the session policy"));
    } finally {
      busy.set(false);
    }
  }

  function patchDraft(patch: Partial<PolicyDraft>) {
    const current = policyEdit();
    if (!current) return;
    policyEdit.set({ ...current, draft: { ...current.draft, ...patch } });
  }

  function requestPolicySave() {
    const current = policyEdit();
    if (!current || busy()) return;
    const { view, draft } = current;
    const { fields, error: validation } = policyFieldsFromDraft(draft);
    if (!fields) {
      policyError.set(validation ?? "Policy is invalid.");
      return;
    }
    policyError.set(null);
    const sessionLabel = `${view.provider}/${view.session_id}`;
    const details: CloudDetailRow[] = [
      { label: "Session", value: `${sessionLabel} (${view.canonical_id})` },
      { label: "Expected policy revision", value: String(view.revision) },
      { label: "Before (effective)", value: policyFieldSummary(view.policy) },
      { label: "After", value: describePolicyFields(fields) },
    ];
    if (props.configured === true) {
      details.push({
        label: "Cloud remote (unchanged)",
        value: cloudRemote() ?? "configured remote",
      });
    }
    const reasons = view.policy.reasons;
    confirm.set({
      title: "Change this session's cloud policy?",
      description:
        "This is a local replication-policy change only. Switching to local-only stops future uploads but does not delete an existing cloud copy. An account attachment-strip floor still wins over a session include setting.",
      confirmLabel: "Save policy",
      details,
      extra: reasons.length > 0
        ? () => (
            <CloudBanner tone="warn" role="status">
              {`Account restrictions: ${reasons.join("; ")}`}
            </CloudBanner>
          )
        : undefined,
      onConfirm: () => {
        confirm.set(null);
        void savePolicy(view, fields);
      },
    });
  }

  async function savePolicy(view: DrivePolicyView, fields: CloudPolicyFields) {
    busy.set(true);
    error.set(null);
    notice.set(null);
    try {
      const result = await studioCloudApi<DrivePolicySetResponse>({
        op: "drive_policy_set",
        session: view.canonical_id,
        expected: view.revision,
        policy: fields,
        confirm: true,
      });
      notice.set(
        `Saved policy revision ${result.revision} for ${result.provider}/${result.session_id}: ${policyFieldSummary(result.policy)}.`,
      );
      policyEdit.set(null);
      await refreshAll();
      props.onChanged();
    } catch (cause) {
      error.set(cloudErrorMessage(cause, "Could not save the session policy"));
      try {
        const fresh = await studioCloudApi<DrivePolicyView>({
          op: "drive_policy",
          session: view.canonical_id,
        });
        policyEdit.set({ view: fresh, draft: policyDraftFromEffective(fresh.policy) });
      } catch (refreshCause) {
        // The original error explains the failed save; keep the draft.
        console.warn("Could not refresh the session policy after a failed save", refreshCause);
      }
      await refreshAll();
    } finally {
      busy.set(false);
    }
  }

  function requestPullSession(row: CloudSessionStatus) {
    if (busy() || !cloudConfigured()) return;
    const sessionRef = row.canonical_id;
    confirm.set({
      title: "Pull this session from the cloud?",
      description:
        "Pulls only this explicitly selected session through its drive policy. This never falls back to a full-library pull. A diverged local copy is reported as a conflict and is not overwritten.",
      confirmLabel: "Pull session",
      details: [
        { label: "Session", value: `${row.provider}/${row.session_id}` },
        { label: "Canonical id", value: sessionRef },
        { label: "Target remote", value: cloudRemote() ?? "configured remote" },
        { label: "Current state", value: driveStateInfo(row.state).label },
      ],
      onConfirm: () => {
        confirm.set(null);
        void pullSession(sessionRef);
      },
    });
  }

  async function pullSession(sessionRef: string) {
    busy.set(true);
    error.set(null);
    notice.set(null);
    try {
      const result = await studioCloudApi<DrivePullView>({
        op: "drive_pull",
        sessions: [sessionRef],
        mode: "auto",
        confirm: true,
      });
      notice.set(`Pulled ${sessionRef}: ${pullSummary(result)}.`);
      await refreshAll();
      props.onChanged();
    } catch (cause) {
      error.set(cloudErrorMessage(cause, "Could not pull the session"));
      await refreshAll();
    } finally {
      busy.set(false);
    }
  }

  async function loadHistory(sessionRef: string) {
    const view = await studioCloudApi<DriveVersionsView>({ op: "drive_versions", session: sessionRef });
    history.set({ view, sessionRef });
    const initial = view.remote_current
      ?? (view.versions.length > 0 ? view.versions[view.versions.length - 1].content_hash : null);
    selectedVersion.set(initial);
    restoredBranch.set(null);
  }

  async function openHistory(sessionRef: string) {
    if (busy()) return;
    busy.set(true);
    error.set(null);
    notice.set(null);
    try {
      await loadHistory(sessionRef);
    } catch (cause) {
      error.set(cloudErrorMessage(cause, "Could not load cloud version history"));
    } finally {
      busy.set(false);
    }
  }

  function requestRestore() {
    const currentHistory = history();
    const selected = selectedVersion();
    if (!currentHistory || !selected || busy()) return;
    const view = currentHistory.view;
    const version = view.versions.find((entry) => entry.content_hash === selected);
    if (!version) {
      error.set("Select a frozen version from the history list.");
      return;
    }
    const sessionRef = currentHistory.sessionRef;
    const expected = view.cas_head;
    confirm.set({
      title: "Restore this version as a local-only branch?",
      description:
        "Materializes a new local session branch from the selected frozen cloud version and reserves it as local-only. The current session head, other branches, and the cloud catalog are not modified.",
      confirmLabel: "Restore local-only branch",
      details: [
        { label: "Source session", value: `${view.provider}/${view.session_id} (${view.canonical_id})` },
        { label: "Selected frozen version", value: version.content_hash },
        { label: "Expected cloud head", value: expected },
        {
          label: "Version details",
          value: `${version.record_count} record(s) · ${formatBytes(version.bytes)} · generation ${version.generation}`,
        },
        { label: "Saved", value: version.saved_at || "—" },
      ],
      onConfirm: () => {
        confirm.set(null);
        void restoreVersion(sessionRef, version.content_hash, expected);
      },
    });
  }

  async function restoreVersion(sessionRef: string, version: string, expected: string) {
    busy.set(true);
    error.set(null);
    notice.set(null);
    try {
      const branch = await studioCloudApi<DriveRestoredBranch>({
        op: "drive_restore_version",
        session: sessionRef,
        version,
        expected,
        confirm: true,
      });
      restoredBranch.set(branch);
      notice.set(
        `Restored ${revisionLabel(branch.content_hash)} as a new local-only branch session ${branch.provider}/${branch.session_id}.`,
      );
      history.set(null);
      await refreshAll();
      props.onChanged();
    } catch (cause) {
      error.set(cloudErrorMessage(cause, "Could not restore the cloud version"));
      try {
        await loadHistory(sessionRef);
      } catch (refreshCause) {
        console.warn("Could not refresh the cloud version history after a failed restore", refreshCause);
      }
      await refreshAll();
    } finally {
      busy.set(false);
    }
  }

  return (
    <Panel testID="studio-cloud-drive">
      <PanelHeader
        icon="Cloud"
        title="Session cloud drive"
        actions={
          <View class="flex-row items-center gap-2">
            <CloudChip
              tone={props.configured === false ? "warn" : cloudConfigured() ? "verified" : "muted"}
              label={
                props.configured === false
                  ? "Not configured"
                  : cloudConfigured()
                    ? "Cloud configured"
                    : "Local policy only"
              }
            />
            <Button
              size="sm"
              variant="ghost"
              class="h-7"
              onPress={() => void refreshAll()}
              disabled={busy()}
            >
              <Icon name="RefreshCw" size={12} tone="ink" />
              <Text class="text-xs font-medium">Refresh status</Text>
            </Button>
          </View>
        }
      />
      <View class="gap-3 p-4">
        <Text class="text-xs leading-5 text-muted">
          Per-session states come from the drive policy decision point. Local-only sessions never upload; switching
          an existing synced session to local-only does not delete the cloud copy.
        </Text>

        <If
          when={report()}
          else={
            <If when={!error()}>
              <Text class="text-[11px] text-muted">Loading session drive status…</Text>
            </If>
          }
        >
          {(entry) => (
            <View class="gap-2.5">
              <View class="flex-row flex-wrap items-center gap-1.5">
                <If when={counts().length === 0}>
                  <CloudChip tone="muted" label="No sessions" />
                </If>
                <Each of={counts()} key={(row) => row.key}>
                  {(row) => (
                    <CloudChip
                      tone={row().tone}
                      label={`${row().label}: ${row().count}`}
                      title={driveStateInfo(row().key).description}
                    />
                  )}
                </Each>
              </View>
              <If
                when={entry().cloud.configured}
                else={
                  <CloudBanner tone="warn" role="status">
                    {"Cloud sync is not configured on this device. Session policies remain editable locally, but pull, version history, and restore are disabled until "}
                    <Text class="font-mono">cloud.toml</Text>
                    {" is configured with "}
                    <Text class="font-mono">sivtr sync init</Text>
                    {"."}
                  </CloudBanner>
                }
              >
                <View class="rounded-sm bg-surface px-3 py-2.5">
                  <CloudDetails
                    rows={[
                      { label: "remote", value: entry().cloud.remote ?? "—" },
                      {
                        label: "generation",
                        value: entry().cloud.generation == null ? "—" : String(entry().cloud.generation),
                      },
                      { label: "device id", value: entry().cloud.device_id ?? "—" },
                      { label: "created", value: entry().cloud.created_at ?? "—" },
                    ]}
                  />
                </View>
              </If>
            </View>
          )}
        </If>

        <CloudError message={error()} />
        <CloudNotice message={notice()} onDismiss={() => notice.set(null)} />

        <If when={restoredBranch()}>
          {(branch) => (
            <View class="flex-row flex-wrap items-center gap-2 border-l-2 border-verified bg-verified/5 px-2.5 py-2">
              <Text class="min-w-0 flex-1 text-[11px] leading-5 text-ink">
                {"Local-only branch "}
                <Text class="font-mono">{branch().canonical_id}</Text>
                {" created from "}
                <Text class="font-mono">{revisionLabel(branch().content_hash)}</Text>
                {"."}
              </Text>
              <View
                role="link"
                accessibilityLabel="Open branch"
                onPress={() => navigate({ name: "studio", source: branch().canonical_id })}
                class="shrink-0 rounded-sm px-1 py-0.5 active:opacity-70"
              >
                <Text class="text-[11px] font-medium text-accent underline underline-offset-2">Open branch</Text>
              </View>
            </View>
          )}
        </If>

        <If when={policyEdit()}>
          {(edit) => (
            <View class="gap-3 border-t border-rule pt-3">
              <View class="flex-row flex-wrap items-center gap-2">
                <Icon name="Settings2" size={14} tone="muted" />
                <Text class="text-sm font-semibold text-ink">
                  {`Policy · ${edit().view.provider}/${edit().view.session_id}`}
                </Text>
                <CloudChip tone="muted" label={`expected revision ${edit().view.revision}`} />
                <Button
                  size="sm"
                  variant="ghost"
                  class="ml-auto h-7"
                  onPress={() => {
                    policyEdit.set(null);
                    policyError.set(null);
                  }}
                  disabled={busy()}
                >
                  <Text class="text-xs font-medium">Close</Text>
                </Button>
              </View>
              <Text class="font-mono text-[11px] text-muted">{edit().view.canonical_id}</Text>
              <If
                when={
                  edit().view.policy.sync !== "local-only"
                  && edit().view.policy.sync !== "encrypted-cloud"
                }
              >
                <CloudBanner tone="warn" role="alert">
                  {"Current effective sync mode is "}
                  <Text class="font-mono">{edit().view.policy.sync}</Text>
                  {", which is managed outside this desktop bridge. Saving a policy here replaces it with the mode selected below."}
                </CloudBanner>
              </If>
              <View class="grid grid-cols-1 gap-2.5 sm:grid-cols-2">
                <View class="gap-1">
                  <Text class="text-[11px] leading-5 text-muted">Sync mode</Text>
                  <Select
                    accessibilityLabel="Sync mode"
                    value={edit().draft.sync}
                    options={SYNC_OPTIONS}
                    onChange={(value) => {
                      if (value === "local-only" || value === "encrypted-cloud") {
                        patchDraft({ sync: value });
                      }
                    }}
                    class="w-full"
                  />
                </View>
                <View class="gap-1">
                  <Text class="text-[11px] leading-5 text-muted">Local placement</Text>
                  <Select
                    accessibilityLabel="Placement"
                    value={edit().draft.placement}
                    options={PLACEMENT_OPTIONS}
                    onChange={(value) => {
                      if (value === "keep" || value === "evictable" || value === "pinned") {
                        patchDraft({ placement: value });
                      }
                    }}
                    class="w-full"
                  />
                </View>
                <View class="gap-1">
                  <Text class="text-[11px] leading-5 text-muted">Attachments</Text>
                  <Select
                    accessibilityLabel="Attachments policy"
                    value={edit().draft.attachments}
                    options={ATTACHMENT_OPTIONS}
                    onChange={(value) => {
                      if (value === "include" || value === "strip") {
                        patchDraft({ attachments: value });
                      }
                    }}
                    class="w-full"
                  />
                </View>
                <View class="gap-1">
                  <Text class="text-[11px] leading-5 text-muted">Retention</Text>
                  <Select
                    accessibilityLabel="Retention policy"
                    value={edit().draft.retentionMode}
                    options={RETENTION_OPTIONS}
                    onChange={(value) => {
                      if (value === "keep" || value === "forever" || value === "days") {
                        patchDraft({ retentionMode: value });
                      }
                    }}
                    class="w-full"
                  />
                </View>
                <If when={edit().draft.retentionMode === "days"}>
                  <View class="gap-1">
                    <Text class="text-[11px] leading-5 text-muted">Retention days (1–36500)</Text>
                    <TextInput
                      accessibilityLabel="Retention days"
                      value={edit().draft.retentionDays}
                      onChange={(value) => patchDraft({ retentionDays: value })}
                      maxLength={6}
                    />
                  </View>
                </If>
                <CloudCheck
                  checked={edit().draft.auto_sync}
                  onChange={(next) => patchDraft({ auto_sync: next })}
                  label="Automatic sync includes this session"
                />
                <CloudCheck
                  checked={edit().draft.versioning}
                  onChange={(next) => patchDraft({ versioning: next })}
                  label="Keep version history when pushing"
                />
              </View>
              <If when={edit().view.policy.reasons.length > 0}>
                <CloudBanner tone="warn" role="status">
                  {`Effective policy restrictions: ${edit().view.policy.reasons.join("; ")}`}
                </CloudBanner>
              </If>
              <CloudError message={policyError()} />
              <View class="flex-row flex-wrap items-center gap-2">
                <Button variant="primary" onPress={requestPolicySave} disabled={busy()}>
                  <Text class="text-xs font-medium">Review policy change…</Text>
                </Button>
                <Text class="min-w-0 text-[11px] leading-5 text-muted">
                  Nothing changes until you confirm the reviewed diff.
                </Text>
              </View>
            </View>
          )}
        </If>

        <If when={history()}>
          {(entry) => (
            <View class="gap-3 border-t border-rule pt-3">
              <View class="flex-row flex-wrap items-center gap-2">
                <Icon name="History" size={14} tone="muted" />
                <Text class="text-sm font-semibold text-ink">
                  {`Cloud history · ${entry().view.provider}/${entry().view.session_id}`}
                </Text>
                <View class="ml-auto flex-row items-center gap-1">
                  <Button
                    size="sm"
                    variant="ghost"
                    class="h-7"
                    onPress={() => void openHistory(entry().sessionRef)}
                    disabled={busy()}
                  >
                    <Icon name="RefreshCw" size={12} tone="ink" />
                    <Text class="text-xs font-medium">Refresh history</Text>
                  </Button>
                  <Button
                    size="sm"
                    variant="ghost"
                    class="h-7"
                    onPress={() => history.set(null)}
                    disabled={busy()}
                  >
                    <Text class="text-xs font-medium">Close</Text>
                  </Button>
                </View>
              </View>
              <CloudDetails
                rows={[
                  { label: "canonical session", value: entry().view.canonical_id },
                  { label: "recorded local head", value: entry().view.head ?? "—" },
                  { label: "remote current (catalog)", value: entry().view.remote_current ?? "none" },
                  { label: "expected head for restore", value: entry().view.cas_head },
                ]}
              />
              <If
                when={entry().view.versions.length === 0}
                else={
                  <View class="border-y border-rule">
                    <Each of={entry().view.versions} key={(version) => version.content_hash}>
                      {(version) => (
                        <View
                          role="radio"
                          accessibilityLabel={`Version ${revisionLabel(version().content_hash)}`}
                          accessibilityState={{
                            checked: selectedVersion() === version().content_hash,
                          }}
                          onPress={() => selectedVersion.set(version().content_hash)}
                          class="flex-row flex-wrap items-start gap-2 border-b border-rule py-2 last:border-b-0 active:opacity-90"
                        >
                          <View
                            class={cn(
                              "mt-0.5 h-3.5 w-3.5 shrink-0 items-center justify-center rounded-full border",
                              selectedVersion() === version().content_hash
                                ? "border-accent bg-accent"
                                : "border-rule bg-card",
                            )}
                          >
                            <If when={selectedVersion() === version().content_hash}>
                              <View class="h-1.5 w-1.5 rounded-full bg-accent-ink" />
                            </If>
                          </View>
                          <View class="min-w-0 flex-1 gap-0.5">
                            <View class="flex-row flex-wrap items-center gap-1.5">
                              <Text class="font-mono text-[11px] text-ink">
                                {revisionLabel(version().content_hash)}
                              </Text>
                              <If when={version().content_hash === entry().view.remote_current}>
                                <CloudChip tone="verified" label="Remote current" />
                              </If>
                              <Text class="font-mono text-[11px] text-muted">
                                {`generation ${version().generation}`}
                              </Text>
                            </View>
                            <Text class="font-mono text-[11px] text-muted">
                              {`${version().record_count} record(s) · ${formatBytes(version().bytes)} · ${version().saved_at || "—"} · ${version().device_id || "—"}`}
                            </Text>
                          </View>
                        </View>
                      )}
                    </Each>
                  </View>
                }
              >
                <View class="border-y border-rule px-2 py-5">
                  <Text class="text-center text-xs text-muted">
                    No frozen cloud versions exist for this session yet. Version history is published by trusted CLI
                    pushes when the session policy enables versioning.
                  </Text>
                </View>
              </If>
              <View class="flex-row flex-wrap items-center gap-2">
                <Tip text={restoreHint()}>
                  <Button
                    variant="outline"
                    onPress={requestRestore}
                    disabled={busy() || !selectedVersion() || !cloudConfigured()}
                  >
                    <Text class="text-xs font-medium">Restore selected as local-only branch…</Text>
                  </Button>
                </Tip>
                <Text class="min-w-0 text-[11px] leading-5 text-muted">
                  Restores create a new local-only branch; the current head and cloud catalog stay unchanged.
                </Text>
              </View>
            </View>
          )}
        </If>

        <If when={report() !== null && visibleSessions().length === 0}>
          <View class="border-y border-rule px-2 py-5">
            <Text class="text-center text-xs text-muted">
              No sessions are tracked by the drive policy yet.
            </Text>
          </View>
        </If>

        <If when={visibleSessions().length > 0}>
          <View class="gap-2 border-t border-rule pt-3">
            <View class="flex-row items-center justify-between gap-2">
              <PanelLabel>Sessions</PanelLabel>
              <Text class="font-mono text-[11px] text-muted">
                {`showing ${visibleSessions().length} of ${sessionTotal()}`}
              </Text>
            </View>
            <View class="border-y border-rule">
              <Each of={visibleSessions()} key={(row) => row.canonical_id}>
                {(row) => {
                  const stateInfo = () => driveStateInfo(row().state);
                  const isSource = () => sessionMatchesSource(row(), props.source);
                  const canPull = () => canPullSession(cloudConfigured(), row());
                  return (
                    <View
                      class={cn(
                        "gap-1.5 border-b border-rule py-2.5 last:border-b-0",
                        isSource() && "bg-surface",
                      )}
                    >
                      <View class="flex-row flex-wrap items-center gap-1.5">
                        <Text class="min-w-0 text-xs font-medium text-ink">
                          {`${row().provider}/${row().session_id}`}
                        </Text>
                        <If when={isSource()}>
                          <CloudChip tone="muted" label="active source" />
                        </If>
                        <CloudChip
                          tone={stateInfo().tone}
                          label={stateInfo().label}
                          title={stateInfo().description}
                        />
                        <View class="ml-auto flex-row flex-wrap items-center gap-1">
                          <Button
                            size="sm"
                            variant="outline"
                            class="h-7"
                            onPress={() => void openPolicy(row().canonical_id)}
                            disabled={busy()}
                          >
                            <Text class="text-xs font-medium">Policy</Text>
                          </Button>
                          <Tip
                            text={
                              cloudConfigured()
                                ? "Browse frozen cloud versions and restore a local-only branch"
                                : "Cloud sync is not configured"
                            }
                          >
                            <Button
                              size="sm"
                              variant="outline"
                              class="h-7"
                              onPress={() => void openHistory(row().canonical_id)}
                              disabled={busy() || !cloudConfigured()}
                            >
                              <Text class="text-xs font-medium">History</Text>
                            </Button>
                          </Tip>
                          <If when={canPull()}>
                            <Button
                              size="sm"
                              variant="outline"
                              class="h-7"
                              onPress={() => requestPullSession(row())}
                              disabled={busy()}
                            >
                              <Text class="text-xs font-medium">Pull…</Text>
                            </Button>
                          </If>
                        </View>
                      </View>
                      <Text class="font-mono text-[11px] leading-5 text-muted">
                        {`${row().local ? "local" : row().offloaded ? "local offloaded" : "no local row"} · ${row().remote ? "cloud copy present" : "no cloud copy"} · ${policyFieldSummary(row().policy)}`}
                      </Text>
                      <Text class="font-mono text-[11px] text-muted">
                        {`stored revision ${row().stored_revision ?? "—"} · head ${revisionLabel(row().head)} · ${row().canonical_id}`}
                      </Text>
                    </View>
                  );
                }}
              </Each>
            </View>
          </View>
        </If>
      </View>

      <CloudConfirmDialog
        spec={confirm()}
        busy={busy()}
        onCancel={() => confirm.set(null)}
      />
    </Panel>
  );
}
