"use client";

import { useCallback, useEffect, useRef, useState } from "react";
import {
  defaultDraftName,
  markKindLabel,
  revisionLabel,
  studioApi,
  type StudioAttachmentAttachInput,
  type StudioAttachmentAttachResult,
  type StudioAttachmentDetachInput,
  type StudioAttachmentDetachResult,
  type StudioCheckpoint,
  type StudioContext,
  type StudioDestination,
  type StudioDiff,
  type StudioDisclosure,
  type StudioEdit,
  type StudioFork,
  type StudioHistoryEntry,
  type StudioItem,
  type StudioItems,
  type StudioLibraryList,
  type StudioLibrarySession,
  type StudioMark,
  type StudioMarkKind,
  type StudioRequestPayload,
  type StudioView,
} from "@/lib/studio";
import {
  clampDraftFocus,
  collectClipboardEntries,
  defaultInsertionPosition,
  executePastePlan,
  maskFieldEdits,
  movePermutation,
  normalizeSelection,
  pastedPositions,
  planPaste,
  replaceFieldEdit,
  type StudioClipboardEntry,
  type StudioFieldAction,
  type StudioFieldActionContext,
} from "@/lib/studio-editor";
import type { ComposePart } from "@/components/studio/studio-compose-panel";
import type { StudioSourcePane } from "@/components/studio/studio-session-pane";

type Draft = {
  name: string;
  revision: string;
  items: StudioItem[];
  /** 1-based display positions of selected items. */
  selected: number[];
  /** 0-based array position of the focused item; -1 when the draft is empty. */
  focus: number;
  /** Saved view head this draft was based on, used for CAS writes. */
  expected: string | null;
  /** Whether the working revision is exactly the saved view head. */
  saved: boolean;
};

type Drafts = Record<StudioDestination, Draft | null>;

type Phase = "idle" | "loading" | "ready" | "error";

const CONTEXT_BUDGET_DEFAULT = "8000";

type Confirm =
  | { kind: "fork"; revision: string; itemCount: number }
  | { kind: "save"; name: string; head: string; revision: string };

type PendingFieldAction = {
  action: StudioFieldAction;
  context: StudioFieldActionContext;
};

function errorMessage(cause: unknown, fallback: string) {
  return cause instanceof Error && cause.message ? cause.message : fallback;
}

function seedDraft(
  destination: StudioDestination,
  source: string,
  seed: StudioItems,
  views: StudioView[],
): Draft {
  const name = defaultDraftName(destination, source);
  const view = views.find((entry) => entry.name === name);
  return {
    name,
    revision: seed.revision,
    items: seed.items,
    selected: [],
    focus: seed.items.length > 0 ? 0 : -1,
    expected: view?.revision ?? null,
    saved: view?.revision === seed.revision,
  };
}

