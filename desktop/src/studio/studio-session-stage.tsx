import { computed, Scroll, signal, Text, View } from "nsh";
import {
  STUDIO_DESTINATIONS,
  revisionLabel,
  type StudioDestination,
  type StudioItem,
  type StudioLibrarySession,
  type StudioMark,
} from "../lib/studio";
import {
  allPositions,
  buildToolPairMap,
  expandSelectionWithPairs,
  foldedPositions as computeFoldedPositions,
  invertSelection,
  normalizeSelection,
  type StudioClipboardEntry,
} from "../lib/studio-editor";
import { cn } from "../lib/utils";
import { Badge } from "../ui/badge";
import { Button } from "../ui/button";
import { TextInput } from "../ui/input";
import { Icon } from "../ui/icon";
import { Panel, PanelHeader } from "../ui/panel";
import { StudioClipboardBar } from "./studio-clipboard-bar";
import { StudioItemList } from "./studio-item-list";
import { CheckBox, Disclosure, Tip, ToolbarDivider } from "./studio-parts";
import {
  StudioPanePreview,
  StudioSourcePaneCard,
  type StudioSourcePane,
} from "./studio-session-pane";

export type StudioDraftPane = {
  destination: StudioDestination;
  source: string;
  revision: string;
  items: StudioItem[];
  selected: number[];
  focus: number;
};

export type StudioSessionStageProps = {
  draft: StudioDraftPane;
  marks: StudioMark[];
  panes: StudioSourcePane[];
  clipboard: StudioClipboardEntry[];
  pasteAt: number;
  busy: boolean;
  linkPairs: boolean;
  onLinkPairsChange: (value: boolean) => void;
  onDraftStateChange: (state: { selected: number[]; focus: number }) => void;
  onDraftReorder: (fromPosition: number, toPosition: number) => void;
  onDraftKeep: () => void;
  onDraftExclude: () => void;
  onDraftCopy: () => void;
  onDraftCut: () => void;
  onPaneStateChange: (source: string, state: { selected: number[]; focus: number }) => void;
  onRemovePane: (source: string) => void;
  onAddPane: (source: string) => Promise<boolean>;
  onCopyPane: (source: string) => void;
  onAddPaneToCompose: (source: string) => void;
  onPasteAtChange: (value: number) => void;
  onPaste: () => void;
  onClearClipboard: () => void;
  librarySessions: StudioLibrarySession[];
  libraryError: string | null;
  libraryBusy: boolean;
  onLoadLibrary: () => void;
  onAnnounce: (message: string) => void;
};

function destinationLabel(destination: StudioDestination): string {
  return STUDIO_DESTINATIONS.find((entry) => entry.key === destination)?.label ?? destination;
}

function paneCellBorder(index: number): string | undefined {
  if (index === 0) return undefined;
  if (index === 1) return "border-t border-rule xl:border-t-0 xl:border-l xl:border-rule";
  return cn("border-t border-rule", index % 2 === 1 && "xl:border-l xl:border-rule");
}

