import { Scroll, Text, View } from "nsh";
import { revisionLabel } from "../lib/studio";
import type { StudioClipboardEntry } from "../lib/studio-editor";
import { Button } from "../ui/button";
import { TextInput } from "../ui/input";
import { Icon } from "../ui/icon";
import { Disclosure, Tip } from "./studio-parts";

export type StudioClipboardBarProps = {
  entries: StudioClipboardEntry[];
  draftLabel: string;
  draftItemCount: number;
  pasteAt: number;
  busy: boolean;
  onPasteAtChange: (value: number) => void;
  onPaste: () => void;
  onClear: () => void;
};

const MEMORY_ONLY_COPY =
  "Lives in this page's memory only. References keep their original source, revision, index, kind, and record reference; nothing is written to the system clipboard, local storage, or disk.";

export function StudioClipboardBar(props: StudioClipboardBarProps) {
  const maxPosition = () => props.draftItemCount + 1;
  return (
    <View
      class="shrink-0 border-t border-rule bg-surface/30"
      accessibilityLabel="Internal clipboard"
      testID="studio-clipboard-bar"
    >
      <View class="flex-row flex-wrap items-center gap-2 px-3 py-1.5">
        <Icon name="ClipboardPaste" size={13} tone="muted" />
        <Text class="shrink-0 text-[12px] font-medium text-ink">Internal clipboard</Text>
        <Text class="shrink-0 font-mono text-[11px] tabular-nums text-muted">
          {`${props.entries.length} item reference(s)`}
        </Text>
        <If
          when={props.entries.length > 0}
          else={
            <Text class="min-w-0 flex-1 shrink truncate text-[11px] leading-4 text-muted">
              Empty. Select items in the draft or a session pane and choose Copy (or Cut) to stage references here.
            </Text>
          }
        >
          <View class="flex-row items-center gap-1.5">
            <Text class="text-[11px] text-muted">Insert at</Text>
            <TextInput
              value={String(props.pasteAt)}
              onChange={(value) => {
                const next = Number(value);
                if (Number.isSafeInteger(next)) props.onPasteAtChange(next);
              }}
              accessibilityLabel="Paste insertion position"
              maxLength={7}
              class="h-6 w-14 font-mono text-[11px]"
            />
            <Text class="font-mono text-[11px] text-muted">
              {`1–${maxPosition()}`}
            </Text>
            <Tip text="Insert the clipboard references into the active draft using local edit and compose only">
              <Button
                size="sm"
                variant="primary"
                class="h-6"
                disabled={
                  props.busy
                  || props.entries.length === 0
                  || props.pasteAt < 1
                  || props.pasteAt > maxPosition()
                }
                onPress={props.onPaste}
              >
                <Icon name="ClipboardPaste" size={12} tone="accent-ink" />
                <Text class="text-[12px] font-medium">
                  {`Paste ${props.entries.length} into ${props.draftLabel} draft`}
                </Text>
              </Button>
            </Tip>
            <Button
              size="sm"
              variant="ghost"
              class="h-6"
              disabled={props.busy}
              onPress={props.onClear}
            >
              <Icon name="Trash2" size={12} tone="muted" />
              <Text class="text-[12px] font-medium">Clear</Text>
            </Button>
          </View>
        </If>
      </View>
      <If when={props.entries.length > 0}>
        <Disclosure
          label="Internal clipboard references"
          header={
            <Text class="text-[11px] leading-4 text-muted">
              {`${MEMORY_ONLY_COPY} Show references.`}
            </Text>
          }
          class="border-t border-rule/60 px-3 py-1.5"
          contentClass="mt-1"
        >
          <Scroll class="max-h-28 shrink-0 border-t border-rule" contentClass="grow">
            <Each of={props.entries} key={(entry, index) => `${entry.key}-${index}`}>
              {(entry, index) => (
                <View class="flex-row items-start gap-2 border-b border-rule py-1.5 last:border-b-0">
                  <Text class="mt-0.5 shrink-0 font-mono text-[11px] tabular-nums text-muted">
                    {`#${index() + 1}`}
                  </Text>
                  <View class="min-w-0 flex-1 shrink gap-0.5">
                    <Text class="truncate text-[12px] font-medium text-ink">{entry().title}</Text>
                    <Text class="truncate font-mono text-[11px] text-muted">
                      {`${entry().provenance.source || "—"} · origin revision ${revisionLabel(entry().provenance.revision)} · index #${entry().provenance.index} · ${entry().provenance.kind}${entry().provenance.recordRef ? ` · ${entry().provenance.recordRef}` : ""}`}
                    </Text>
                    <Text class="truncate font-mono text-[11px] text-muted/80">
                      {`resolves from revision ${revisionLabel(entry().revision)} position #${entry().position} of ${entry().revisionItemCount}`}
                    </Text>
                  </View>
                </View>
              )}
            </Each>
          </Scroll>
        </Disclosure>
      </If>
    </View>
  );
}