import { computed, Text, View } from "nsh";
import {
  STUDIO_MARKS,
  markKindLabel,
  revisionLabel,
  type StudioMark,
  type StudioMarkKind,
} from "../lib/studio";
import { cn } from "../lib/utils";
import { Button } from "../ui/button";
import { TextInput } from "../ui/input";
import { Icon, type IconName } from "../ui/icon";
import { PanelLabel } from "../ui/panel";
import { ErrorNote, Tip } from "./studio-parts";

export type StudioMarksPanelProps = {
  marks: StudioMark[];
  marksError: string | null;
  hasFocusedItem: boolean;
  focusPosition: number;
  focusedMarks: StudioMark[];
  pinnedMarks: StudioMark[];
  commentDraft: string;
  revision: string;
  busy: boolean;
  onCommentDraftChange: (value: string) => void;
  onToggleMark: (kind: StudioMarkKind) => void;
  onAddComment: () => void;
  onRemoveComment: () => void;
  onFocusMark: (position: number) => void;
  onKeepPinned: () => void;
};

function markIcon(kind: StudioMarkKind): IconName {
  if (kind === "pin") return "Pin";
  if (kind === "bookmark") return "Bookmark";
  return "Layers";
}

export function StudioMarksPanel(props: StudioMarksPanelProps) {
  const toggleMarks = computed(() => STUDIO_MARKS.filter((mark) => mark.kind !== "comment"));
  const currentComment = computed(
    () => props.focusedMarks.find((mark) => mark.kind === "comment")?.label,
  );
  const hasComment = computed(() => props.focusedMarks.some((mark) => mark.kind === "comment"));
  return (
    <View class="gap-4" testID="studio-marks-panel">
      <View class="flex-row items-center justify-between gap-2">
        <PanelLabel>Annotations</PanelLabel>
        <Text class="font-mono text-[11px] tabular-nums text-muted">{`${props.marks.length} mark(s)`}</Text>
      </View>
      <If when={props.marksError}>
        <ErrorNote message={props.marksError ?? ""} class="border-0 bg-transparent px-0 py-0" />
      </If>
      <If
        when={props.hasFocusedItem}
        else={
          <Text class="text-xs leading-5 text-muted">
            Focus an item to pin, bookmark, fold, or comment on it.
          </Text>
        }
      >
        <View class="gap-2.5">
          <Text class="text-[13px] font-semibold text-ink">{`Item #${props.focusPosition}`}</Text>
          <View class="flex-row flex-wrap gap-1.5">
            <Each of={toggleMarks()} key={(mark) => mark.kind}>
              {(mark) => {
                const active = () =>
                  props.focusedMarks.some((entry) => entry.kind === mark().kind);
                return (
                  <Tip
                    text={active() ? `Remove ${mark().label.toLowerCase()}` : mark().description}
                    class="shrink-0 flex-row"
                  >
                    <Button
                      variant="outline"
                      class={cn(active() && "border-ink bg-surface text-ink")}
                      disabled={props.busy}
                      accessibilityLabel={mark().label}
                      onPress={() => props.onToggleMark(mark().kind)}
                    >
                      <Icon name={markIcon(mark().kind)} size={14} tone={active() ? "ink" : "muted"} />
                      <Text class="text-xs font-medium">{mark().label}</Text>
                    </Button>
                  </Tip>
                );
              }}
            </Each>
          </View>
          <Text class="text-[11px] leading-5 text-muted">
            Fold marks collapse the item in the folded reading view; they never exclude it.
          </Text>
          <View class="gap-2">
            <TextInput
              value={props.commentDraft}
              onChange={props.onCommentDraftChange}
              onSubmit={() => props.onAddComment()}
              accessibilityLabel="Comment for the focused item"
              placeholder="Local comment"
              maxLength={2_000}
            />
            <View class="flex-row flex-wrap items-center gap-1.5">
              <Button
                variant="outline"
                disabled={props.busy || !props.commentDraft.trim()}
                onPress={props.onAddComment}
              >
                <Icon name="MessageSquare" size={14} tone="ink" />
                <Text class="text-xs font-medium">Add comment</Text>
              </Button>
              <If when={hasComment()}>
                <Button variant="ghost" disabled={props.busy} onPress={props.onRemoveComment}>
                  <Text class="text-xs font-medium">Remove comment</Text>
                </Button>
              </If>
            </View>
            <If when={currentComment()}>
              <Text class="text-[11px] leading-5 text-muted">{`Current: ${currentComment() ?? ""}`}</Text>
            </If>
          </View>
        </View>
      </If>

      <View class="gap-2 border-t border-rule pt-3">
        <PanelLabel>Annotations on this revision</PanelLabel>
        <If
          when={props.marks.length > 0}
          else={
            <Text class="text-xs leading-5 text-muted">
              {`No marks on revision ${revisionLabel(props.revision)}.`}
            </Text>
          }
        >
          <View class="border-y border-rule">
            <Each of={props.marks} key={(mark, index) => `${mark.index}-${mark.kind}-${index}`}>
              {(mark) => (
                <View
                  class="border-b border-rule px-2 py-2 last:border-b-0 hover:bg-surface active:opacity-80"
                  role="button"
                  accessibilityLabel={`${markKindLabel(mark().kind)} on #${mark().index}`}
                  onPress={() => {
                    if (!props.busy) props.onFocusMark(mark().index);
                  }}
                >
                  <Text class="text-xs text-ink">
                    {`${markKindLabel(mark().kind)} on #${mark().index}`}
                  </Text>
                  <If when={mark().label}>
                    <Text class="truncate font-mono text-[11px] text-muted">{mark().label}</Text>
                  </If>
                </View>
              )}
            </Each>
          </View>
        </If>
      </View>

      <View class="gap-2 border-t border-rule pt-3">
        <Tip text="Create an unsaved revision that keeps only pinned items" class="shrink-0 flex-row">
          <Button
            variant="outline"
            disabled={props.busy || props.pinnedMarks.length === 0}
            onPress={props.onKeepPinned}
          >
            <Text class="text-xs font-medium">New revision from pinned items</Text>
          </Button>
        </Tip>
        <Text class="text-[11px] leading-5 text-muted">
          {`Marks belong to revision ${revisionLabel(props.revision)}. Editing produces a new revision, so marks do not follow edits; the captured source is never modified.`}
        </Text>
      </View>
    </View>
  );
}
