import { linkedSignal, resource, Scroll, signal, Text, View } from "nsh";
import { studioApi, studioItemTitle, type StudioItem, type StudioItems } from "../../lib/studio";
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
} from "../../lib/studio-cloud";
import { formatBytes } from "../../lib/utils";
import { Button } from "../../ui/button";
import { Icon } from "../../ui/icon";
import { Panel, PanelHeader } from "../../ui/panel";
import {
  PREVIEW_ITEM_LIMIT,
  frozenStaleMessage,
  itemPreviewText,
  replicaEmptyMessage,
  sourceList,
  uploadPlanDetails,
} from "./model";
import {
  CloudBanner,
  CloudChip,
  CloudConfirmDialog,
  CloudDetails,
  CloudError,
  CloudNotice,
  Tip,
  cloudErrorMessage,
  type CloudConfirmSpec,
} from "./ui";

type LocalPreview = { revision: string; items: StudioItem[] };
type UploadPlan = {
  revision: string;
  response: ReplicaPushResponse;
  expectation: ReplicaPushExpectation;
};

export function StudioCloudFrozen(props: {
  draftRevision: string;
  configured: boolean | null;
  refreshToken: number;
  onChanged: () => void;
}) {
  const localPreview = signal<LocalPreview | null>(null);
  const plan = signal<UploadPlan | null>(null);
  const replicas = signal<ReplicaListItem[] | null>(null);
  const replicaRemote = signal<string | null>(null);
  const listError = signal<string | null>(null);
  // Clearing errors/notices when the frozen draft revision changes without
  // writing signals from an effect: a set value holds until the draft changes.
  const error = linkedSignal<string | null>(() => {
    void props.draftRevision;
    return null;
  });
  const notice = linkedSignal<string | null>(() => {
    void props.draftRevision;
    return null;
  });
  const busy = signal(false);
  const confirm = signal<CloudConfirmSpec | null>(null);

  async function loadReplicas() {
    if (props.configured !== true) {
      replicas.set(null);
      listError.set(null);
      return;
    }
    try {
      const list = await studioCloudApi<ReplicaListView>({ op: "replica_list" });
      replicas.set(Array.isArray(list.replicas) ? list.replicas : []);
      replicaRemote.set(typeof list.remote === "string" ? list.remote : null);
      listError.set(null);
    } catch (cause) {
      replicas.set(null);
      listError.set(cloudErrorMessage(cause, "Could not list remote replicas"));
    }
  }

  resource(
    () => `${props.refreshToken}:${String(props.configured)}`,
    async () => {
      await loadReplicas();
      return true;
    },
  );

  const previewCurrent = () => isFrozenPreviewCurrent(localPreview(), props.draftRevision);
  const currentPlan = () => {
    const current = plan();
    return current !== null && current.revision === props.draftRevision ? current : null;
  };
  const frozenState = () => frozenRevisionState(replicas() ?? [], props.draftRevision);
  const staleMessage = () => frozenStaleMessage(localPreview(), plan(), props.draftRevision);
  const replicaRows = () => replicas() ?? [];
  const replicaMessage = () => replicaEmptyMessage(props.configured, replicas(), listError());
  const uploadPlanHint = () => {
    if (props.configured === false) return "Cloud sync is not configured on this device";
    if (!previewCurrent()) return "Preview the exact frozen revision first";
    return "Build the encrypted upload plan without uploading";
  };

  async function previewRevision() {
    if (busy()) return;
    busy.set(true);
    error.set(null);
    notice.set(null);
    try {
      const requested = props.draftRevision;
      const result = await studioApi<StudioItems>({ op: "show", revision: requested });
      if (result.revision !== requested) {
        throw new Error("The daemon returned a different revision than the frozen draft requested.");
      }
      localPreview.set({ revision: result.revision, items: result.items });
      const currentPlanValue = plan();
      if (currentPlanValue && currentPlanValue.revision !== result.revision) plan.set(null);
      notice.set(
        `Previewed the exact frozen revision ${revisionLabel(result.revision)} (${result.items.length} item(s)). Nothing was uploaded.`,
      );
    } catch (cause) {
      error.set(cloudErrorMessage(cause, "Could not preview the frozen revision"));
    } finally {
      busy.set(false);
    }
  }

  async function previewUploadPlan() {
    if (busy() || !previewCurrent()) return;
    busy.set(true);
    error.set(null);
    notice.set(null);
    try {
      const revision = props.draftRevision;
      const response = await studioCloudApi<ReplicaPushResponse>({
        op: "replica_push",
        revision,
        confirm: false,
      });
      const result = Array.isArray(response.results) ? response.results[0] : undefined;
      if (!result || result.revision !== revision || result.status !== "pending-confirmation") {
        throw new Error("The daemon returned an unexpected replica upload plan for this revision.");
      }
      plan.set({ revision, response, expectation: replicaPushExpectation(result) });
      notice.set(
        `Planned an encrypted upload of frozen revision ${revisionLabel(revision)}. This is a preview only; nothing was uploaded.`,
      );
    } catch (cause) {
      error.set(cloudErrorMessage(cause, "Could not preview the replica upload plan"));
    } finally {
      busy.set(false);
    }
  }

  async function uploadFrozen(revision: string, expected: ReplicaPushExpectation) {
    busy.set(true);
    error.set(null);
    notice.set(null);
    try {
      const result = await studioCloudApi<ReplicaPushResponse>({
        op: "replica_push",
        revision,
        confirm: true,
        expected,
      });
      const row = Array.isArray(result.results) ? result.results[0] : undefined;
      notice.set(
        `Frozen revision ${revisionLabel(revision)} is in cloud storage (${row?.status ?? "done"}). Uploaded ${result.uploaded}, already present ${result.present}.`,
      );
      plan.set(null);
      await loadReplicas();
      props.onChanged();
    } catch (cause) {
      error.set(cloudErrorMessage(cause, "Could not upload the frozen replica"));
      plan.set(null);
      await loadReplicas();
    } finally {
      busy.set(false);
    }
  }

  function requestUpload() {
    const current = currentPlan();
    if (!current || busy()) return;
    const result = current.response.results[0];
    if (!result) return;
    const revision = current.revision;
    const expected = current.expectation;
    confirm.set({
      title: "Upload this frozen revision?",
      description:
        "Uploads exactly this frozen Studio revision as an encrypted replica object on the configured cloud remote. Local-only sessions and attachment-strip policies are refused by the backend. Nothing else is uploaded.",
      confirmLabel: "Upload replica",
      details: [
        { label: "Frozen revision (source version)", value: revision },
        { label: "Target remote", value: current.response.remote },
        { label: "Object key", value: result.object },
        {
          label: "Package / ciphertext bytes",
          value: `${formatBytes(result.package_bytes)} / ${formatBytes(result.bytes)}`,
        },
        { label: "Items / attachments", value: `${result.item_count} / ${result.attachment_count}` },
        { label: "Sources", value: sourceList(result.sources) },
      ],
      onConfirm: () => {
        confirm.set(null);
        void uploadFrozen(revision, expected);
      },
    });
  }

  function requestPull(row: ReplicaListItem) {
    if (busy()) return;
    const remote = replicaRemote() ?? "the configured cloud remote";
    confirm.set({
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
        confirm.set(null);
        void pullReplica(row);
      },
    });
  }

  async function pullReplica(row: ReplicaListItem) {
    busy.set(true);
    error.set(null);
    notice.set(null);
    try {
      const result = await studioCloudApi<ReplicaPullResponse>({
        op: "replica_pull",
        revisions: [row.revision],
        expected: [replicaListExpectation(row)],
        confirm: true,
      });
      notice.set(
        `Pulled frozen revision ${revisionLabel(row.revision)}: imported ${result.imported}, already local ${result.already_local}.`,
      );
      await loadReplicas();
      props.onChanged();
    } catch (cause) {
      error.set(cloudErrorMessage(cause, "Could not pull the replica"));
      await loadReplicas();
    } finally {
      busy.set(false);
    }
  }

  return (
    <Panel testID="studio-cloud-frozen">
      <PanelHeader
        icon="Cloud"
        title="Frozen Cloud draft"
        actions={
          <View class="flex-row items-center gap-2">
            <CloudChip tone={frozenState().tone} label={frozenState().label} />
            <Button
              size="sm"
              variant="ghost"
              class="h-7"
              onPress={() => void loadReplicas()}
              disabled={busy() || props.configured !== true}
            >
              <Icon name="RefreshCw" size={12} tone="ink" />
              <Text class="text-xs font-medium">Remote replicas</Text>
            </Button>
          </View>
        }
      />
      <View class="gap-3 p-4">
        <Text class="text-xs leading-5 text-muted">
          The Cloud destination draft is an immutable content-addressed Studio revision. Uploading sends only the
          exact frozen revision you preview here; saving a view or editing the draft never uploads anything.
        </Text>

        <View class="flex-row flex-wrap items-center gap-2 rounded-sm bg-surface px-3 py-2">
          <Text class="text-[11px] text-muted">Active Cloud draft</Text>
          <Text class="min-w-0 flex-1 font-mono text-[11px] text-ink">
            {props.draftRevision || "—"}
          </Text>
          <Button
            size="sm"
            variant="outline"
            class="h-7"
            onPress={() => void previewRevision()}
            disabled={busy() || !props.draftRevision}
          >
            <Icon name="Eye" size={14} tone="ink" />
            <Text class="text-xs font-medium">Preview exact frozen revision</Text>
          </Button>
        </View>

        <If when={staleMessage()}>
          {(message) => (
            <CloudBanner tone="warn" role="alert">
              {message()}
            </CloudBanner>
          )}
        </If>

        <CloudError message={error()} />
        <CloudNotice message={notice()} onDismiss={() => notice.set(null)} />

        <If
          when={localPreview()}
          else={
            <View class="border-y border-rule px-2 py-5">
              <Text class="text-center text-xs text-muted">
                Preview the exact frozen revision before planning an upload. The preview comes from the local studio
                store; it does not contact the cloud.
              </Text>
            </View>
          }
        >
          {(preview) => (
            <View class="gap-2 border-t border-rule pt-3">
              <View class="flex-row flex-wrap items-center gap-2">
                <Text class="text-xs font-medium text-ink">Exact frozen version preview</Text>
                <CloudChip
                  tone={previewCurrent() ? "verified" : "warn"}
                  label={previewCurrent() ? "Current draft revision" : "Stale preview"}
                />
                <Text class="ml-auto font-mono text-[11px] text-muted">
                  {`sha256 ${preview().revision.slice(0, 16)}… · ${preview().items.length} item(s)`}
                </Text>
              </View>
              <Text class="text-[11px] leading-5 text-muted">
                {"Built from the local studio store with manifest integrity verification at revision "}
                <Text class="font-mono">{preview().revision}</Text>
                {". This preview is the exact frozen bytes the replica would carry (no provider command runs and nothing has been uploaded)."}
              </Text>
              <If
                when={preview().items.length === 0}
                else={
                  <View class="border-y border-rule">
                    <Each
                      of={preview().items.slice(0, PREVIEW_ITEM_LIMIT)}
                      key={(item, index) => `${item.revision}-${item.index}-${index}`}
                    >
                      {(item, index) => (
                        <View class="gap-1.5 border-b border-rule py-2 last:border-b-0">
                          <View class="flex-row flex-wrap items-center gap-1.5">
                            <Text class="font-mono text-[11px] text-muted">{`#${index() + 1}`}</Text>
                            <Text class="min-w-0 flex-1 truncate text-xs font-medium text-ink">
                              {studioItemTitle(item())}
                            </Text>
                            <Text class="shrink-0 font-mono text-[11px] text-muted">{item().kind}</Text>
                          </View>
                          <Scroll class="max-h-28 rounded-sm bg-surface" contentClass="p-2">
                            <Text class="font-mono text-[11px] leading-5 text-ink/85">
                              {itemPreviewText(item())}
                            </Text>
                          </Scroll>
                        </View>
                      )}
                    </Each>
                  </View>
                }
              >
                <Text class="text-[11px] text-muted">This revision has no items.</Text>
              </If>
              <If when={preview().items.length > PREVIEW_ITEM_LIMIT}>
                <Text class="text-[11px] text-muted">
                  {`Showing the first ${PREVIEW_ITEM_LIMIT} of ${preview().items.length} items in the frozen preview.`}
                </Text>
              </If>
            </View>
          )}
        </If>

        <View class="flex-row flex-wrap items-center gap-1.5 border-t border-rule pt-3">
          <Tip text={uploadPlanHint()}>
            <Button
              size="sm"
              variant="outline"
              onPress={() => void previewUploadPlan()}
              disabled={busy() || !previewCurrent() || props.configured !== true}
            >
              <Icon name="Upload" size={14} tone="ink" />
              <Text class="text-xs font-medium">Preview upload plan</Text>
            </Button>
          </Tip>
          <If when={currentPlan()}>
            {() => (
              <Button
                size="sm"
                variant="primary"
                onPress={requestUpload}
                disabled={busy() || props.configured !== true}
              >
                <Icon name="Upload" size={14} tone="accent-ink" />
                <Text class="text-xs font-medium">Upload frozen revision…</Text>
              </Button>
            )}
          </If>
          <If when={props.configured === false}>
            <Text class="min-w-0 text-[11px] leading-5 text-warn">
              {"Cloud sync is not configured on this device. Configure cloud.toml with "}
              <Text class="font-mono">sivtr sync init</Text>
              {"; uploads and pulls are disabled."}
            </Text>
          </If>
        </View>

        <If when={currentPlan()}>
          {(current) => (
            <View class="gap-2 border-t border-rule pt-3">
              <View class="flex-row flex-wrap items-center gap-2">
                <Text class="text-xs font-medium text-ink">Upload plan preview</Text>
                <CloudChip tone="warn" label="Not uploaded" />
                <Text class="ml-auto font-mono text-[11px] text-muted">{revisionLabel(current().revision)}</Text>
              </View>
              <CloudDetails rows={uploadPlanDetails(current())} />
              <Text class="text-[11px] leading-5 text-muted">
                Confirming re-checks this exact plan against the backend before writing; a changed preview is
                rejected.
              </Text>
            </View>
          )}
        </If>

        <View class="gap-2 border-t border-rule pt-3">
          <View class="flex-row flex-wrap items-center gap-2">
            <Text class="text-xs font-medium text-ink">Remote frozen replicas</Text>
            <If when={props.configured === true ? replicaRemote() : null}>
              {(remote) => (
                <Text class="min-w-0 font-mono text-[11px] text-muted">{remote()}</Text>
              )}
            </If>
          </View>
          <CloudError message={listError()} />
          <If when={replicaMessage()}>
            {(message) => <Text class="text-[11px] leading-5 text-muted">{message()}</Text>}
          </If>
          <If when={replicaRows().length > 0}>
            <View class="border-y border-rule">
              <Each of={replicaRows()} key={(row) => row.revision}>
                {(row) => (
                  <View class="flex-row flex-wrap items-center gap-2 border-b border-rule py-2 last:border-b-0">
                    <View class="min-w-0 flex-1 gap-0.5">
                      <Text class="font-mono text-[11px] text-ink">
                        {revisionLabel(row().revision)}
                      </Text>
                      <Text class="font-mono text-[11px] text-muted">
                        {`${row().item_count} item(s) · ${row().attachment_count} attachment(s) · ${formatBytes(row().bytes)}`}
                      </Text>
                    </View>
                    <CloudChip
                      tone={row().local ? "verified" : "warn"}
                      label={row().local ? "Local" : "Cloud only"}
                    />
                    <If when={!row().local}>
                      <Button
                        size="sm"
                        variant="outline"
                        class="h-7"
                        onPress={() => requestPull(row())}
                        disabled={busy()}
                      >
                        <Text class="text-xs font-medium">Pull…</Text>
                      </Button>
                    </If>
                    <If when={row().revision === props.draftRevision}>
                      <Text class="font-mono text-[11px] text-muted">active draft</Text>
                    </If>
                  </View>
                )}
              </Each>
            </View>
          </If>
        </View>
      </View>

      <CloudConfirmDialog
        spec={confirm()}
        busy={busy()}
        onCancel={() => confirm.set(null)}
      />
    </Panel>
  );
}
