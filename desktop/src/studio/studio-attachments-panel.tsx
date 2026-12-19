import { cleanup, computed, effect, linkedSignal, Scroll, signal, Text, View } from "nsh";
import { Picker, type PickedFile } from "nsh";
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
} from "../lib/studio";
import {
  executeAttachmentDownloads,
  planAttachmentDownloads,
  prepareAttachmentUpload,
  saveOpaqueDownload,
  type PreparedAttachmentUpload,
} from "../lib/studio-attachments";
import {
  MAX_ATTACHMENT_BYTES,
  MAX_DOWNLOAD_FILES,
  MAX_DOWNLOAD_TOTAL_BYTES,
  MAX_WEB_ATTACHMENT_BATCH_BYTES,
} from "../lib/studio-protection";
import { formatBytes } from "../lib/utils";
import { Badge } from "../ui/badge";
import { Button } from "../ui/button";
import { Modal } from "../ui/dialog";
import { Icon } from "../ui/icon";
import { Select } from "../ui/select";
import {
  attachmentKey,
  attachmentLabel,
  attachmentSourceOptions,
  errorMessage,
  nextSourceChoice,
  resolveAttachmentSource,
  shortHash,
} from "./studio-workbench-state";
import { CheckBox, ErrorNote, NoticeNote, Tip } from "./studio-parts";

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

function DetailCell(props: { label: string; value: string; mono?: boolean; wide?: boolean }) {
  return (
    <View class={props.wide ? "min-w-0 gap-0.5 sm:col-span-2" : "min-w-0 gap-0.5"}>
      <Text class="text-[11px] leading-5 text-muted">{props.label}</Text>
      <Text
        class={props.mono
          ? "font-mono text-[11px] leading-5 text-ink"
          : "text-[11px] leading-5 text-ink"}
      >
        {props.value}
      </Text>
    </View>
  );
}

function AttachmentRefsBlock(props: { state: RefsState }) {
  return (
    <View class="gap-1.5 border-t border-rule pt-2">
      <If when={props.state.state === "loading"}>
        <View class="flex-row items-center gap-1">
          <Icon name="LoaderCircle" size={12} tone="muted" class="animate-spin" />
          <Text class="text-[11px] text-muted">Loading references…</Text>
        </View>
      </If>
      <If when={props.state.state === "error"}>
        <Text class="text-[11px] text-danger" role="alert">
          {props.state.state === "error" ? props.state.error : ""}
        </Text>
      </If>
      <If when={props.state.state === "ok"}>
        <If when={props.state.state === "ok"}>
          <View class="gap-1.5">
            <Text class="text-[11px] font-medium text-muted">
              {props.state.state === "ok"
                ? `References: ${props.state.result.count}${props.state.result.truncated ? " (truncated; showing the first results)" : ""}`
                : ""}
            </Text>
            <If
              when={props.state.state === "ok" && props.state.result.refs.length === 0}
              else={
                <If when={props.state.state === "ok" && props.state.result.refs.length > 0}>
                  <Scroll class="max-h-40 shrink-0 border-t border-rule" contentClass="grow">
                    <Each
                      of={props.state.state === "ok" ? props.state.result.refs.slice(0, 30) : []}
                      key={(ref, index) => `${ref.revision}-${ref.source}-${ref.index}-${index}`}
                    >
                      {(ref) => (
                        <Text class="border-b border-rule py-1.5 font-mono text-[11px] leading-5 text-muted last:border-b-0">
                          {`${revisionLabel(ref().revision)} · ${ref().source} #${ref().index} · ${ref().media_type} · ${formatBytes(ref().bytes)}${ref().name ? ` · ${ref().name}` : ""}`}
                        </Text>
                      )}
                    </Each>
                  </Scroll>
                </If>
              }
            >
              <Text class="text-[11px] text-muted">No stored revision references this payload.</Text>
            </If>
            <If when={props.state.state === "ok" && props.state.result.refs.length > 30}>
              <Text class="text-[11px] text-muted">
                {props.state.state === "ok"
                  ? `Showing 30 of ${props.state.result.refs.length} references returned.`
                  : ""}
              </Text>
            </If>
          </View>
        </If>
      </If>
    </View>
  );
}

