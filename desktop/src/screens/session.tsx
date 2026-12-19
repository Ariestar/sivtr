import { computed, effect, Image, resource, signal, Text, View } from "nsh";
import { cloudState, refreshVersion } from "../app/cloud-state";
import { goBack, navigate } from "../app/router";
import { copyText } from "../console/clipboard";
import { CheckRow, tooltipBubble } from "../console/controls";
import { errorText } from "../console/common";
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
import type { Capability, PartCategory, Session, SessionRecord } from "../lib/types";
import { cn, fetchJson } from "../lib/utils";
import { Button, IconButton } from "../ui/button";
import { ConfirmDialog, Modal } from "../ui/dialog";
import { EmptyState, ErrorState, Skeleton } from "../ui/empty-state";
import { Icon, type IconName } from "../ui/icon";
import { TextInput } from "../ui/input";
import { Panel, PanelHeader } from "../ui/panel";
import { PageScroll, ScrollArea } from "../ui/scroll";
import { Select } from "../ui/select";
import { StatusStamp } from "../ui/status-stamp";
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
    <View class="grid grid-cols-[76px_minmax(0,1fr)] items-start gap-2">
      <Text class="font-mono text-[10px] uppercase leading-5 tracking-[0.06em] text-muted">
        {props.label}
      </Text>
      <Text class="min-w-0 font-mono text-[11px] leading-5 text-ink">{props.value}</Text>
    </View>
  );
}

