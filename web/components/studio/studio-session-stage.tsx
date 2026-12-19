"use client";

import { useMemo, useState } from "react";
import {
  ArrowDown,
  ArrowUp,
  Copy,
  Layers,
  Plus,
  RefreshCw,
  Scissors,
  X,
} from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Panel, PanelHeader } from "@/components/ui/panel";
import {
  STUDIO_DESTINATIONS,
  revisionLabel,
  type StudioDestination,
  type StudioItem,
  type StudioLibrarySession,
  type StudioMark,
} from "@/lib/studio";
import {
  allPositions,
  buildToolPairMap,
  expandSelectionWithPairs,
  foldedPositions as computeFoldedPositions,
  invertSelection,
  normalizeSelection,
  type StudioClipboardEntry,
} from "@/lib/studio-editor";
import { StudioItemList } from "@/components/studio/studio-item-list";
import { StudioClipboardBar } from "@/components/studio/studio-clipboard-bar";
import {
  StudioPanePreview,
  StudioSourcePaneCard,
  type StudioSourcePane,
} from "@/components/studio/studio-session-pane";
import { cn } from "@/lib/utils";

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

function destinationLabel(destination: StudioDestination) {
  return STUDIO_DESTINATIONS.find((entry) => entry.key === destination)?.label ?? destination;
}

/** Hairline separation between draft and pane cells across 1-col and xl 2-col grids. */
function paneCellBorder(index: number): string | undefined {
  if (index === 0) return undefined;
  if (index === 1) return "border-t border-rule xl:border-t-0 xl:border-l xl:border-rule";
  return cn("border-t border-rule", index % 2 === 1 && "xl:border-l xl:border-rule");
}

