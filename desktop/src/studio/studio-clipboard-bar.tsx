import { Scroll, Text, View } from "nsh";
import { revisionLabel } from "../lib/studio";
import type { StudioClipboardEntry } from "../lib/studio-editor";
import { Button } from "../ui/button";
import { TextInput } from "../ui/input";
import { Icon } from "../ui/icon";
import { Tip } from "./studio-parts";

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
    <View class="border-t border-rule" accessibilityLabel="Internal clipboard" testID="studio-clipboard-bar">
      <If
        when={props.entries.length > 0}
        else={
          <View class="flex-row flex-wrap items-center gap-2 px-4 py-2.5">
            <Icon name="Copy" size={14} tone="muted" />
            <Text class="text-xs font-semibold text-ink">Internal clipboard</Text>
            <Text class="font-mono text-[11px] tabular-nums text-muted">0 item references</Text>
            <Text class="min-w-0 flex-1 shrink truncate text-[11px] leading-5 text-muted">
              Empty. Select items in the draft or a session pane and choose Copy selection (or Cut in the draft) to
              stage references here.
            </Text>
            <Button size="sm" variant="ghost" class="ml-auto h-7" disabled={props.busy} onPress={props.onClear}>
              <Icon name="Trash2" size={12} tone="ink" />
              <Text class="text-xs font-medium">Clear</Text>
            </Button>
          </View>
        }
      >
        <View class="gap-2 px-4 py-3">
          <View class="flex-row flex-wrap items-center gap-2">
            <Icon name="Copy" size={14} tone="muted" />
            <Text class="text-xs font-semibold text-ink">Internal clipboard</Text>
            <Text class="font-mono text-[11px] tabular-nums text-muted">
              {`${props.entries.length} item reference(s)`}
            </Text>
            <Button size="sm" variant="ghost" class="ml-auto h-7" disabled={props.busy} onPress={props.onClear}>
              <Icon name="Trash2" size={12} tone="ink" />
              <Text class="text-xs font-medium">Clear</Text>
            </Button>
          </View>
          <Text class="text-[11px] leading-5 text-muted">{MEMORY_ONLY_COPY}</Text>
          <Scroll class="max-h-32 shrink-0 border-y border-rule" contentClass="grow">
            <Each of={props.entries} key={(entry, index) => `${entry.key}-${index}`}>
              {(entry, index) => (
                <View class="flex-row items-start gap-2 border-b border-rule py-1.5 last:border-b-0">
                  <Text class="mt-0.5 shrink-0 font-mono text-[11px] tabular-nums text-muted">
                    {`#${index() + 1}`}
                  </Text>
                  <View class="min-w-0 flex-1 shrink gap-0.5">
                    <Text class="truncate text-xs font-medium text-ink">{entry().title}</Text>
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
          <View class="flex-row flex-wrap items-end gap-2">
            <View class="gap-1">
              <Text class="text-[11px] text-muted">Insert at position</Text>
              <TextInput
                value={String(props.pasteAt)}
                onChange={(value) => {
                  const next = Number(value);
                  if (Number.isSafeInteger(next)) props.onPasteAtChange(next);
                }}
                accessibilityLabel="Paste insertion position"
                maxLength={7}
                class="h-8 w-24 font-mono text-[11px]"
              />
            </View>
            <Text class="pb-2 font-mono text-[11px] text-muted">
              {`1 = before first · ${maxPosition()} = append`}
            </Text>
            <Tip
              text="Insert the clipboard references into the active draft using local edit and compose only"
              class="ml-auto shrink-0 flex-row"
            >
              <Button
                size="sm"
                variant="primary"
                disabled={
                  props.busy
                  || props.entries.length === 0
                  || props.pasteAt < 1
                  || props.pasteAt > maxPosition()
                }
                onPress={props.onPaste}
              >
                <Icon name="ClipboardPaste" size={14} tone="accent-ink" />
                <Text class="text-xs font-medium">
                  {`Paste ${props.entries.length} into ${props.draftLabel} draft`}
                </Text>
              </Button>
            </Tip>
          </View>
        </View>
      </If>
    </View>
  );
}
