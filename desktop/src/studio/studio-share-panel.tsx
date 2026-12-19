import { computed, Scroll, signal, Text, View } from "nsh";
import { Clipboard } from "nsh";
import { revisionLabel, type StudioDisclosure } from "../lib/studio";
import {
  SHARE_EXPIRY_OPTIONS,
  buildShareSnapshotCommand,
  projectedShareRecords,
  shareConfirmationKey,
  shareExpiryLabel,
  type ShareExpiry,
  type SharePreviewRecord,
} from "../lib/studio-share";
import { formatBytes } from "../lib/utils";
import { Badge } from "../ui/badge";
import { Button } from "../ui/button";
import { Icon } from "../ui/icon";
import { Panel, PanelHeader } from "../ui/panel";
import { Select } from "../ui/select";
import { CheckBox, WarnNote } from "./studio-parts";

const DISCLOSURE_RECORD_LIMIT = 12;

export type StudioDisclosureState = {
  revision: string;
  result: StudioDisclosure;
};

export type StudioSharePanelProps = {
  draftRevision: string;
  disclosure: StudioDisclosureState | null;
  stale: boolean;
  includeAttachments: boolean;
  onIncludeAttachmentsChange: (value: boolean) => void;
  onPreview: () => void;
  busy: boolean;
};

function ShareRecordRow(props: { record: StudioDisclosure["records"][number]; detail: SharePreviewRecord | undefined }) {
  const open = signal(false);
  return (
    <View class="border-b border-rule py-2 last:border-b-0">
      <View
        class="gap-0.5 active:opacity-80"
        role="button"
        accessibilityLabel={`Review projected record ${props.record.title}`}
        accessibilityState={{ expanded: open() }}
        onPress={() => open.update((value) => !value)}
      >
        <View class="flex-row items-center gap-1.5">
          <Icon name={open() ? "ChevronDown" : "ChevronRight"} size={12} tone="muted" />
          <Text class="min-w-0 flex-1 shrink truncate text-xs text-ink">{props.record.title}</Text>
        </View>
        <Text class="truncate font-mono text-[11px] text-muted">
          {`${props.record.ref} · ${props.record.parts} part(s) · ${formatBytes(props.record.bytes)}`}
        </Text>
      </View>
      <If when={open()}>
        <View class="mt-2 gap-2 border-t border-rule/60 pt-2">
          <If
            when={(props.detail?.parts.length ?? 0) > 0}
            else={
              <Text class="text-[11px] text-muted">This record has no disclosable text parts.</Text>
            }
          >
            <Each of={props.detail?.parts ?? []} key={(part, index) => `${part.label}-${index}`}>
              {(part) => (
                <View class="gap-1">
                  <Text class="font-mono text-[10px] uppercase tracking-[0.08em] text-muted">
                    {part().label}
                  </Text>
                  <If when={part().input}>
                    <Scroll class="max-h-40 shrink-0 rounded-sm bg-surface" contentClass="p-2">
                      <Text class="font-mono text-[11px] leading-5 text-ink/85">
                        {part().input}
                      </Text>
                    </Scroll>
                  </If>
                  <If when={part().output}>
                    <Scroll class="max-h-40 shrink-0 rounded-sm bg-surface" contentClass="p-2">
                      <Text class="font-mono text-[11px] leading-5 text-ink/85">
                        {part().output}
                      </Text>
                    </Scroll>
                  </If>
                </View>
              )}
            </Each>
          </If>
        </View>
      </If>
    </View>
  );
}