export function StudioSessionStage({
  draft,
  marks,
  panes,
  clipboard,
  pasteAt,
  busy,
  linkPairs,
  onLinkPairsChange,
  onDraftStateChange,
  onDraftReorder,
  onDraftKeep,
  onDraftExclude,
  onDraftCopy,
  onDraftCut,
  onPaneStateChange,
  onRemovePane,
  onAddPane,
  onCopyPane,
  onAddPaneToCompose,
  onPasteAtChange,
  onPaste,
  onClearClipboard,
  librarySessions,
  libraryError,
  libraryBusy,
  onLoadLibrary,
  onAnnounce,
}: StudioSessionStageProps) {
  const [sessionInput, setSessionInput] = useState("");
  const [adding, setAdding] = useState(false);
  const [addOpen, setAddOpen] = useState(false);
  const [showLibrary, setShowLibrary] = useState(false);

  const selected = normalizeSelection(draft.selected, draft.items.length);
  const pairMap = useMemo(() => buildToolPairMap(draft.items), [draft.items]);
  const foldedSet = useMemo(() => new Set(computeFoldedPositions(marks)), [marks]);
  const focusedItem =
    draft.focus >= 0 && draft.focus < draft.items.length ? draft.items[draft.focus] : null;
  const openSources = useMemo(() => new Set(panes.map((pane) => pane.source)), [panes]);

  async function submitSessionInput() {
    const reference = sessionInput.trim();
    if (!reference || busy || adding) return;
    setAdding(true);
    try {
      const added = await onAddPane(reference);
      if (added) setSessionInput("");
    } finally {
      setAdding(false);
    }
  }

  async function addFromLibrary(session: StudioLibrarySession) {
    const reference = session.session || [session.provider, session.session_id].filter(Boolean).join("/");
    if (!reference || busy || adding) return;
    setAdding(true);
    try {
      await onAddPane(reference);
    } finally {
      setAdding(false);
    }
  }

  return (
    <Panel className="min-w-0">
      <PanelHeader
        icon={Layers}
        title="Working draft"
        meta={`${destinationLabel(draft.destination)} · ${panes.length + 1} pane(s)`}
        actions={
          <Button
            size="sm"
            variant="outline"
            aria-expanded={addOpen}
            aria-controls="studio-add-session"
            onClick={() => setAddOpen((open) => !open)}
            title="Open another captured session beside this draft"
          >
            <Plus className="h-3.5 w-3.5" aria-hidden="true" /> Add session
          </Button>
        }
      />

      {addOpen ? (
        <div id="studio-add-session" className="space-y-3 border-b border-rule bg-surface/40 px-4 py-3">
          <form
            className="flex flex-wrap items-end gap-2"
            onSubmit={(event) => {
              event.preventDefault();
              void submitSessionInput();
            }}
          >
            <label className="min-w-0 flex-1 basis-56 text-[11px] leading-5 text-muted">
              Add another session pane (provider/sessionId or canonical source)
              <Input
                value={sessionInput}
                onChange={(event) => setSessionInput(event.target.value)}
                placeholder="provider/sessionId"
                aria-label="Session source to open side by side"
                className="mt-1 h-8 font-mono text-[11px]"
              />
            </label>
            <Button type="submit" size="sm" variant="outline" disabled={busy || adding || !sessionInput.trim()}>
              <Plus className="h-3.5 w-3.5" aria-hidden="true" /> Add pane
            </Button>
            <Button
              type="button"
              size="sm"
              variant="outline"
              onClick={() => {
                setShowLibrary((current) => !current);
                if (!showLibrary && librarySessions.length === 0 && !libraryBusy) onLoadLibrary();
              }}
              disabled={busy || libraryBusy}
              aria-expanded={showLibrary}
              aria-controls="studio-library-sessions"
            >
              {libraryBusy ? (
                <RefreshCw className="h-3.5 w-3.5 animate-spin" aria-hidden="true" />
              ) : (
                <RefreshCw className="h-3.5 w-3.5" aria-hidden="true" />
              )}
              Load real sessions
            </Button>
          </form>
          {showLibrary ? (
            <div id="studio-library-sessions" className="space-y-2 border-t border-rule pt-3">
              <div className="flex items-center gap-2 text-[11px] text-muted">
                <span className="font-medium text-ink">Real library sessions</span>
                <Button size="sm" variant="ghost" className="ml-auto h-7" onClick={onLoadLibrary} disabled={libraryBusy}>
                  <RefreshCw className="h-3 w-3" aria-hidden="true" /> Refresh list
                </Button>
              </div>
              {libraryError ? (
                <p role="alert" className="text-[11px] text-danger">{libraryError}</p>
              ) : null}
              {librarySessions.length === 0 ? (
                <p className="text-[11px] text-muted">
                  {libraryBusy ? "Loading sessions from the local library…" : "No active library sessions were returned."}
                </p>
              ) : (
                <ul className="max-h-44 divide-y divide-rule overflow-y-auto border-y border-rule">
                  {librarySessions.slice(0, 40).map((session) => {
                    const reference = session.session || [session.provider, session.session_id].filter(Boolean).join("/");
                    const open = openSources.has(reference);
                    return (
                      <li
                        key={`${session.global_id || reference}-${session.session_id}`}
                        className="flex items-center gap-3 py-2"
                      >
                        <span className="min-w-0 flex-1">
                          <span className="block truncate text-xs font-medium text-ink">
                            {session.title || session.session_id || reference}
                          </span>
                          <span className="block truncate font-mono text-[11px] text-muted">
                            {reference} · {session.record_count} record(s)
                          </span>
                        </span>
                        {open ? (
                          <Badge>Open</Badge>
                        ) : (
                          <Button
                            size="sm"
                            variant="outline"
                            className="h-7"
                            onClick={() => void addFromLibrary(session)}
                            disabled={busy || adding || !reference}
                          >
                            Add pane
                          </Button>
                        )}
                      </li>
                    );
                  })}
                </ul>
              )}
              <p className="text-[11px] leading-5 text-muted">
                Opening a pane captures that source at its current local revision; the library list does not touch any
                provider or remote service.
              </p>
            </div>
          ) : null}
        </div>
      ) : null}

      <div className={cn("grid grid-cols-1", panes.length > 0 && "xl:grid-cols-2")}>
        <section className={cn("min-w-0 bg-card", paneCellBorder(0))} aria-label="Active draft items">
          <div className="flex flex-wrap items-center gap-2 border-b border-rule px-3 py-2">
            <Badge className="border-ink bg-ink text-paper">Draft</Badge>
            <h3 className="text-[13px] font-semibold text-ink">{destinationLabel(draft.destination)} draft</h3>
            <code
              className="min-w-0 max-w-full truncate font-mono text-[11px] text-muted"
              title={draft.source}
            >
              {draft.source || "—"}
            </code>
            <span className="ml-auto shrink-0 font-mono text-[11px] tabular text-muted">
              {draft.items.length} items · {revisionLabel(draft.revision)}
            </span>
          </div>
          <div className="flex flex-wrap items-center gap-1 border-b border-rule bg-surface/40 px-3 py-1.5">
            <Button
              size="sm"
              variant="ghost"
              className="h-7"
              onClick={() => onDraftStateChange({ selected: allPositions(draft.items.length), focus: draft.focus })}
              disabled={draft.items.length === 0}
            >
              All
            </Button>
            <Button
              size="sm"
              variant="ghost"
              className="h-7"
              onClick={() => onDraftStateChange({ selected: [], focus: draft.focus })}
              disabled={selected.length === 0}
            >
              None
            </Button>
            <Button
              size="sm"
              variant="ghost"
              className="h-7"
              onClick={() => onDraftStateChange({ selected: invertSelection(selected, draft.items.length), focus: draft.focus })}
              disabled={draft.items.length === 0}
            >
              Invert
            </Button>
            <span className="mx-1 h-4 w-px bg-rule" aria-hidden="true" />
            <Button
              size="sm"
              variant="outline"
              className="h-7"
              onClick={onDraftKeep}
              disabled={busy || selected.length === 0}
              title="Keep only the selected items in a new derived draft revision"
            >
              Keep selected
            </Button>
            <Button
              size="sm"
              variant="outline"
              className="h-7"
              onClick={onDraftExclude}
              disabled={busy || selected.length === 0}
              title="Exclude the selected items from the draft; captured sources stay unchanged"
            >
              Exclude selected
            </Button>
            <Button
              size="sm"
              variant="outline"
              className="h-7 w-7 px-0"
              onClick={() => {
                if (draft.focus > 0) onDraftReorder(draft.focus + 1, draft.focus);
              }}
              disabled={busy || draft.focus <= 0}
              title="Move the focused item up (Alt+Up or drag handle)"
            >
              <ArrowUp className="h-3.5 w-3.5" aria-hidden="true" />
            </Button>
            <Button
              size="sm"
              variant="outline"
              className="h-7 w-7 px-0"
              onClick={() => {
                if (draft.focus >= 0 && draft.focus < draft.items.length - 1) {
                  onDraftReorder(draft.focus + 1, draft.focus + 2);
                }
              }}
              disabled={busy || draft.focus < 0 || draft.focus >= draft.items.length - 1}
              title="Move the focused item down (Alt+Down or drag handle)"
            >
              <ArrowDown className="h-3.5 w-3.5" aria-hidden="true" />
            </Button>
            <span className="mx-1 h-4 w-px bg-rule" aria-hidden="true" />
            <Button
              size="sm"
              variant="outline"
              className="h-7"
              onClick={onDraftCopy}
              disabled={busy || selected.length === 0}
              title="Copy references to the internal clipboard"
            >
              <Copy className="h-3.5 w-3.5" aria-hidden="true" /> Copy
            </Button>
            <Button
              size="sm"
              variant="outline"
              className="h-7"
              onClick={onDraftCut}
              disabled={busy || selected.length === 0}
              title="Copy references to the internal clipboard, then exclude them from this draft only. The captured source revision is never modified."
            >
              <Scissors className="h-3.5 w-3.5" aria-hidden="true" /> Cut
            </Button>
            <label
              className="ml-auto flex items-center gap-1.5 text-[11px] text-muted"
              title="Selecting a tool call or result also selects its counterpart when both share a non-empty call_id"
            >
              <input
                type="checkbox"
                checked={linkPairs}
                onChange={(event) => {
                  const next = event.target.checked;
                  if (next && selected.length > 0) {
                    onDraftStateChange({
                      selected: expandSelectionWithPairs(draft.items, selected),
                      focus: draft.focus,
                    });
                  }
                  if (next) {
                    for (const pane of panes) {
                      if (pane.selected.length > 0) {
                        onPaneStateChange(pane.source, {
                          selected: expandSelectionWithPairs(pane.items, pane.selected),
                          focus: pane.focus,
                        });
                      }
                    }
                  }
                  onLinkPairsChange(next);
                }}
              />
              Link tool pairs
            </label>
            <span className="font-mono text-[11px] tabular text-muted">{selected.length} selected</span>
          </div>
          <StudioItemList
            items={draft.items}
            selected={selected}
            focus={draft.focus}
            marks={marks}
            pairMap={pairMap}
            foldedPositions={foldedSet}
            reorderable
            busy={busy}
            linkPairs={linkPairs}
            label={`${destinationLabel(draft.destination)} draft items`}
            emptyMessage="This revision has no items. Capture a session with captured events or records first."
            className="max-h-80"
            onStateChange={onDraftStateChange}
            onReorder={onDraftReorder}
            onExcludeSelected={onDraftExclude}
            onAnnounce={onAnnounce}
          />
          <StudioPanePreview item={focusedItem} />
          <details className="border-t border-rule px-3 py-2 text-[11px] leading-5 text-muted">
            <summary className="cursor-pointer font-medium text-ink/80">Selection &amp; keyboard help</summary>
            <p className="mt-1">
              Click or drag to select a range, Shift+click/Shift+arrows to extend. Arrow keys or j/k move focus, Space
              toggles, a selects all, i inverts, x excludes, Alt+Up/Down reorders, or drag the handle. Indices in edit
              requests are 1-based display positions. Link tool pairs links a call or result to its counterpart only when
              both share a call_id; unpaired items show a hint and are never guessed.
            </p>
          </details>
        </section>

        {panes.map((pane, index) => (
          <StudioSourcePaneCard
            key={pane.source}
            pane={pane}
            linkPairs={linkPairs}
            busy={busy}
            className={paneCellBorder(index + 1)}
            onSelectionChange={(nextSelected, nextFocus) =>
              onPaneStateChange(pane.source, { selected: nextSelected, focus: nextFocus })
            }
            onRemove={() => onRemovePane(pane.source)}
            onCopy={() => onCopyPane(pane.source)}
            onAddToCompose={() => onAddPaneToCompose(pane.source)}
          />
        ))}
      </div>

      {panes.length > 0 ? (
        <p className="border-t border-rule px-4 py-2 text-[11px] leading-5 text-muted">
          <X className="mr-1 inline h-3 w-3" aria-hidden="true" /> Closing a session pane only removes it from this view.
          Captured revisions stay addressable and drafts are unaffected.
        </p>
      ) : null}

      <StudioClipboardBar
        entries={clipboard}
        draftLabel={destinationLabel(draft.destination)}
        draftItemCount={draft.items.length}
        pasteAt={pasteAt}
        busy={busy}
        onPasteAtChange={onPasteAtChange}
        onPaste={onPaste}
        onClear={onClearClipboard}
      />
    </Panel>
  );
}
