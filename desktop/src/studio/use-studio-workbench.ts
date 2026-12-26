/**
 * NSH signal store for the Session Studio workbench.
 *
 * Port of the former web workbench hook: component
 * bodies in NSH run once, so all workbench state lives in signals and the
 * derived views are `computed` accessors. Async actions keep the same busy
 * guard, error/notice semantics, CAS save confirmation, independent
 * destination drafts and local-only guarantees as the previous hook.
 */
import { cleanup, computed, effect, linkedSignal, signal, type Accessor } from "nsh";
import {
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
} from "../lib/studio";
import {
  clampDraftFocus,
  collectClipboardEntries,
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
} from "../lib/studio-editor";
import {
  CONTEXT_BUDGET_DEFAULT,
  clampPastePosition,
  currentPastePosition,
  emptyDrafts,
  errorMessage,
  seedDraft,
  validateContextBudget,
  type BranchResult,
  type ComposePart,
  type Confirm,
  type ContextPreview,
  type DiffPreview,
  type DisclosurePreview,
  type Draft,
  type Drafts,
  type PendingFieldAction,
  type Phase,
  type StudioSourcePane,
} from "./studio-workbench-state";

export function useStudioWorkbench(source: Accessor<string>) {
  const phase = signal<Phase>(source() ? "loading" : "idle");
  const drafts = signal<Drafts>(emptyDrafts());
  const active = signal<StudioDestination>("branch");
  const seedRevision = signal<string | null>(null);
  const views = signal<StudioView[]>([]);
  const viewsError = signal<string | null>(null);
  const history = signal<StudioHistoryEntry[]>([]);
  const historyName = signal<string | null>(null);
  const historyError = signal<string | null>(null);
  const busy = signal(false);
  const actionError = signal<string | null>(null);
  const notice = signal<string | null>(null);
  const composeInput = signal("");
  const composeParts = signal<ComposePart[]>([]);
  const marks = signal<StudioMark[]>([]);
  const marksError = signal<string | null>(null);
  const checkpointName = signal("");
  const checkpoints = signal<StudioCheckpoint[]>([]);
  const checkpointsError = signal<string | null>(null);
  const contextBudget = signal(CONTEXT_BUDGET_DEFAULT);
  const contextPreview = signal<ContextPreview | null>(null);
  const disclosure = signal<DisclosurePreview | null>(null);
  const includeDisclosureAttachments = signal(true);
  const diffResult = signal<DiffPreview | null>(null);
  const branchResult = signal<StudioFork | null>(null);
  const confirm = signal<Confirm | null>(null);
  const pendingFieldAction = signal<PendingFieldAction | null>(null);
  const reloadKey = signal(0);
  const panes = signal<StudioSourcePane[]>([]);
  const clipboard = signal<StudioClipboardEntry[]>([]);
  const linkPairs = signal(true);
  const librarySessions = signal<StudioLibrarySession[]>([]);
  const libraryError = signal<string | null>(null);
  const libraryBusy = signal(false);
  const announce = signal("");
  let busyRef = false;
  let loadSeq = 0;
  let marksSeq = 0;

  async function refreshViews(): Promise<StudioView[] | null> {
    try {
      const list = await studioApi<StudioView[]>({ op: "views" });
      views.set(list);
      viewsError.set(null);
      return list;
    } catch (cause) {
      viewsError.set(errorMessage(cause, "Could not load saved views"));
      return null;
    }
  }

  async function refreshHistory(name: string): Promise<void> {
    try {
      const entries = await studioApi<StudioHistoryEntry[]>({ op: "history", name });
      history.set(entries);
      historyName.set(name);
      historyError.set(null);
    } catch (cause) {
      history.set([]);
      historyName.set(name);
      historyError.set(errorMessage(cause, `Could not load history for "${name}"`));
    }
  }

  async function refreshCheckpoints(): Promise<void> {
    try {
      const entries = await studioApi<StudioCheckpoint[]>({ op: "checkpoints" });
      checkpoints.set(entries);
      checkpointsError.set(null);
    } catch (cause) {
      checkpoints.set([]);
      checkpointsError.set(errorMessage(cause, "Could not load checkpoints"));
    }
  }

  // Source capture lifecycle. State resets and the capture hand-off run in a
  // microtask so signal writes happen after the effect's reactive run.
  effect(() => {
    const src = source();
    reloadKey();
    const seq = ++loadSeq;
    cleanup(() => {
      if (loadSeq === seq) loadSeq += 1;
    });
    queueMicrotask(() => {
      if (seq !== loadSeq) return;
      actionError.set(null);
      notice.set(null);
      history.set([]);
      historyName.set(null);
      historyError.set(null);
      composeParts.set([]);
      composeInput.set("");
      marks.set([]);
      marksError.set(null);
      checkpoints.set([]);
      checkpointsError.set(null);
      checkpointName.set("");
      contextPreview.set(null);
      disclosure.set(null);
      diffResult.set(null);
      branchResult.set(null);
      confirm.set(null);
      pendingFieldAction.set(null);
      panes.set([]);
      clipboard.set([]);
      linkPairs.set(true);
      librarySessions.set([]);
      libraryError.set(null);
      libraryBusy.set(false);
      announce.set("");
      if (!src) {
        drafts.set(emptyDrafts());
        phase.set("idle");
        return;
      }
      drafts.set(emptyDrafts());
      phase.set("loading");
      void (async () => {
        try {
          const seed = await studioApi<StudioItems>({ op: "capture", source: src });
          if (seq !== loadSeq) return;
          const list = await refreshViews();
          if (seq !== loadSeq) return;
          seedRevision.set(seed.revision);
          drafts.set({
            branch: seedDraft("branch", src, seed, list ?? []),
            cloud: seedDraft("cloud", src, seed, list ?? []),
            share: seedDraft("share", src, seed, list ?? []),
          });
          active.set("branch");
          phase.set("ready");
          void refreshCheckpoints();
          notice.set(
            `Captured ${src} at ${revisionLabel(seed.revision)}. Every destination draft starts from this local revision.`,
          );
        } catch (cause) {
          if (seq !== loadSeq) return;
          phase.set("error");
          actionError.set(errorMessage(cause, "Could not capture the session"));
        }
      })();
    });
  });

  const draft = computed(() => drafts()[active()]);

  const focusedItem = computed<StudioItem | null>(() => {
    const current = draft();
    return current && current.focus >= 0 && current.focus < current.items.length
      ? current.items[current.focus]
      : null;
  });

  const viewHead = computed<string | null>(() => {
    const current = draft();
    if (!current) return null;
    return views().find((view) => view.name === current.name.trim())?.revision ?? current.expected;
  });

  const canStep = computed(() => {
    const current = draft();
    const head = viewHead();
    return Boolean(current && head && current.saved && current.revision === head && current.name.trim());
  });

  const activeRevision = computed(() => drafts()[active()]?.revision ?? null);
  const draftFocus = computed(() => draft()?.focus ?? -1);
  // Writable values that reset when the destination/draft changes.
  const commentDraft = linkedSignal(() => {
    active();
    draftFocus();
    return "";
  });
  const pasteAtOverride = linkedSignal<number | null>(() => {
    active();
    activeRevision();
    return null;
  });

  const focusedMarks = computed(() => {
    const focus = draftFocus();
    return focus >= 0 ? marks().filter((mark) => mark.index === focus + 1) : [];
  });

  const pinnedMarks = computed(() => marks().filter((mark) => mark.kind === "pin"));

  const contextStale = computed(() => {
    const preview = contextPreview();
    const current = draft();
    return Boolean(preview && preview.revision !== current?.revision);
  });

  const disclosureStale = computed(() => {
    const current = disclosure();
    const currentDraft = draft();
    return Boolean(
      current
      && (current.revision !== currentDraft?.revision
        || current.result.include_attachments !== includeDisclosureAttachments()),
    );
  });

  const diffStale = computed(() => {
    const diff = diffResult();
    const current = draft();
    return Boolean(diff && diff.right !== current?.revision);
  });

  // Load marks for the active revision.
  effect(() => {
    const revision = activeRevision();
    const seq = ++marksSeq;
    cleanup(() => {
      if (marksSeq === seq) marksSeq += 1;
    });
    queueMicrotask(() => {
      if (seq !== marksSeq) return;
      marks.set([]);
      marksError.set(null);
      if (!revision) return;
      void (async () => {
        try {
          const list = await studioApi<StudioMark[]>({ op: "marks", revision });
          if (seq !== marksSeq) return;
          marks.set(list);
          marksError.set(null);
        } catch (cause) {
          if (seq !== marksSeq) return;
          marks.set([]);
          marksError.set(errorMessage(cause, "Could not load annotations"));
        }
      })();
    });
  });

  const currentPasteAt = computed(() => {
    const current = draft();
    if (!current) return 1;
    return currentPastePosition(current.selected, current.focus, current.items.length, pasteAtOverride());
  });

  const canDiff = computed(() => {
    const current = draft();
    const head = viewHead();
    return current ? Boolean(head && head !== current.revision) : false;
  });

  function updateDraft(destination: StudioDestination, patch: Partial<Draft>) {
    drafts.update((current) => {
      const target = current[destination];
      if (!target) return current;
      return { ...current, [destination]: { ...target, ...patch } };
    });
  }

  async function run(work: () => Promise<void>): Promise<boolean> {
    if (busyRef) return false;
    busyRef = true;
    busy.set(true);
    actionError.set(null);
    notice.set(null);
    try {
      await work();
      return true;
    } catch (cause) {
      actionError.set(errorMessage(cause, "Studio request failed"));
      return false;
    } finally {
      busyRef = false;
      busy.set(false);
    }
  }

  function handleDraftStateChange(state: { selected: number[]; focus: number }) {
    const current = draft();
    if (!current) return;
    updateDraft(active(), {
      selected: normalizeSelection(state.selected, current.items.length),
      focus: clampDraftFocus(state.focus, current.items.length),
    });
  }

  function applyEdits(edits: StudioEdit[], description: string) {
    const currentDraft = draft();
    if (!currentDraft) return;
    const destination = active();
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
      notice.set(`${description} Working revision ${revisionLabel(result.revision)} is local and unsaved.`);
    });
  }

  function applySelection(action: "keep" | "exclude") {
    const current = draft();
    if (!current || busy()) return;
    const indices = normalizeSelection(current.selected, current.items.length);
    if (indices.length === 0) {
      actionError.set("Select at least one item first.");
      return;
    }
    if (action === "keep" && indices.length === current.items.length) {
      notice.set("Every item is already kept.");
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
    const currentDraft = draft();
    if (!currentDraft || busy()) return;
    const order = movePermutation(currentDraft.items.length, fromPosition, toPosition);
    if (!order) return;
    const destination = active();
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
      notice.set(message);
      announce.set(message);
    });
  }

  function replaceFieldText(position: number, path: string, text: string) {
    if (!draft() || busy()) return;
    applyEdits(
      [replaceFieldEdit(position, path, text)],
      `Updated text in ${path} on item ${position} in the draft.`,
    );
  }

  function maskFields(position: number, paths: string[]) {
    if (!draft() || busy()) return;
    const edits = maskFieldEdits(position, paths);
    if (edits.length === 0) {
      actionError.set("Path must be a JSON Pointer such as /text.");
      return;
    }
    applyEdits(
      edits,
      `Masked ${edits.length} field(s) on item ${position}. The captured source revision is unchanged.`,
    );
  }

  function performFieldAction(action: StudioFieldAction, context: StudioFieldActionContext) {
    const currentDraft = draft();
    if (!currentDraft || busy()) return;
    if (currentDraft.revision !== context.revision) {
      actionError.set("The draft revision changed; close the dialog and try the field action again.");
      return;
    }
    const destination = active();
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
      notice.set(
        `${action.label} created derived revision ${revisionLabel(result.revision)} from ${revisionLabel(originalRevision)}. The original revision, earlier revisions, and captured source remain stored and addressable; nothing was uploaded or shared.`,
      );
    });
  }

  function runFieldAction(action: StudioFieldAction, context: StudioFieldActionContext) {
    if (!draft() || busy()) return;
    if (context.fields.length === 0) {
      actionError.set("Select at least one visible field for this action.");
      return;
    }
    if (action.confirmation) {
      pendingFieldAction.set({ action, context });
      return;
    }
    performFieldAction(action, context);
  }

  function confirmFieldAction(key?: string) {
    const pending = pendingFieldAction();
    if (!pending || busy()) return;
    pendingFieldAction.set(null);
    if (pending.action.confirmation?.requiresKey && !key) {
      actionError.set("Enter the 64-character hexadecimal field key.");
      return;
    }
    const context: StudioFieldActionContext = pending.action.confirmation?.requiresKey && key
      ? { ...pending.context, key }
      : pending.context;
    performFieldAction(pending.action, context);
  }

  function cancelFieldAction() {
    pendingFieldAction.set(null);
  }

  function attachAttachment(input: Omit<StudioAttachmentAttachInput, "revision">): Promise<boolean> {
    const currentDraft = draft();
    if (!currentDraft) {
      actionError.set("Open a Studio draft before adding attachments.");
      return Promise.resolve(false);
    }
    const destination = active();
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
      notice.set(
        `Added attachment "${label}" as derived revision ${revisionLabel(result.revision)}. Original revision ${revisionLabel(currentDraft.revision)} stays stored and addressable; nothing was uploaded or shared.`,
      );
    });
  }

  function detachAttachment(input: Omit<StudioAttachmentDetachInput, "revision">): Promise<boolean> {
    const currentDraft = draft();
    if (!currentDraft) {
      actionError.set("Open a Studio draft before removing attachments.");
      return Promise.resolve(false);
    }
    const destination = active();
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
      notice.set(
        `Removed attachment reference "${label}" as derived revision ${revisionLabel(result.revision)}. Original revision ${revisionLabel(currentDraft.revision)} and earlier revisions remain stored; ${result.remaining_refs} other reference(s) still use this payload.`,
      );
    });
  }

  function renameDraft(name: string) {
    const current = draft();
    if (!current) return;
    const matched = views().find((view) => view.name === name.trim());
    updateDraft(active(), {
      name,
      expected: matched?.revision ?? null,
      saved: matched?.revision === current.revision,
    });
  }

  function selectDestination(destination: StudioDestination) {
    active.set(destination);
    actionError.set(null);
    notice.set(null);
    const next = drafts()[destination];
    const saved = next ? views().find((view) => view.name === next.name.trim()) : undefined;
    if (saved) {
      void refreshHistory(saved.name);
    } else {
      history.set([]);
      historyName.set(null);
      historyError.set(null);
    }
  }

  function requestSaveVersion() {
    const current = draft();
    if (!current || busy()) return;
    const name = current.name.trim();
    if (!name) {
      actionError.set("Give this version a name before saving.");
      return;
    }
    if (viewsError()) {
      actionError.set(
        "Saved views are unavailable, so version conflict state is unknown. Retry Views before moving a named version.",
      );
      return;
    }
    const known = views().find((view) => view.name === name);
    if (known && known.revision !== current.revision) {
      // The seeded or edited draft must never silently replace a saved head.
      confirm.set({ kind: "save", name, head: known.revision, revision: current.revision });
      return;
    }
    void performSaveVersion(name);
  }

  function performSaveVersion(name: string) {
    const currentDraft = draft();
    if (!currentDraft || busy()) return;
    const destination = active();
    void run(async () => {
      const known = views().find((view) => view.name === name);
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
        notice.set(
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
    const current = draft();
    if (!current || busy()) return;
    const name = current.name.trim();
    if (!name) {
      actionError.set("Save a named version before undo or redo.");
      return;
    }
    const head = views().find((view) => view.name === name)?.revision ?? current.expected;
    if (!head) {
      actionError.set("Save a named version before undo or redo.");
      return;
    }
    if (!current.saved || current.revision !== head) {
      actionError.set("Save the working revision first; undo or redo would replace the unsaved draft.");
      return;
    }
    void run(async () => {
      const result = await studioApi<StudioItems>({ op: kind, name, expected: head });
      updateDraft(active(), {
        revision: result.revision,
        items: result.items,
        selected: [],
        focus: clampDraftFocus(current.focus, result.items.length),
        expected: result.revision,
        saved: true,
      });
      await refreshViews();
      await refreshHistory(name);
      notice.set(
        `${kind === "undo" ? "Undid" : "Redid"} view "${name}" to ${revisionLabel(result.revision)}. The active draft was replaced with the returned items.`,
      );
    });
  }

  function loadView(view: StudioView) {
    if (busy()) return;
    void run(async () => {
      const result = await studioApi<StudioItems>({ op: "show", revision: view.revision });
      updateDraft(active(), {
        name: view.name,
        revision: result.revision,
        items: result.items,
        selected: [],
        focus: clampDraftFocus(0, result.items.length),
        expected: view.revision,
        saved: true,
      });
      await refreshHistory(view.name);
      notice.set(`Loaded view "${view.name}" at ${revisionLabel(view.revision)} into the ${active()} draft.`);
    });
  }

  function loadRevision(entry: StudioHistoryEntry) {
    if (busy()) return;
    void run(async () => {
      const result = await studioApi<StudioItems>({ op: "show", revision: entry.revision });
      updateDraft(active(), {
        revision: result.revision,
        items: result.items,
        selected: [],
        focus: clampDraftFocus(0, result.items.length),
        saved: false,
      });
      notice.set(
        `Loaded historical revision ${revisionLabel(entry.revision)} as an unsaved draft. The view head did not move.`,
      );
    });
  }

  function requestFork() {
    const current = draft();
    if (!current || busy()) return;
    confirm.set({ kind: "fork", revision: current.revision, itemCount: current.items.length });
  }

  function performFork(revision: string) {
    void run(async () => {
      const result = await studioApi<StudioFork>({ op: "fork", revision });
      branchResult.set(result);
      notice.set(
        `Created local branch session ${result.session_id} from ${revisionLabel(revision)}. The parent revision and saved views are unchanged; nothing was uploaded or shared.`,
      );
    });
  }

  function requestForkRevision(revision: string, itemCount: number) {
    if (busy()) return;
    confirm.set({ kind: "fork", revision, itemCount });
  }

  function openRevisionItems(revision: string, items: StudioItem[]) {
    if (!draft() || busy()) return;
    const destination = active();
    updateDraft(destination, {
      revision,
      items,
      selected: [],
      focus: clampDraftFocus(0, items.length),
      saved: false,
    });
    actionError.set(null);
    notice.set(
      `Opened merged revision ${revisionLabel(revision)} in the ${destination} draft as an unsaved working revision. The saved view head did not move.`,
    );
    announce.set(`Opened revision ${revisionLabel(revision)} in the ${destination} draft.`);
  }

  function confirmFork() {
    const pending = confirm();
    if (!pending || pending.kind !== "fork") return;
    const revision = pending.revision;
    confirm.set(null);
    performFork(revision);
  }

  function confirmSaveHead() {
    const pending = confirm();
    if (!pending || pending.kind !== "save") return;
    const name = pending.name;
    confirm.set(null);
    void performSaveVersion(name);
  }

  function previewContext() {
    const current = draft();
    if (!current || busy()) return;
    const budgetCheck = validateContextBudget(contextBudget());
    if (!budgetCheck.ok) {
      actionError.set(budgetCheck.error);
      return;
    }
    const budget = budgetCheck.budget;
    const revision = current.revision;
    void run(async () => {
      const preview = await studioApi<StudioContext>({
        op: "context",
        revision,
        budget_tokens: budget,
      });
      contextPreview.set({ revision, preview });
      notice.set(
        `Previewed rebuild context for ${revisionLabel(revision)} at a ${budget} token budget. No model was invoked and nothing was sent.`,
      );
    });
  }

  function previewDisclosure() {
    const current = draft();
    if (!current || busy()) return;
    const revision = current.revision;
    void run(async () => {
      const result = await studioApi<StudioDisclosure>({
        op: "disclose",
        revision,
        export: true,
        include_attachments: includeDisclosureAttachments(),
      });
      disclosure.set({ revision, result });
      notice.set(
        `Projected the share disclosure for ${revisionLabel(revision)}. Nothing was shared, uploaded, or linked.`,
      );
    });
  }

  function saveCheckpoint() {
    const current = draft();
    if (!current || busy()) return;
    const name = checkpointName().trim();
    if (!name) {
      actionError.set("Name the checkpoint before saving.");
      return;
    }
    const revision = current.revision;
    void run(async () => {
      await studioApi<{ checkpoint: string; revision: string }>({
        op: "checkpoint",
        name,
        revision,
      });
      checkpointName.set("");
      await refreshCheckpoints();
      notice.set(
        `Saved checkpoint "${name}" at ${revisionLabel(revision)}. Checkpoints never move a view head.`,
      );
    });
  }

  function loadCheckpoint(checkpoint: StudioCheckpoint) {
    if (busy()) return;
    const destination = active();
    void run(async () => {
      const result = await studioApi<StudioItems>({ op: "restore", checkpoint: checkpoint.name });
      updateDraft(destination, {
        revision: result.revision,
        items: result.items,
        selected: [],
        focus: clampDraftFocus(0, result.items.length),
        saved: false,
      });
      notice.set(
        `Loaded checkpoint "${checkpoint.name}" at ${revisionLabel(result.revision)} as an unsaved draft. The view head did not move.`,
      );
    });
  }

  function toggleMarkAt(index: number, kind: StudioMarkKind) {
    const current = draft();
    if (!current || busy()) return;
    if (index < 1 || index > current.items.length) {
      actionError.set("Focus an item before annotating it.");
      return;
    }
    const revision = current.revision;
    const adding = !marks().some((mark) => mark.index === index && mark.kind === kind);
    void run(async () => {
      const list = await studioApi<StudioMark[]>({
        op: "mark",
        revision,
        index,
        kind,
        ...(adding ? { label: "" } : {}),
      });
      marks.set(list);
      marksError.set(null);
      notice.set(
        adding
          ? `Added ${markKindLabel(kind).toLowerCase()} on item ${index}. Annotations stay local to revision ${revisionLabel(revision)}.`
          : `Removed ${markKindLabel(kind).toLowerCase()} on item ${index}.`,
      );
    });
  }

  function toggleMark(kind: StudioMarkKind) {
    const current = draft();
    if (!current || busy()) return;
    if (current.focus < 0) {
      actionError.set("Focus an item before annotating it.");
      return;
    }
    toggleMarkAt(current.focus + 1, kind);
  }

  function focusPosition(position: number) {
    const current = draft();
    if (!current) return;
    updateDraft(active(), { focus: clampDraftFocus(position - 1, current.items.length) });
  }

  function addComment() {
    const current = draft();
    if (!current || busy()) return;
    if (current.focus < 0) {
      actionError.set("Focus an item before commenting.");
      return;
    }
    const label = commentDraft().trim();
    if (!label) {
      actionError.set("Write a comment first.");
      return;
    }
    const revision = current.revision;
    const index = current.focus + 1;
    void run(async () => {
      const list = await studioApi<StudioMark[]>({
        op: "mark",
        revision,
        index,
        kind: "comment",
        label,
      });
      marks.set(list);
      marksError.set(null);
      commentDraft.set("");
      notice.set(`Saved a comment on item ${index}.`);
    });
  }

  function removeComment() {
    const current = draft();
    if (!current || busy() || current.focus < 0) return;
    const revision = current.revision;
    const index = current.focus + 1;
    void run(async () => {
      const list = await studioApi<StudioMark[]>({ op: "mark", revision, index, kind: "comment" });
      marks.set(list);
      marksError.set(null);
      notice.set(`Removed the comment on item ${index}.`);
    });
  }

  function keepPinned() {
    const current = draft();
    if (!current || busy()) return;
    const pins = pinnedMarks();
    if (pins.length === 0) {
      actionError.set("Pin at least one item first.");
      return;
    }
    const revision = current.revision;
    const destination = active();
    void run(async () => {
      const result = await studioApi<StudioItems>({ op: "pinned", revision });
      updateDraft(destination, {
        revision: result.revision,
        items: result.items,
        selected: [],
        focus: result.items.length > 0 ? 0 : -1,
        saved: false,
      });
      notice.set(
        `Created unsaved revision ${revisionLabel(result.revision)} from ${pins.length} pinned item(s). The view head did not move.`,
      );
    });
  }

  function previewDiff() {
    const current = draft();
    if (!current || busy()) return;
    const head = views().find((view) => view.name === current.name.trim())?.revision ?? current.expected;
    if (!head) {
      actionError.set("Save a named version before comparing.");
      return;
    }
    if (head === current.revision) {
      actionError.set("The draft already matches the saved head.");
      return;
    }
    const right = current.revision;
    void run(async () => {
      const result = await studioApi<StudioDiff>({ op: "diff", left: head, right });
      diffResult.set({ left: head, right, changes: result.changes });
      notice.set(
        `Compared saved head ${revisionLabel(head)} with draft ${revisionLabel(right)}: ${result.changes.length} changed item(s).`,
      );
    });
  }

  function addComposeSource() {
    const reference = composeInput().trim();
    if (!reference || busy()) return;
    void run(async () => {
      const result = await studioApi<StudioItems>({ op: "capture", source: reference });
      composeParts.update((current) => [
        ...current,
        { source: reference, revision: result.revision, itemCount: result.items.length },
      ]);
      composeInput.set("");
      notice.set(
        `Captured ${reference} at ${revisionLabel(result.revision)} for composition. Nothing was sent or uploaded.`,
      );
    });
  }

  function addActiveRevision() {
    const current = draft();
    if (!current) return;
    const label = source() || "active draft";
    composeParts.update((currentParts) => [
      ...currentParts,
      { source: label, revision: current.revision, itemCount: current.items.length },
    ]);
  }

  function addPaneToCompose(option: { source: string; revision: string; itemCount: number }) {
    composeParts.update((current) => [
      ...current,
      { source: option.source, revision: option.revision, itemCount: option.itemCount },
    ]);
    notice.set(`Added ${option.source} at ${revisionLabel(option.revision)} to the compose queue.`);
  }

  function moveComposePart(index: number, direction: -1 | 1) {
    const target = index + direction;
    composeParts.update((current) => {
      if (target < 0 || target >= current.length) return current;
      const next = [...current];
      [next[index], next[target]] = [next[target], next[index]];
      return next;
    });
  }

  function removeComposePart(index: number) {
    composeParts.update((current) => current.filter((_, partIndex) => partIndex !== index));
  }

  function composeDraft() {
    const current = draft();
    if (!current || busy()) return;
    const parts = composeParts();
    if (parts.length === 0) {
      actionError.set("Add at least one revision to compose.");
      return;
    }
    const revisions = parts.map((part) => part.revision);
    const destination = active();
    void run(async () => {
      const result = await studioApi<StudioItems>({ op: "compose", revisions });
      updateDraft(destination, {
        revision: result.revision,
        items: result.items,
        selected: [],
        focus: result.items.length > 0 ? 0 : -1,
        saved: false,
      });
      notice.set(
        `Composed ${revisions.length} revision(s) into local draft ${revisionLabel(result.revision)}. Preview only; nothing was uploaded or shared.`,
      );
    });
  }

  async function addPane(reference: string): Promise<boolean> {
    const trimmed = reference.trim();
    if (!trimmed || busyRef) return false;
    busyRef = true;
    busy.set(true);
    actionError.set(null);
    notice.set(null);
    try {
      const result = await studioApi<StudioItems>({ op: "capture", source: trimmed });
      panes.update((current) => {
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
      notice.set(
        `Captured ${trimmed} at ${revisionLabel(result.revision)} as a read-only pane beside the active draft. Nothing was sent or uploaded.`,
      );
      return true;
    } catch (cause) {
      actionError.set(errorMessage(cause, `Could not capture ${trimmed}`));
      return false;
    } finally {
      busyRef = false;
      busy.set(false);
    }
  }

  function updatePaneState(sourceKey: string, state: { selected: number[]; focus: number }) {
    panes.update((current) => current.map((pane) => {
      if (pane.source !== sourceKey) return pane;
      return {
        ...pane,
        selected: normalizeSelection(state.selected, pane.items.length),
        focus: clampDraftFocus(state.focus, pane.items.length),
      };
    }));
  }

  function removePane(sourceKey: string) {
    panes.update((current) => current.filter((pane) => pane.source !== sourceKey));
  }

  function addPaneRevisionToCompose(sourceKey: string) {
    const pane = panes().find((entry) => entry.source === sourceKey);
    if (!pane) return;
    addPaneToCompose({ source: pane.source, revision: pane.revision, itemCount: pane.items.length });
  }

  function copyPane(sourceKey: string) {
    const pane = panes().find((entry) => entry.source === sourceKey);
    if (!pane || busy()) return;
    const entries = collectClipboardEntries(
      pane.revision,
      pane.items,
      normalizeSelection(pane.selected, pane.items.length),
    );
    if (entries.length === 0) {
      actionError.set("Select at least one item in this pane to copy.");
      return;
    }
    clipboard.set(entries);
    pasteAtOverride.set(null);
    actionError.set(null);
    notice.set(
      `Copied ${entries.length} item reference(s) from ${pane.source} to the internal clipboard. Original references were preserved and the source revision is unchanged.`,
    );
  }

  function copyDraftSelection() {
    const current = draft();
    if (!current || busy()) return;
    const entries = collectClipboardEntries(
      current.revision,
      current.items,
      normalizeSelection(current.selected, current.items.length),
    );
    if (entries.length === 0) {
      actionError.set("Select at least one item in the active draft to copy.");
      return;
    }
    clipboard.set(entries);
    pasteAtOverride.set(null);
    actionError.set(null);
    notice.set(
      `Copied ${entries.length} item reference(s) from the ${active()} draft to the internal clipboard. Original references were preserved; nothing left this page.`,
    );
  }

  function cutDraftSelection() {
    const currentDraft = draft();
    if (!currentDraft || busy()) return;
    const destination = active();
    const indices = normalizeSelection(currentDraft.selected, currentDraft.items.length);
    if (indices.length === 0) {
      actionError.set("Select at least one item in the active draft to cut.");
      return;
    }
    // Non-destructive cut: stage references first, then derive an exclusion
    // revision for this draft only. Source and pre-cut revisions stay intact.
    const entries = collectClipboardEntries(currentDraft.revision, currentDraft.items, indices);
    clipboard.set(entries);
    pasteAtOverride.set(null);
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
      notice.set(
        `Cut ${indices.length} item(s) to the internal clipboard and excluded them from the ${destination} draft. The captured source revision and pre-cut revision ${revisionLabel(currentDraft.revision)} stay addressable.`,
      );
    });
  }

  function pasteClipboard() {
    const currentDraft = draft();
    if (!currentDraft || busy()) return;
    const at = currentPasteAt();
    const planned = planPaste({
      targetRevision: currentDraft.revision,
      targetCount: currentDraft.items.length,
      at,
      entries: clipboard(),
    });
    if (!planned.ok) {
      actionError.set(planned.error);
      return;
    }
    const destination = active();
    const count = clipboard().length;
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
      pasteAtOverride.set(null);
      notice.set(
        `Pasted ${count} item reference(s) into the ${destination} draft at position ${at}: unsaved local revision ${revisionLabel(result.revision)}. Original references were preserved; no source revision was edited.`,
      );
    });
  }

  async function loadLibrary(): Promise<void> {
    if (libraryBusy()) return;
    libraryBusy.set(true);
    libraryError.set(null);
    try {
      const page = await studioApi<StudioLibraryList>({ op: "library_list", state: "active", limit: 50 });
      librarySessions.set(page.items);
    } catch (cause) {
      libraryError.set(errorMessage(cause, "Could not load sessions from the library"));
    } finally {
      libraryBusy.set(false);
    }
  }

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
    setAnnounce: (message: string) => announce.set(message),
    views,
    viewsError,
    history,
    historyName,
    historyError,
    checkpoints,
    checkpointsError,
    checkpointName,
    setCheckpointName: (value: string) => checkpointName.set(value),
    contextBudget,
    setContextBudget: (value: string) => contextBudget.set(value),
    contextPreview,
    contextStale,
    disclosure,
    disclosureStale,
    includeDisclosureAttachments,
    setIncludeDisclosureAttachments: (value: boolean) => includeDisclosureAttachments.set(value),
    diffResult,
    diffStale,
    focusedItem,
    focusedMarks,
    pinnedMarks,
    marks,
    marksError,
    commentDraft,
    setCommentDraft: (value: string) => commentDraft.set(value),
    panes,
    clipboard,
    linkPairs,
    setLinkPairs: (value: boolean) => linkPairs.set(value),
    librarySessions,
    libraryError,
    libraryBusy,
    composeInput,
    setComposeInput: (value: string) => composeInput.set(value),
    composeParts,
    refreshViews: () => void refreshViews(),
    reload: () => reloadKey.update((value) => value + 1),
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
      const name = drafts()[active()]?.name.trim();
      if (name) void refreshHistory(name);
    },
    refreshCheckpoints: () => void refreshCheckpoints(),
    loadLibrary: () => void loadLibrary(),
    openRevisionItems,
    requestForkRevision,
    confirmFork,
    confirmSaveHead,
    cancelConfirm: () => confirm.set(null),
    dismissError: () => actionError.set(null),
    dismissNotice: () => notice.set(null),
    dismissBranchResult: () => branchResult.set(null),
    changePasteAt: (value: number) =>
      pasteAtOverride.set(clampPastePosition(value, draft()?.items.length ?? 0)),
    clearClipboard: () => {
      clipboard.set([]);
      notice.set("Cleared the internal clipboard. No source revision was affected.");
    },
  };
}

export type StudioWorkbenchStore = ReturnType<typeof useStudioWorkbench>;
export type { BranchResult, Draft };