export function StudioSessionStage(props: StudioSessionStageProps) {
  const sessionInput = signal("");
  const adding = signal(false);
  const addOpen = signal(false);
  const showLibrary = signal(false);

  const selected = computed(() => normalizeSelection(props.draft.selected, props.draft.items.length));
  const pairMap = computed(() => buildToolPairMap(props.draft.items));
  const foldedSet = computed(() => new Set(computeFoldedPositions(props.marks)));
  const focusedItem = computed<StudioItem | null>(() =>
    props.draft.focus >= 0 && props.draft.focus < props.draft.items.length
      ? props.draft.items[props.draft.focus]
      : null,
  );
  const openSources = computed(() => new Set(props.panes.map((pane) => pane.source)));

  async function submitSessionInput() {
    const reference = sessionInput().trim();
    if (!reference || props.busy || adding()) return;
    adding.set(true);
    try {
      const added = await props.onAddPane(reference);
      if (added) sessionInput.set("");
    } finally {
      adding.set(false);
    }
  }

  async function addFromLibrary(session: StudioLibrarySession) {
    const reference = session.session || [session.provider, session.session_id].filter(Boolean).join("/");
    if (!reference || props.busy || adding()) return;
    adding.set(true);
    try {
      await props.onAddPane(reference);
    } finally {
      adding.set(false);
    }
  }

  function handleLinkPairsChange(next: boolean) {
    const currentSelected = selected();
    if (next && currentSelected.length > 0) {
      props.onDraftStateChange({
        selected: expandSelectionWithPairs(props.draft.items, currentSelected),
        focus: props.draft.focus,
      });
    }
    if (next) {
      for (const pane of props.panes) {
        if (pane.selected.length > 0) {
          props.onPaneStateChange(pane.source, {
            selected: expandSelectionWithPairs(pane.items, pane.selected),
            focus: pane.focus,
          });
        }
      }
    }
    props.onLinkPairsChange(next);
  }

  return (
    <Panel class="min-w-0" testID="studio-session-stage">
      <PanelHeader
        icon="Layers"
        title="Working draft"
        meta={`${destinationLabel(props.draft.destination)} · ${props.panes.length + 1} pane(s)`}
        actions={
          <Tip text="Open another captured session beside this draft">
            <Button
              size="sm"
              variant="outline"
              accessibilityLabel="Add session"
              onPress={() => addOpen.update((open) => !open)}
            >
              <Icon name="Plus" size={14} tone="ink" />
              <Text class="text-xs font-medium">Add session</Text>
            </Button>
          </Tip>
        }
      />

      <If when={addOpen()}>
        <View class="gap-3 border-b border-rule bg-surface/40 px-4 py-3" testID="studio-add-session">
          <View class="flex-row flex-wrap items-end gap-2">
            <View class="min-w-0 flex-1 shrink gap-1">
              <Text class="text-[11px] leading-5 text-muted">
                Add another session pane (provider/sessionId or canonical source)
              </Text>
              <TextInput
                value={sessionInput()}
                onChange={(value) => sessionInput.set(value)}
                onSubmit={() => {
                  void submitSessionInput();
                }}
                placeholder="provider/sessionId"
                accessibilityLabel="Session source to open side by side"
                class="h-8 font-mono text-[11px]"
              />
            </View>
            <Button
              size="sm"
              variant="outline"
              disabled={props.busy || adding() || !sessionInput().trim()}
              onPress={() => {
                void submitSessionInput();
              }}
            >
              <Icon name="Plus" size={14} tone="ink" />
              <Text class="text-xs font-medium">Add pane</Text>
            </Button>
            <Button
              size="sm"
              variant="outline"
              disabled={props.busy || props.libraryBusy}
              accessibilityLabel="Load real sessions"
              onPress={() => {
                const next = !showLibrary();
                showLibrary.set(next);
                if (next && props.librarySessions.length === 0 && !props.libraryBusy) props.onLoadLibrary();
              }}
            >
              <Icon
                name="RefreshCw"
                size={14}
                tone="ink"
                class={props.libraryBusy ? "animate-spin" : undefined}
              />
              <Text class="text-xs font-medium">Load real sessions</Text>
            </Button>
          </View>
          <If when={showLibrary()}>
            <View class="gap-2 border-t border-rule pt-3" testID="studio-library-sessions">
              <View class="flex-row items-center gap-2">
                <Text class="text-[11px] font-medium text-ink">Real library sessions</Text>
                <Button
                  size="sm"
                  variant="ghost"
                  class="ml-auto h-7"
                  disabled={props.libraryBusy}
                  onPress={props.onLoadLibrary}
                >
                  <Icon name="RefreshCw" size={12} tone="ink" />
                  <Text class="text-xs font-medium">Refresh list</Text>
                </Button>
              </View>
              <If when={props.libraryError}>
                <Text class="text-[11px] leading-5 text-danger" role="alert">
                  {props.libraryError}
                </Text>
              </If>
              <If
                when={props.librarySessions.length > 0}
                else={
                  <Text class="text-[11px] leading-5 text-muted">
                    {props.libraryBusy
                      ? "Loading sessions from the local library…"
                      : "No active library sessions were returned."}
                  </Text>
                }
              >
                <Scroll class="max-h-44 shrink-0 border-y border-rule" contentClass="grow">
                  <Each of={props.librarySessions.slice(0, 40)} key={(session) => `${session.global_id || session.session}-${session.session_id}`}>
                    {(session) => {
                      const reference = () =>
                        session().session
                        || [session().provider, session().session_id].filter(Boolean).join("/");
                      return (
                        <View class="flex-row items-center gap-3 border-b border-rule py-2 last:border-b-0">
                          <View class="min-w-0 flex-1 shrink gap-0.5">
                            <Text class="truncate text-xs font-medium text-ink">
                              {session().title || session().session_id || reference()}
                            </Text>
                            <Text class="truncate font-mono text-[11px] text-muted">
                              {`${reference()} · ${session().record_count} record(s)`}
                            </Text>
                          </View>
                          <If
                            when={openSources().has(reference())}
                            else={
                              <Button
                                size="sm"
                                variant="outline"
                                class="h-7"
                                disabled={props.busy || adding() || !reference()}
                                onPress={() => {
                                  void addFromLibrary(session());
                                }}
                              >
                                <Text class="text-xs font-medium">Add pane</Text>
                              </Button>
                            }
                          >
                            <Badge label="Open" />
                          </If>
                        </View>
                      );
                    }}
                  </Each>
                </Scroll>
              </If>
              <Text class="text-[11px] leading-5 text-muted">
                Opening a pane captures that source at its current local revision; the library list does not touch any
                provider or remote service.
              </Text>
            </View>
          </If>
        </View>
      </If>

      <View class={cn("grid grid-cols-1", props.panes.length > 0 && "xl:grid-cols-2")}>
        <View class={cn("min-w-0 bg-card", paneCellBorder(0))} accessibilityLabel="Active draft items">
          <View class="flex-row flex-wrap items-center gap-2 border-b border-rule px-3 py-2">
            <Badge class="border-ink bg-ink">
              <Text class="font-mono text-[10px] uppercase leading-4 tracking-[0.06em] text-paper">Draft</Text>
            </Badge>
            <Text class="text-[13px] font-semibold text-ink">
              {`${destinationLabel(props.draft.destination)} draft`}
            </Text>
            <Tip text={props.draft.source} class="min-w-0 max-w-full shrink flex-row">
              <Text class="min-w-0 max-w-full shrink truncate font-mono text-[11px] text-muted">
                {props.draft.source || "—"}
              </Text>
            </Tip>
            <Text class="ml-auto shrink-0 font-mono text-[11px] tabular-nums text-muted">
              {`${props.draft.items.length} items · ${revisionLabel(props.draft.revision)}`}
            </Text>
          </View>
          <View class="flex-row flex-wrap items-center gap-1 border-b border-rule bg-surface/40 px-3 py-1.5">
            <Button
              size="sm"
              variant="ghost"
              class="h-7"
              disabled={props.draft.items.length === 0}
              onPress={() =>
                props.onDraftStateChange({
                  selected: allPositions(props.draft.items.length),
                  focus: props.draft.focus,
                })
              }
            >
              <Text class="text-xs font-medium">All</Text>
            </Button>
            <Button
              size="sm"
              variant="ghost"
              class="h-7"
              disabled={selected().length === 0}
              onPress={() => props.onDraftStateChange({ selected: [], focus: props.draft.focus })}
            >
              <Text class="text-xs font-medium">None</Text>
            </Button>
            <Button
              size="sm"
              variant="ghost"
              class="h-7"
              disabled={props.draft.items.length === 0}
              onPress={() =>
                props.onDraftStateChange({
                  selected: invertSelection(selected(), props.draft.items.length),
                  focus: props.draft.focus,
                })
              }
            >
              <Text class="text-xs font-medium">Invert</Text>
            </Button>
            <ToolbarDivider />
            <Tip text="Keep only the selected items in a new derived draft revision">
              <Button
                size="sm"
                variant="outline"
                class="h-7"
                disabled={props.busy || selected().length === 0}
                onPress={props.onDraftKeep}
              >
                <Text class="text-xs font-medium">Keep selected</Text>
              </Button>
            </Tip>
            <Tip text="Exclude the selected items from the draft; captured sources stay unchanged">
              <Button
                size="sm"
                variant="outline"
                class="h-7"
                disabled={props.busy || selected().length === 0}
                onPress={props.onDraftExclude}
              >
                <Text class="text-xs font-medium">Exclude selected</Text>
              </Button>
            </Tip>
            <Tip text="Move the focused item up (Alt+Up or drag handle)">
              <Button
                size="sm"
                variant="outline"
                class="h-7 w-7 px-0"
                accessibilityLabel="Move focused item up"
                disabled={props.busy || props.draft.focus <= 0}
                onPress={() => {
                  if (props.draft.focus > 0) props.onDraftReorder(props.draft.focus + 1, props.draft.focus);
                }}
              >
                <Icon name="ArrowUp" size={14} tone="ink" />
              </Button>
            </Tip>
            <Tip text="Move the focused item down (Alt+Down or drag handle)">
              <Button
                size="sm"
                variant="outline"
                class="h-7 w-7 px-0"
                accessibilityLabel="Move focused item down"
                disabled={
                  props.busy || props.draft.focus < 0 || props.draft.focus >= props.draft.items.length - 1
                }
                onPress={() => {
                  if (props.draft.focus >= 0 && props.draft.focus < props.draft.items.length - 1) {
                    props.onDraftReorder(props.draft.focus + 1, props.draft.focus + 2);
                  }
                }}
              >
                <Icon name="ArrowDown" size={14} tone="ink" />
              </Button>
            </Tip>
            <ToolbarDivider />
            <Tip text="Copy references to the internal clipboard">
              <Button
                size="sm"
                variant="outline"
                class="h-7"
                disabled={props.busy || selected().length === 0}
                onPress={props.onDraftCopy}
              >
                <Icon name="Copy" size={14} tone="ink" />
                <Text class="text-xs font-medium">Copy</Text>
              </Button>
            </Tip>
            <Tip text="Copy references to the internal clipboard, then exclude them from this draft only. The captured source revision is never modified.">
              <Button
                size="sm"
                variant="outline"
                class="h-7"
                disabled={props.busy || selected().length === 0}
                onPress={props.onDraftCut}
              >
                <Icon name="Scissors" size={14} tone="ink" />
                <Text class="text-xs font-medium">Cut</Text>
              </Button>
            </Tip>
            <Tip
              text="Selecting a tool call or result also selects its counterpart when both share a non-empty call_id"
              class="ml-auto shrink-0 flex-row items-center gap-1.5"
            >
              <View class="flex-row items-center gap-1.5">
                <CheckBox
                  checked={props.linkPairs}
                  label="Link tool pairs"
                  onChange={handleLinkPairsChange}
                />
                <Text class="text-[11px] text-muted">Link tool pairs</Text>
              </View>
            </Tip>
            <Text class="font-mono text-[11px] tabular-nums text-muted">{`${selected().length} selected`}</Text>
          </View>
          <StudioItemList
            items={props.draft.items}
            selected={selected()}
            focus={props.draft.focus}
            marks={props.marks}
            pairMap={pairMap()}
            foldedPositions={foldedSet()}
            reorderable={true}
            busy={props.busy}
            linkPairs={props.linkPairs}
            label={`${destinationLabel(props.draft.destination)} draft items`}
            emptyMessage="This revision has no items. Capture a session with captured events or records first."
            class="max-h-80"
            onStateChange={props.onDraftStateChange}
            onReorder={props.onDraftReorder}
            onExcludeSelected={props.onDraftExclude}
            onAnnounce={props.onAnnounce}
          />
          <StudioPanePreview item={focusedItem()} />
          <Disclosure
            label="Selection & keyboard help"
            header={
              <Text class="text-[11px] font-medium text-ink/80">Selection & keyboard help</Text>
            }
            class="border-t border-rule px-3 py-2"
            contentClass="mt-1"
          >
            <Text class="text-[11px] leading-5 text-muted">
              Click or drag to select a range, Shift+click/Shift+arrows to extend. Arrow keys or j/k move focus, Space
              toggles, a selects all, i inverts, x excludes, Alt+Up/Down reorders, or drag the handle. Indices in edit
              requests are 1-based display positions. Link tool pairs links a call or result to its counterpart only when
              both share a call_id; unpaired items show a hint and are never guessed.
            </Text>
          </Disclosure>
        </View>

        <Each of={props.panes} key={(pane) => pane.source}>
          {(pane, index) => (
            <StudioSourcePaneCard
              pane={pane()}
              linkPairs={props.linkPairs}
              busy={props.busy}
              className={paneCellBorder(index() + 1)}
              onSelectionChange={(nextSelected, nextFocus) =>
                props.onPaneStateChange(pane().source, { selected: nextSelected, focus: nextFocus })
              }
              onRemove={() => props.onRemovePane(pane().source)}
              onCopy={() => props.onCopyPane(pane().source)}
              onAddToCompose={() => props.onAddPaneToCompose(pane().source)}
            />
          )}
        </Each>
      </View>

      <If when={props.panes.length > 0}>
        <View class="flex-row items-start gap-1 border-t border-rule px-4 py-2">
          <Icon name="X" size={12} tone="muted" class="mt-1" />
          <Text class="min-w-0 flex-1 text-[11px] leading-5 text-muted">
            Closing a session pane only removes it from this view. Captured revisions stay addressable and drafts are
            unaffected.
          </Text>
        </View>
      </If>

      <StudioClipboardBar
        entries={props.clipboard}
        draftLabel={destinationLabel(props.draft.destination)}
        draftItemCount={props.draft.items.length}
        pasteAt={props.pasteAt}
        busy={props.busy}
        onPasteAtChange={props.onPasteAtChange}
        onPaste={props.onPaste}
        onClear={props.onClearClipboard}
      />
    </Panel>
  );
}