export function StudioAttachmentsPanel(props: StudioAttachmentsPanelProps) {
  const attachments = signal<StudioAttachment[]>([]);
  const totalBytes = signal(0);
  const listLoading = signal(false);
  const listError = signal<string | null>(null);
  const refreshTick = signal(0);
  const selectedKeys = signal<string[]>([]);
  const focusedKey = signal<string | null>(null);
  const verifyByHash = signal<Record<string, VerifyState>>({});
  const refsByHash = signal<Record<string, RefsState>>({});
  const pendingAction = signal<string | null>(null);
  const localError = signal<string | null>(null);
  const localNotice = signal<string | null>(null);
  const chosenFile = signal<PickedFile | null>(null);
  const attachConfirm = signal<AttachConfirm | null>(null);
  const detachTarget = signal<StudioAttachment | null>(null);
  const mutating = signal(false);
  let listSeq = 0;

  const sourceOptions = computed(() => attachmentSourceOptions(props.items));
  const sourceOptionKey = computed(() => sourceOptions().join("\u0000"));
  const sourceChoice = linkedSignal<string>(() => {
    sourceOptionKey();
    return nextSourceChoice(sourceOptions(), props.source, "");
  });
  const sourceSelectOptions = computed(() =>
    sourceOptions().map((entry) => ({ value: entry, title: entry })),
  );
  const selectedAttachments = computed(() =>
    attachments().filter((attachment) => selectedKeys().includes(attachmentKey(attachment))),
  );
  const focusedAttachment = computed(
    () => attachments().find((attachment) => attachmentKey(attachment) === focusedKey()) ?? null,
  );
  const downloadPlan = computed(() =>
    selectedAttachments().length > 0 ? planAttachmentDownloads(selectedAttachments()) : null,
  );
  const focusedVerify = computed(() => {
    const attachment = focusedAttachment();
    return attachment ? verifyByHash()[attachment.hash] : undefined;
  });
  const focusedRefs = computed(() => {
    const attachment = focusedAttachment();
    return attachment ? refsByHash()[attachment.hash] : undefined;
  });
  const resolvedSource = computed(() =>
    resolveAttachmentSource(sourceOptions(), sourceChoice(), props.source),
  );
  const disabled = computed(() => props.busy || mutating() || pendingAction() !== null);

  // Load the attachment references whenever the revision (or refresh tick) changes.
  effect(() => {
    const revision = props.revision;
    refreshTick();
    const seq = ++listSeq;
    cleanup(() => {
      if (listSeq === seq) listSeq += 1;
    });
    queueMicrotask(() => {
      if (seq !== listSeq) return;
      if (!revision) {
        attachments.set([]);
        totalBytes.set(0);
        return;
      }
      listLoading.set(true);
      listError.set(null);
      localError.set(null);
      localNotice.set(null);
      selectedKeys.set([]);
      focusedKey.set(null);
      verifyByHash.set({});
      refsByHash.set({});
      chosenFile.set(null);
      attachConfirm.set(null);
      detachTarget.set(null);
      void (async () => {
        try {
          const result = await studioApi<StudioAttachmentList>({ op: "attachment_list", revision });
          if (seq !== listSeq) return;
          attachments.set(result.attachments);
          totalBytes.set(result.total_bytes);
          focusedKey.set(result.attachments.length > 0 ? attachmentKey(result.attachments[0]) : null);
        } catch (cause) {
          if (seq !== listSeq) return;
          attachments.set([]);
          totalBytes.set(0);
          listError.set(errorMessage(cause, "Could not load attachments for this revision."));
        } finally {
          if (seq === listSeq) listLoading.set(false);
        }
      })();
    });
  });

  function downloadPlanError(): string | null {
    const plan = downloadPlan();
    return plan && !plan.ok ? plan.error : null;
  }

  function downloadPlanSummary(): string | null {
    const plan = downloadPlan();
    if (!plan || !plan.ok || selectedAttachments().length === 0) return null;
    return `${plan.unique.length} unique payload(s), ${formatBytes(plan.totalBytes)} total, transferred in ${plan.batches.length} sequential batch(es) at most ${formatBytes(MAX_WEB_ATTACHMENT_BATCH_BYTES)} and ${MAX_DOWNLOAD_FILES} files.`;
  }

  function verifyText(value: VerifyState): string {
    if (value.state === "loading") return "Verifying stored payload size and SHA-256…";
    if (value.state === "ok") {
      return `Verified: stored payload matches its SHA-256 and ${value.bytes} byte size.`;
    }
    return `Verification failed: ${value.error}`;
  }

  function verifyClass(value: VerifyState): string {
    if (value.state === "ok") return "border-verified bg-verified/5 text-ink";
    if (value.state === "error") return "border-danger bg-danger/5 text-danger";
    return "border-rule bg-surface text-muted";
  }

  async function runLocal(label: string, work: () => Promise<void>) {
    if (pendingAction() !== null) return;
    pendingAction.set(label);
    localError.set(null);
    localNotice.set(null);
    try {
      await work();
    } catch (cause) {
      localError.set(errorMessage(cause, `${label} failed.`));
    } finally {
      pendingAction.set(null);
    }
  }

  function toggleSelected(key: string) {
    selectedKeys.update((current) =>
      current.includes(key) ? current.filter((entry) => entry !== key) : [...current, key],
    );
  }

  function toggleAll() {
    if (selectedAttachments().length === attachments().length) {
      selectedKeys.set([]);
    } else {
      selectedKeys.set(attachments().map(attachmentKey));
    }
  }

  function verifyAttachment(attachment: StudioAttachment) {
    void runLocal(`Verifying ${shortHash(attachment.hash)}`, async () => {
      verifyByHash.update((current) => ({ ...current, [attachment.hash]: { state: "loading" } }));
      try {
        const result = await studioApi<StudioAttachmentVerify>({
          op: "attachment_verify",
          hashes: [attachment.hash],
        });
        const entry = result.attachments.find((candidate) => candidate.hash === attachment.hash);
        if (!entry || entry.verified !== true) {
          throw new Error("The daemon did not verify this attachment.");
        }
        verifyByHash.update((current) => ({
          ...current,
          [attachment.hash]: { state: "ok", bytes: entry.bytes },
        }));
      } catch (cause) {
        verifyByHash.update((current) => ({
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
      refsByHash.update((current) => ({ ...current, [attachment.hash]: { state: "loading" } }));
      try {
        const result = await studioApi<StudioAttachmentRefs>({
          op: "attachment_refs",
          hash: attachment.hash,
        });
        refsByHash.update((current) => ({
          ...current,
          [attachment.hash]: { state: "ok", result },
        }));
      } catch (cause) {
        refsByHash.update((current) => ({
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
    if (selectedAttachments().length === 0) {
      localError.set("Select at least one attachment to download.");
      return;
    }
    void runLocal("Downloading selected attachments", async () => {
      const outcome = await executeAttachmentDownloads(
        (payload) => studioApi<StudioAttachmentRead>(payload),
        selectedAttachments(),
        saveOpaqueDownload,
      );
      if (outcome.failures.length > 0) {
        const details = outcome.failures
          .slice(0, 3)
          .map((failure) => `${failure.name}: ${failure.error}`)
          .join(" · ");
        const extra = outcome.failures.length > 3 ? ` (+${outcome.failures.length - 3} more)` : "";
        localError.set(
          `Downloaded ${outcome.downloaded.length} file(s); ${outcome.failures.length} failed: ${details}${extra}`,
        );
      } else {
        localNotice.set(
          `Downloaded ${outcome.downloaded.length} file(s) after verifying size and SHA-256. Your browser may ask permission before saving multiple files.`,
        );
      }
    });
  }

  async function chooseFile() {
    localError.set(null);
    localNotice.set(null);
    try {
      const picked = await Picker.pickFiles({ multiple: false, maxSize: MAX_ATTACHMENT_BYTES });
      const file = picked[0] ?? null;
      if (!file) {
        chosenFile.set(null);
        return;
      }
      if (file.status === "tooLarge" || file.size > MAX_ATTACHMENT_BYTES) {
        chosenFile.set(null);
        localError.set(
          `File is ${formatBytes(file.size)}; attachments are limited to ${formatBytes(MAX_ATTACHMENT_BYTES)} each.`,
        );
        return;
      }
      if (!file.file) {
        chosenFile.set(null);
        localError.set("The chosen file could not be read from this device.");
        return;
      }
      chosenFile.set(file);
    } catch (cause) {
      localError.set(errorMessage(cause, "Could not open the file picker."));
    }
  }

  function prepareChosenFile() {
    const picked = chosenFile();
    if (!picked) {
      localError.set("Choose a file from this device first.");
      return;
    }
    const targetSource = resolvedSource();
    if (!targetSource) {
      localError.set("This draft has no source for the attachment; capture a session with items first.");
      return;
    }
    void runLocal("Preparing attachment", async () => {
      const fileObject = picked.file;
      if (!fileObject) throw new Error("The chosen file could not be read from this device.");
      const buffer = await fileObject.arrayBuffer();
      if (buffer.byteLength > MAX_ATTACHMENT_BYTES) {
        throw new Error(
          `File is ${formatBytes(buffer.byteLength)}; attachments are limited to ${formatBytes(MAX_ATTACHMENT_BYTES)} each.`,
        );
      }
      const prepared = await prepareAttachmentUpload({
        name: picked.name,
        mediaType: picked.type,
        bytes: new Uint8Array(buffer),
      });
      attachConfirm.set({ prepared, source: targetSource });
    });
  }

  async function confirmAttach() {
    const pending = attachConfirm();
    if (!pending || mutating()) return;
    mutating.set(true);
    localError.set(null);
    try {
      const ok = await props.onAttach({
        media_type: pending.prepared.media_type,
        name: pending.prepared.name,
        data: pending.prepared.data,
        expected_hash: pending.prepared.expected_hash,
        source: pending.source,
      });
      if (ok) {
        attachConfirm.set(null);
        chosenFile.set(null);
        localNotice.set("Attachment added as a derived revision; the original revision remains stored.");
      } else {
        // The workbench header shows the daemon/validation error.
        attachConfirm.set(null);
      }
    } finally {
      mutating.set(false);
    }
  }

  async function confirmDetach() {
    const target = detachTarget();
    if (!target || mutating()) return;
    mutating.set(true);
    localError.set(null);
    try {
      const ok = await props.onDetach({ index: target.index, source: target.source });
      if (ok) {
        detachTarget.set(null);
        localNotice.set(
          "Attachment reference removed in a derived revision; the original revision remains stored.",
        );
      } else {
        detachTarget.set(null);
      }
    } finally {
      mutating.set(false);
    }
  }

  return (
    <View class="gap-4" testID="studio-attachments-panel">
      <View class="flex-row flex-wrap items-center gap-2">
        <View class="flex-row items-center gap-2">
          <Icon name="Paperclip" size={14} tone="muted" />
          <Text class="font-mono text-[11px] tabular-nums text-muted">
            {`${attachments().length} ref(s) · ${formatBytes(totalBytes())}`}
          </Text>
        </View>
        <Button
          size="sm"
          variant="ghost"
          class="ml-auto h-7"
          disabled={disabled() || listLoading()}
          onPress={() => refreshTick.update((value) => value + 1)}
        >
          <Icon name="RefreshCw" size={12} tone="ink" />
          <Text class="text-xs font-medium">Refresh</Text>
        </Button>
      </View>
      <Text class="text-[11px] leading-5 text-muted">
        {"Real attachment references on revision "}
        <Text class="font-mono">{revisionLabel(props.revision)}</Text>
        {". Adding or removing writes a new derived revision; this revision, earlier revisions, and the captured source stay stored. Payloads are never rendered inline (HTML and SVG included): downloads verify size and SHA-256 and save as opaque files with sanitized names."}
      </Text>

      <If when={listError()}>
        <ErrorNote message={listError() ?? ""} />
      </If>
      <If when={localError()}>
        <ErrorNote message={localError() ?? ""} />
      </If>
      <If when={localNotice()}>
        <NoticeNote message={localNotice() ?? ""} />
      </If>

      <View class="gap-2 border-t border-rule pt-3">
        <Text class="text-[13px] font-semibold text-ink">Add attachment from this device</Text>
        <Text class="text-[11px] leading-5 text-muted">
          {`No path is typed or sent: pick a file (max ${formatBytes(MAX_ATTACHMENT_BYTES)}). The app reads it locally, computes its SHA-256, and submits base64 data; the daemon stores it as one new attachment reference.`}
        </Text>
        <View class="flex-row flex-wrap items-end gap-2">
          <View class="min-w-0 flex-1 shrink gap-1">
            <Text class="text-[11px] leading-5 text-muted">File</Text>
            <Button
              size="sm"
              variant="outline"
              disabled={disabled() || listLoading()}
              accessibilityLabel="Choose an attachment file from this device"
              onPress={() => {
                void chooseFile();
              }}
            >
              <Icon name="Paperclip" size={14} tone="ink" />
              <Text class="text-xs font-medium">Choose file</Text>
            </Button>
          </View>
          <If when={sourceOptions().length > 1}>
            <View class="gap-1">
              <Text class="text-[11px] leading-5 text-muted">Source</Text>
              <Select
                value={sourceChoice() || null}
                options={sourceSelectOptions()}
                onChange={(value) => sourceChoice.set(value ?? "")}
                placeholder="Choose source…"
                accessibilityLabel="Source for the new attachment"
                disabled={disabled() || listLoading()}
                class="w-48"
              />
            </View>
          </If>
          <Tip
            text={
              !resolvedSource()
                ? "This draft needs a source before attaching"
                : "Validate the file and open the confirmation"
            }
          >
            <Button
              size="sm"
              variant="outline"
              disabled={disabled() || listLoading() || !chosenFile() || !resolvedSource()}
              onPress={prepareChosenFile}
            >
              <Icon name="Plus" size={14} tone="ink" />
              <Text class="text-xs font-medium">Add attachment</Text>
            </Button>
          </Tip>
        </View>
        <If when={chosenFile()}>
          <Text class="font-mono text-[11px] leading-5 text-muted">
            {`Picked: ${chosenFile()?.name ?? ""} · ${chosenFile()?.type || "application/octet-stream"} · ${formatBytes(chosenFile()?.size ?? 0)}`}
          </Text>
        </If>
        <If when={pendingAction() === "Preparing attachment"}>
          <View class="flex-row items-center gap-1" role="status">
            <Icon name="LoaderCircle" size={12} tone="muted" class="animate-spin" />
            <Text class="text-[11px] text-muted">Reading and hashing the file locally…</Text>
          </View>
        </If>
      </View>

      <View class="gap-2 border-t border-rule pt-3">
        <View class="flex-row flex-wrap items-center gap-2">
          <Text class="text-[13px] font-semibold text-ink">Attachment references</Text>
          <If when={attachments().length > 0}>
            <View class="ml-auto flex-row items-center gap-3">
              <View class="flex-row items-center gap-1.5">
                <CheckBox
                  checked={selectedAttachments().length === attachments().length && attachments().length > 0}
                  disabled={disabled() || listLoading()}
                  label="Select all attachments"
                  onChange={toggleAll}
                />
                <Text class="text-[11px] text-muted">Select all</Text>
              </View>
              <Tip
                text={
                  downloadPlanError()
                    ?? `Download ${selectedAttachments().length} selected attachment(s); files are verified and saved as opaque files`
                }
              >
                <Button
                  size="sm"
                  variant="outline"
                  disabled={
                    disabled()
                    || listLoading()
                    || selectedAttachments().length === 0
                    || downloadPlanError() !== null
                  }
                  onPress={downloadSelected}
                >
                  <Icon
                    name={pendingAction() === "Downloading selected attachments" ? "LoaderCircle" : "Download"}
                    size={14}
                    tone="ink"
                    class={pendingAction() === "Downloading selected attachments" ? "animate-spin" : undefined}
                  />
                  <Text class="text-xs font-medium">
                    {`Download selected (${selectedAttachments().length})`}
                  </Text>
                </Button>
              </Tip>
            </View>
          </If>
        </View>
        <If when={downloadPlanError()}>
          <Text class="text-[11px] leading-5 text-danger" role="alert">
            {downloadPlanError()}
          </Text>
        </If>
        <If when={downloadPlanSummary()}>
          <Text class="text-[11px] leading-5 text-muted">{downloadPlanSummary()}</Text>
        </If>
        <If when={pendingAction() !== null && pendingAction() !== "Preparing attachment"}>
          <View class="flex-row items-center gap-1" role="status">
            <Icon name="LoaderCircle" size={12} tone="muted" class="animate-spin" />
            <Text class="text-[11px] text-muted">{`${pendingAction() ?? ""}…`}</Text>
          </View>
        </If>
        <If
          when={!listLoading() && attachments().length > 0}
          else={
            <If when={listLoading()}>
              <View class="flex-row items-center gap-1" role="status">
                <Icon name="LoaderCircle" size={12} tone="muted" class="animate-spin" />
                <Text class="text-[11px] text-muted">Loading attachment references…</Text>
              </View>
            </If>
          }
        >
          <Scroll class="max-h-64 shrink-0 border-t border-rule" contentClass="grow">
            <Each of={attachments()} key={(attachment) => attachmentKey(attachment)}>
              {(attachment) => {
                const key = () => attachmentKey(attachment());
                const isSelected = () => selectedKeys().includes(key());
                const isFocused = () => focusedKey() === key();
                const verified = () => verifyByHash()[attachment().hash];
                return (
                  <View
                    class={isFocused() ? "flex-row items-start gap-2 border-b border-rule bg-surface py-2 last:border-b-0" : "flex-row items-start gap-2 border-b border-rule py-2 last:border-b-0"}
                  >
                    <CheckBox
                      checked={isSelected()}
                      label={`Select attachment ${attachmentLabel(attachment())}`}
                      onChange={() => toggleSelected(key())}
                      class="mt-0.5"
                    />
                    <View
                      class="min-w-0 flex-1 shrink gap-0.5 active:opacity-80"
                      role="button"
                      accessibilityLabel={`Inspect attachment ${attachmentLabel(attachment())}`}
                      onPress={() => focusedKey.set(key())}
                    >
                      <View class="flex-row flex-wrap items-center gap-1.5">
                        <Text class="min-w-0 flex-1 shrink truncate text-xs font-medium text-ink">
                          {attachmentLabel(attachment())}
                        </Text>
                        <Badge label={attachment().media_type} />
                        <If when={verified()?.state === "ok"}>
                          <Badge variant="verified" label="verified" />
                        </If>
                        <If when={verified()?.state === "error"}>
                          <Badge variant="danger" label="verify failed" />
                        </If>
                      </View>
                      <Text class="truncate font-mono text-[11px] text-muted">
                        {`${formatBytes(attachment().bytes)} · ${attachment().source} #${attachment().index} · ${shortHash(attachment().hash)}`}
                      </Text>
                    </View>
                  </View>
                );
              }}
            </Each>
          </Scroll>
        </If>
        <If when={!listLoading() && attachments().length === 0}>
          <View class="border-t border-rule px-3 py-6">
            <Text class="text-center text-xs text-muted">No attachment references in this revision.</Text>
          </View>
        </If>
      </View>

      <If when={focusedAttachment()}>
        {(focused) => (
          <View class="gap-2 border-t border-rule pt-3">
            <View class="flex-row flex-wrap items-center gap-1.5">
              <Text class="min-w-0 flex-1 text-xs font-medium text-ink">
                {`Preview metadata · ${attachmentLabel(focused())}`}
              </Text>
              <View class="ml-auto flex-row flex-wrap gap-1">
                <Button
                  size="sm"
                  variant="outline"
                  disabled={disabled()}
                  onPress={() => verifyAttachment(focused())}
                >
                  <Icon name="ShieldCheck" size={14} tone="ink" />
                  <Text class="text-xs font-medium">Verify payload</Text>
                </Button>
                <Button
                  size="sm"
                  variant="outline"
                  disabled={disabled()}
                  onPress={() => loadReferences(focused())}
                >
                  <Icon name="Link2" size={14} tone="ink" />
                  <Text class="text-xs font-medium">References</Text>
                </Button>
                <Button
                  size="sm"
                  variant="outline"
                  disabled={disabled()}
                  onPress={() => detachTarget.set(focused())}
                >
                  <Icon name="Trash2" size={14} tone="ink" />
                  <Text class="text-xs font-medium">Remove by reference</Text>
                </Button>
              </View>
            </View>
            <View class="grid grid-cols-1 gap-x-3 gap-y-1.5 sm:grid-cols-2">
              <DetailCell label="name" value={focused().name ?? "—"} />
              <DetailCell label="media type" value={focused().media_type} mono />
              <DetailCell
                label="size"
                value={`${focused().bytes} bytes (${formatBytes(focused().bytes)})`}
                mono
              />
              <DetailCell label="reference" value={`${focused().source} #${focused().index}`} mono />
              <DetailCell label="origin revision" value={focused().origin_revision} mono />
              <DetailCell label="time" value={focused().at ?? "—"} mono />
              <DetailCell label="SHA-256" value={focused().hash} mono wide />
            </View>
            <If when={focusedVerify()}>
              {(verify) => (
                <View
                  role={verify().state === "error" ? "alert" : "status"}
                  class={`border-l-2 px-2.5 py-1.5 ${verifyClass(verify())}`}
                >
                  <Text class="text-[11px] leading-5">{verifyText(verify())}</Text>
                </View>
              )}
            </If>
            <If when={focusedRefs()}>
              {(refs) => <AttachmentRefsBlock state={refs()} />}
            </If>
          </View>
        )}
      </If>
      <Text class="text-[11px] leading-5 text-muted">
        {`Verification re-hashes the stored payload and rejects corruption. Downloading is limited to ${MAX_DOWNLOAD_FILES} files, ${formatBytes(MAX_DOWNLOAD_TOTAL_BYTES)} total, in sequential ${formatBytes(MAX_WEB_ATTACHMENT_BATCH_BYTES)} batches; inline HTML/SVG preview is intentionally unsupported.`}
      </Text>

      <If when={attachConfirm()}>
        {(confirm) => (
          <Modal
            open={true}
            title="Add attachment as a derived revision?"
            description={`Adds one attachment reference to revision ${revisionLabel(props.revision)} and writes a new derived revision. The current revision, earlier revisions, and the captured source stay stored and unchanged.`}
            onOpenChange={(open) => {
              if (!open && !mutating()) attachConfirm.set(null);
            }}
            footer={
              <View class="flex-row gap-2">
                <Button variant="outline" disabled={mutating()} onPress={() => attachConfirm.set(null)}>
                  <Text class="text-xs font-medium">Cancel</Text>
                </Button>
                <Button
                  variant="primary"
                  testID="attachment-confirm-add"
                  disabled={mutating()}
                  busy={mutating()}
                  onPress={() => {
                    void confirmAttach();
                  }}
                >
                  <If when={!mutating()}>
                    <Icon name="Plus" size={14} tone="accent-ink" />
                  </If>
                  <Text class="text-xs font-medium">Add attachment</Text>
                </Button>
              </View>
            }
          >
            <View class="gap-3">
              <View class="grid grid-cols-1 gap-x-3 gap-y-1.5 sm:grid-cols-2">
                <DetailCell label="file name" value={confirm().prepared.name} />
                <DetailCell label="media type" value={confirm().prepared.media_type} mono />
                <DetailCell label="size" value={formatBytes(confirm().prepared.bytes)} mono />
                <DetailCell label="source" value={confirm().source} mono />
                <DetailCell label="SHA-256 check" value={confirm().prepared.expected_hash} mono wide />
              </View>
              <Text class="text-[11px] leading-5 text-muted">
                The payload is stored locally as base64-decoded bytes; no file path is sent and nothing is uploaded or
                shared.
              </Text>
            </View>
          </Modal>
        )}
      </If>

      <If when={detachTarget()}>
        {(target) => (
          <Modal
            open={true}
            title="Remove attachment reference?"
            description={`Removes the reference at ${target().source} #${target().index} (${attachmentLabel(target())}) by writing a new derived revision. Other references to the same payload are kept, and this revision, earlier revisions, and the captured source stay stored and addressable.`}
            onOpenChange={(open) => {
              if (!open && !mutating()) detachTarget.set(null);
            }}
            footer={
              <View class="flex-row gap-2">
                <Button variant="outline" disabled={mutating()} onPress={() => detachTarget.set(null)}>
                  <Text class="text-xs font-medium">Cancel</Text>
                </Button>
                <Button
                  variant="primary"
                  testID="attachment-confirm-remove"
                  disabled={mutating()}
                  busy={mutating()}
                  onPress={() => {
                    void confirmDetach();
                  }}
                >
                  <If when={!mutating()}>
                    <Icon name="Trash2" size={14} tone="accent-ink" />
                  </If>
                  <Text class="text-xs font-medium">Remove reference</Text>
                </Button>
              </View>
            }
          >
            <View class="gap-3">
              <View class="grid grid-cols-1 gap-x-3 gap-y-1.5 sm:grid-cols-2">
                <DetailCell label="name" value={target().name ?? "—"} />
                <DetailCell label="media type" value={target().media_type} mono />
                <DetailCell label="size" value={formatBytes(target().bytes)} mono />
                <DetailCell label="reference" value={`${target().source} #${target().index}`} mono />
                <DetailCell label="SHA-256" value={target().hash} mono wide />
              </View>
            </View>
          </Modal>
        )}
      </If>
    </View>
  );
}