export function StudioSharePanel(props: StudioSharePanelProps) {
  const expires = signal<ShareExpiry>("7d");
  const confirmedKey = signal<string | null>(null);
  const copiedKey = signal<string | null>(null);
  const copyError = signal<string | null>(null);

  const previewed = computed(() =>
    Boolean(
      props.disclosure
      && !props.stale
      && props.disclosure.revision === props.draftRevision
      && props.disclosure.result.include_attachments === props.includeAttachments,
    ),
  );
  const handoff = computed(() => {
    const current = props.disclosure;
    if (!current || !previewed()) return null;
    return {
      revision: current.revision,
      digest: current.result.digest,
      includeAttachments: current.result.include_attachments,
      expires: expires(),
    };
  });
  const confirmationKey = computed(() => {
    const current = handoff();
    return current ? shareConfirmationKey(current) : null;
  });
  const confirmed = computed(() => {
    const key = confirmationKey();
    return key !== null && confirmedKey() === key;
  });
  const command = computed(() => {
    const key = confirmationKey();
    const current = handoff();
    return key !== null && current ? buildShareSnapshotCommand(current) : null;
  });
  const copied = computed(() => {
    const key = confirmationKey();
    return key !== null && copiedKey() === key;
  });
  const projected = computed(() => projectedShareRecords(props.disclosure?.result ?? null));
  const previewRevision = computed(() => props.disclosure?.revision);
  const previewAttachments = computed(() => props.disclosure?.result.include_attachments ?? false);
  const expiryOptions = SHARE_EXPIRY_OPTIONS.map((option) => ({
    value: option.value,
    title: option.label,
  }));
  const reviewLabel = () => {
    const current = props.disclosure;
    if (!current) return "";
    return `I reviewed revision ${current.revision} and digest ${current.result.digest}, with ${
      previewAttachments() ? "attachment payloads included" : "attachments excluded"
    }, for a ${shareExpiryLabel(expires())} fixed snapshot.`;
  };

  function resetHandoff() {
    confirmedKey.set(null);
    copiedKey.set(null);
    copyError.set(null);
  }

  function changeExpiry(next: ShareExpiry) {
    expires.set(next);
    resetHandoff();
  }

  function changeAttachments(value: boolean) {
    props.onIncludeAttachmentsChange(value);
    resetHandoff();
  }

  function previewAgain() {
    props.onPreview();
    resetHandoff();
  }

  function changeConfirmation(checked: boolean) {
    const key = confirmationKey();
    confirmedKey.set(checked && key ? key : null);
    copiedKey.set(null);
    copyError.set(null);
  }

  async function copyCommand() {
    const text = command();
    const key = confirmationKey();
    if (!text || key === null) return;
    copyError.set(null);
    try {
      const result = await Clipboard.writeText(text);
      if (result === "failed") throw new Error("clipboard write failed");
      copiedKey.set(key);
    } catch {
      copyError.set("Clipboard unavailable; select the command and copy it manually.");
    }
  }

  return (
    <Panel accessibilityLabel="Share draft" testID="studio-share-panel">
      <PanelHeader
        icon="ShieldCheck"
        title="Share disclosure"
        actions={
          <View class="flex-row flex-wrap items-center gap-2">
            <Badge variant="warning" label="Preview only" />
            <Button size="sm" variant="outline" disabled={props.busy} onPress={previewAgain}>
              <Icon name="Eye" size={14} tone="ink" />
              <Text class="text-xs font-medium">Preview disclosure</Text>
            </Button>
          </View>
        }
      />
      <View class="gap-3 p-4">
        <Text class="text-xs leading-5 text-muted">
          {"Builds the redacted projection a fixed snapshot share would publish from this draft revision, with "}
          <Text class="font-mono">export:true</Text>
          {" so the projected records can be reviewed here. The digest identifies those exact bytes. No link is created and nothing is uploaded; publishing uses the trusted CLI handoff below, never a browser upload."}
        </Text>
        <View class="flex-row items-center gap-2">
          <CheckBox
            testID="share-include-attachments"
            checked={props.includeAttachments}
            label="Include attachment payloads (matches the default share policy)"
            onChange={changeAttachments}
          />
          <Text class="min-w-0 flex-1 text-[11px] leading-5 text-muted">
            Include attachment payloads (matches the default share policy)
          </Text>
        </View>
        <If when={props.stale}>
          <WarnNote>
            {`${props.disclosure && props.disclosure.revision !== props.draftRevision
              ? `This preview belongs to revision ${revisionLabel(props.disclosure.revision)}; the active draft has changed.`
              : "The attachment setting changed."} Preview again and confirm the new digest before publishing.`}
          </WarnNote>
        </If>
        <If
          when={props.disclosure}
          else={
            <View class="border-y border-rule px-3 py-6">
              <Text class="text-center text-xs text-muted">
                No disclosure preview yet. Previewing reads the local revision only.
              </Text>
            </View>
          }
        >
          {(current) => (
            <View class="gap-3">
              <View class="rounded-sm bg-surface px-3 py-2">
                <Text class="font-mono text-[10px] uppercase tracking-[0.08em] text-muted">
                  Preview digest
                </Text>
                <Text class="mt-0.5 font-mono text-[11px] text-ink">
                  {current().result.digest}
                </Text>
              </View>
              <View class="grid grid-cols-2 gap-x-3 gap-y-1.5 sm:grid-cols-3">
                <View class="min-w-0 gap-0.5">
                  <Text class="text-[11px] leading-5 text-muted">revision</Text>
                  <Text class="font-mono text-[11px] leading-5 text-ink">{current().revision}</Text>
                </View>
                <View class="min-w-0 gap-0.5">
                  <Text class="text-[11px] leading-5 text-muted">scope</Text>
                  <Text class="font-mono text-[11px] leading-5 text-ink">
                    {current().result.scope}
                  </Text>
                </View>
                <View class="min-w-0 gap-0.5">
                  <Text class="text-[11px] leading-5 text-muted">records</Text>
                  <Text class="font-mono text-[11px] leading-5 text-ink">{String(current().result.record_count)}</Text>
                </View>
                <View class="min-w-0 gap-0.5">
                  <Text class="text-[11px] leading-5 text-muted">attachments</Text>
                  <Text class="font-mono text-[11px] leading-5 text-ink">
                    {`${current().result.attachment_count} · ${formatBytes(current().result.attachment_bytes)}`}
                  </Text>
                </View>
                <View class="min-w-0 gap-0.5">
                  <Text class="text-[11px] leading-5 text-muted">record bytes</Text>
                  <Text class="font-mono text-[11px] leading-5 text-ink">
                    {formatBytes(current().result.record_bytes)}
                  </Text>
                </View>
                <View class="min-w-0 gap-0.5">
                  <Text class="text-[11px] leading-5 text-muted">redactions</Text>
                  <Text class="font-mono text-[11px] leading-5 text-ink">{String(current().result.redactions)}</Text>
                </View>
                <View class="min-w-0 gap-0.5">
                  <Text class="text-[11px] leading-5 text-muted">attachments included</Text>
                  <Text class="font-mono text-[11px] leading-5 text-ink">
                    {current().result.include_attachments ? "yes" : "no"}
                  </Text>
                </View>
              </View>
              <If when={current().result.warnings.length > 0}>
                <WarnNote>{`Warnings: ${current().result.warnings.join(", ")}`}</WarnNote>
              </If>
              <View class="gap-2 border-t border-rule pt-3">
                <Text class="text-[13px] font-semibold text-ink">Projected records and content</Text>
                <If
                  when={current().result.records.length > 0}
                  else={<Text class="text-xs text-muted">The projection has no records.</Text>}
                >
                  <View class="border-y border-rule">
                    <Each
                      of={current().result.records.slice(0, DISCLOSURE_RECORD_LIMIT)}
                      key={(record, index) => `${record.ref}-${index}`}
                    >
                      {(record, index) => (
                        <ShareRecordRow record={record()} detail={projected()[index()]} />
                      )}
                    </Each>
                  </View>
                </If>
                <If when={current().result.records.length > DISCLOSURE_RECORD_LIMIT}>
                  <Text class="text-[11px] text-muted">
                    {`Showing ${DISCLOSURE_RECORD_LIMIT} of ${current().result.records.length} projected records.`}
                  </Text>
                </If>
              </View>
              <If
                when={current().result.attachments.length > 0}
                else={
                  <Text class="text-[11px] leading-5 text-muted">
                    No attachment references are part of this projection. Excluded attachment payloads and metadata are
                    absent from the published bytes.
                  </Text>
                }
              >
                <View class="gap-2 border-t border-rule pt-3">
                  <Text class="text-[13px] font-semibold text-ink">Attachments</Text>
                  <View class="border-y border-rule">
                    <Each
                      of={current().result.attachments.slice(0, DISCLOSURE_RECORD_LIMIT)}
                      key={(attachment, index) => `${attachment.hash}-${index}`}
                    >
                      {(attachment) => (
                        <View class="border-b border-rule py-2 last:border-b-0">
                          <Text class="truncate text-xs text-ink">
                            {attachment().name || attachment().hash}
                          </Text>
                          <Text class="truncate font-mono text-[11px] text-muted">
                            {`${attachment().media_type} · ${formatBytes(attachment().bytes)} · ${attachment().included ? "included" : "reference only"}`}
                          </Text>
                        </View>
                      )}
                    </Each>
                  </View>
                  <If when={current().result.attachments.length > DISCLOSURE_RECORD_LIMIT}>
                    <Text class="text-[11px] text-muted">
                      {`Showing ${DISCLOSURE_RECORD_LIMIT} of ${current().result.attachments.length} attachments.`}
                    </Text>
                  </If>
                </View>
              </If>

              <View class="gap-3 border-t border-rule pt-4">
                <View class="flex-row flex-wrap items-center gap-2">
                  <Icon name="Terminal" size={14} tone="muted" />
                  <Text class="text-sm font-semibold text-ink">Publish fixed snapshot</Text>
                  <Badge label="Trusted CLI handoff" />
                </View>
                <Text class="text-[11px] leading-5 text-muted">
                  This page cannot upload or create a link. Confirm the exact target revision, digest, attachment
                  choice, and lifetime to get a CLI command bound to this preview. Keep preview and real send
                  separate: running that command in your terminal is the publish action.
                </Text>
                <View class="flex-row items-center gap-2">
                  <Text class="text-[11px] leading-5 text-muted">Lifetime</Text>
                  <Select
                    accessibilityLabel="Share lifetime"
                    value={expires()}
                    options={expiryOptions}
                    onChange={(value) => {
                      if (value) changeExpiry(value as ShareExpiry);
                    }}
                    class="w-40"
                  />
                </View>
                <View class="flex-row items-start gap-2">
                  <CheckBox
                    testID="share-confirm-checkbox"
                    checked={confirmed()}
                    disabled={confirmationKey() === null}
                    label={reviewLabel()}
                    onChange={changeConfirmation}
                    class="mt-0.5"
                  />
                  <Text class="min-w-0 flex-1 text-xs leading-5 text-ink">
                    {"I reviewed revision "}
                    <Text class="font-mono text-[11px]">{current().revision}</Text>
                    {" and digest "}
                    <Text class="font-mono text-[11px]">{current().result.digest}</Text>
                    {", with "}
                    {previewAttachments() ? "attachment payloads included" : "attachments excluded"}
                    {", for a "}
                    {`${shareExpiryLabel(expires())} fixed snapshot.`}
                  </Text>
                </View>
                <If
                  when={confirmationKey() === null}
                  else={
                    <If
                      when={confirmed() && command() !== null}
                      else={
                        <View class="rounded-sm bg-surface px-2.5 py-1.5">
                          <Text class="text-[11px] leading-5 text-muted">
                            Confirm the exact revision and digest above to reveal the publish command. Nothing is sent
                            from this page.
                          </Text>
                        </View>
                      }
                    >
                      <View class="gap-2">
                        <View class="rounded-sm bg-surface px-3 py-2">
                          <Text class="font-mono text-[10px] uppercase tracking-[0.08em] text-muted">
                            Run in a trusted terminal
                          </Text>
                          <Text class="mt-1 font-mono text-[11px] leading-5 text-ink">
                            {command() ?? ""}
                          </Text>
                        </View>
                        <View class="flex-row flex-wrap items-center gap-2">
                          <Button
                            size="sm"
                            variant="outline"
                            onPress={() => {
                              void copyCommand();
                            }}
                          >
                            <Icon name={copied() ? "Check" : "Copy"} size={14} tone="ink" />
                            <Text class="text-xs font-medium">
                              {copied() ? "Copied command" : "Copy command"}
                            </Text>
                          </Button>
                          <Text class="text-[11px] leading-5 text-muted">Not sent by this page.</Text>
                        </View>
                        <If when={copyError()}>
                          <Text class="text-[11px] leading-5 text-danger" role="alert">
                            {copyError()}
                          </Text>
                        </If>
                        <Text class="text-[11px] leading-5 text-muted">
                          {"The command re-checks this preview digest before uploading. The link is fixed to this snapshot; revoke it with "}
                          <Text class="font-mono">{"sivtr share revoke <id>"}</Text>
                          {" and inspect local records plus server-observed page views with "}
                          <Text class="font-mono">{"sivtr share audit <id>"}</Text>
                          {"."}
                        </Text>
                      </View>
                    </If>
                  }
                >
                  <WarnNote>
                    {previewed()
                      ? "The preview digest is incomplete; run the preview again."
                      : `Preview revision ${revisionLabel(previewRevision())} with the current attachment setting before publishing.`}
                  </WarnNote>
                </If>
              </View>

              <Text class="text-[11px] leading-5 text-muted">
                Preview details are kept in this page only. No share record, link, or upload exists yet.
              </Text>
            </View>
          )}
        </If>
      </View>
    </Panel>
  );
}