export function useStudioWorkbench(source: string) {
  const [phase, setPhase] = useState<Phase>(source ? "loading" : "idle");
  const [drafts, setDrafts] = useState<Drafts>({ branch: null, cloud: null, share: null });
  const [active, setActive] = useState<StudioDestination>("branch");
  const [seedRevision, setSeedRevision] = useState<string | null>(null);
  const [views, setViews] = useState<StudioView[]>([]);
  const [viewsError, setViewsError] = useState<string | null>(null);
  const [history, setHistory] = useState<StudioHistoryEntry[]>([]);
  const [historyName, setHistoryName] = useState<string | null>(null);
  const [historyError, setHistoryError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [actionError, setActionError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [composeInput, setComposeInput] = useState("");
  const [composeParts, setComposeParts] = useState<ComposePart[]>([]);
  const [marks, setMarks] = useState<StudioMark[]>([]);
  const [marksError, setMarksError] = useState<string | null>(null);
  const [commentDraft, setCommentDraft] = useState("");
  const [checkpointName, setCheckpointName] = useState("");
  const [checkpoints, setCheckpoints] = useState<StudioCheckpoint[]>([]);
  const [checkpointsError, setCheckpointsError] = useState<string | null>(null);
  const [contextBudget, setContextBudget] = useState(CONTEXT_BUDGET_DEFAULT);
  const [contextPreview, setContextPreview] = useState<{
    revision: string;
    preview: StudioContext;
  } | null>(null);
  const [disclosure, setDisclosure] = useState<{
    revision: string;
    result: StudioDisclosure;
  } | null>(null);
  const [includeDisclosureAttachments, setIncludeDisclosureAttachments] = useState(true);
  const [diffResult, setDiffResult] = useState<{
    left: string;
    right: string;
    changes: StudioDiff["changes"];
  } | null>(null);
  const [branchResult, setBranchResult] = useState<StudioFork | null>(null);
  const [confirm, setConfirm] = useState<Confirm | null>(null);
  const [pendingFieldAction, setPendingFieldAction] = useState<PendingFieldAction | null>(null);
  const [reloadKey, setReloadKey] = useState(0);
  const [panes, setPanes] = useState<StudioSourcePane[]>([]);
  const [clipboard, setClipboard] = useState<StudioClipboardEntry[]>([]);
  const [pasteAtOverride, setPasteAtOverride] = useState<number | null>(null);
  const [linkPairs, setLinkPairs] = useState(true);
  const [librarySessions, setLibrarySessions] = useState<StudioLibrarySession[]>([]);
  const [libraryError, setLibraryError] = useState<string | null>(null);
  const [libraryBusy, setLibraryBusy] = useState(false);
  const [announce, setAnnounce] = useState("");
  const busyRef = useRef(false);

  const refreshViews = useCallback(async () => {
    try {
      const list = await studioApi<StudioView[]>({ op: "views" });
      setViews(list);
      setViewsError(null);
      return list;
    } catch (cause) {
      setViewsError(errorMessage(cause, "Could not load saved views"));
      return null;
    }
  }, []);

  const refreshHistory = useCallback(async (name: string) => {
    try {
      const entries = await studioApi<StudioHistoryEntry[]>({ op: "history", name });
      setHistory(entries);
      setHistoryName(name);
      setHistoryError(null);
    } catch (cause) {
      setHistory([]);
      setHistoryName(name);
      setHistoryError(errorMessage(cause, `Could not load history for "${name}"`));
    }
  }, []);

  const refreshCheckpoints = useCallback(async () => {
    try {
      const entries = await studioApi<StudioCheckpoint[]>({ op: "checkpoints" });
      setCheckpoints(entries);
      setCheckpointsError(null);
    } catch (cause) {
      setCheckpoints([]);
      setCheckpointsError(errorMessage(cause, "Could not load checkpoints"));
    }
  }, []);

  useEffect(() => {
    if (!source) {
      setPhase("idle");
      return;
    }
    let cancelled = false;
    setPhase("loading");
    setActionError(null);
    setNotice(null);
    setHistory([]);
    setHistoryName(null);
    setHistoryError(null);
    setComposeParts([]);
    setComposeInput("");
    setMarks([]);
    setMarksError(null);
    setCommentDraft("");
    setCheckpoints([]);
    setCheckpointsError(null);
    setCheckpointName("");
    setContextPreview(null);
    setDisclosure(null);
    setDiffResult(null);
    setBranchResult(null);
    setConfirm(null);
    setPendingFieldAction(null);
    setPanes([]);
    setClipboard([]);
    setPasteAtOverride(null);
    setLinkPairs(true);
    setLibrarySessions([]);
    setLibraryError(null);
    setLibraryBusy(false);
    setAnnounce("");
    void (async () => {
      try {
        const seed = await studioApi<StudioItems>({ op: "capture", source });
        if (cancelled) return;
        const list = await refreshViews();
        if (cancelled) return;
        setSeedRevision(seed.revision);
        setDrafts({
          branch: seedDraft("branch", source, seed, list ?? []),
          cloud: seedDraft("cloud", source, seed, list ?? []),
          share: seedDraft("share", source, seed, list ?? []),
        });
        setActive("branch");
        setPhase("ready");
        void refreshCheckpoints();
        setNotice(
          `Captured ${source} at ${revisionLabel(seed.revision)}. Every destination draft starts from this local revision.`,
        );
      } catch (cause) {
        if (cancelled) return;
        setPhase("error");
        setActionError(errorMessage(cause, "Could not capture the session"));
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [source, reloadKey, refreshViews, refreshCheckpoints]);

  const updateDraft = useCallback((destination: StudioDestination, patch: Partial<Draft>) => {
    setDrafts((current) => {
      const draft = current[destination];
      if (!draft) return current;
      return { ...current, [destination]: { ...draft, ...patch } };
    });
  }, []);

  const run = useCallback(async (work: () => Promise<void>): Promise<boolean> => {
    if (busyRef.current) return false;
    busyRef.current = true;
    setBusy(true);
    setActionError(null);
    setNotice(null);
    try {
      await work();
      return true;
    } catch (cause) {
      setActionError(errorMessage(cause, "Studio request failed"));
      return false;
    } finally {
      busyRef.current = false;
      setBusy(false);
    }
  }, []);

  const draft = drafts[active];
  const focusedItem = draft && draft.focus >= 0 && draft.focus < draft.items.length
    ? draft.items[draft.focus]
    : null;
  const viewHead = draft
    ? views.find((view) => view.name === draft.name.trim())?.revision ?? draft.expected
    : null;
  const canStep = Boolean(
    draft && viewHead && draft.saved && draft.revision === viewHead && draft.name.trim(),
  );
  const activeRevision = drafts[active]?.revision ?? null;
  const draftFocus = draft?.focus ?? -1;
  const focusedMarks = draftFocus >= 0
    ? marks.filter((mark) => mark.index === draftFocus + 1)
    : [];
  const pinnedMarks = marks.filter((mark) => mark.kind === "pin");
  const contextStale = Boolean(contextPreview && contextPreview.revision !== draft?.revision);
  const disclosureStale = Boolean(
    disclosure
    && (disclosure.revision !== draft?.revision
      || disclosure.result.include_attachments !== includeDisclosureAttachments),
  );
  const diffStale = Boolean(diffResult && diffResult.right !== draft?.revision);

  useEffect(() => {
    if (!activeRevision) {
      setMarks([]);
      setMarksError(null);
      return;
    }
    const revision = activeRevision;
    setMarks([]);
    setMarksError(null);
    let cancelled = false;
    void (async () => {
      try {
        const list = await studioApi<StudioMark[]>({ op: "marks", revision });
        if (cancelled) return;
        setMarks(list);
        setMarksError(null);
      } catch (cause) {
        if (cancelled) return;
        setMarks([]);
        setMarksError(errorMessage(cause, "Could not load annotations"));
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [activeRevision]);

  useEffect(() => {
    setCommentDraft("");
  }, [active, draftFocus]);

  useEffect(() => {
    setPasteAtOverride(null);
  }, [active, activeRevision]);

  function handleDraftStateChange(state: { selected: number[]; focus: number }) {
    if (!draft) return;
    updateDraft(active, {
      selected: normalizeSelection(state.selected, draft.items.length),
      focus: clampDraftFocus(state.focus, draft.items.length),
    });
  }

  function applyEdits(edits: StudioEdit[], description: string) {
    const currentDraft = draft;
    if (!currentDraft) return;
    const destination = active;
    void run(async () => {
      const result = await studioApi<StudioItems>({
        op: "edit",
        revision: currentDraft.revision,
        edits,
      });
      updateDraft(destination, {
        revision: result.revision,
        items: result.items,
        selected: [],
        focus: clampDraftFocus(currentDraft.focus, result.items.length),
        saved: false,
      });
      setNotice(`${description} Working revision ${revisionLabel(result.revision)} is local and unsaved.`);
    });
  }

  function applySelection(action: "keep" | "exclude") {
    if (!draft || busy) return;
    const indices = normalizeSelection(draft.selected, draft.items.length);
    if (indices.length === 0) {
      setActionError("Select at least one item first.");
      return;
    }
    if (action === "keep" && indices.length === draft.items.length) {
      setNotice("Every item is already kept.");
      return;
    }
    applyEdits(
      [{ action, indices }],
      action === "keep"
        ? `Kept ${indices.length} selected item(s).`
        : `Excluded ${indices.length} selected item(s).`,
    );
  }

  function reorderDraft(fromPosition: number, toPosition: number) {
    const currentDraft = draft;
    if (!currentDraft || busy) return;
    const order = movePermutation(currentDraft.items.length, fromPosition, toPosition);
    if (!order) return;
    const destination = active;
    void run(async () => {
      const result = await studioApi<StudioItems>({
        op: "edit",
        revision: currentDraft.revision,
        edits: [{ action: "order", indices: order }],
      });
      updateDraft(destination, {
        revision: result.revision,
        items: result.items,
        selected: [],
        focus: clampDraftFocus(toPosition - 1, result.items.length),
        saved: false,
      });
      const message = `Moved item ${fromPosition} to position ${toPosition} in local revision ${revisionLabel(result.revision)}.`;
      setNotice(message);
      setAnnounce(message);
    });
  }

  function replaceFieldText(position: number, path: string, text: string) {
    if (!draft || busy) return;
    applyEdits(
      [replaceFieldEdit(position, path, text)],
      `Updated text in ${path} on item ${position} in the draft.`,
    );
  }

  function maskFields(position: number, paths: string[]) {
    if (!draft || busy) return;
    const edits = maskFieldEdits(position, paths);
    if (edits.length === 0) {
      setActionError("Path must be a JSON Pointer such as /text.");
      return;
    }
    applyEdits(
      edits,
      `Masked ${edits.length} field(s) on item ${position}. The captured source revision is unchanged.`,
    );
  }

  function performFieldAction(action: StudioFieldAction, context: StudioFieldActionContext) {
    const currentDraft = draft;
    if (!currentDraft || busy) return;
    if (currentDraft.revision !== context.revision) {
      setActionError("The draft revision changed; close the dialog and try the field action again.");
      return;
    }
    const destination = active;
    const originalRevision = currentDraft.revision;
    void run(async () => {
      const result = await action.run(context);
      if (!result || typeof result.revision !== "string" || !result.revision || !Array.isArray(result.items)) {
        throw new Error(`Field action "${action.label}" returned an unexpected payload.`);
      }
      updateDraft(destination, {
        revision: result.revision,
        items: result.items,
        selected: [],
        focus: clampDraftFocus(currentDraft.focus, result.items.length),
        saved: false,
      });
      setNotice(
        `${action.label} created derived revision ${revisionLabel(result.revision)} from ${revisionLabel(originalRevision)}. The original revision, earlier revisions, and captured source remain stored and addressable; nothing was uploaded or shared.`,
      );
    });
  }

  function runFieldAction(action: StudioFieldAction, context: StudioFieldActionContext) {
    const currentDraft = draft;
    if (!currentDraft || busy) return;
    if (context.fields.length === 0) {
      setActionError("Select at least one visible field for this action.");
      return;
    }
    if (action.confirmation) {
      setPendingFieldAction({ action, context });
      return;
    }
    performFieldAction(action, context);
  }

  function confirmFieldAction(key?: string) {
    const pending = pendingFieldAction;
    if (!pending || busy) return;
    setPendingFieldAction(null);
    if (pending.action.confirmation?.requiresKey && !key) {
      setActionError("Enter the 64-character hexadecimal field key.");
      return;
    }
    const context: StudioFieldActionContext = pending.action.confirmation?.requiresKey && key
      ? { ...pending.context, key }
      : pending.context;
    performFieldAction(pending.action, context);
  }

  function cancelFieldAction() {
    setPendingFieldAction(null);
  }

  function attachAttachment(input: Omit<StudioAttachmentAttachInput, "revision">): Promise<boolean> {
    const currentDraft = draft;
    if (!currentDraft) {
      setActionError("Open a Studio draft before adding attachments.");
      return Promise.resolve(false);
    }
    const destination = active;
    return run(async () => {
      const result = await studioApi<StudioAttachmentAttachResult>({
        op: "attachment_attach",
        revision: currentDraft.revision,
        ...input,
      });
      if (
        !result
        || typeof result.revision !== "string"
        || !result.revision
        || !Array.isArray(result.items)
        || !result.attachment
      ) {
        throw new Error("The daemon returned an unexpected attachment payload.");
      }
      updateDraft(destination, {
        revision: result.revision,
        items: result.items,
        selected: [],
        focus: clampDraftFocus(currentDraft.focus, result.items.length),
        saved: false,
      });
      const label = result.attachment.name || result.attachment.hash.slice(0, 12);
      setNotice(
        `Added attachment "${label}" as derived revision ${revisionLabel(result.revision)}. Original revision ${revisionLabel(currentDraft.revision)} stays stored and addressable; nothing was uploaded or shared.`,
      );
    });
  }

  function detachAttachment(input: Omit<StudioAttachmentDetachInput, "revision">): Promise<boolean> {
    const currentDraft = draft;
    if (!currentDraft) {
      setActionError("Open a Studio draft before removing attachments.");
      return Promise.resolve(false);
    }
    const destination = active;
    return run(async () => {
      const result = await studioApi<StudioAttachmentDetachResult>({
        op: "attachment_detach",
        revision: currentDraft.revision,
        index: input.index,
        ...(input.source ? { source: input.source } : {}),
      });
      if (
        !result
        || typeof result.revision !== "string"
        || !result.revision
        || !Array.isArray(result.items)
        || !result.removed
      ) {
        throw new Error("The daemon returned an unexpected attachment payload.");
      }
      updateDraft(destination, {
        revision: result.revision,
        items: result.items,
        selected: [],
        focus: clampDraftFocus(currentDraft.focus, result.items.length),
        saved: false,
      });
      const label = result.removed.name || result.removed.hash.slice(0, 12);
      setNotice(
        `Removed attachment reference "${label}" as derived revision ${revisionLabel(result.revision)}. Original revision ${revisionLabel(currentDraft.revision)} and earlier revisions remain stored; ${result.remaining_refs} other reference(s) still use this payload.`,
      );
    });
  }

  function renameDraft(name: string) {
    if (!draft) return;
    const matched = views.find((view) => view.name === name.trim());
    updateDraft(active, {
      name,
      expected: matched?.revision ?? null,
      saved: matched?.revision === draft.revision,
    });
  }

  function selectDestination(destination: StudioDestination) {
    setActive(destination);
    setActionError(null);
    setNotice(null);
    const next = drafts[destination];
    const saved = next ? views.find((view) => view.name === next.name.trim()) : undefined;
    if (saved) {
      void refreshHistory(saved.name);
    } else {
      setHistory([]);
      setHistoryName(null);
      setHistoryError(null);
    }
  }

  function requestSaveVersion() {
    if (!draft || busy) return;
    const name = draft.name.trim();
    if (!name) {
      setActionError("Give this version a name before saving.");
      return;
    }
    if (viewsError) {
      setActionError("Saved views are unavailable, so version conflict state is unknown. Retry Views before moving a named version.");
      return;
    }
    const known = views.find((view) => view.name === name);
    if (known && known.revision !== draft.revision) {
      // The seeded or edited draft must never silently replace a saved head.
      setConfirm({ kind: "save", name, head: known.revision, revision: draft.revision });
      return;
    }
    void performSaveVersion(name);
  }

  function performSaveVersion(name: string) {
    const currentDraft = draft;
    if (!currentDraft || busy) return;
    const destination = active;
    void run(async () => {
      const known = views.find((view) => view.name === name);
      const expected = known?.revision ?? currentDraft.expected;
      const payload: StudioRequestPayload = {
        op: "show",
        revision: currentDraft.revision,
        name,
        ...(expected ? { expected } : {}),
      };
      try {
        const result = await studioApi<StudioItems>(payload);
        updateDraft(destination, {
          revision: result.revision,
          items: result.items,
          expected: result.revision,
          saved: true,
        });
        const list = await refreshViews();
        if (list) {
          const head = list.find((view) => view.name === name)?.revision ?? result.revision;
          updateDraft(destination, { expected: head, saved: head === result.revision });
        }
        await refreshHistory(name);
        setNotice(
          `Saved view "${name}" at ${revisionLabel(result.revision)}. This is a local named view; nothing was published, uploaded, or shared.`,
        );
      } catch (cause) {
        // A CAS conflict must not overwrite the draft. Refresh heads and keep
        // the items, so the user can retry deliberately after seeing the error.
        const list = await refreshViews();
        if (list) {
          const head = list.find((view) => view.name === name)?.revision ?? null;
          updateDraft(destination, { expected: head, saved: head === currentDraft.revision });
        }
        throw cause;
      }
    });
  }

  function historyStep(kind: "undo" | "redo") {
    if (!draft || busy) return;
    const name = draft.name.trim();
    if (!name) {
      setActionError("Save a named version before undo or redo.");
      return;
    }
    const head = views.find((view) => view.name === name)?.revision ?? draft.expected;
    if (!head) {
      setActionError("Save a named version before undo or redo.");
      return;
    }
    if (!draft.saved || draft.revision !== head) {
      setActionError("Save the working revision first; undo or redo would replace the unsaved draft.");
      return;
    }
    void run(async () => {
      const result = await studioApi<StudioItems>({ op: kind, name, expected: head });
      updateDraft(active, {
        revision: result.revision,
        items: result.items,
        selected: [],
        focus: clampDraftFocus(draft.focus, result.items.length),
        expected: result.revision,
        saved: true,
      });
      await refreshViews();
      await refreshHistory(name);
      setNotice(
        `${kind === "undo" ? "Undid" : "Redid"} view "${name}" to ${revisionLabel(result.revision)}. The active draft was replaced with the returned items.`,
      );
    });
  }

  function loadView(view: StudioView) {
    if (busy) return;
    void run(async () => {
      const result = await studioApi<StudioItems>({ op: "show", revision: view.revision });
      updateDraft(active, {
        name: view.name,
        revision: result.revision,
        items: result.items,
        selected: [],
        focus: clampDraftFocus(0, result.items.length),
        expected: view.revision,
        saved: true,
      });
      await refreshHistory(view.name);
      setNotice(`Loaded view "${view.name}" at ${revisionLabel(view.revision)} into the ${active} draft.`);
    });
  }

  function loadRevision(entry: StudioHistoryEntry) {
    if (busy) return;
    void run(async () => {
      const result = await studioApi<StudioItems>({ op: "show", revision: entry.revision });
      updateDraft(active, {
        revision: result.revision,
        items: result.items,
        selected: [],
        focus: clampDraftFocus(0, result.items.length),
        saved: false,
      });
      setNotice(
        `Loaded historical revision ${revisionLabel(entry.revision)} as an unsaved draft. The view head did not move.`,
      );
    });
  }

  function requestFork() {
    if (!draft || busy) return;
    setConfirm({ kind: "fork", revision: draft.revision, itemCount: draft.items.length });
  }

  function performFork(revision: string) {
    void run(async () => {
      const result = await studioApi<StudioFork>({ op: "fork", revision });
      setBranchResult(result);
      setNotice(
        `Created local branch session ${result.session_id} from ${revisionLabel(revision)}. The parent revision and saved views are unchanged; nothing was uploaded or shared.`,
      );
    });
  }

  function requestForkRevision(revision: string, itemCount: number) {
    if (busy) return;
    setConfirm({ kind: "fork", revision, itemCount });
  }

  function openRevisionItems(revision: string, items: StudioItem[]) {
    if (!draft || busy) return;
    const destination = active;
    updateDraft(destination, {
      revision,
      items,
      selected: [],
      focus: clampDraftFocus(0, items.length),
      saved: false,
    });
    setActionError(null);
    setNotice(
      `Opened merged revision ${revisionLabel(revision)} in the ${destination} draft as an unsaved working revision. The saved view head did not move.`,
    );
    setAnnounce(`Opened revision ${revisionLabel(revision)} in the ${destination} draft.`);
  }

  function confirmFork() {
    if (!confirm || confirm.kind !== "fork") return;
    const revision = confirm.revision;
    setConfirm(null);
    performFork(revision);
  }

  function confirmSaveHead() {
    if (!confirm || confirm.kind !== "save") return;
    const name = confirm.name;
    setConfirm(null);
    void performSaveVersion(name);
  }

  function previewContext() {
    if (!draft || busy) return;
    const budget = Number(contextBudget);
    if (!Number.isSafeInteger(budget) || budget < 1 || budget > 1_000_000) {
      setActionError("Token budget must be a whole number between 1 and 1000000.");
      return;
    }
    const revision = draft.revision;
    void run(async () => {
      const preview = await studioApi<StudioContext>({
        op: "context",
        revision,
        budget_tokens: budget,
      });
      setContextPreview({ revision, preview });
      setNotice(
        `Previewed rebuild context for ${revisionLabel(revision)} at a ${budget} token budget. No model was invoked and nothing was sent.`,
      );
    });
  }

  function previewDisclosure() {
    if (!draft || busy) return;
    const revision = draft.revision;
    void run(async () => {
      const result = await studioApi<StudioDisclosure>({
        op: "disclose",
        revision,
        export: true,
        include_attachments: includeDisclosureAttachments,
      });
      setDisclosure({ revision, result });
      setNotice(
        `Projected the share disclosure for ${revisionLabel(revision)}. Nothing was shared, uploaded, or linked.`,
      );
    });
  }

  function saveCheckpoint() {
    if (!draft || busy) return;
    const name = checkpointName.trim();
    if (!name) {
      setActionError("Name the checkpoint before saving.");
      return;
    }
    const revision = draft.revision;
    void run(async () => {
      await studioApi<{ checkpoint: string; revision: string }>({
        op: "checkpoint",
        name,
        revision,
      });
      setCheckpointName("");
      await refreshCheckpoints();
      setNotice(
        `Saved checkpoint "${name}" at ${revisionLabel(revision)}. Checkpoints never move a view head.`,
      );
    });
  }

  function loadCheckpoint(checkpoint: StudioCheckpoint) {
    if (busy) return;
    const destination = active;
    void run(async () => {
      const result = await studioApi<StudioItems>({ op: "restore", checkpoint: checkpoint.name });
      updateDraft(destination, {
        revision: result.revision,
        items: result.items,
        selected: [],
        focus: clampDraftFocus(0, result.items.length),
        saved: false,
      });
      setNotice(
        `Loaded checkpoint "${checkpoint.name}" at ${revisionLabel(result.revision)} as an unsaved draft. The view head did not move.`,
      );
    });
  }

  function toggleMarkAt(index: number, kind: StudioMarkKind) {
    if (!draft || busy) return;
    if (index < 1 || index > draft.items.length) {
      setActionError("Focus an item before annotating it.");
      return;
    }
    const revision = draft.revision;
    const adding = !marks.some((mark) => mark.index === index && mark.kind === kind);
    void run(async () => {
      const list = await studioApi<StudioMark[]>({
        op: "mark",
        revision,
        index,
        kind,
        ...(adding ? { label: "" } : {}),
      });
      setMarks(list);
      setMarksError(null);
      setNotice(
        adding
          ? `Added ${markKindLabel(kind).toLowerCase()} on item ${index}. Annotations stay local to revision ${revisionLabel(revision)}.`
          : `Removed ${markKindLabel(kind).toLowerCase()} on item ${index}.`,
      );
    });
  }

  function toggleMark(kind: StudioMarkKind) {
    if (!draft || busy) return;
    if (draft.focus < 0) {
      setActionError("Focus an item before annotating it.");
      return;
    }
    toggleMarkAt(draft.focus + 1, kind);
  }

  function focusPosition(position: number) {
    if (!draft) return;
    updateDraft(active, { focus: clampDraftFocus(position - 1, draft.items.length) });
  }

  function addComment() {
    if (!draft || busy) return;
    if (draft.focus < 0) {
      setActionError("Focus an item before commenting.");
      return;
    }
    const label = commentDraft.trim();
    if (!label) {
      setActionError("Write a comment first.");
      return;
    }
    const revision = draft.revision;
    const index = draft.focus + 1;
    void run(async () => {
      const list = await studioApi<StudioMark[]>({
        op: "mark",
        revision,
        index,
        kind: "comment",
        label,
      });
      setMarks(list);
      setMarksError(null);
      setCommentDraft("");
      setNotice(`Saved a comment on item ${index}.`);
    });
  }

  function removeComment() {
    if (!draft || busy || draft.focus < 0) return;
    const revision = draft.revision;
    const index = draft.focus + 1;
    void run(async () => {
      const list = await studioApi<StudioMark[]>({ op: "mark", revision, index, kind: "comment" });
      setMarks(list);
      setMarksError(null);
      setNotice(`Removed the comment on item ${index}.`);
    });
  }

  function keepPinned() {
    if (!draft || busy) return;
    if (pinnedMarks.length === 0) {
      setActionError("Pin at least one item first.");
      return;
    }
    const revision = draft.revision;
    const destination = active;
    void run(async () => {
      const result = await studioApi<StudioItems>({ op: "pinned", revision });
      updateDraft(destination, {
        revision: result.revision,
        items: result.items,
        selected: [],
        focus: result.items.length > 0 ? 0 : -1,
        saved: false,
      });
      setNotice(
        `Created unsaved revision ${revisionLabel(result.revision)} from ${pinnedMarks.length} pinned item(s). The view head did not move.`,
      );
    });
  }

  function previewDiff() {
    if (!draft || busy) return;
    const head = views.find((view) => view.name === draft.name.trim())?.revision ?? draft.expected;
    if (!head) {
      setActionError("Save a named version before comparing.");
      return;
    }
    if (head === draft.revision) {
      setActionError("The draft already matches the saved head.");
      return;
    }
    const right = draft.revision;
    void run(async () => {
      const result = await studioApi<StudioDiff>({ op: "diff", left: head, right });
      setDiffResult({ left: head, right, changes: result.changes });
      setNotice(
        `Compared saved head ${revisionLabel(head)} with draft ${revisionLabel(right)}: ${result.changes.length} changed item(s).`,
      );
    });
  }

  function addComposeSource() {
    const reference = composeInput.trim();
    if (!reference || busy) return;
    void run(async () => {
      const result = await studioApi<StudioItems>({ op: "capture", source: reference });
      setComposeParts((current) => [
        ...current,
        { source: reference, revision: result.revision, itemCount: result.items.length },
      ]);
      setComposeInput("");
      setNotice(`Captured ${reference} at ${revisionLabel(result.revision)} for composition. Nothing was sent or uploaded.`);
    });
  }

  function addActiveRevision() {
    if (!draft) return;
    setComposeParts((current) => [
      ...current,
      { source: source || "active draft", revision: draft.revision, itemCount: draft.items.length },
    ]);
  }

  function addPaneToCompose(option: { source: string; revision: string; itemCount: number }) {
    setComposeParts((current) => [
      ...current,
      { source: option.source, revision: option.revision, itemCount: option.itemCount },
    ]);
    setNotice(`Added ${option.source} at ${revisionLabel(option.revision)} to the compose queue.`);
  }

  function moveComposePart(index: number, direction: -1 | 1) {
    const target = index + direction;
    setComposeParts((current) => {
      if (target < 0 || target >= current.length) return current;
      const next = [...current];
      [next[index], next[target]] = [next[target], next[index]];
      return next;
    });
  }

  function removeComposePart(index: number) {
    setComposeParts((current) => current.filter((_, partIndex) => partIndex !== index));
  }

  function composeDraft() {
    if (!draft || busy) return;
    if (composeParts.length === 0) {
      setActionError("Add at least one revision to compose.");
      return;
    }
    const revisions = composeParts.map((part) => part.revision);
    const destination = active;
    void run(async () => {
      const result = await studioApi<StudioItems>({ op: "compose", revisions });
      updateDraft(destination, {
        revision: result.revision,
        items: result.items,
        selected: [],
        focus: result.items.length > 0 ? 0 : -1,
        saved: false,
      });
      setNotice(
        `Composed ${revisions.length} revision(s) into local draft ${revisionLabel(result.revision)}. Preview only; nothing was uploaded or shared.`,
      );
    });
  }

  async function addPane(reference: string): Promise<boolean> {
    const trimmed = reference.trim();
    if (!trimmed || busyRef.current) return false;
    busyRef.current = true;
    setBusy(true);
    setActionError(null);
    setNotice(null);
    try {
      const result = await studioApi<StudioItems>({ op: "capture", source: trimmed });
      setPanes((current) => {
        if (current.some((pane) => pane.source === trimmed)) {
          return current.map((pane) => pane.source === trimmed
            ? {
                ...pane,
                revision: result.revision,
                items: result.items,
                selected: [],
                focus: result.items.length > 0 ? 0 : -1,
              }
            : pane);
        }
        return [
          ...current,
          {
            source: trimmed,
            revision: result.revision,
            items: result.items,
            selected: [],
            focus: result.items.length > 0 ? 0 : -1,
          },
        ];
      });
      setNotice(
        `Captured ${trimmed} at ${revisionLabel(result.revision)} as a read-only pane beside the active draft. Nothing was sent or uploaded.`,
      );
      return true;
    } catch (cause) {
      setActionError(errorMessage(cause, `Could not capture ${trimmed}`));
      return false;
    } finally {
      busyRef.current = false;
      setBusy(false);
    }
  }

  function updatePaneState(sourceKey: string, state: { selected: number[]; focus: number }) {
    setPanes((current) => current.map((pane) => {
      if (pane.source !== sourceKey) return pane;
      return {
        ...pane,
        selected: normalizeSelection(state.selected, pane.items.length),
        focus: clampDraftFocus(state.focus, pane.items.length),
      };
    }));
  }

  function removePane(sourceKey: string) {
    setPanes((current) => current.filter((pane) => pane.source !== sourceKey));
  }

  function addPaneRevisionToCompose(sourceKey: string) {
    const pane = panes.find((entry) => entry.source === sourceKey);
    if (!pane) return;
    addPaneToCompose({ source: pane.source, revision: pane.revision, itemCount: pane.items.length });
  }

  function copyPane(sourceKey: string) {
    const pane = panes.find((entry) => entry.source === sourceKey);
    if (!pane || busy) return;
    const entries = collectClipboardEntries(
      pane.revision,
      pane.items,
      normalizeSelection(pane.selected, pane.items.length),
    );
    if (entries.length === 0) {
      setActionError("Select at least one item in this pane to copy.");
      return;
    }
    setClipboard(entries);
    setPasteAtOverride(null);
    setActionError(null);
    setNotice(
      `Copied ${entries.length} item reference(s) from ${pane.source} to the internal clipboard. Original references were preserved and the source revision is unchanged.`,
    );
  }

  function copyDraftSelection() {
    if (!draft || busy) return;
    const entries = collectClipboardEntries(
      draft.revision,
      draft.items,
      normalizeSelection(draft.selected, draft.items.length),
    );
    if (entries.length === 0) {
      setActionError("Select at least one item in the active draft to copy.");
      return;
    }
    setClipboard(entries);
    setPasteAtOverride(null);
    setActionError(null);
    setNotice(
      `Copied ${entries.length} item reference(s) from the ${active} draft to the internal clipboard. Original references were preserved; nothing left this page.`,
    );
  }

  function cutDraftSelection() {
    const currentDraft = draft;
    if (!currentDraft || busy) return;
    const destination = active;
    const indices = normalizeSelection(currentDraft.selected, currentDraft.items.length);
    if (indices.length === 0) {
      setActionError("Select at least one item in the active draft to cut.");
      return;
    }
    // Non-destructive cut: stage references first, then derive an exclusion
    // revision for this draft only. Source and pre-cut revisions stay intact.
    const entries = collectClipboardEntries(currentDraft.revision, currentDraft.items, indices);
    setClipboard(entries);
    setPasteAtOverride(null);
    void run(async () => {
      const result = await studioApi<StudioItems>({
        op: "edit",
        revision: currentDraft.revision,
        edits: [{ action: "exclude", indices }],
      });
      updateDraft(destination, {
        revision: result.revision,
        items: result.items,
        selected: [],
        focus: clampDraftFocus(currentDraft.focus, result.items.length),
        saved: false,
      });
      setNotice(
        `Cut ${indices.length} item(s) to the internal clipboard and excluded them from the ${destination} draft. The captured source revision and pre-cut revision ${revisionLabel(currentDraft.revision)} stay addressable.`,
      );
    });
  }

  function pasteClipboard() {
    const currentDraft = draft;
    if (!currentDraft || busy) return;
    const at = Math.min(
      Math.max(
        pasteAtOverride ?? defaultInsertionPosition(currentDraft.selected, currentDraft.focus, currentDraft.items.length),
        1,
      ),
      currentDraft.items.length + 1,
    );
    const planned = planPaste({
      targetRevision: currentDraft.revision,
      targetCount: currentDraft.items.length,
      at,
      entries: clipboard,
    });
    if (!planned.ok) {
      setActionError(planned.error);
      return;
    }
    const destination = active;
    const count = clipboard.length;
    void run(async () => {
      const result = await executePastePlan(
        (payload) => studioApi<StudioItems>(payload),
        planned.plan,
      );
      const inserted = pastedPositions(planned.plan);
      updateDraft(destination, {
        revision: result.revision,
        items: result.items,
        selected: inserted.filter((position) => position <= result.items.length),
        focus: clampDraftFocus(at - 1, result.items.length),
        saved: false,
      });
      setPasteAtOverride(null);
      setNotice(
        `Pasted ${count} item reference(s) into the ${destination} draft at position ${at}: unsaved local revision ${revisionLabel(result.revision)}. Original references were preserved; no source revision was edited.`,
      );
    });
  }

  async function loadLibrary() {
    if (libraryBusy) return;
    setLibraryBusy(true);
    setLibraryError(null);
    try {
      const page = await studioApi<StudioLibraryList>({ op: "library_list", state: "active", limit: 50 });
      setLibrarySessions(page.items);
    } catch (cause) {
      setLibraryError(errorMessage(cause, "Could not load sessions from the library"));
    } finally {
      setLibraryBusy(false);
    }
  }


  const currentPasteAt = draft
    ? Math.min(
        Math.max(
          pasteAtOverride ?? defaultInsertionPosition(draft.selected, draft.focus, draft.items.length),
          1,
        ),
        draft.items.length + 1,
      )
    : 1;
  const canDiff = draft ? Boolean(viewHead && viewHead !== draft.revision) : false;

  return {
    phase,
    actionError,
    notice,
    branchResult,
    confirm,
    pendingFieldAction,
    busy,
    active,
    drafts,
    draft,
    seedRevision,
    viewHead,
    canStep,
    currentPasteAt,
    canDiff,
    announce,
    setAnnounce,
    views,
    viewsError,
    history,
    historyName,
    historyError,
    checkpoints,
    checkpointsError,
    checkpointName,
    setCheckpointName,
    contextBudget,
    setContextBudget,
    contextPreview,
    contextStale,
    disclosure,
    disclosureStale,
    includeDisclosureAttachments,
    setIncludeDisclosureAttachments,
    diffResult,
    diffStale,
    focusedItem,
    focusedMarks,
    pinnedMarks,
    marks,
    marksError,
    commentDraft,
    setCommentDraft,
    panes,
    clipboard,
    linkPairs,
    setLinkPairs,
    librarySessions,
    libraryError,
    libraryBusy,
    composeInput,
    setComposeInput,
    composeParts,
    refreshViews: () => void refreshViews(),
    reload: () => setReloadKey((value) => value + 1),
    selectDestination,
    renameDraft,
    requestSaveVersion,
    historyStep,
    requestFork,
    previewContext,
    previewDisclosure,
    saveCheckpoint,
    loadView,
    loadRevision,
    loadCheckpoint,
    toggleMark,
    toggleMarkAt,
    focusPosition,
    addComment,
    removeComment,
    keepPinned,
    previewDiff,
    addComposeSource,
    addActiveRevision,
    moveComposePart,
    removeComposePart,
    composeDraft,
    addPane,
    updatePaneState,
    removePane,
    copyPane,
    copyDraftSelection,
    cutDraftSelection,
    pasteClipboard,
    addPaneRevisionToCompose,
    addPaneToCompose,
    replaceFieldText,
    maskFields,
    runFieldAction,
    confirmFieldAction,
    cancelFieldAction,
    attachAttachment,
    detachAttachment,
    handleDraftStateChange,
    reorderDraft,
    applySelection,
    refreshActiveHistory: () => {
      const name = drafts[active]?.name.trim();
      if (name) void refreshHistory(name);
    },
    refreshCheckpoints: () => void refreshCheckpoints(),
    loadLibrary: () => void loadLibrary(),
    openRevisionItems,
    requestForkRevision,
    confirmFork,
    confirmSaveHead,
    cancelConfirm: () => setConfirm(null),
    dismissError: () => setActionError(null),
    dismissNotice: () => setNotice(null),
    dismissBranchResult: () => setBranchResult(null),
    changePasteAt: (value: number) =>
      setPasteAtOverride(Math.min(Math.max(value, 1), (draft?.items.length ?? 0) + 1)),
    clearClipboard: () => {
      setClipboard([]);
      setNotice("Cleared the internal clipboard. No source revision was affected.");
    },
  };
}