function FactsStrip(props: { facts: SessionFact[] }) {
  return (
    <View
      class="grid grid-cols-2 border-b border-rule sm:grid-cols-3 lg:grid-cols-4"
      accessibilityLabel="Session metadata"
    >
      <Each of={props.facts} key={(fact) => fact.label}>
        {(fact) => (
          <View class="min-w-0 border-b border-r border-rule/70 bg-card px-4 py-2.5">
            <Text class="truncate font-mono text-[10px] uppercase leading-4 tracking-[0.06em] text-muted">
              {fact().label}
            </Text>
            <Text
              class="mt-1 truncate font-mono text-[11px] leading-5 text-ink"
              tooltip={tooltipBubble(fact().title ?? fact().value)}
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
    <View class="border-b border-rule p-4">
      <View class="mb-2.5 flex-row items-center gap-2">
        <Icon name="Image" size={14} tone="muted" />
        <Text class="text-[13px] font-semibold text-ink">Images</Text>
        <Text class="font-mono text-[11px] tabular-nums text-muted">{props.images.length}</Text>
      </View>
      <View class="grid grid-cols-2 gap-2 sm:grid-cols-3">
        <Each
          of={props.images}
          key={(image, index) => `${image.at ?? ""}-${index}`}
        >
          {(image, index) => (
            <Image
              src={image().dataUrl}
              accessibilityLabel={image().name ?? `Session image ${index() + 1}`}
              class="h-40 w-full rounded-sm border border-rule bg-surface object-contain"
            />
          )}
        </Each>
      </View>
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

  function togglePart(key: string) {
    openParts.update((current) => ({ ...current, [key]: !current[key] }));
  }

  return (
    <If
      when={props.records.length === 0}
      else={
        <View>
          <View class="flex-row flex-wrap items-center gap-1 border-b border-rule pb-2">
            <Each of={filters()} key={(option) => option.key}>
              {(option) => (
                <View
                  role="button"
                  accessibilityLabel={`${option().label} filter`}
                  accessibilityState={{ pressed: activeFilter() === option().key }}
                  onPress={() => filter.set(option().key)}
                  class={cn(
                    "h-6 flex-row items-center gap-1 rounded-sm border px-2 active:opacity-80",
                    activeFilter() === option().key
                      ? "border-ink bg-ink text-paper"
                      : "border-rule bg-transparent text-muted",
                  )}
                >
                  <Text class="text-[10px]">{option().label}</Text>
                  <Text class="font-mono text-[10px] tabular-nums">{option().count}</Text>
                </View>
              )}
            </Each>
            <Text class="ml-auto font-mono text-[10px] tabular-nums text-muted">
              {`${filtered().visibleParts} / ${filtered().total} parts`}
            </Text>
          </View>

          <If
            when={filtered().records.length === 0}
            else={
              <Each
                of={filtered().records}
                key={(record) => `${record.idx}-${record.workRef}`}
              >
                {(record, recordIndex) => {
                  const recordKey = () => `${record().idx}-${record().workRef}`;
                  const recordOpen = () =>
                    openRecords()[recordKey()] ?? recordIndex() === 0;
                  return (
                    <View class="border-b border-rule/70 py-2 last:border-b-0">
                      <View
                        role="button"
                        accessibilityLabel={`Record ${record().idx + 1} ${record().title}`}
                        accessibilityState={{ expanded: recordOpen() }}
                        onPress={() => toggleRecord(recordKey(), recordIndex() === 0)}
                        class="flex-row items-start gap-2 active:opacity-90"
                      >
                        <Icon
                          name="ChevronRight"
                          size={12}
                          tone="muted"
                          class={cn("mt-0.5 transition-transform", recordOpen() ? "rotate-90" : "")}
                        />
                        <Text class="w-[28px] shrink-0 pt-0.5 font-mono text-[10px] text-muted">
                          {`#${record().idx + 1}`}
                        </Text>
                        <View class="min-w-0 flex-1">
                          <Text class="text-[13px] font-medium leading-5 text-ink">
                            {record().title}
                          </Text>
                          <Text class="mt-0.5 font-mono text-[10px] leading-4 text-muted">
                            {record().workRef}
                          </Text>
                        </View>
                        <Text class="hidden shrink-0 whitespace-nowrap font-mono text-[10px] text-muted sm:block">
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
                            <Text class="font-mono text-[10px] text-muted">
                              {record().outcome}
                            </Text>
                          </View>
                        </If>
                      </View>

                      <If when={recordOpen()}>
                        <View class="ml-5 mt-1 border-l border-rule pl-3">
                          <If
                            when={record().parts.length === 0}
                            else={
                              <Each
                                of={record().parts}
                                key={(part, partIndex) => `${record().idx}-${partIndex}`}
                              >
                                {(part, partIndex) => {
                                  const partKey = () => `${record().idx}:${partIndex()}`;
                                  const partOpen = () => openParts()[partKey()] === true;
                                  return (
                                    <View class="border-b border-rule/50 py-1.5 last:border-b-0">
                                      <View
                                        role="button"
                                        accessibilityLabel={`${partLabel(part().category)} ${part().target}`}
                                        accessibilityState={{ expanded: partOpen() }}
                                        onPress={() => togglePart(partKey())}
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
                                          size={12}
                                          tone={part().category === "error" ? "danger" : "muted"}
                                        />
                                        <Text class="text-[10px] font-medium text-ink">
                                          {partLabel(part().category)}
                                        </Text>
                                        <Text class="min-w-0 font-mono text-[10px] text-muted">
                                          {part().target}
                                        </Text>
                                        <If when={part().title.length > 0}>
                                          <Text class="min-w-0 max-w-[45%] truncate text-[10px] text-muted">
                                            {part().title}
                                          </Text>
                                        </If>
                                        <Text class="ml-auto shrink-0 whitespace-nowrap font-mono text-[10px] text-muted">
                                          {part().at}
                                        </Text>
                                        <StatusGlyph tone={partStatusLabel(part())} />
                                      </View>
                                      <If when={partOpen()}>
                                        <View class="mt-1.5 gap-1.5">
                                          <If when={part().input.length > 0}>
                                            <ScrollArea
                                              class="max-h-[360px] rounded-sm bg-surface"
                                              contentClass="p-2"
                                            >
                                              <Text class="select-text font-mono text-[10px] leading-relaxed text-ink/80">
                                                {part().input}
                                              </Text>
                                            </ScrollArea>
                                          </If>
                                          <If when={part().output.length > 0}>
                                            <ScrollArea
                                              class="max-h-[360px] rounded-sm border border-rule bg-card"
                                              contentClass="p-2"
                                            >
                                              <Text class="select-text font-mono text-[10px] leading-relaxed text-ink/80">
                                                {part().output}
                                              </Text>
                                            </ScrollArea>
                                          </If>
                                        </View>
                                      </If>
                                    </View>
                                  );
                                }}
                              </Each>
                            }
                          >
                            <Text class="py-1.5 text-[10px] text-muted">No parts in this record.</Text>
                          </If>
                        </View>
                      </If>
                    </View>
                  );
                }}
              </Each>
            }
          >
            <Text class="py-6 text-center text-xs text-muted">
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

function SessionDetail(props: {
  session: Session;
  attachments: SessionAttachment[];
  requestedId: string;
}) {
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
  const canCreate = () =>
    shareMode() === "hosted" || recipient().trim().length > 0;

  function openCreateShare() {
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
      const data = await fetchJson<{ output?: { offloaded?: { size_bytes?: number } } }>(
        "/api/session/offload",
        {
          method: "POST",
          headers: { "content-type": "application/json" },
          body: JSON.stringify({
            provider: props.session.provider,
            sessionId: nativeSessionId(props.session),
          }),
        },
      );
      const freed = data.output?.offloaded?.size_bytes ?? 0;
      offloadOpen.set(false);
      toast.success(offloadedNotice(freed));
      refreshVersion.update((version) => version + 1);
      navigate({ name: "library" });
    } catch (error) {
      offloadOpen.set(false);
      toast.error(error instanceof Error && error.message ? error.message : "Offload failed");
    } finally {
      offloadPending.set(false);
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

  return (
    <>
      <View class="grid grid-cols-1 gap-4 xl:grid-cols-[minmax(0,1fr)_360px]">
        <Panel class="min-w-0">
          <View class="flex-row flex-wrap items-start justify-between gap-3 border-b border-rule px-4 py-3">
            <View class="min-w-0 flex-row items-start gap-2">
              <IconButton
                icon="ArrowLeft"
                label="Back to library"
                variant="ghost"
                class="-ml-1.5 h-8 w-8 shrink-0"
                onPress={() => goBack({ name: "library" })}
              />
              <View class="min-w-0">
                <Text
                  role="header"
                  accessibilityLevel={1}
                  class="text-lg font-semibold leading-snug text-ink"
                >
                  {props.session.title}
                </Text>
                <Text class="mt-1 font-mono text-[11px] leading-5 text-muted">
                  {sessionIdLine(props.session)}
                </Text>
              </View>
            </View>
            <View class="shrink-0 flex-row items-center gap-2">
              <StatusStamp state={statusState()} />
              <Button
                variant="primary"
                accessibilityLabel="Open session in Studio"
                onPress={() => navigate({ name: "studio", source: props.session.id })}
              >
                <Icon name="Clapperboard" size={14} tone="accent-ink" />
                <Text class="text-xs font-medium">Open Studio</Text>
              </Button>
            </View>
          </View>

          <FactsStrip facts={facts()} />

          <If when={images().length > 0}>
            <ImagesSection images={images()} />
          </If>

          <View class="p-4">
            <View class="mb-2.5 flex-row items-center gap-2">
              <Icon name="MessageSquare" size={14} tone="muted" />
              <Text class="text-[13px] font-semibold text-ink">Conversation</Text>
            </View>

            <If when={initialRecordsLoading()}>
              <View class="gap-2">
                <Skeleton class="h-16 w-full" />
                <Skeleton class="h-16 w-full" />
              </View>
            </If>

            <If when={initialRecordsError()}>
              <View class="flex-row items-center justify-between gap-3 rounded-sm bg-surface px-3 py-2">
                <Text class="min-w-0 shrink text-xs text-muted">
                  {recordsError() ?? "Could not load records"}
                </Text>
                <Button size="sm" variant="outline" onPress={retryRecords}>
                  <Text class="text-xs font-medium">Retry</Text>
                </Button>
              </View>
            </If>

            <If when={showConversation()}>
              <View>
                <If when={recordsError() !== null && records().length > 0}>
                  <View class="mb-2 flex-row items-center justify-between gap-3 rounded-sm bg-surface px-3 py-2">
                    <Text class="min-w-0 shrink text-xs text-muted">
                      {recordsError() ?? ""}
                    </Text>
                    <Button size="sm" variant="outline" onPress={retryRecords}>
                      <Text class="text-xs font-medium">Retry</Text>
                    </Button>
                  </View>
                </If>
                <ConversationView records={records()} />
                <View class="mt-3 flex-row items-center justify-between gap-3 border-t border-rule pt-3">
                  <Text class="font-mono text-[11px] tabular-nums text-muted">
                    {recordLoadFooter(records().length, totalRecords())}
                  </Text>
                  <If when={records().length < totalRecords()}>
                    <Button
                      size="sm"
                      variant="outline"
                      disabled={recordsLoading()}
                      onPress={loadMoreRecords}
                    >
                      <Text class="text-xs font-medium">
                        {recordsLoading() ? "Loading…" : "Load more"}
                      </Text>
                    </Button>
                  </If>
                </View>
              </View>
            </If>
          </View>
        </Panel>

        <View class="min-w-0">
          <Panel>
            <PanelHeader icon="Info" title="Details" />
            <View>
              <View class="border-b border-rule px-4 py-4">
                <Text class="text-[13px] font-semibold text-ink">Provenance</Text>
                <View class="mt-1.5 flex-row items-start gap-1.5">
                  <Icon name="ShieldCheck" size={14} tone="verified" class="mt-0.5" />
                  <Text class="font-mono text-[11px] leading-5 text-muted">
                    managed / server-decrypted
                  </Text>
                </View>
                <View class="mt-3 gap-2.5">
                  <ProvenanceRow
                    label="session"
                    value={decodeSessionId(props.requestedId)}
                  />
                  <ProvenanceRow label="source path" value={props.session.sourcePath} />
                  <ProvenanceRow
                    label="revision"
                    value={
                      props.session.revision === null ? "—" : String(props.session.revision)
                    }
                  />
                  <If when={props.session.parentSessionId}>
                    {(parent) => (
                      <ProvenanceRow
                        label="lineage"
                        value={`${props.session.relation ?? "child"} · ${parent()}`}
                      />
                    )}
                  </If>
                </View>
              </View>

              <View class="border-b border-rule px-4 py-4">
                <Text class="text-[13px] font-semibold text-ink">Sharing</Text>
                <Text class="mt-0.5 text-[11px] leading-4 text-muted">
                  Scoped read-only links and device transfers for this session.
                </Text>
                <View class="mt-3">
                  <View class="flex-row flex-wrap items-center justify-between gap-2">
                    <Text class="text-[11px] text-muted">{shareSummary()}</Text>
                    <Button size="sm" variant="outline" onPress={openCreateShare}>
                      <Icon name="Plus" size={14} tone="ink" />
                      <Text class="text-xs font-medium">Create share</Text>
                    </Button>
                  </View>
                  <If when={visibleShares().length > 0}>
                    <View class="mt-2 border-t border-rule">
                      <Each of={visibleShares()} key={(capability) => capability.id}>
                        {(capability) => (
                          <View class="flex-row items-center justify-between gap-2 border-b border-rule py-2.5 last:border-b-0">
                            <View class="min-w-0 flex-1">
                              <Text
                                class="truncate font-mono text-[11px] text-ink"
                                tooltip={tooltipBubble(capability().id)}
                              >
                                {capability().id}
                              </Text>
                              <Text
                                class="mt-0.5 truncate text-[11px] text-muted"
                                tooltip={tooltipBubble(shareSubtitle(capability()))}
                              >
                                {shareSubtitle(capability())}
                              </Text>
                            </View>
                            <Button
                              size="sm"
                              variant="outline"
                              disabled={
                                capability().transport === "peer" ||
                                revokePending() !== null
                              }
                              onPress={() => {
                                void revokeShare(capability());
                              }}
                            >
                              <Text class="text-xs font-medium">
                                {sessionShareActionLabel(capability())}
                              </Text>
                            </Button>
                          </View>
                        )}
                      </Each>
                    </View>
                  </If>
                </View>
              </View>

              <View class="px-4 py-4">
                <Text class="text-[13px] font-semibold text-ink">Local storage</Text>
                <View class="mt-2">
                  <Text class="text-xs leading-5 text-muted">
                    Remove this session from the local archive to free space. The native agent file and the encrypted cloud copy stay.
                  </Text>
                  <View class="mt-3 flex-row">
                    <Button
                      size="sm"
                      variant="danger-outline"
                      disabled={offloadPending()}
                      onPress={() => offloadOpen.set(true)}
                    >
                      <Icon name="HardDriveDownload" size={14} tone="danger" />
                      <Text class="text-xs font-medium">Remove local copy</Text>
                    </Button>
                  </View>
                </View>
              </View>
            </View>
          </Panel>
        </View>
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
              <Text class="text-xs font-medium">Cancel</Text>
            </Button>
            <Button
              variant="primary"
              disabled={!canCreate() || createPending()}
              busy={createPending()}
              onPress={() => {
                void submitCreateShare();
              }}
            >
              <Text class="text-xs font-medium">
                {createPending() ? "Creating…" : "Create"}
              </Text>
            </Button>
          </View>
        }
      >
        <View class="gap-3">
          <View class="gap-1.5">
            <Text class="text-xs font-medium text-ink">Access</Text>
            <Select
              value={shareMode()}
              options={modeOptions}
              onChange={(value) =>
                shareMode.set(value === "device" ? "device" : "hosted")
              }
              accessibilityLabel="Access"
              class="w-full"
            />
          </View>
          <If when={shareMode() === "device"}>
            <View class="gap-1.5">
              <Text class="text-xs font-medium text-ink">Recipient</Text>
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
            <Text class="text-xs font-medium text-ink">Link lifetime</Text>
            <Select
              value={expiresIn()}
              options={expiryOptions}
              onChange={(value) => expiresIn.set(value ?? "7d")}
              accessibilityLabel="Link lifetime"
              class="w-full"
            />
          </View>
          <View class="gap-1.5">
            <Text class="text-xs font-medium text-ink">Attachments</Text>
            <CheckRow
              checked={includeAttachments()}
              onChange={includeAttachments.set}
              label="Include images and attachments"
              testID="share-include-attachments"
            />
          </View>
          <Text class="text-[11px] leading-4 text-muted">
            {shareMode() === "hosted"
              ? "The link is served by sivtr and revocable from this page."
              : "The recipient device must already be registered on the cloud remote."}
          </Text>
          <If when={createError()}>
            {(message) => (
              <Text class="text-[11px] text-danger">{message()}</Text>
            )}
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

export function SessionScreen(props: { id: string }) {
  const meta = resource(
    () => ({ id: props.id, version: refreshVersion() }),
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
    <PageScroll testID="session-screen">
      <View class="mx-auto w-full max-w-[1500px] gap-4">
        <If when={metaLoading()}>
          <Panel>
            <View class="gap-3 p-4">
              <Skeleton width={240} height={20} />
              <Skeleton class="h-16 w-full" />
              <Skeleton class="h-40 w-full" />
            </View>
          </Panel>
        </If>

        <If when={metaError()}>
          {(error) => (
            <Panel>
              <ErrorState
                title="Could not load this session"
                message={errorText(error())}
                onRetry={meta.refetch}
              />
            </Panel>
          )}
        </If>

        <If when={notFound()}>
          <Panel>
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
                  <Text class="text-xs font-medium">Back to library</Text>
                </Button>
              }
            />
          </Panel>
        </If>

        <If when={currentData()}>
          {(data) => (
            <SessionDetail
              session={data().session}
              attachments={data().attachments}
              requestedId={data().id}
            />
          )}
        </If>
      </View>
    </PageScroll>
  );
}
