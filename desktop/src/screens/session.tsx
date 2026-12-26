import { computed, effect, Image, resource, signal, Text, View, windowSize } from "nsh";
import { cloudState, refreshVersion } from "../app/cloud-state";
import { libraryFocusedRowId, librarySelectedId } from "../app/library-state";
import { goBack, navigate } from "../app/router";
import { SyncStatus } from "../app/sync-status";
import { SidebarToggle } from "../app/toolbar";
import { copyText } from "../console/clipboard";
import { CheckRow, tooltipBubble } from "../console/controls";
import { errorText, errorTextOr } from "../console/common";
import { offloadLocalCopy, restoreLibrarySession } from "../console/session-actions";
import {
  RECORD_PAGE_SIZE,
  decodeSessionId,
  imageAttachments,
  nativeSessionId,
  offloadedNotice,
  recordLoadFooter,
  relevantSessionShares,
  sessionFacts,
  sessionIdLine,
  sessionShareActionLabel,
  sessionSharePayload,
  sessionRelevantSharesSummary,
  shareSubtitle,
  splitSessionRef,
  type ImageAttachment,
  type SessionFact,
} from "../console/session-model";
import {
  filterConversationRecords,
  partCategoryLabel,
  partStatusLabel,
  visibleConversationFilters,
  type ConversationFilter,
} from "../lib/conversation-view";
import { SHARE_EXPIRY_OPTIONS } from "../lib/studio-share";
import { cloudStateIndex, sessionCloudState } from "../lib/session-state";
import {
  getSession,
  getSessionAttachments,
  getSessionRecordPage,
  type SessionAttachment,
} from "../lib/sivtr";
import type { Capability, ConversationPart, PartCategory, Session, SessionRecord } from "../lib/types";
import { cn, fetchJson } from "../lib/utils";
import { Button } from "../ui/button";
import { ConfirmDialog, Modal } from "../ui/dialog";
import { EmptyState, ErrorState, Skeleton } from "../ui/empty-state";
import { Icon, type IconName } from "../ui/icon";
import { TextInput } from "../ui/input";
import { ScrollArea } from "../ui/scroll";
import { Select } from "../ui/select";
import { StatusStamp } from "../ui/status-stamp";
import { Tabs } from "../ui/tabs";
import { toast } from "../ui/toast";

const PART_ICONS: Record<PartCategory, IconName> = {
  user: "MessageSquare",
  assistant: "Bot",
  thinking: "Cpu",
  skill: "BookOpen",
  "tool-call": "Settings2",
  "tool-output": "FileStack",
  shell: "Terminal",
  error: "TriangleAlert",
};

function partIcon(category: PartCategory): IconName {
  return PART_ICONS[category] ?? "Settings2";
}

function partLabel(category: PartCategory): string {
  return partCategoryLabel(category) || category;
}

function isProseCategory(category: PartCategory): boolean {
  return (
    category === "user" ||
    category === "assistant" ||
    category === "thinking" ||
    category === "skill"
  );
}

function StatusGlyph(props: { tone: "success" | "failure" | "pending" }) {
  const icon = (): IconName =>
    props.tone === "failure" ? "TriangleAlert" : props.tone === "success" ? "CheckCircle2" : "Timer";
  const tone = () =>
    props.tone === "failure" ? "danger" : props.tone === "success" ? "verified" : "muted";
  return (
    <View accessibilityLabel={props.tone} class="flex-row items-center">
      <Icon name={icon()} size={12} tone={tone()} />
    </View>
  );
}

function ProvenanceRow(props: { label: string; value: string }) {
  return (
    <View class="grid grid-cols-[96px_minmax(0,1fr)] items-start gap-3">
      <Text class="text-[12px] leading-5 text-muted">{props.label}</Text>
      <Text class="min-w-0 font-mono text-[11px] leading-5 text-ink">{props.value}</Text>
    </View>
  );
}

function FactsList(props: { facts: SessionFact[] }) {
  return (
    <View accessibilityLabel="Session metadata" class="gap-0">
      <Each of={props.facts} key={(fact) => fact.label}>
        {(fact) => (
          <View class="grid grid-cols-[120px_minmax(0,1fr)] items-start gap-3 py-1.5">
            <Text class="text-[12px] leading-5 text-muted">{fact().label}</Text>
            <Text
              class="min-w-0 truncate font-mono text-[11px] leading-5 text-ink"
              tooltip={fact().title ? tooltipBubble(fact().title ?? fact().value) : undefined}
            >
              {fact().value}
            </Text>
          </View>
        )}
      </Each>
    </View>
  );
}

