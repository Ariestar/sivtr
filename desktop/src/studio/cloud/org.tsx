import { resource, Scroll, signal, Text, View } from "nsh";
import {
  conflictCandidateSummary,
  conflictKeyLabel,
  formatConflictValue,
  isNameCollisionCandidate,
  orgCommentLabel,
  orgEnableExpectation,
  orgPreviewExpectation,
  studioCloudApi,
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
} from "../../lib/studio-cloud";
import { cn } from "../../lib/utils";
import { Button } from "../../ui/button";
import { Icon } from "../../ui/icon";
import { TextInput } from "../../ui/input";
import { Panel, PanelHeader } from "../../ui/panel";
import { Select, type SelectOption } from "../../ui/select";
import { blockedRows, listSummary, orgPreviewDetails, orgStatusDetails } from "./model";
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
} from "./ui";

const DIRECTION_OPTIONS: SelectOption[] = [
  { value: "sync", title: "Sync preview (merge + plan upload)" },
  { value: "pull", title: "Pull preview (merge + download only)" },
];

function conflictCandidates(conflict: OrgConflict): OrgConflictCandidate[] {
  return Array.isArray(conflict.candidates) ? conflict.candidates : [];
}

function augmentLocalMissing(message: string): string {
  return message.includes("not available locally")
    ? `${message} Pull the referenced frozen revision from Remote frozen replicas first, then resolve again.`
    : message;
}

function ConflictCandidateRow(props: {
  candidate: OrgConflictCandidate;
  onChoose: (candidate: OrgConflictCandidate) => void;
  onAction: (candidate: OrgConflictCandidate, action: "set" | "delete") => void;
}) {
  const open = signal(false);
  const collision = () => isNameCollisionCandidate(props.candidate);
  const renameDisabled = () =>
    props.candidate.value === null
    || typeof props.candidate.value !== "object"
    || Array.isArray(props.candidate.value);
  return (
    <View class="gap-2 border-b border-rule py-2.5 last:border-b-0">
      <View class="flex-row flex-wrap items-center gap-1.5">
        <CloudChip
          tone={props.candidate.action === "delete" ? "danger" : "warn"}
          label={props.candidate.action}
        />
        <Text class="min-w-0 flex-1 text-xs text-ink">
          {conflictCandidateSummary(props.candidate)}
        </Text>
        <If when={props.candidate.op}>
          {(op) => <Text class="font-mono text-[11px] text-muted">{op()}</Text>}
        </If>
      </View>
      <If when={props.candidate.value !== undefined}>
        <View class="gap-1.5">
          <View
            role="button"
            accessibilityLabel={open() ? "Hide raw candidate value" : "Show raw candidate value"}
            onPress={() => open.set(!open())}
            class="flex-row items-center gap-1 active:opacity-70"
          >
            <Icon name={open() ? "ChevronDown" : "ChevronRight"} size={12} tone="muted" />
            <Text class="text-[11px] leading-5 text-muted">Raw candidate value</Text>
          </View>
          <If when={open()}>
            <Scroll class="max-h-32 rounded-sm bg-surface" contentClass="p-2">
              <Text class="font-mono text-[11px] leading-5">
                {formatConflictValue(props.candidate.value)}
              </Text>
            </Scroll>
          </If>
        </View>
      </If>
      <View class="flex-row flex-wrap gap-1.5">
        <If when={props.candidate.op}>
          <Button
            size="sm"
            variant="outline"
            class="h-7"
            onPress={() => props.onChoose(props.candidate)}
          >
            <Text class="text-xs font-medium">Choose this candidate…</Text>
          </Button>
        </If>
        <If when={collision()}>
          <Button
            size="sm"
            variant="outline"
            class="h-7"
            onPress={() => props.onAction(props.candidate, "set")}
            disabled={renameDisabled()}
          >
            <Text class="text-xs font-medium">Rename this collection…</Text>
          </Button>
        </If>
        <If when={collision()}>
          <Button
            size="sm"
            variant="outline"
            class="h-7"
            onPress={() => props.onAction(props.candidate, "delete")}
          >
            <Text class="text-xs font-medium">Remove this collection…</Text>
          </Button>
        </If>
      </View>
    </View>
  );
}

