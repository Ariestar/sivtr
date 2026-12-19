import { computed, Scroll, Text, View } from "nsh";
import {
  composeSummary,
  revisionLabel,
  type StudioDestination,
} from "../lib/studio";
import { Button, IconButton } from "../ui/button";
import { TextInput } from "../ui/input";
import { SectionLabel } from "./studio-parts";
import type { ComposePart } from "./studio-workbench-state";

export type StudioComposeOption = {
  source: string;
  revision: string;
  itemCount: number;
};

export type StudioComposePanelProps = {
  active: StudioDestination;
  composeParts: ComposePart[];
  composeInput: string;
  onComposeInputChange: (value: string) => void;
  onAddComposeSource: () => void;
  onAddActiveRevision: () => void;
  activeDraftAvailable: boolean;
  options: StudioComposeOption[];
  onAddOption: (option: StudioComposeOption) => void;
  onMovePart: (index: number, direction: -1 | 1) => void;
  onRemovePart: (index: number) => void;
  onCompose: () => void;
  busy: boolean;
};

export function StudioComposePanel(props: StudioComposePanelProps) {
  const queuedRevisions = computed(() => new Set(props.composeParts.map((part) => part.revision)));
  return (
    <View class="gap-3" testID="studio-compose-panel">
      <Text class="text-[11px] leading-5 text-muted">
        Capture another session and concatenate revisions in order. Compose runs locally; it accepts no remote target
        and sends nothing. Adding the same revision again keeps the duplicate in the concatenation order.
      </Text>
      <View class="flex-row items-center gap-1.5">
        <TextInput
          value={props.composeInput}
          onChange={props.onComposeInputChange}
          onSubmit={() => props.onAddComposeSource()}
          placeholder="provider/sessionId"
          accessibilityLabel="Session to compose"
          class="min-w-0 flex-1 font-mono text-[11px]"
        />
        <Button
          variant="outline"
          disabled={props.busy || !props.composeInput.trim()}
          onPress={props.onAddComposeSource}
        >
          <Text class="text-xs font-medium">Add</Text>
        </Button>
      </View>
      <View class="flex-row flex-wrap items-center gap-1.5">
        <Button
          variant="outline"
          disabled={props.busy || !props.activeDraftAvailable}
          onPress={props.onAddActiveRevision}
        >
          <Text class="text-xs font-medium">Add active draft</Text>
        </Button>
      </View>
      <If when={props.options.length > 0}>
        <View class="gap-1.5 border-t border-rule pt-3">
          <SectionLabel>Open sessions side by side</SectionLabel>
          <Scroll class="max-h-28 shrink-0 border-t border-rule" contentClass="grow">
            <Each of={props.options} key={(option) => option.source}>
              {(option) => (
                <View class="flex-row items-center gap-2 border-b border-rule py-2 last:border-b-0">
                  <View class="min-w-0 flex-1 shrink gap-0.5">
                    <Text class="truncate text-xs text-ink">{option().source}</Text>
                    <Text class="truncate font-mono text-[11px] text-muted">
                      {`${option().itemCount} item(s) · ${revisionLabel(option().revision)}${queuedRevisions().has(option().revision) ? " · queued" : ""}`}
                    </Text>
                  </View>
                  <Button
                    size="sm"
                    variant="ghost"
                    class="h-7"
                    disabled={props.busy}
                    onPress={() => props.onAddOption(option())}
                  >
                    <Text class="text-xs font-medium">Add</Text>
                  </Button>
                </View>
              )}
            </Each>
          </Scroll>
        </View>
      </If>
      <View class="gap-1.5 border-t border-rule pt-3">
        <SectionLabel>Concatenation queue</SectionLabel>
        <If
          when={props.composeParts.length > 0}
          else={
            <Text class="text-xs leading-5 text-muted">
              No revisions queued. The order below is the concatenation order.
            </Text>
          }
        >
          <View class="border-t border-rule">
            <Each of={props.composeParts} key={(part, index) => `${part.revision}-${index}`}>
              {(part, index) => (
                <View class="flex-row items-center gap-1 border-b border-rule py-2 last:border-b-0">
                  <View class="min-w-0 flex-1 shrink gap-0.5">
                    <Text class="truncate text-xs text-ink">{part().source}</Text>
                    <Text class="truncate font-mono text-[11px] text-muted">
                      {composeSummary(part().source, part().revision, part().itemCount)}
                    </Text>
                  </View>
                  <IconButton
                    icon="ArrowUp"
                    label={`Move composition part ${index() + 1} up`}
                    variant="ghost"
                    iconSize={12}
                    class="h-6 w-6"
                    disabled={props.busy || index() === 0}
                    onPress={() => props.onMovePart(index(), -1)}
                  />
                  <IconButton
                    icon="ArrowDown"
                    label={`Move composition part ${index() + 1} down`}
                    variant="ghost"
                    iconSize={12}
                    class="h-6 w-6"
                    disabled={props.busy || index() === props.composeParts.length - 1}
                    onPress={() => props.onMovePart(index(), 1)}
                  />
                  <IconButton
                    icon="Trash2"
                    label={`Remove composition part ${index() + 1}`}
                    variant="ghost"
                    iconSize={12}
                    class="h-6 w-6"
                    disabled={props.busy}
                    onPress={() => props.onRemovePart(index())}
                  />
                </View>
              )}
            </Each>
          </View>
        </If>
      </View>
      <View class="gap-2 border-t border-rule pt-3">
        <Button
          variant="primary"
          disabled={props.busy || props.composeParts.length === 0}
          onPress={props.onCompose}
        >
          <Text class="text-xs font-medium">{`Compose into ${props.active} draft`}</Text>
        </Button>
        <Text class="text-[11px] leading-5 text-muted">
          The composed result is a local draft revision until you save a version.
        </Text>
      </View>
    </View>
  );
}