function ImagesSection(props: { images: ImageAttachment[] }) {
  return (
    <View class="gap-2">
      <View class="flex-row items-center gap-2">
        <Icon name="Image" size={14} tone="muted" />
        <Text class="text-[12px] font-medium text-ink">Images</Text>
        <Text class="text-[11px] tabular-nums text-muted">{props.images.length}</Text>
      </View>
      <View class="grid grid-cols-2 gap-2 sm:grid-cols-3">
        <Each of={props.images} key={(image, index) => `${image.at ?? ""}-${index}`}>
          {(image, index) => (
            <Image
              src={image().dataUrl}
              accessibilityLabel={image().name ?? `Session image ${index() + 1}`}
              class="h-36 w-full rounded-md border border-rule bg-surface object-contain"
            />
          )}
        </Each>
      </View>
    </View>
  );
}

function CodeBlock(props: { text: string }) {
  return (
    <ScrollArea class="max-h-[320px] rounded-md border border-rule bg-surface" contentClass="p-2.5">
      <View selectable>
        <Text class="font-mono text-[11px] leading-relaxed text-ink/85">{props.text}</Text>
      </View>
    </ScrollArea>
  );
}

function PartContent(props: { part: ConversationPart }) {
  const prose = () => isProseCategory(props.part.category);
  return (
    <View class="mt-1.5 gap-1.5 pl-6">
      <If when={props.part.input.length > 0}>
        <If
          when={prose()}
          else={<CodeBlock text={props.part.input} />}
        >
          <View selectable class="py-0.5">
            <Text
              class={cn(
                "text-[14px] leading-6",
                props.part.category === "thinking" ? "text-muted" : "text-ink",
              )}
            >
              {props.part.input}
            </Text>
          </View>
        </If>
      </If>
      <If when={props.part.output.length > 0}>
        <CodeBlock text={props.part.output} />
      </If>
    </View>
  );
}