type OrgPreviewState = {
  direction: OrgPreviewDirection;
  view: OrgPreviewView;
  expectation: OrgPreviewExpectation;
};

export function StudioCloudOrg(props: {
  configured: boolean | null;
  refreshToken: number;
  onChanged: () => void;
}) {
  const status = signal<OrgStatusView | null>(null);
  const direction = signal<OrgPreviewDirection>("sync");
  const preview = signal<OrgPreviewState | null>(null);
  const enableComments = signal(false);
  const error = signal<string | null>(null);
  const notice = signal<string | null>(null);
  const busy = signal(false);
  const confirm = signal<CloudConfirmSpec | null>(null);
  const renameDraft = signal("");

  async function loadStatus() {
    if (props.configured !== true) {
      status.set(null);
      return;
    }
    try {
      const view = await studioCloudApi<OrgStatusView>({ op: "replica_org_status" });
      status.set(view);
      error.set(null);
    } catch (cause) {
      error.set(cloudErrorMessage(cause, "Could not load organization sync status"));
    }
  }

  resource(
    () => `${props.refreshToken}:${String(props.configured)}`,
    async () => {
      await loadStatus();
      return true;
    },
  );

  async function previewSync() {
    if (busy() || props.configured !== true) return;
    busy.set(true);
    error.set(null);
    notice.set(null);
    try {
      const requested = direction();
      const view = await studioCloudApi<OrgPreviewView>({
        op: "replica_org_preview",
        direction: requested,
      });
      if (view.preview !== true || view.writes !== false) {
        throw new Error("The daemon returned an unexpected organization sync preview.");
      }
      preview.set({ direction: requested, view, expectation: orgPreviewExpectation(view) });
      notice.set(
        `Previewed organization ${requested === "pull" ? "pull" : "sync"} for ${view.remote}. Preview only — nothing was written or uploaded.`,
      );
    } catch (cause) {
      error.set(cloudErrorMessage(cause, "Could not preview organization sync"));
    } finally {
      busy.set(false);
    }
  }

  function requestToggle(enabled: boolean) {
    const currentStatus = status();
    if (!currentStatus || busy()) return;
    const expected = orgEnableExpectation(currentStatus);
    const includeComments = enabled ? enableComments() : false;
    const remote = currentStatus.remote;
    confirm.set({
      title: enabled ? "Enable organization sync?" : "Disable organization sync?",
      description: enabled
        ? "Stores a local opt-in for cross-device organization metadata sync (views, checkpoints, annotations, library organization). Automatic cloud push/pull hooks then synchronize this metadata. Explicit push and pull still require a preview and confirmation. Local-only items and attachment-stripped revisions stay blocked."
        : "Disables organization sync on this device. Existing cloud organization objects and local copies are kept; automatic sync stops. Private comments stay local by default.",
      confirmLabel: enabled ? "Enable organization sync" : "Disable organization sync",
      details: [
        { label: "Target remote", value: remote },
        { label: "Device id", value: currentStatus.device_id },
        {
          label: "Current setting",
          value: `${currentStatus.enabled ? "enabled" : "disabled"} · comments ${currentStatus.include_comments ? "included" : "local only"}`,
        },
        {
          label: "Requested setting",
          value: `${enabled ? "enabled" : "disabled"} · comments ${includeComments ? "included (opt-in)" : "not uploaded"}`,
        },
        {
          label: "Withheld now",
          value: `${currentStatus.withheld.comments} comment(s) · ${currentStatus.withheld.local_only} local-only item(s)`,
        },
      ],
      extra: enabled && includeComments
        ? () => (
            <CloudBanner tone="warn" role="status">
              Private comments are opted in for organization sync and may be uploaded after you confirm.
            </CloudBanner>
          )
        : () => (
            <CloudBanner tone="verified" role="status">
              Private comments are not uploaded by default. Leaving the opt-in unchecked keeps comments local.
            </CloudBanner>
          ),
      onConfirm: () => {
        confirm.set(null);
        void setOrgEnabled(enabled, includeComments, expected);
      },
    });
  }

  async function setOrgEnabled(
    enabled: boolean,
    includeComments: boolean,
    expected: OrgEnableExpectation,
  ) {
    busy.set(true);
    error.set(null);
    notice.set(null);
    try {
      const result = await studioCloudApi<OrgEnableResult>({
        op: "replica_org_enable",
        enabled,
        include_comments: includeComments,
        expected,
        confirm: true,
      });
      notice.set(
        `Organization sync ${result.enabled ? "enabled" : "disabled"}. Private comments: ${result.include_comments ? "included (opt-in)" : "not uploaded"}.`,
      );
      if (!result.enabled) enableComments.set(false);
      preview.set(null);
      await loadStatus();
      props.onChanged();
    } catch (cause) {
      error.set(cloudErrorMessage(cause, "Could not update organization sync settings"));
      preview.set(null);
      await loadStatus();
    } finally {
      busy.set(false);
    }
  }

  function requestRun(push: boolean) {
    const currentPreview = preview();
    const currentStatus = status();
    if (!currentPreview || !currentStatus || busy()) return;
    if (currentPreview.direction !== (push ? "sync" : "pull")) return;
    const expected = currentPreview.expectation;
    const view = currentPreview.view;
    confirm.set({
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
        {
          label: "Withheld",
          value: `${view.withheld.comments} comment(s) · ${view.withheld.local_only} local-only item(s)`,
        },
        { label: "Revisions to upload", value: listSummary(view.revisions.to_upload) },
        { label: "Revisions to download", value: listSummary(view.revisions.to_download) },
      ],
      onConfirm: () => {
        confirm.set(null);
        void runOrgSync(push, expected);
      },
    });
  }

  async function runOrgSync(push: boolean, expected: OrgPreviewExpectation) {
    busy.set(true);
    error.set(null);
    notice.set(null);
    try {
      const result = await studioCloudApi<OrgSyncResult>({
        op: push ? "replica_org_push" : "replica_org_pull",
        confirm: true,
        expected,
      });
      notice.set(
        `Organization ${push ? "push" : "pull"} finished: local ops created ${result.local_ops.created}, remote ops new ${result.remote_ops.new}, merged applied ${result.merged.applied}, conflicts ${result.conflicts.length}, revisions uploaded ${result.revisions.uploaded}, pulled ${result.revisions.pulled}, object written ${result.objects.written}.`,
      );
      preview.set(null);
      await loadStatus();
      props.onChanged();
    } catch (cause) {
      error.set(cloudErrorMessage(cause, "Organization sync failed"));
      preview.set(null);
      await loadStatus();
    } finally {
      busy.set(false);
    }
  }

  function requestChoose(conflict: OrgConflict, candidate: OrgConflictCandidate) {
    const currentStatus = status();
    if (!candidate.op || !currentStatus || busy()) return;
    const key = conflict.key;
    const choose = candidate.op;
    confirm.set({
      title: "Resolve conflict with this candidate?",
      description:
        "Records a new organization operation that causally follows this conflict and applies the chosen candidate. Other conflicts stay unresolved until you handle them.",
      confirmLabel: "Choose candidate",
      details: [
        { label: "Conflict key", value: key },
        { label: "Conflict kind", value: conflict.kind },
        { label: "Chosen candidate", value: `${choose} · ${conflictCandidateSummary(candidate)}` },
        { label: "Target remote", value: currentStatus.remote },
        { label: "Device id", value: currentStatus.device_id },
      ],
      onConfirm: () => {
        confirm.set(null);
        void resolveChoose(key, choose);
      },
    });
  }

  function requestCollectionAction(candidate: OrgConflictCandidate, action: "set" | "delete") {
    const currentStatus = status();
    if (!candidate.key || !currentStatus || busy()) return;
    const key = candidate.key;
    const currentName = typeof candidate.name === "string" ? candidate.name : "";
    const id = typeof candidate.id === "string" ? candidate.id : key.replace(/^collection:/, "");
    renameDraft.set(currentName);
    const label = action === "set" ? "Rename this collection" : "Remove this collection";
    confirm.set({
      title: `${label}?`,
      description:
        action === "set"
          ? "Renames this conflicting collection. Its description and rules remain server-side; choose a name that does not collide."
          : "Deletes this conflicting collection so the surviving collection can sync.",
      confirmLabel: label,
      details: [
        { label: "Resolution key", value: key },
        {
          label: "Collection",
          value:
            typeof candidate.name === "string"
              ? candidate.name
              : typeof candidate.id === "string"
                ? candidate.id
                : "—",
        },
        { label: "Action", value: action },
        { label: "Target remote", value: currentStatus.remote },
        { label: "Device id", value: currentStatus.device_id },
      ],
      extra: action === "set"
        ? () => (
            <View class="gap-1">
              <Text class="text-[11px] leading-5 text-muted">New collection name</Text>
              <TextInput
                accessibilityLabel="New collection name"
                value={renameDraft()}
                onChange={(value) => renameDraft.set(value)}
              />
            </View>
          )
        : undefined,
      onConfirm: () => {
        if (action === "set") {
          const name = renameDraft().trim();
          if (!name) return;
          confirm.set(null);
          void resolveAction(key, "set", { id, name });
          return;
        }
        confirm.set(null);
        void resolveAction(key, "delete", undefined);
      },
    });
  }

  async function resolveChoose(key: string, choose: string) {
    busy.set(true);
    error.set(null);
    notice.set(null);
    try {
      const result = await studioCloudApi<OrgResolveResult>({
        op: "replica_org_resolve",
        key,
        choose,
        confirm: true,
      });
      notice.set(`Resolved ${result.key} with ${result.action}; ${result.conflicts.length} conflict(s) remain.`);
      preview.set(null);
      await loadStatus();
      props.onChanged();
    } catch (cause) {
      error.set(augmentLocalMissing(cloudErrorMessage(cause, "Could not resolve the conflict")));
      preview.set(null);
      await loadStatus();
    } finally {
      busy.set(false);
    }
  }

  async function resolveAction(key: string, action: "set" | "delete", value: unknown) {
    busy.set(true);
    error.set(null);
    notice.set(null);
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
      notice.set(`Resolved ${result.key} with ${result.action}; ${result.conflicts.length} conflict(s) remain.`);
      preview.set(null);
      await loadStatus();
      props.onChanged();
    } catch (cause) {
      error.set(augmentLocalMissing(cloudErrorMessage(cause, "Could not resolve the collection conflict")));
      preview.set(null);
      await loadStatus();
    } finally {
      busy.set(false);
    }
  }

  return (
    <View class="min-w-0">
      <If when={props.configured === false}>
        <Panel testID="studio-cloud-org">
          <PanelHeader
            icon="GitMerge"
            title="Organization sync"
            actions={<CloudChip tone="warn" label="Not configured" />}
          />
          <View class="gap-2 p-4">
            <Text class="text-xs leading-5 text-muted">
              {"Cloud sync is not configured on this device, so organization sync cannot be previewed or toggled. Configure "}
              <Text class="font-mono">cloud.toml</Text>
              {" with "}
              <Text class="font-mono">sivtr sync init</Text>
              {"; nothing was enabled or uploaded."}
            </Text>
          </View>
        </Panel>
      </If>

      <If when={props.configured !== false}>
        <Panel testID="studio-cloud-org">
          <PanelHeader
            icon="GitMerge"
            title="Organization sync"
            actions={
              <View class="flex-row flex-wrap items-center gap-2">
                <If when={status()}>
                  {(current) => (
                    <View class="flex-row flex-wrap items-center gap-1.5">
                      <CloudChip
                        tone={current().enabled ? "verified" : "muted"}
                        label={current().enabled ? "Enabled" : "Disabled"}
                      />
                      <CloudChip
                        tone={current().include_comments ? "danger" : "verified"}
                        label={current().include_comments ? "Comments opted in" : "Comments local"}
                      />
                      <If when={current().conflicts.length > 0}>
                        <CloudChip tone="danger" label={`${current().conflicts.length} conflict(s)`} />
                      </If>
                    </View>
                  )}
                </If>
                <Button
                  size="sm"
                  variant="ghost"
                  class="h-7"
                  onPress={() => void loadStatus()}
                  disabled={busy() || props.configured !== true}
                >
                  <Icon name="RefreshCw" size={12} tone="ink" />
                  <Text class="text-xs font-medium">Refresh</Text>
                </Button>
              </View>
            }
          />
          <View class="gap-4 p-4">
            <Text class="text-xs leading-5 text-muted">
              Opt-in cross-device sync of views, checkpoints, annotations, and library organization. Off by default;
              every push, pull, and resolution requires confirmation and re-validates the preview. Local-only sessions
              and attachment-stripped revisions are blocked, never uploaded.
            </Text>

            <If when={props.configured === null}>
              <Text class="text-[11px] text-muted">Checking cloud configuration…</Text>
            </If>
            <CloudError message={error()} />
            <CloudNotice message={notice()} onDismiss={() => notice.set(null)} />

            <If when={status()}>
              {(entry) => (
                <View class="gap-4">
                  <View class="gap-3 border-t border-rule pt-3">
                    <View class="flex-row flex-wrap items-center gap-2">
                      <Text class="text-xs font-medium text-ink">
                        {orgCommentLabel(entry().enabled, entry().include_comments)}
                      </Text>
                      <Text class="ml-auto font-mono text-[11px] text-muted">
                        {`withheld: ${entry().withheld.comments} comment(s) · ${entry().withheld.local_only} local-only item(s)`}
                      </Text>
                    </View>
                    <CloudDetails rows={orgStatusDetails(entry())} />
                    <If when={entry().blocked.length > 0}>
                      <CloudBanner tone="warn" role="status">
                        {`Blocked from sync (${entry().blocked.length}): ${blockedRows(entry().blocked)}`}
                      </CloudBanner>
                    </If>
                    <View class="flex-row flex-wrap items-center gap-2">
                      <If when={entry().enabled}>
                        <Button
                          variant="outline"
                          onPress={() => requestToggle(false)}
                          disabled={busy()}
                        >
                          <Text class="text-xs font-medium">Disable organization sync…</Text>
                        </Button>
                      </If>
                      <If when={!entry().enabled}>
                        <View class="flex-row flex-wrap items-center gap-2">
                          <CloudCheck
                            checked={enableComments()}
                            onChange={(next) => enableComments.set(next)}
                            label="Also upload private comments (off by default)"
                          />
                          <Button
                            variant="outline"
                            onPress={() => requestToggle(true)}
                            disabled={busy()}
                          >
                            <Text class="text-xs font-medium">Enable organization sync…</Text>
                          </Button>
                        </View>
                      </If>
                    </View>
                  </View>

                  <View class="gap-3 border-t border-rule pt-3">
                    <View class="flex-row flex-wrap items-center gap-2">
                      <Text class="text-sm font-semibold text-ink">Sync preview</Text>
                      <Select
                        accessibilityLabel="Preview direction"
                        value={direction()}
                        options={DIRECTION_OPTIONS}
                        onChange={(value) => {
                          if (value === "sync" || value === "pull") {
                            direction.set(value);
                            preview.set(null);
                          }
                        }}
                        class="w-64"
                      />
                      <Button
                        variant="outline"
                        class="ml-auto"
                        onPress={() => void previewSync()}
                        disabled={busy() || props.configured !== true}
                      >
                        <Text class="text-xs font-medium">Preview</Text>
                      </Button>
                    </View>
                    <If
                      when={preview()}
                      else={
                        <Text class="text-[11px] leading-5 text-muted">
                          Preview reads local and remote organization metadata and reports what would change. It
                          writes nothing and uploads nothing.
                        </Text>
                      }
                    >
                      {(current) => (
                        <View class="gap-2.5 border-t border-rule pt-3">
                          <View class="flex-row flex-wrap items-center gap-2">
                            <Text class="text-xs font-medium text-ink">
                              {current().direction === "pull" ? "Pull preview" : "Sync preview"}
                            </Text>
                            <CloudChip tone="warn" label="Preview only · not written" />
                            <Text class="ml-auto font-mono text-[11px] text-muted">
                              {`${current().direction} · enabled ${current().view.enabled ? "yes" : "no"}`}
                            </Text>
                          </View>
                          <CloudDetails rows={orgPreviewDetails(current().view)} />
                          <If when={current().direction === "sync" && !entry().enabled}>
                            <CloudBanner tone="warn" role="status">
                              Organization sync is disabled. Enable it before confirming a push.
                            </CloudBanner>
                          </If>
                          <View class="flex-row flex-wrap items-center gap-2">
                            <If when={current().direction === "sync"}>
                              <Tip
                                text={
                                  entry().enabled
                                    ? "Confirm and push this previewed sync"
                                    : "Enable organization sync first"
                                }
                              >
                                <Button
                                  variant="primary"
                                  onPress={() => requestRun(true)}
                                  disabled={busy() || !entry().enabled}
                                >
                                  <Text class="text-xs font-medium">{"Confirm push & merge…"}</Text>
                                </Button>
                              </Tip>
                            </If>
                            <If when={current().direction === "pull"}>
                              <Tip
                                text={
                                  entry().enabled
                                    ? "Confirm and pull this previewed sync"
                                    : "Enable organization sync first"
                                }
                              >
                                <Button
                                  variant="primary"
                                  onPress={() => requestRun(false)}
                                  disabled={busy() || !entry().enabled}
                                >
                                  <Text class="text-xs font-medium">Confirm pull…</Text>
                                </Button>
                              </Tip>
                            </If>
                            <Text class="min-w-0 text-[11px] leading-5 text-muted">
                              Confirming re-checks this preview against the backend; a changed preview is rejected.
                            </Text>
                          </View>
                        </View>
                      )}
                    </If>
                  </View>

                  <View class="gap-3 border-t border-rule pt-3">
                    <View class="flex-row flex-wrap items-center gap-2">
                      <Icon name="ShieldAlert" size={14} tone="muted" />
                      <Text class="text-sm font-semibold text-ink">Organization conflicts</Text>
                      <CloudChip
                        tone={entry().conflicts.length > 0 ? "danger" : "verified"}
                        label={
                          entry().conflicts.length === 0
                            ? "No conflicts"
                            : `${entry().conflicts.length} unresolved`
                        }
                      />
                    </View>
                    <If
                      when={entry().conflicts.length === 0}
                      else={
                        <View class="gap-4">
                          <Each of={entry().conflicts} key={(conflict) => conflict.key}>
                            {(conflict, index) => (
                              <View
                                class={cn(
                                  "gap-2",
                                  index() > 0 && "border-t border-rule pt-3",
                                )}
                              >
                                <View class="gap-1">
                                  <View class="flex-row flex-wrap items-center gap-1.5">
                                    <Text class="text-xs font-medium text-ink">
                                      {conflictKeyLabel(conflict().key)}
                                    </Text>
                                    <CloudChip tone="danger" label={conflict().kind} />
                                    <Text class="ml-auto font-mono text-[11px] text-muted">
                                      {`winner: ${conflict().winner ?? "—"}`}
                                    </Text>
                                  </View>
                                  <Text class="font-mono text-[11px] text-muted">
                                    {conflict().key}
                                  </Text>
                                  <Text class="text-[11px] leading-5 text-muted">
                                    {`Effective: ${conflict().effective.action}${conflict().effective.action === "set" ? ` · ${formatConflictValue(conflict().effective.value)}` : ""}`}
                                  </Text>
                                </View>
                                <View class="border-y border-rule">
                                  <Each
                                    of={conflictCandidates(conflict())}
                                    key={(candidate, candidateIndex) =>
                                      candidate.op ?? candidate.key ?? `${conflict().key}-${candidateIndex}`
                                    }
                                  >
                                    {(candidate) => (
                                      <ConflictCandidateRow
                                        candidate={candidate()}
                                        onChoose={(chosen) => requestChoose(conflict(), chosen)}
                                        onAction={(target, action) => requestCollectionAction(target, action)}
                                      />
                                    )}
                                  </Each>
                                </View>
                              </View>
                            )}
                          </Each>
                        </View>
                      }
                    >
                      <Text class="text-[11px] leading-5 text-muted">
                        No concurrent organization edits need a decision. New conflicts appear here after a preview
                        or merge.
                      </Text>
                    </If>
                  </View>
                </View>
              )}
            </If>

            <If when={props.configured === true && status() === null && !error()}>
              <Text class="text-[11px] text-muted">Loading organization sync status…</Text>
            </If>
            <If when={props.configured === true && status() === null && Boolean(error())}>
              <View>
                <Button variant="outline" onPress={() => void loadStatus()} disabled={busy()}>
                  <Text class="text-xs font-medium">Retry organization status</Text>
                </Button>
              </View>
            </If>
          </View>

          <CloudConfirmDialog
            spec={confirm()}
            busy={busy()}
            onCancel={() => confirm.set(null)}
          />
        </Panel>
      </If>
    </View>
  );
}
