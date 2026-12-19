import { computed, Text, View } from "nsh";
import { revisionLabel, type StudioDiffChange } from "../lib/studio";
import { explainDiffChanges } from "../lib/studio-editor";
import { Badge } from "../ui/badge";
import { WarnNote } from "./studio-parts";

const DIFF_DISPLAY_LIMIT = 12;

const KIND_LABEL: Record<string, string> = {
  added: "Added",
  removed: "Removed",
  modified: "Modified",
  moved: "Moved",
};

export type StudioDiffViewProps = {
  left: string;
  right: string;
  changes: StudioDiffChange[];
  stale?: boolean;
  limit?: number;
};

export function StudioDiffView(props: StudioDiffViewProps) {
  const explained = computed(() => explainDiffChanges(props.changes));
  const limit = () => props.limit ?? DIFF_DISPLAY_LIMIT;
  const visible = computed(() => explained().slice(0, limit()));
  return (
    <View class="mt-1 gap-2" testID="studio-diff-view">
      <If when={props.stale}>
        <WarnNote>This comparison belongs to an older draft revision.</WarnNote>
      </If>
      <Text class="font-mono text-[11px] tabular-nums text-muted">
        {`${revisionLabel(props.left)} → ${revisionLabel(props.right)} · ${props.changes.length} change(s)`}
      </Text>
      <If
        when={props.changes.length > 0}
        else={<Text class="text-xs text-muted">No changed items.</Text>}
      >
        <View class="border-y border-rule">
          <Each of={visible()} key={(entry) => entry.index}>
            {(entry) => (
              <View class="gap-1.5 border-b border-rule py-2 last:border-b-0">
                <View class="flex-row flex-wrap items-center gap-1.5">
                  <Text class="font-mono text-[11px] tabular-nums text-muted">{`#${entry().index}`}</Text>
                  <Badge label={KIND_LABEL[entry().kind] ?? entry().kind} />
                  <Text class="min-w-0 flex-1 shrink text-xs text-ink">{entry().summary}</Text>
                </View>
                <If when={entry().fields.length > 0}>
                  <View class="gap-1 border-l-2 border-rule pl-2">
                    <Each of={entry().fields} key={(field) => field.path}>
                      {(field) => (
                        <View class="gap-0.5">
                          <Text class="text-[11px] leading-5 text-muted">{field().label}</Text>
                          <Text class="font-mono text-[11px] text-muted">
                            <Text class="line-through decoration-muted/60">{field().before}</Text>
                            {" → "}
                            <Text class="text-ink">{field().after}</Text>
                          </Text>
                        </View>
                      )}
                    </Each>
                  </View>
                </If>
                <If when={entry().before || entry().after}>
                  <View class="grid grid-cols-1 gap-x-3 gap-y-1 sm:grid-cols-2">
                    <If when={entry().before}>
                      {(before) => (
                        <View class="min-w-0">
                          <Text class="text-[11px] leading-5 text-muted">
                            <Text class="font-mono text-[10px] uppercase tracking-[0.06em]">before</Text>
                            {" "}
                            <Text class="text-ink">{before().title}</Text>
                          </Text>
                          <Text class="truncate font-mono text-[11px] text-muted">{before().sourceRef}</Text>
                        </View>
                      )}
                    </If>
                    <If when={entry().after}>
                      {(after) => (
                        <View class="min-w-0">
                          <Text class="text-[11px] leading-5 text-muted">
                            <Text class="font-mono text-[10px] uppercase tracking-[0.06em]">after</Text>
                            {" "}
                            <Text class="text-ink">{after().title}</Text>
                          </Text>
                          <Text class="truncate font-mono text-[11px] text-muted">{after().sourceRef}</Text>
                        </View>
                      )}
                    </If>
                  </View>
                </If>
              </View>
            )}
          </Each>
        </View>
      </If>
      <If when={explained().length > visible().length}>
        <Text class="text-[11px] text-muted">
          {`Showing ${visible().length} of ${explained().length} changed items.`}
        </Text>
      </If>
    </View>
  );
}