function ConversationView(props: { records: SessionRecord[] }) {
  const filter = signal<ConversationFilter>("all");
  const openRecords = signal<Record<string, boolean>>({});
  const openParts = signal<Record<string, boolean>>({});

  const filters = computed(() => visibleConversationFilters(props.records));
  const activeFilter = computed((): ConversationFilter => {
    const current = filter();
    return filters().some((option) => option.key === current) ? current : "all";
  });
  const filtered = computed(() => filterConversationRecords(props.records, activeFilter()));

  function toggleRecord(key: string, defaultOpen: boolean) {
    openRecords.update((current) => ({
      ...current,
      [key]: !(current[key] ?? defaultOpen),
    }));
  }

  function togglePart(key: string, defaultOpen: boolean) {
    openParts.update((current) => ({
      ...current,
      [key]: !(current[key] ?? defaultOpen),
    }));
  }

  return (
    <If
      when={props.records.length === 0}
      else={
        <View class="gap-3">
          <View class="flex-row flex-wrap items-center gap-1.5">
            <Each of={filters()} key={(option) => option.key}>
              {(option) => (
                <View
                  role="button"
                  accessibilityLabel={`${option().label} filter`}
                  accessibilityState={{ pressed: activeFilter() === option().key }}
                  onPress={() => filter.set(option().key)}
                  class={cn(
                    "h-6 flex-row items-center gap-1 rounded-full border px-2.5 active:opacity-80",
                    activeFilter() === option().key
                      ? "border-transparent bg-ink"
                      : "border-rule bg-transparent hover:bg-surface",
                  )}
                >
                  <Text
                    class={cn(
                      "text-[12px]",
                      activeFilter() === option().key ? "text-paper" : "text-muted",
                    )}
                  >
                    {option().label}
                  </Text>
                  <Text
                    class={cn(
                      "text-[11px] tabular-nums",
                      activeFilter() === option().key ? "text-paper/80" : "text-muted",
                    )}
                  >
                    {option().count}
                  </Text>
                </View>
              )}
            </Each>
            <Text class="ml-auto text-[11px] tabular-nums text-muted">
              {`${filtered().visibleParts} / ${filtered().total} parts`}
            </Text>
          </View>

          <If
            when={filtered().records.length === 0}
            else={
              <View class="gap-1">
                <Each
                  of={filtered().records}
                  key={(record) => `${record.idx}-${record.workRef}`}
                >
                  {(record, recordIndex) => {
                    const recordKey = () => `${record().idx}-${record().workRef}`;
                    const recordOpen = () =>
                      openRecords()[recordKey()] ?? recordIndex() === 0;
                    return (
                      <View class="gap-0">
                        <View
                          role="button"
                          accessibilityLabel={`Record ${record().idx + 1} ${record().title}`}
                          accessibilityState={{ expanded: recordOpen() }}
                          onPress={() => toggleRecord(recordKey(), recordIndex() === 0)}
                          class="flex-row items-center gap-2 rounded-md py-1.5 hover:bg-surface active:opacity-90"
                        >
                          <Icon
                            name="ChevronRight"
                            size={12}
                            tone="muted"
                            class={cn("transition-transform", recordOpen() ? "rotate-90" : "")}
                          />
                          <Text class="w-[26px] shrink-0 text-[11px] tabular-nums text-muted">
                            {`#${record().idx + 1}`}
                          </Text>
                          <Text class="min-w-0 flex-1 shrink truncate text-[13px] font-medium text-ink">
                            {record().title}
                          </Text>
                          <Text class="hidden shrink-0 whitespace-nowrap text-[11px] text-muted sm:block">
                            {record().at}
                          </Text>
                          <If when={record().outcome !== "unknown"}>
                            <View class="shrink-0 flex-row items-center gap-1">
                              <StatusGlyph
                                tone={partStatusLabel({
                                  status: record().outcome,
                                  exitCode: record().exitCode,
                                })}
                              />
                              <Text class="text-[11px] text-muted">{record().outcome}</Text>
                            </View>
                          </If>
                        </View>

                        <If when={recordOpen()}>
                          <View class="ml-[18px] mt-0.5 border-l border-rule pb-2 pl-3">
                            <Text class="mb-1 text-[11px] text-muted">{record().workRef}</Text>
                            <If when={record().parts.length === 0}>
                              <Text class="py-1.5 text-[12px] text-muted">No parts in this record.</Text>
                            </If>
                            <If when={record().parts.length > 0}>
                              <Each
                                of={record().parts}
                                key={(part, partIndex) => `${record().idx}-${partIndex}`}
                              >
                                {(part, partIndex) => {
                                  const partKey = () => `${record().idx}:${partIndex()}`;
                                  const defaultPartOpen = () =>
                                    part().kind === "message" && isProseCategory(part().category);
                                  const partOpen = () =>
                                    openParts()[partKey()] ?? defaultPartOpen();
                                  return (
                                    <View class="py-1.5">
                                      <View
                                        role="button"
                                        accessibilityLabel={`${partLabel(part().category)} ${part().target}`}
                                        accessibilityState={{ expanded: partOpen() }}
                                        onPress={() => togglePart(partKey(), defaultPartOpen())}
                                        class="flex-row flex-wrap items-center gap-2 active:opacity-90"
                                      >
                                        <Icon
                                          name="ChevronRight"
                                          size={12}
                                          tone="muted"
                                          class={cn(
                                            "transition-transform",
                                            partOpen() ? "rotate-90" : "",
                                          )}
                                        />
                                        <Icon
                                          name={partIcon(part().category)}
                                          size={13}
                                          tone={part().category === "error" ? "danger" : "muted"}
                                        />
                                        <Text class="text-[12px] font-medium text-ink">
                                          {partLabel(part().category)}
                                        </Text>
                                        <If when={part().kind !== "message"}>
                                          <Text class="min-w-0 truncate font-mono text-[11px] text-muted">
                                            {part().target}
                                          </Text>
                                        </If>
                                        <If when={part().title.length > 0}>
                                          <Text class="min-w-0 max-w-[45%] truncate text-[12px] text-muted">
                                            {part().title}
                                          </Text>
                                        </If>
                                        <Text class="ml-auto shrink-0 whitespace-nowrap text-[11px] text-muted">
                                          {part().at}
                                        </Text>
                                        <StatusGlyph tone={partStatusLabel(part())} />
                                      </View>
                                      <If when={partOpen()}>
                                        <PartContent part={part()} />
                                      </If>
                                    </View>
                                  );
                                }}
                              </Each>
                            </If>
                          </View>
                        </If>
                      </View>
                    );
                  }}
                </Each>
              </View>
            }
          >
            <Text class="py-6 text-center text-[13px] text-muted">
              No parts match this filter in the loaded records.
            </Text>
          </If>
        </View>
      }
    >
      <EmptyState
        icon="MessageSquare"
        title="No records yet"
        description="This session has no captured records."
        class="py-8"
      />
    </If>
  );
}

function SessionDetailView(props: {
  session: Session;
  attachments: SessionAttachment[];
  requestedId: string;
  variant: "pane" | "route";
}) {
  const tab = signal<"conversation" | "details">("conversation");
  const facts = computed(() => sessionFacts(props.session));
  const images = computed(() => imageAttachments(props.attachments));
  const statusState = computed(() => {
    const enrichment = cloudState();
    if (enrichment !== undefined) {
      return sessionCloudState(props.session.id, cloudStateIndex(enrichment));
    }
    return props.session.state;
  });

  // --- Shares ---------------------------------------------------------------
  const sharesResource = resource(
    () => `session-shares:${props.session.id}:${refreshVersion()}`,
    async () => fetchJson<{ capabilities: Capability[] }>("/api/shares"),
  );
  const capabilities = computed(() => sharesResource()?.capabilities ?? []);
  const relevantShares = computed(() =>
    relevantSessionShares(capabilities(), props.session),
  );
  const visibleShares = computed(() => relevantShares().slice(0, 3));
  const shareSummary = computed(() =>
    sessionRelevantSharesSummary({
      error: sharesResource.error() !== undefined,
      count: relevantShares().length,
    }),
  );
  const revokePending = signal<string | null>(null);

  async function revokeShare(capability: Capability) {
    if (capability.transport === "peer" || revokePending() !== null) return;
    revokePending.set(capability.id);
    try {
      await fetchJson<{ revoked: string }>("/api/shares", {
        method: "DELETE",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ id: capability.id }),
      });
      toast.success("Revoked");
      sharesResource.refetch();
    } catch (error) {
      toast.error(error instanceof Error && error.message ? error.message : "Revoke failed");
    } finally {
      revokePending.set(null);
    }
  }

  // --- Create share dialog --------------------------------------------------
  const createOpen = signal(false);
  const shareMode = signal<"hosted" | "device">("hosted");
  const recipient = signal("");
  const expiresIn = signal("7d");
  const includeAttachments = signal(true);
  const createPending = signal(false);
  const createError = signal<string | null>(null);

  const modeOptions = [
    { value: "hosted", title: "Web link (anyone with the URL)" },
    { value: "device", title: "Device share (registered device)" },
  ];
  const expiryOptions = SHARE_EXPIRY_OPTIONS.map((option) => ({
    value: option.value,
    title: option.label,
  }));
  const canCreate = () => shareMode() === "hosted" || recipient().trim().length > 0;

  function openCreateShare() {
    libraryFocusedRowId.set(null);
    recipient.set("");
    createError.set(null);
    createOpen.set(true);
  }

  function handleCreateOpenChange(open: boolean) {
    if (!open && createPending()) return;
    createOpen.set(open);
    if (!open) {
      recipient.set("");
      createError.set(null);
    }
  }

  async function submitCreateShare() {
    if (createPending() || !canCreate()) return;
    createPending.set(true);
    createError.set(null);
    try {
      const data = await fetchJson<{ capability_id?: string; url?: string | null }>(
        "/api/shares",
        {
          method: "POST",
          headers: { "content-type": "application/json" },
          body: JSON.stringify(
            sessionSharePayload({
              sessionId: props.session.id,
              mode: shareMode(),
              recipient: recipient(),
              expiresIn: expiresIn(),
              includeAttachments: includeAttachments(),
            }),
          ),
        },
      );
      if (data.url) {
        const copied = await copyText(data.url, "Read-only link copied");
        if (!copied) toast.success("Share created");
      } else {
        toast.success("Share created");
      }
      createOpen.set(false);
      recipient.set("");
      sharesResource.refetch();
    } catch (error) {
      const message = error instanceof Error && error.message ? error.message : "Create failed";
      createError.set(message);
      toast.error(message);
    } finally {
      createPending.set(false);
    }
  }

  // --- Local storage offload ------------------------------------------------
  const offloadOpen = signal(false);
  const offloadPending = signal(false);

  async function confirmOffload() {
    if (offloadPending()) return;
    offloadPending.set(true);
    try {
      const freed = await offloadLocalCopy(props.session);
      offloadOpen.set(false);
      if (librarySelectedId() === props.session.id) librarySelectedId.set(null);
      toast.success(offloadedNotice(freed));
      navigate({ name: "library" });
      refreshVersion.update((version) => version + 1);
    } catch (error) {
      offloadOpen.set(false);
      toast.error(errorTextOr(error, "Offload failed"));
    } finally {
      offloadPending.set(false);
    }
  }

  // --- Restore archived/trashed --------------------------------------------
  const restorePending = signal(false);

  async function confirmRestore() {
    if (restorePending()) return;
    restorePending.set(true);
    try {
      await restoreLibrarySession(props.session);
    } catch (error) {
      toast.error(errorTextOr(error, "Restore failed"));
    } finally {
      restorePending.set(false);
    }
  }

  // --- Record paging --------------------------------------------------------
  const records = signal<SessionRecord[]>([]);
  const totalRecords = signal(0);
  const recordOffset = signal(0);
  const recordsLoading = signal(false);
  const recordsError = signal<string | null>(null);
  let recordRequest = 0;

  async function loadRecordsFor(id: string, nextOffset: number, append: boolean) {
    const ref = splitSessionRef(id);
    const requestId = ++recordRequest;
    if (!ref) {
      recordsLoading.set(false);
      recordsError.set("A session id must have the form provider/sessionId");
      return;
    }
    recordsLoading.set(true);
    recordsError.set(null);
    try {
      const page = await getSessionRecordPage(
        ref.provider,
        ref.sessionId,
        nextOffset,
        RECORD_PAGE_SIZE,
      );
      if (requestId !== recordRequest) return;
      if (!page) {
        totalRecords.set(0);
        if (!append) records.set([]);
        recordOffset.set(0);
        recordsError.set("Session not found");
        return;
      }
      totalRecords.set(page.total);
      if (append) records.update((current) => [...current, ...page.records]);
      else records.set(page.records);
      recordOffset.set(nextOffset + page.records.length);
    } catch (error) {
      if (requestId !== recordRequest) return;
      recordsError.set(errorText(error) || "Could not load records");
    } finally {
      if (requestId === recordRequest) recordsLoading.set(false);
    }
  }

  effect(() => {
    const id = props.session.id;
    recordRequest += 1;
    const generation = recordRequest;
    queueMicrotask(() => {
      if (generation !== recordRequest) return;
      records.set([]);
      totalRecords.set(0);
      recordOffset.set(0);
      recordsError.set(null);
      recordsLoading.set(false);
      void loadRecordsFor(id, 0, false);
    });
    return () => {
      recordRequest += 1;
    };
  });

  const initialRecordsLoading = () => recordsLoading() && records().length === 0;
  const initialRecordsError = () => recordsError() !== null && records().length === 0;
  const showConversation = () => !initialRecordsLoading() && !initialRecordsError();

  function loadMoreRecords() {
    void loadRecordsFor(props.session.id, recordOffset(), true);
  }

  function retryRecords() {
    const append = records().length > 0;
    void loadRecordsFor(props.session.id, append ? recordOffset() : 0, append);
  }

  function renderConversationTab() {
    return (
      <View class="min-h-0 flex-1">
        <ScrollArea class="min-h-0 flex-1" contentClass="px-5 py-4">
          <View class="w-full max-w-[860px] gap-4">
            <If when={images().length > 0}>
              <ImagesSection images={images()} />
            </If>

            <If when={initialRecordsLoading()}>
              <View class="gap-2">
                <Skeleton class="h-16 w-full" />
                <Skeleton class="h-24 w-full" />
              </View>
            </If>

            <If when={initialRecordsError()}>
              <View class="flex-row items-center justify-between gap-3 rounded-md bg-surface px-3 py-2">
                <Text class="min-w-0 shrink text-[13px] text-muted">
                  {recordsError() ?? "Could not load records"}
                </Text>
                <Button size="sm" variant="outline" onPress={retryRecords}>
                  <Text class="text-[13px] font-medium">Retry</Text>
                </Button>
              </View>
            </If>

            <If when={showConversation()}>
              <View class="gap-3">
                <If when={recordsError() !== null && records().length > 0}>
                  <View class="flex-row items-center justify-between gap-3 rounded-md bg-surface px-3 py-2">
                    <Text class="min-w-0 shrink text-[13px] text-muted">
                      {recordsError() ?? ""}
                    </Text>
                    <Button size="sm" variant="outline" onPress={retryRecords}>
                      <Text class="text-[13px] font-medium">Retry</Text>
                    </Button>
                  </View>
                </If>
                <ConversationView records={records()} />
                <View class="flex-row items-center justify-between gap-3 border-t border-rule pt-3">
                  <Text class="text-[11px] tabular-nums text-muted">
                    {recordLoadFooter(records().length, totalRecords())}
                  </Text>
                  <If when={records().length < totalRecords()}>
                    <Button
                      size="sm"
                      variant="outline"
                      disabled={recordsLoading()}
                      onPress={loadMoreRecords}
                    >
                      <Text class="text-[13px] font-medium">
                        {recordsLoading() ? "Loading…" : "Load more"}
                      </Text>
                    </Button>
                  </If>
                </View>
              </View>
            </If>
          </View>
        </ScrollArea>
      </View>
    );
  }

  function renderDetailsTab() {
    return (
      <View class="min-h-0 flex-1">
        <ScrollArea class="min-h-0 flex-1" contentClass="px-5 py-4">
          <View class="w-full max-w-[680px] gap-5">
            <View class="gap-1">
              <Text class="text-[13px] font-semibold text-ink">Facts</Text>
              <FactsList facts={facts()} />
            </View>

            <View class="gap-2 border-t border-rule pt-4">
              <Text class="text-[13px] font-semibold text-ink">Provenance</Text>
              <View class="flex-row items-center gap-1.5">
                <Icon name="ShieldCheck" size={14} tone="verified" />
                <Text class="font-mono text-[11px] leading-5 text-muted">
                  managed / server-decrypted
                </Text>
              </View>
              <View class="mt-1 gap-2">
                <ProvenanceRow label="Session" value={decodeSessionId(props.requestedId)} />
                <ProvenanceRow label="Source path" value={props.session.sourcePath} />
                <ProvenanceRow
                  label="Revision"
                  value={
                    props.session.revision === null ? "—" : String(props.session.revision)
                  }
                />
                <If when={props.session.parentSessionId}>
                  {(parent) => (
                    <ProvenanceRow
                      label="Lineage"
                      value={`${props.session.relation ?? "child"} · ${parent()}`}
                    />
                  )}
                </If>
              </View>
              <If when={props.session.libraryState !== "active"}>
                <View class="mt-2 flex-row">
                  <Button
                    size="sm"
                    variant="outline"
                    disabled={restorePending()}
                    testID="session-restore"
                    onPress={() => {
                      void confirmRestore();
                    }}
                  >
                    <Icon name="Undo2" size={13} tone="ink" />
                    <Text class="text-[13px] font-medium">
                      {restorePending() ? "Restoring…" : "Restore session"}
                    </Text>
                  </Button>
                </View>
              </If>
            </View>

            <View class="gap-2 border-t border-rule pt-4">
              <View class="flex-row items-center justify-between gap-2">
                <View class="min-w-0 gap-0.5">
                  <Text class="text-[13px] font-semibold text-ink">Sharing</Text>
                  <Text class="text-[12px] leading-4 text-muted">
                    Scoped read-only links and device transfers for this session.
                  </Text>
                </View>
                <Button size="sm" variant="outline" onPress={openCreateShare}>
                  <Icon name="Plus" size={13} tone="ink" />
                  <Text class="text-[13px] font-medium">Create share</Text>
                </Button>
              </View>
              <Text class="text-[12px] text-muted">{shareSummary()}</Text>
              <If when={visibleShares().length > 0}>
                <View class="mt-1 border-t border-rule">
                  <Each of={visibleShares()} key={(capability) => capability.id}>
                    {(capability) => (
                      <View class="flex-row items-center justify-between gap-2 border-b border-rule py-2.5 last:border-b-0">
                        <View class="min-w-0 flex-1 gap-0.5">
                          <Text
                            class="truncate font-mono text-[11px] text-ink"
                            tooltip={tooltipBubble(capability().id)}
                          >
                            {capability().id}
                          </Text>
                          <Text
                            class="truncate text-[12px] text-muted"
                            tooltip={tooltipBubble(shareSubtitle(capability()))}
                          >
                            {shareSubtitle(capability())}
                          </Text>
                        </View>
                        <Button
                          size="sm"
                          variant="outline"
                          disabled={
                            capability().transport === "peer" || revokePending() !== null
                          }
                          onPress={() => {
                            void revokeShare(capability());
                          }}
                        >
                          <Text class="text-[13px] font-medium">
                            {sessionShareActionLabel(capability())}
                          </Text>
                        </Button>
                      </View>
                    )}
                  </Each>
                </View>
              </If>
            </View>

            <View class="gap-2 border-t border-rule pt-4">
              <Text class="text-[13px] font-semibold text-ink">Local storage</Text>
              <Text class="text-[12px] leading-5 text-muted">
                Remove this session from the local archive to free space. The native agent file and the encrypted cloud copy stay.
              </Text>
              <View class="flex-row">
                <Button
                  size="sm"
                  variant="danger-outline"
                  disabled={offloadPending()}
                  onPress={() => {
                    libraryFocusedRowId.set(null);
                    offloadOpen.set(true);
                  }}
                >
                  <Icon name="HardDriveDownload" size={13} tone="danger" />
                  <Text class="text-[13px] font-medium">Remove local copy</Text>
                </Button>
              </View>
            </View>
          </View>
        </ScrollArea>
      </View>
    );
  }

  const tabItems = [
    { value: "conversation", label: "Conversation" },
    { value: "details", label: "Details" },
  ];

  return (
    <>
      <View class="flex-1 min-h-0 min-w-0 flex-col bg-background">
        <View class="shrink-0 bg-background">
          <View
            class={cn(
              "flex-row items-start gap-3",
              props.variant === "pane" ? "px-4 pb-3 pt-4" : "px-5 pb-3 pt-4",
            )}
          >
            <View class="min-w-0 flex-1 gap-1">
              <Text
                role="header"
                accessibilityLevel={1}
                class="text-[17px] font-semibold leading-snug text-ink"
              >
                {props.session.title}
              </Text>
              <Text class="text-[12px] leading-5 text-muted">
                {sessionIdLine(props.session)}
              </Text>
            </View>
            <View class="shrink-0 flex-row items-center gap-2">
              <StatusStamp state={statusState()} />
              <Button
                variant="primary"
                size="sm"
                accessibilityLabel="Open session in Studio"
                onPress={() => navigate({ name: "studio", source: props.session.id })}
              >
                <Icon name="Clapperboard" size={13} tone="accent-ink" />
                <Text class="text-[13px] font-medium">Open Studio</Text>
              </Button>
            </View>
          </View>
          <Tabs
            items={tabItems}
            value={tab()}
            onChange={(value) => {
              libraryFocusedRowId.set(null);
              tab.set(value === "details" ? "details" : "conversation");
            }}
            accessibilityLabel="Session sections"
            class={props.variant === "pane" ? "px-2" : "px-3"}
          />
        </View>

        <If when={tab() === "conversation"} else={renderDetailsTab()}>
          {renderConversationTab()}
        </If>
      </View>

      <Modal
        open={createOpen()}
        title="Create share"
        description={`Scope: ${props.session.callNumber}. Links are read-only.`}
        onOpenChange={handleCreateOpenChange}
        footer={
          <View class="flex-row gap-2">
            <Button
              variant="outline"
              disabled={createPending()}
              onPress={() => handleCreateOpenChange(false)}
            >
              <Text class="text-[13px] font-medium">Cancel</Text>
            </Button>
            <Button
              variant="primary"
              disabled={!canCreate() || createPending()}
              busy={createPending()}
              onPress={() => {
                void submitCreateShare();
              }}
            >
              <Text class="text-[13px] font-medium">
                {createPending() ? "Creating…" : "Create"}
              </Text>
            </Button>
          </View>
        }
      >
        <View class="gap-3">
          <View class="gap-1.5">
            <Text class="text-[13px] font-medium text-ink">Access</Text>
            <Select
              value={shareMode()}
              options={modeOptions}
              onChange={(value) => shareMode.set(value === "device" ? "device" : "hosted")}
              accessibilityLabel="Access"
              class="w-full"
            />
          </View>
          <If when={shareMode() === "device"}>
            <View class="gap-1.5">
              <Text class="text-[13px] font-medium text-ink">Recipient</Text>
              <TextInput
                value={recipient()}
                onChange={recipient.set}
                placeholder="device name registered on the remote"
                accessibilityLabel="Recipient"
                testID="share-recipient"
              />
            </View>
          </If>
          <View class="gap-1.5">
            <Text class="text-[13px] font-medium text-ink">Link lifetime</Text>
            <Select
              value={expiresIn()}
              options={expiryOptions}
              onChange={(value) => expiresIn.set(value ?? "7d")}
              accessibilityLabel="Link lifetime"
              class="w-full"
            />
          </View>
          <View class="gap-1.5">
            <Text class="text-[13px] font-medium text-ink">Attachments</Text>
            <CheckRow
              checked={includeAttachments()}
              onChange={includeAttachments.set}
              label="Include images and attachments"
              testID="share-include-attachments"
            />
          </View>
          <Text class="text-[12px] leading-4 text-muted">
            {shareMode() === "hosted"
              ? "The link is served by sivtr and revocable from this page."
              : "The recipient device must already be registered on the cloud remote."}
          </Text>
          <If when={createError()}>
            {(message) => <Text class="text-[12px] text-danger">{message()}</Text>}
          </If>
        </View>
      </Modal>

      <ConfirmDialog
        open={offloadOpen()}
        onOpenChange={(open) => {
          if (!open && offloadPending()) return;
          offloadOpen.set(open);
        }}
        title="Remove local copy?"
        description="This removes the session from the local archive. The native agent file and the encrypted cloud copy stay."
        confirmLabel="Remove local copy"
        pendingLabel="Removing…"
        destructive
        pending={offloadPending()}
        onConfirm={() => {
          void confirmOffload();
        }}
      />
    </>
  );
}

/** Reusable reading pane used by the Library master-detail and the Session route. */
export function SessionReader(props: { id: string; variant: "pane" | "route" }) {
  const meta = resource(
    () => ({ id: props.id, variant: props.variant, version: refreshVersion() }),
    async (source) => {
      const session = await getSession(source.id);
      if (!session) {
        return {
          id: source.id,
          session: null as Session | null,
          attachments: [] as SessionAttachment[],
        };
      }
      const attachments = await getSessionAttachments(
        session.provider,
        nativeSessionId(session),
      );
      return { id: source.id, session, attachments };
    },
  );

  const current = computed(() => {
    const value = meta();
    return value && value.id === props.id ? value : undefined;
  });
  const metaError = computed(() => {
    if (current() !== undefined) return undefined;
    if (meta.error() === undefined) return undefined;
    if (meta.loading()) return undefined;
    return meta.error();
  });
  const metaLoading = () => current() === undefined && metaError() === undefined;
  const currentData = computed(() => {
    const value = current();
    if (!value || !value.session) return null;
    return { session: value.session, attachments: value.attachments, id: value.id };
  });
  const notFound = computed(() => current() !== undefined && current()?.session === null);

  return (
    <View
      class="flex-1 min-h-0 min-w-0 flex-col bg-background"
      testID={props.variant === "pane" ? "session-reader" : undefined}
    >
      <If when={metaLoading()}>
        <View class="gap-3 p-5">
          <Skeleton width={240} height={20} />
          <Skeleton class="h-16 w-full" />
          <Skeleton class="h-40 w-full" />
        </View>
      </If>

      <If when={metaError()}>
        {(error) => (
          <ErrorState
            title="Could not load this session"
            message={errorText(error())}
            onRetry={meta.refetch}
          />
        )}
      </If>

      <If when={notFound()}>
        <EmptyState
          icon="MessageSquare"
          title="Session not found"
          description={`No session matches ${props.id}.`}
          action={
            <Button
              size="sm"
              variant="outline"
              onPress={() => goBack({ name: "library" })}
            >
              <Text class="text-[13px] font-medium">Back to library</Text>
            </Button>
          }
        />
      </If>

      <If when={currentData()}>
        {(data) => (
          <SessionDetailView
            session={data().session}
            attachments={data().attachments}
            requestedId={data().id}
            variant={props.variant}
          />
        )}
      </If>
    </View>
  );
}

export function SessionScreen(props: { id: string }) {
  const wide = () => windowSize().width >= 900;
  return (
    <View class="flex-1 min-h-0 min-w-0 flex-col bg-background" testID="session-screen">
      <View class="h-12 shrink-0 flex-row items-center gap-2 border-b border-rule bg-background px-3">
        <Button
          variant="ghost"
          size="sm"
          accessibilityLabel="Back to library"
          testID="session-back"
          onPress={() => goBack({ name: "library" })}
        >
          <Icon name="ArrowLeft" size={14} tone="ink" />
          <Text class="text-[13px] font-medium">Back</Text>
        </Button>
        <If when={wide()}>
          <SidebarToggle />
        </If>
        <View class="flex-1" />
        <SyncStatus />
      </View>
      <SessionReader id={props.id} variant="route" />
    </View>
  );
}
