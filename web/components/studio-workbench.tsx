"use client";

import Link from "next/link";
import { useCallback, useEffect, useRef, useState, type KeyboardEvent } from "react";
import {
  ArrowDown,
  ArrowUp,
  Bookmark,
  Cloud,
  Eye,
  GitBranch,
  History,
  Info,
  Layers,
  Loader2,
  MessageSquare,
  Pin,
  Redo2,
  RefreshCw,
  Save,
  Share2,
  ShieldCheck,
  Trash2,
  Undo2,
  X,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import {
  STUDIO_DESTINATIONS,
  STUDIO_MARKS,
  composeSummary,
  defaultDraftName,
  markKindLabel,
  revisionLabel,
  studioApi,
  studioItemAt,
  studioItemBody,
  studioItemJsonLength,
  studioItemStatus,
  studioItemTitle,
  studioJson,
  studioValueLabel,
  topLevelJsonPaths,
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
  type StudioMark,
  type StudioMarkKind,
  type StudioRequestPayload,
  type StudioView,
} from "@/lib/studio";
import { cn, formatBytes } from "@/lib/utils";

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

type ComposePart = {
  source: string;
  revision: string;
  itemCount: number;
};

type Phase = "idle" | "loading" | "ready" | "error";

const DESTINATION_PREVIEW: Record<StudioDestination, string> = {
  branch: "Branch preview — a local named view on this device. Saving does not create a repository branch, push to a remote, or upload anything.",
  cloud: "Cloud preview — nothing has been uploaded. Saving writes a local named view only; no cloud target is contacted.",
  share: "Share preview — no link exists and nothing has been sent. Saving writes a local named view only.",
};

const PREVIEW_ITEM_LIMIT = 80;
const PREVIEW_TEXT_LIMIT = 3_000;
const CONTEXT_BUDGET_DEFAULT = "8000";
const CONTEXT_MAX_TOKENS = 1_000_000;
const DISCLOSURE_RECORD_LIMIT = 12;
const DIFF_CHANGE_LIMIT = 12;

type Confirm =
  | { kind: "fork"; revision: string; itemCount: number }
  | { kind: "save"; name: string; head: string; revision: string };

function errorMessage(cause: unknown, fallback: string) {
  return cause instanceof Error && cause.message ? cause.message : fallback;
}

function clampFocus(focus: number, length: number) {
  if (length === 0) return -1;
  return Math.min(Math.max(focus, 0), length - 1);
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

function previewText(item: StudioItem) {
  const body = studioItemBody(item);
  if (!body) return "No text projection for this item; inspect the raw value.";
  return body.length > PREVIEW_TEXT_LIMIT
    ? `${body.slice(0, PREVIEW_TEXT_LIMIT)}\n… [truncated for preview]`
    : body;
}

function historyDetail(entry: StudioHistoryEntry) {
  return Object.entries(entry)
    .filter(([key, value]) => key !== "revision" && value !== null && value !== undefined && value !== "")
    .slice(0, 4)
    .map(([key, value]) => `${key}=${typeof value === "string" ? value : JSON.stringify(value)}`)
    .join(" · ");
}

function destinationIcon(destination: StudioDestination) {
  if (destination === "branch") return GitBranch;
  if (destination === "cloud") return Cloud;
  return Share2;
}

function costLabel(preview: StudioContext) {
  const { cost } = preview;
  if (cost.priced && cost.cost_microdollars !== null) {
    return `$${(cost.cost_microdollars / 1_000_000).toFixed(4)}`;
  }
  if (!cost.model) return "—";
  return cost.note ?? "unpriced";
}

export function StudioWorkbench({ source }: { source: string }) {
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
  const [maskPath, setMaskPath] = useState("/text");
  const [replacePath, setReplacePath] = useState("/text");
  const [replaceValue, setReplaceValue] = useState("");
  const [replaceAsJson, setReplaceAsJson] = useState(false);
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
  const [reloadKey, setReloadKey] = useState(0);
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

  const run = useCallback(async (work: () => Promise<void>) => {
    if (busyRef.current) return;
    busyRef.current = true;
    setBusy(true);
    setActionError(null);
    setNotice(null);
    try {
      await work();
    } catch (cause) {
      setActionError(errorMessage(cause, "Studio request failed"));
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

  function setSelection(mode: "all" | "none" | "invert") {
    setDrafts((current) => {
      const currentDraft = current[active];
      if (!currentDraft) return current;
      const all = currentDraft.items.map((_, index) => index + 1);
      const selected = mode === "all"
        ? all
        : mode === "none"
          ? []
          : all.filter((position) => !currentDraft.selected.includes(position));
      return { ...current, [active]: { ...currentDraft, selected } };
    });
  }

  function toggleSelection(position: number, extend = false) {
    setDrafts((current) => {
      const currentDraft = current[active];
      if (!currentDraft) return current;
      let selected: number[];
      if (extend) {
        const anchor = Math.max(1, currentDraft.focus + 1);
        const [low, high] = position < anchor ? [position, anchor] : [anchor, position];
        const range = Array.from({ length: high - low + 1 }, (_, index) => low + index);
        selected = [...new Set([...currentDraft.selected, ...range])].sort((left, right) => left - right);
      } else {
        selected = currentDraft.selected.includes(position)
          ? currentDraft.selected.filter((entry) => entry !== position)
          : [...currentDraft.selected, position].sort((left, right) => left - right);
      }
      return { ...current, [active]: { ...currentDraft, selected, focus: position - 1 } };
    });
  }

  function moveFocus(next: number, extend: boolean) {
    setDrafts((current) => {
      const currentDraft = current[active];
      if (!currentDraft) return current;
      if (!extend || currentDraft.focus < 0) {
        return { ...current, [active]: { ...currentDraft, focus: next } };
      }
      const [low, high] = currentDraft.focus <= next
        ? [currentDraft.focus + 1, next + 1]
        : [next + 1, currentDraft.focus + 1];
      const range = Array.from({ length: high - low + 1 }, (_, index) => low + index);
      const selected = [...new Set([...currentDraft.selected, ...range])].sort((left, right) => left - right);
      return { ...current, [active]: { ...currentDraft, focus: next, selected } };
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

  async function applyEdit(edit: StudioEdit, description: string) {
    const currentDraft = draft;
    if (!currentDraft) return;
    const destination = active;
    await run(async () => {
      const result = await studioApi<StudioItems>({
        op: "edit",
        revision: currentDraft.revision,
        edits: [edit],
      });
      updateDraft(destination, {
        revision: result.revision,
        items: result.items,
        selected: [],
        focus: clampFocus(currentDraft.focus, result.items.length),
        saved: false,
      });
      setNotice(`${description} Working revision ${revisionLabel(result.revision)} is local and unsaved.`);
    });
  }

  function applySelection(action: "keep" | "exclude") {
    if (!draft || busy) return;
    const indices = [...draft.selected].sort((left, right) => left - right);
    if (indices.length === 0) {
      setActionError("Select at least one item first.");
      return;
    }
    if (action === "keep" && indices.length === draft.items.length) {
      setNotice("Every item is already kept.");
      return;
    }
    void applyEdit(
      { action, indices },
      action === "keep"
        ? `Kept ${indices.length} selected item(s).`
        : `Excluded ${indices.length} selected item(s).`,
    );
  }

  function moveFocusedItem(direction: -1 | 1) {
    if (!draft || busy || draft.focus < 0) return;
    const target = draft.focus + direction;
    if (target < 0 || target >= draft.items.length) return;
    const order = draft.items.map((_, index) => index + 1);
    [order[draft.focus], order[target]] = [order[target], order[draft.focus]];
    void run(async () => {
      const result = await studioApi<StudioItems>({
        op: "edit",
        revision: draft.revision,
        edits: [{ action: "order", indices: order }],
      });
      updateDraft(active, {
        revision: result.revision,
        items: result.items,
        selected: [],
        focus: target,
        saved: false,
      });
      setNotice(`Moved item ${draft.focus + 1} to position ${target + 1} in local revision ${revisionLabel(result.revision)}.`);
    });
  }

  function applyMask() {
    if (!draft || busy) return;
    if (draft.focus < 0) {
      setActionError("Focus an item before masking a field.");
      return;
    }
    const path = maskPath.trim();
    if (!path.startsWith("/")) {
      setActionError("Path must be a JSON Pointer such as /text.");
      return;
    }
    void applyEdit(
      { action: "mask", index: draft.focus + 1, path },
      `Masked ${path} on item ${draft.focus + 1}. The captured source revision is unchanged.`,
    );
  }

  function applyReplace() {
    if (!draft || busy) return;
    if (draft.focus < 0) {
      setActionError("Focus an item before replacing a field.");
      return;
    }
    const path = replacePath.trim();
    if (!path.startsWith("/")) {
      setActionError("Path must be a JSON Pointer such as /text.");
      return;
    }
    let value: unknown = replaceValue;
    if (replaceAsJson) {
      try {
        value = JSON.parse(replaceValue);
      } catch {
        setActionError("Replace value is not valid JSON.");
        return;
      }
    }
    void applyEdit(
      { action: "replace", index: draft.focus + 1, path, value },
      `Replaced ${path} on item ${draft.focus + 1} in the draft.`,
    );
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
        focus: clampFocus(draft.focus, result.items.length),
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
        focus: clampFocus(0, result.items.length),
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
        focus: clampFocus(0, result.items.length),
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
    if (!Number.isSafeInteger(budget) || budget < 1 || budget > CONTEXT_MAX_TOKENS) {
      setActionError(`Token budget must be a whole number between 1 and ${CONTEXT_MAX_TOKENS}.`);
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
        focus: clampFocus(0, result.items.length),
        saved: false,
      });
      setNotice(
        `Loaded checkpoint "${checkpoint.name}" at ${revisionLabel(result.revision)} as an unsaved draft. The view head did not move.`,
      );
    });
  }

  function toggleMark(kind: StudioMarkKind) {
    if (!draft || busy) return;
    if (draft.focus < 0) {
      setActionError("Focus an item before annotating it.");
      return;
    }
    const revision = draft.revision;
    const index = draft.focus + 1;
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
      setComposeParts((current) =>
        current.some((part) => part.revision === result.revision)
          ? current
          : [...current, { source: reference, revision: result.revision, itemCount: result.items.length }]);
      setComposeInput("");
      setNotice(`Captured ${reference} at ${revisionLabel(result.revision)} for composition. Nothing was sent or uploaded.`);
    });
  }

  function addActiveRevision() {
    if (!draft) return;
    setComposeParts((current) =>
      current.some((part) => part.revision === draft.revision)
        ? current
        : [...current, { source: source || "active draft", revision: draft.revision, itemCount: draft.items.length }]);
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

  function composeDraft() {
    if (!draft || busy) return;
    if (composeParts.length === 0) {
      setActionError("Add at least one revision to compose.");
      return;
    }
    const revisions = composeParts.map((part) => part.revision);
    void run(async () => {
      const result = await studioApi<StudioItems>({ op: "compose", revisions });
      updateDraft(active, {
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

  function handleListKeyDown(event: KeyboardEvent<HTMLDivElement>) {
    const target = event.target as HTMLElement;
    if (target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement || target instanceof HTMLSelectElement) {
      return;
    }
    const currentDraft = drafts[active];
    if (!currentDraft || currentDraft.items.length === 0) return;
    const focus = currentDraft.focus;
    if (event.key === "ArrowDown" || event.key === "j") {
      event.preventDefault();
      moveFocus(focus < 0 ? 0 : Math.min(currentDraft.items.length - 1, focus + 1), event.shiftKey);
      return;
    }
    if (event.key === "ArrowUp" || event.key === "k") {
      event.preventDefault();
      moveFocus(focus < 0 ? 0 : Math.max(0, focus - 1), event.shiftKey);
      return;
    }
    if (event.key === "Home" || event.key === "End") {
      event.preventDefault();
      moveFocus(event.key === "Home" ? 0 : currentDraft.items.length - 1, event.shiftKey);
      return;
    }
    if (event.key === " ") {
      event.preventDefault();
      toggleSelection(Math.max(1, focus + 1), event.shiftKey);
      return;
    }
    if (event.key === "Escape") {
      setSelection("none");
      return;
    }
    if (event.key === "a" && !event.metaKey && !event.ctrlKey && !event.altKey) {
      setSelection("all");
      return;
    }
    if (event.key === "i" && !event.metaKey && !event.ctrlKey && !event.altKey) {
      setSelection("invert");
      return;
    }
    if (event.key === "x" || event.key === "Delete" || event.key === "Backspace") {
      event.preventDefault();
      applySelection("exclude");
    }
  }

  if (phase === "idle") {
    return (
      <section className="border border-rule bg-card p-5">
        <div className="flex items-center gap-2 text-xs font-semibold"><Layers className="h-3.5 w-3.5 text-muted" /> Session Studio</div>
        <p className="mt-2 max-w-xl text-xs text-muted">
          Studio opens from a real session. Pick one in the library, then choose Studio to capture its history and build
          independent branch, cloud, and share drafts with previews.
        </p>
        <Button asChild variant="outline" size="sm" className="mt-3"><Link href="/library">Browse sessions</Link></Button>
      </section>
    );
  }

  if (phase === "loading" || phase === "error" || !draft) {
    return (
      <section className="border border-rule bg-card p-5">
        <div className="flex items-center gap-2 text-xs font-semibold">
          {phase === "loading" ? <Loader2 className="h-3.5 w-3.5 animate-spin text-muted" /> : <Info className="h-3.5 w-3.5 text-danger" />}
          {phase === "loading" ? "Capturing session" : "Studio could not open this session"}
        </div>
        <p className="mt-2 break-all font-mono text-[10px] text-muted">{source || "No source session"}</p>
        {actionError ? <p role="alert" className="mt-2 text-xs text-danger">{actionError}</p> : null}
        {phase === "error" ? (
          <Button variant="outline" size="sm" className="mt-3" onClick={() => setReloadKey((value) => value + 1)}>
            <RefreshCw className="h-3.5 w-3.5" /> Retry capture
          </Button>
        ) : null}
      </section>
    );
  }

  const ActiveIcon = destinationIcon(active);
  const previewItems = draft.items.slice(0, PREVIEW_ITEM_LIMIT);
  const paths = focusedItem ? topLevelJsonPaths(focusedItem.value) : [];

  return (
    <div className="space-y-3">
      <section className="border border-rule bg-card">
        <div className="flex flex-wrap items-center gap-2 border-b border-rule px-3 py-2">
          <span className="text-[10px] uppercase tracking-wide text-muted">Source</span>
          <code className="min-w-0 break-all font-mono text-[11px] text-ink">{source}</code>
          <span className="font-mono text-[10px] text-muted">captured revision {revisionLabel(seedRevision)}</span>
          <div className="ml-auto flex flex-wrap items-center gap-1">
            <Button size="sm" variant="outline" onClick={() => void refreshViews()} disabled={busy}>
              <RefreshCw className="h-3.5 w-3.5" /> Views
            </Button>
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-2 px-3 py-2">
          <div className="flex flex-wrap gap-1" role="tablist" aria-label="Studio destinations">
            {STUDIO_DESTINATIONS.map((destination) => {
              const Icon = destinationIcon(destination.key);
              const destinationDraft = drafts[destination.key];
              const selected = active === destination.key;
              return (
                <button
                  key={destination.key}
                  type="button"
                  role="tab"
                  aria-selected={selected}
                  title={destination.description}
                  onClick={() => selectDestination(destination.key)}
                  className={cn(
                    "inline-flex h-7 items-center gap-1.5 rounded-md border px-2.5 text-[11px] font-medium transition-colors",
                    selected
                      ? "border-ink bg-ink text-paper"
                      : "border-rule bg-card text-ink hover:bg-surface",
                  )}
                >
                  <Icon className="h-3.5 w-3.5" />
                  {destination.label}
                  <span className="font-mono text-[10px] opacity-70">
                    {destinationDraft ? revisionLabel(destinationDraft.revision) : "—"}
                  </span>
                </button>
              );
            })}
          </div>
          <label className="ml-auto flex items-center gap-1.5 text-[10px] text-muted">
            Version name
            <Input
              value={draft.name}
              onChange={(event) => renameDraft(event.target.value)}
              aria-label="Version name"
              className="h-7 w-52"
            />
          </label>
        </div>

        <div className="flex flex-wrap items-center gap-1 border-t border-rule px-3 py-2">
          <Button size="sm" variant="primary" onClick={requestSaveVersion} disabled={busy}>
            <Save className="h-3.5 w-3.5" /> Save version
          </Button>
          <Button size="sm" variant="outline" onClick={() => historyStep("undo")} disabled={busy || !canStep} title={canStep ? "Move the saved view head back" : "Save the working revision before undoing"}>
            <Undo2 className="h-3.5 w-3.5" /> Undo
          </Button>
          <Button size="sm" variant="outline" onClick={() => historyStep("redo")} disabled={busy || !canStep} title={canStep ? "Move the saved view head forward" : "Save the working revision before redoing"}>
            <Redo2 className="h-3.5 w-3.5" /> Redo
          </Button>
          <Button
            size="sm"
            variant="outline"
            onClick={requestFork}
            disabled={busy || draft.items.length === 0}
            title="Create a new local archive session from the active draft revision"
          >
            <GitBranch className="h-3.5 w-3.5" /> Create local branch
          </Button>
          {busy ? <span className="inline-flex items-center gap-1 text-[10px] text-muted"><Loader2 className="h-3 w-3 animate-spin" /> Working…</span> : null}
          <span className="ml-auto font-mono text-[10px] text-muted">
            draft {revisionLabel(draft.revision)} · view head {revisionLabel(viewHead)}
          </span>
        </div>

        <p className="border-t border-rule px-3 py-1.5 text-[10px] text-muted">
          Branch, Cloud, and Share are independent drafts. Switching tabs keeps each draft's items, revision, and saved
          view head; edits only affect the active draft.
        </p>

        {actionError ? (
          <div role="alert" className="flex items-start gap-2 border-t border-danger/40 bg-danger/5 px-3 py-2 text-[11px] text-danger">
            <Info className="mt-0.5 h-3 w-3 shrink-0" />
            <span className="min-w-0 flex-1 break-words">{actionError}</span>
            <button type="button" aria-label="Dismiss error" onClick={() => setActionError(null)} className="shrink-0"><X className="h-3 w-3" /></button>
          </div>
        ) : null}
        {notice ? (
          <div className="flex items-start gap-2 border-t border-rule bg-surface px-3 py-2 text-[11px] text-muted">
            <Info className="mt-0.5 h-3 w-3 shrink-0" />
            <span className="min-w-0 flex-1 break-words">{notice}</span>
            <button type="button" aria-label="Dismiss notice" onClick={() => setNotice(null)} className="shrink-0"><X className="h-3 w-3" /></button>
          </div>
        ) : null}
        {branchResult ? (
          <div className="flex items-start gap-2 border-t border-rule bg-verified/10 px-3 py-2 text-[11px] text-ink">
            <GitBranch className="mt-0.5 h-3 w-3 shrink-0 text-verified" />
            <span className="min-w-0 flex-1 break-words">
              Local branch session{" "}
              <code className="break-all font-mono text-[10px]">{branchResult.session_id}</code> was created from{" "}
              <span className="font-mono text-[10px]">{revisionLabel(branchResult.revision)}</span>. It was written to the
              local archive; nothing was uploaded, shared, or sent to a provider by this action.
            </span>
            <Link
              href={`/studio?source=${encodeURIComponent(branchResult.session_id)}`}
              className="shrink-0 font-medium text-accent underline underline-offset-2"
            >
              Open branch
            </Link>
            <button type="button" aria-label="Dismiss branch result" onClick={() => setBranchResult(null)} className="shrink-0"><X className="h-3 w-3" /></button>
          </div>
        ) : null}
      </section>

      <div className="grid grid-cols-1 gap-3 xl:grid-cols-[minmax(0,1fr)_380px]">
        <div className="min-w-0 space-y-3">
          <section className="border border-rule bg-card">
            <div className="flex h-10 items-center gap-2 border-b border-rule px-3">
              <ActiveIcon className="h-3.5 w-3.5 text-muted" />
              <h2 className="text-xs font-semibold">{active} draft items</h2>
              <span className="ml-auto font-mono text-[10px] text-muted">{draft.items.length} items · {revisionLabel(draft.revision)}</span>
            </div>
            <div className="flex flex-wrap items-center gap-1 border-b border-rule px-3 py-1.5">
              <Button size="sm" variant="outline" onClick={() => setSelection("all")} disabled={draft.items.length === 0}>All</Button>
              <Button size="sm" variant="outline" onClick={() => setSelection("none")} disabled={draft.selected.length === 0}>None</Button>
              <Button size="sm" variant="outline" onClick={() => setSelection("invert")} disabled={draft.items.length === 0}>Invert</Button>
              <span className="mx-1 h-4 w-px bg-rule" />
              <Button size="sm" variant="outline" onClick={() => applySelection("keep")} disabled={busy || draft.selected.length === 0}>Keep selected</Button>
              <Button size="sm" variant="outline" onClick={() => applySelection("exclude")} disabled={busy || draft.selected.length === 0}>Exclude selected</Button>
              <Button size="sm" variant="outline" onClick={() => moveFocusedItem(-1)} disabled={busy || draft.focus <= 0} title="Move the focused item up"><ArrowUp className="h-3.5 w-3.5" /></Button>
              <Button size="sm" variant="outline" onClick={() => moveFocusedItem(1)} disabled={busy || draft.focus < 0 || draft.focus >= draft.items.length - 1} title="Move the focused item down"><ArrowDown className="h-3.5 w-3.5" /></Button>
              <span className="ml-auto font-mono text-[10px] text-muted">{draft.selected.length} selected</span>
            </div>

            {draft.items.length === 0 ? (
              <p className="px-3 py-6 text-xs text-muted">This revision has no items. Capture a session with captured events or records first.</p>
            ) : (
              <div
                tabIndex={0}
                role="group"
                aria-label="Studio draft items. Arrow keys move focus, Space toggles selection, a selects all, x excludes."
                onKeyDown={handleListKeyDown}
                className="max-h-[560px] overflow-y-auto focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent"
              >
                {draft.items.map((item, index) => {
                  const position = index + 1;
                  const selected = draft.selected.includes(position);
                  const focused = draft.focus === index;
                  const itemMarks = marks.filter((mark) => mark.index === position);
                  return (
                    <div
                      key={index}
                      role="listitem"
                      onClick={(event) => toggleSelection(position, event.shiftKey)}
                      className={cn(
                        "flex cursor-pointer items-start gap-2 border-b border-rule/60 px-3 py-2 text-[11px]",
                        focused && "bg-surface",
                        selected && "bg-accent/10",
                      )}
                    >
                      <input
                        type="checkbox"
                        checked={selected}
                        onChange={() => toggleSelection(position)}
                        onClick={(event) => event.stopPropagation()}
                        aria-label={`Select item ${position}`}
                        className="mt-0.5"
                      />
                      <span className="w-8 shrink-0 pt-0.5 font-mono text-[10px] text-muted">#{position}</span>
                      <span className="mt-0.5 shrink-0 border border-rule px-1 text-[9px] uppercase text-muted">{item.kind}</span>
                      {itemMarks.length > 0 ? (
                        <span
                          className="mt-0.5 shrink-0 border border-accent/40 bg-accent/10 px-1 text-[9px] text-accent"
                          title={itemMarks
                            .map((mark) => `${markKindLabel(mark.kind)}${mark.label ? `: ${mark.label}` : ""}`)
                            .join("\n")}
                        >
                          {itemMarks.map((mark) => markKindLabel(mark.kind)).join(" · ")}
                        </span>
                      ) : null}
                      <span className="min-w-0 flex-1">
                        <span className="block truncate font-medium text-ink">{studioItemTitle(item)}</span>
                        <span className="block truncate font-mono text-[10px] text-muted">{item.source || "—"}</span>
                      </span>
                      <span className="shrink-0 font-mono text-[10px] text-muted">{studioItemAt(item)}</span>
                    </div>
                  );
                })}
              </div>
            )}

            <p className="border-t border-rule px-3 py-1.5 text-[10px] text-muted">
              Keyboard: ↑/↓ or j/k move, Shift+↑/↓ extends selection, Space toggles, a selects all, i inverts, x excludes,
              Esc clears. Indices in edit requests are 1-based display positions.
            </p>
          </section>

          <section className="border border-rule bg-card">
            <div className="flex h-10 flex-wrap items-center gap-2 border-b border-rule px-3">
              <Eye className="h-3.5 w-3.5 text-muted" />
              <h2 className="text-xs font-semibold">Preview</h2>
              <span className="border border-warn px-1.5 py-0.5 font-mono text-[9px] uppercase text-warn">Not sent</span>
              <span className="ml-auto font-mono text-[10px] text-muted">{revisionLabel(draft.revision)}</span>
            </div>
            <div className="space-y-2 p-3">
              <p className="text-[11px] text-muted">{DESTINATION_PREVIEW[active]}</p>
              <p className="font-mono text-[10px] text-muted">
                Projection of the daemon-returned items below. The original source revision stays unchanged, and this
                preview is not export bytes.
              </p>
              {previewItems.length === 0 ? (
                <p className="border border-rule px-3 py-4 text-xs text-muted">Nothing to preview.</p>
              ) : (
                previewItems.map((item, index) => (
                  <article key={index} className="border border-rule/70 bg-paper">
                    <header className="flex flex-wrap items-center gap-2 border-b border-rule/70 px-2 py-1 text-[10px]">
                      <span className="font-mono text-muted">#{index + 1}</span>
                      <span className="min-w-0 truncate font-medium">{studioItemTitle(item)}</span>
                      <span className="ml-auto shrink-0 font-mono text-muted">{item.kind} · {item.source || "—"}</span>
                    </header>
                    <pre className="max-h-64 overflow-auto whitespace-pre-wrap break-words p-2 font-mono text-[10px] text-ink/85">{previewText(item)}</pre>
                  </article>
                ))
              )}
              {draft.items.length > previewItems.length ? (
                <p className="text-[10px] text-muted">Showing the first {PREVIEW_ITEM_LIMIT} of {draft.items.length} items in the preview.</p>
              ) : null}
            </div>
          </section>

          {active === "share" ? (
            <section className="border border-rule bg-card">
              <div className="flex h-10 flex-wrap items-center gap-2 border-b border-rule px-3">
                <ShieldCheck className="h-3.5 w-3.5 text-muted" />
                <h2 className="text-xs font-semibold">Share disclosure</h2>
                <span className="border border-warn px-1.5 py-0.5 font-mono text-[9px] uppercase text-warn">Not shared</span>
                <Button
                  size="sm"
                  variant="outline"
                  className="ml-auto"
                  onClick={previewDisclosure}
                  disabled={busy}
                >
                  <Eye className="h-3.5 w-3.5" /> Preview disclosure
                </Button>
              </div>
              <div className="space-y-2 p-3">
                <p className="text-[11px] text-muted">
                  Builds the redacted projection a share would publish from this draft revision, with{" "}
                  <code className="font-mono">export:true</code> so the projected records are returned locally. The digest
                  identifies those exact bytes. No link is created and nothing is uploaded.
                </p>
                <label className="flex items-center gap-1.5 text-[10px] text-muted">
                  <input
                    type="checkbox"
                    checked={includeDisclosureAttachments}
                    onChange={(event) => setIncludeDisclosureAttachments(event.target.checked)}
                  />
                  Include attachment payloads (matches the default share policy)
                </label>
                {disclosureStale ? (
                  <p role="alert" className="border border-warn/50 bg-warn/5 px-2 py-1 text-[10px] text-warn">
                    {disclosure && disclosure.revision !== draft.revision
                      ? `This preview belongs to revision ${revisionLabel(disclosure.revision)}; the active draft has changed.`
                      : "The attachment setting changed."}{" "}
                    Preview again before relying on the digest.
                  </p>
                ) : null}
                {!disclosure ? (
                  <p className="border border-rule px-3 py-4 text-xs text-muted">
                    No disclosure preview yet. Previewing reads the local revision only.
                  </p>
                ) : (
                  <div className="space-y-2">
                    <div className="border border-rule bg-paper px-2 py-1.5">
                      <div className="text-[9px] uppercase tracking-wide text-muted">Digest</div>
                      <div className="break-all font-mono text-[10px] text-ink">{disclosure.result.digest}</div>
                    </div>
                    <dl className="grid grid-cols-2 gap-x-3 gap-y-1 text-[10px] sm:grid-cols-3">
                      <div><dt className="text-muted">scope</dt><dd className="break-all font-mono">{disclosure.result.scope}</dd></div>
                      <div><dt className="text-muted">records</dt><dd className="font-mono">{disclosure.result.record_count}</dd></div>
                      <div><dt className="text-muted">attachments</dt><dd className="font-mono">{disclosure.result.attachment_count} · {formatBytes(disclosure.result.attachment_bytes)}</dd></div>
                      <div><dt className="text-muted">record bytes</dt><dd className="font-mono">{formatBytes(disclosure.result.record_bytes)}</dd></div>
                      <div><dt className="text-muted">redactions</dt><dd className="font-mono">{disclosure.result.redactions}</dd></div>
                      <div><dt className="text-muted">attachments included</dt><dd className="font-mono">{disclosure.result.include_attachments ? "yes" : "no"}</dd></div>
                    </dl>
                    {disclosure.result.warnings.length > 0 ? (
                      <div className="border border-warn/50 bg-warn/5 px-2 py-1 text-[10px] text-warn">
                        Warnings: {disclosure.result.warnings.join(", ")}
                      </div>
                    ) : null}
                    <div className="text-[10px] font-medium text-muted">Projected records</div>
                    {disclosure.result.records.length === 0 ? (
                      <p className="text-[10px] text-muted">The projection has no records.</p>
                    ) : (
                      <ul className="divide-y divide-rule border border-rule">
                        {disclosure.result.records.slice(0, DISCLOSURE_RECORD_LIMIT).map((record, index) => (
                          <li key={`${record.ref}-${index}`} className="px-2 py-1">
                            <div className="truncate text-[10px]">{record.title}</div>
                            <div className="truncate font-mono text-[9px] text-muted">
                              {record.ref} · {record.parts} part(s) · {formatBytes(record.bytes)}
                            </div>
                          </li>
                        ))}
                      </ul>
                    )}
                    {disclosure.result.records.length > DISCLOSURE_RECORD_LIMIT ? (
                      <p className="text-[10px] text-muted">
                        Showing {DISCLOSURE_RECORD_LIMIT} of {disclosure.result.records.length} projected records.
                      </p>
                    ) : null}
                    {disclosure.result.attachments.length > 0 ? (
                      <>
                        <div className="text-[10px] font-medium text-muted">Attachments</div>
                        <ul className="divide-y divide-rule border border-rule">
                          {disclosure.result.attachments.slice(0, DISCLOSURE_RECORD_LIMIT).map((attachment, index) => (
                            <li key={`${attachment.hash}-${index}`} className="px-2 py-1">
                              <div className="truncate text-[10px]">{attachment.name || attachment.hash}</div>
                              <div className="truncate font-mono text-[9px] text-muted">
                                {attachment.media_type} · {formatBytes(attachment.bytes)} · {attachment.included ? "included" : "reference only"}
                              </div>
                            </li>
                          ))}
                        </ul>
                        {disclosure.result.attachments.length > DISCLOSURE_RECORD_LIMIT ? (
                          <p className="text-[10px] text-muted">
                            Showing {DISCLOSURE_RECORD_LIMIT} of {disclosure.result.attachments.length} attachments.
                          </p>
                        ) : null}
                      </>
                    ) : null}
                    <p className="text-[10px] text-muted">
                      Stored in this page only for inspection. No share record, link, or upload exists.
                    </p>
                  </div>
                )}
              </div>
            </section>
          ) : null}
        </div>

        <aside className="min-w-0 space-y-3">
          <section className="border border-rule bg-card">
            <div className="flex h-10 items-center gap-2 border-b border-rule px-3">
              <Info className="h-3.5 w-3.5 text-muted" />
              <h2 className="text-xs font-semibold">Inspector</h2>
              {focusedItem ? <span className="ml-auto font-mono text-[10px] text-muted">item {draft.focus + 1} / {draft.items.length}</span> : null}
            </div>
            {!focusedItem ? (
              <p className="px-3 py-4 text-xs text-muted">Focus an item to inspect its provenance, raw value, and mask or replace fields.</p>
            ) : (
              <div className="space-y-3 p-3">
                <dl className="divide-y divide-rule border border-rule text-[10px]">
                  <div className="px-2 py-1"><dt className="text-muted">display position</dt><dd className="mt-0.5 font-mono">#{draft.focus + 1} (1-based)</dd></div>
                  <div className="px-2 py-1"><dt className="text-muted">item index</dt><dd className="mt-0.5 font-mono">{focusedItem.index}</dd></div>
                  <div className="px-2 py-1"><dt className="text-muted">kind</dt><dd className="mt-0.5 font-mono">{focusedItem.kind}</dd></div>
                  <div className="px-2 py-1"><dt className="text-muted">source</dt><dd className="mt-0.5 break-all font-mono">{focusedItem.source || "—"}</dd></div>
                  <div className="px-2 py-1"><dt className="text-muted">origin revision</dt><dd className="mt-0.5 break-all font-mono">{focusedItem.revision || "—"}</dd></div>
                  <div className="px-2 py-1"><dt className="text-muted">status</dt><dd className="mt-0.5 font-mono">{studioItemStatus(focusedItem)}</dd></div>
                  <div className="px-2 py-1"><dt className="text-muted">value size</dt><dd className="mt-0.5 font-mono">{studioItemJsonLength(focusedItem)} bytes</dd></div>
                </dl>

                {paths.length > 0 ? (
                  <div>
                    <div className="text-[10px] text-muted">Top-level paths</div>
                    <div className="mt-1 flex flex-wrap gap-1">
                      {paths.map((path) => (
                        <button
                          key={path}
                          type="button"
                          className="rounded-sm border border-rule px-1.5 py-0.5 font-mono text-[9px] text-muted hover:border-ink hover:text-ink"
                          onClick={() => {
                            setMaskPath(path);
                            setReplacePath(path);
                          }}
                        >
                          {path}
                        </button>
                      ))}
                    </div>
                  </div>
                ) : null}

                <details>
                  <summary className="cursor-pointer text-[10px] font-medium text-muted">Raw item value</summary>
                  <pre className="mt-1 max-h-56 overflow-auto whitespace-pre-wrap break-words border border-rule bg-paper p-2 font-mono text-[9px] text-ink/85">{studioJson(focusedItem.value)}</pre>
                </details>

                <form
                  className="space-y-1.5 border-t border-rule pt-2"
                  onSubmit={(event) => {
                    event.preventDefault();
                    applyMask();
                  }}
                >
                  <div className="text-[10px] font-medium">Mask field</div>
                  <p className="text-[10px] text-muted">Writes a derived value into the draft; the captured source revision is not modified.</p>
                  <div className="flex gap-1">
                    <Input value={maskPath} onChange={(event) => setMaskPath(event.target.value)} aria-label="Mask JSON Pointer path" className="h-7" />
                    <Button type="submit" size="sm" variant="outline" disabled={busy}>Mask</Button>
                  </div>
                </form>

                <form
                  className="space-y-1.5 border-t border-rule pt-2"
                  onSubmit={(event) => {
                    event.preventDefault();
                    applyReplace();
                  }}
                >
                  <div className="text-[10px] font-medium">Replace field</div>
                  <Input value={replacePath} onChange={(event) => setReplacePath(event.target.value)} aria-label="Replace JSON Pointer path" className="h-7" />
                  <textarea
                    value={replaceValue}
                    onChange={(event) => setReplaceValue(event.target.value)}
                    aria-label="Replacement value"
                    placeholder='Replacement value, for example "redacted"'
                    className="min-h-16 w-full rounded-md border border-rule bg-paper px-2.5 py-2 font-mono text-[10px] text-ink placeholder:text-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent"
                  />
                  <div className="flex items-center justify-between gap-2">
                    <label className="flex items-center gap-1.5 text-[10px] text-muted">
                      <input type="checkbox" checked={replaceAsJson} onChange={(event) => setReplaceAsJson(event.target.checked)} />
                      Interpret as JSON
                    </label>
                    <Button type="submit" size="sm" variant="outline" disabled={busy}>Replace</Button>
                  </div>
                </form>
              </div>
            )}
          </section>

          <section className="border border-rule bg-card">
            <div className="flex h-10 items-center gap-2 border-b border-rule px-3">
              <Pin className="h-3.5 w-3.5 text-muted" />
              <h2 className="text-xs font-semibold">Marks</h2>
              <span className="ml-auto font-mono text-[10px] text-muted">{marks.length} mark(s)</span>
            </div>
            <div className="space-y-2 p-3">
              {marksError ? <p role="alert" className="text-[10px] text-danger">{marksError}</p> : null}
              {!focusedItem ? (
                <p className="text-[10px] text-muted">Focus an item to pin, bookmark, fold, or comment on it.</p>
              ) : (
                <div className="space-y-1.5">
                  <div className="text-[10px] font-medium">Item #{draft.focus + 1}</div>
                  <div className="flex flex-wrap gap-1">
                    {STUDIO_MARKS.filter((mark) => mark.kind !== "comment").map((mark) => {
                      const activeMark = focusedMarks.some((entry) => entry.kind === mark.kind);
                      return (
                        <Button
                          key={mark.kind}
                          size="sm"
                          variant={activeMark ? "primary" : "outline"}
                          aria-pressed={activeMark}
                          onClick={() => toggleMark(mark.kind)}
                          disabled={busy}
                          title={activeMark ? `Remove ${mark.label.toLowerCase()}` : mark.description}
                        >
                          {mark.kind === "pin" ? (
                            <Pin className="h-3.5 w-3.5" />
                          ) : mark.kind === "bookmark" ? (
                            <Bookmark className="h-3.5 w-3.5" />
                          ) : (
                            <Layers className="h-3.5 w-3.5" />
                          )}
                          {mark.label}
                        </Button>
                      );
                    })}
                  </div>
                  <form
                    className="space-y-1"
                    onSubmit={(event) => {
                      event.preventDefault();
                      addComment();
                    }}
                  >
                    <Input
                      value={commentDraft}
                      onChange={(event) => setCommentDraft(event.target.value)}
                      aria-label="Comment for the focused item"
                      placeholder="Local comment"
                      maxLength={2_000}
                      className="h-7"
                    />
                    <div className="flex flex-wrap items-center gap-1">
                      <Button type="submit" size="sm" variant="outline" disabled={busy || !commentDraft.trim()}>
                        <MessageSquare className="h-3.5 w-3.5" /> Add comment
                      </Button>
                      {focusedMarks.some((mark) => mark.kind === "comment") ? (
                        <Button type="button" size="sm" variant="ghost" onClick={removeComment} disabled={busy}>
                          Remove comment
                        </Button>
                      ) : null}
                    </div>
                    {focusedMarks.find((mark) => mark.kind === "comment")?.label ? (
                      <p className="break-words text-[10px] text-muted">
                        Current: {focusedMarks.find((mark) => mark.kind === "comment")?.label}
                      </p>
                    ) : null}
                  </form>
                </div>
              )}

              <div className="text-[10px] font-medium text-muted">Annotations on this revision</div>
              {marks.length === 0 ? (
                <p className="text-[10px] text-muted">No marks on revision {revisionLabel(draft.revision)}.</p>
              ) : (
                <ul className="divide-y divide-rule border border-rule">
                  {marks.map((mark, index) => (
                    <li key={`${mark.index}-${mark.kind}-${index}`}>
                      <button
                        type="button"
                        onClick={() => moveFocus(mark.index - 1, false)}
                        disabled={busy}
                        className="block w-full px-2 py-1 text-left hover:bg-surface"
                      >
                        <span className="block text-[10px]">{markKindLabel(mark.kind)} on #{mark.index}</span>
                        {mark.label ? <span className="block truncate text-[9px] text-muted">{mark.label}</span> : null}
                      </button>
                    </li>
                  ))}
                </ul>
              )}
              <Button
                size="sm"
                variant="outline"
                onClick={keepPinned}
                disabled={busy || pinnedMarks.length === 0}
                title="Create an unsaved revision that keeps only pinned items"
              >
                New revision from pinned items
              </Button>
              <p className="text-[10px] text-muted">
                Marks belong to revision {revisionLabel(draft.revision)}. Editing produces a new revision, so marks do not
                follow edits; the captured source is never modified.
              </p>
            </div>
          </section>

          <section className="border border-rule bg-card">
            <div className="flex h-10 items-center gap-2 border-b border-rule px-3">
              <History className="h-3.5 w-3.5 text-muted" />
              <h2 className="text-xs font-semibold">Versions</h2>
              <Button
                size="sm"
                variant="ghost"
                className="ml-auto"
                onClick={() => {
                  const name = drafts[active]?.name.trim();
                  if (name) void refreshHistory(name);
                }}
                disabled={busy || !drafts[active]}
              >
                <RefreshCw className="h-3 w-3" /> History
              </Button>
            </div>
            <div className="p-3">
              <div className="text-[10px] font-medium text-muted">Saved views</div>
              {viewsError ? <p role="alert" className="mt-1 text-[10px] text-danger">{viewsError}</p> : null}
              {views.length === 0 ? (
                <p className="mt-1 text-[10px] text-muted">No saved views yet. Save the active draft to create one.</p>
              ) : (
                <ul className="mt-1 divide-y divide-rule border border-rule">
                  {views.map((view) => (
                    <li key={view.name} className="flex items-center gap-2 px-2 py-1.5">
                      <button
                        type="button"
                        onClick={() => loadView(view)}
                        disabled={busy}
                        className="min-w-0 flex-1 text-left"
                        title={`Load ${view.name} into the active draft`}
                      >
                        <span className="block truncate text-[10px] font-medium">{view.name}</span>
                        <span className="block font-mono text-[9px] text-muted">{revisionLabel(view.revision)}</span>
                      </button>
                      <Button size="sm" variant="outline" onClick={() => loadView(view)} disabled={busy}>Load</Button>
                    </li>
                  ))}
                </ul>
              )}

              <div className="mt-3 text-[10px] font-medium text-muted">
                History{historyName ? ` · ${historyName}` : ""}
              </div>
              {historyError ? <p role="alert" className="mt-1 text-[10px] text-danger">{historyError}</p> : null}
              {history.length === 0 ? (
                <p className="mt-1 text-[10px] text-muted">Save a named view or load one to see its revisions.</p>
              ) : (
                <ul className="mt-1 divide-y divide-rule border border-rule">
                  {history.map((entry, index) => {
                    const detail = historyDetail(entry);
                    return (
                      <li key={`${entry.revision}-${index}`}>
                        <button
                          type="button"
                          onClick={() => loadRevision(entry)}
                          disabled={busy}
                          className="block w-full px-2 py-1.5 text-left hover:bg-surface"
                        >
                          <span className="block font-mono text-[10px]">{revisionLabel(entry.revision)}</span>
                          {detail ? <span className="block truncate font-mono text-[9px] text-muted">{detail}</span> : null}
                        </button>
                      </li>
                    );
                  })}
                </ul>
              )}
              <p className="mt-2 text-[10px] text-muted">
                Loading a historical revision produces an unsaved draft. Save under a new name to fork instead of moving
                the existing view head.
              </p>

              <div className="mt-3 flex items-center gap-1">
                <div className="text-[10px] font-medium text-muted">Checkpoints</div>
                <Button
                  size="sm"
                  variant="ghost"
                  className="ml-auto"
                  onClick={() => void refreshCheckpoints()}
                  disabled={busy}
                >
                  <RefreshCw className="h-3 w-3" /> Refresh
                </Button>
              </div>
              {checkpointsError ? <p role="alert" className="mt-1 text-[10px] text-danger">{checkpointsError}</p> : null}
              <form
                className="mt-1 flex gap-1"
                onSubmit={(event) => {
                  event.preventDefault();
                  saveCheckpoint();
                }}
              >
                <Input
                  value={checkpointName}
                  onChange={(event) => setCheckpointName(event.target.value)}
                  placeholder="Checkpoint name"
                  aria-label="Checkpoint name"
                  maxLength={256}
                  className="h-7"
                />
                <Button type="submit" size="sm" variant="outline" disabled={busy || !checkpointName.trim()}>
                  Save
                </Button>
              </form>
              {checkpoints.length === 0 ? (
                <p className="mt-1 text-[10px] text-muted">No checkpoints yet. Save one to pin the working revision.</p>
              ) : (
                <ul className="mt-1 divide-y divide-rule border border-rule">
                  {checkpoints.map((checkpoint) => (
                    <li key={checkpoint.name} className="flex items-center gap-2 px-2 py-1.5">
                      <span className="min-w-0 flex-1">
                        <span className="block truncate text-[10px] font-medium">{checkpoint.name}</span>
                        <span className="block font-mono text-[9px] text-muted">{revisionLabel(checkpoint.revision)}</span>
                      </span>
                      <Button size="sm" variant="outline" onClick={() => loadCheckpoint(checkpoint)} disabled={busy}>
                        Load
                      </Button>
                    </li>
                  ))}
                </ul>
              )}
              <p className="mt-1 text-[10px] text-muted">
                Checkpoints pin a revision. Loading one produces an unsaved draft and never moves a view head.
              </p>

              <div className="mt-3 flex flex-wrap items-center gap-1">
                <div className="text-[10px] font-medium text-muted">Diff</div>
                <Button
                  size="sm"
                  variant="outline"
                  className="ml-auto"
                  onClick={previewDiff}
                  disabled={busy || !viewHead || viewHead === draft.revision}
                  title={viewHead ? "Compare the saved head with the current draft" : "Save a named version before comparing"}
                >
                  Diff vs saved head
                </Button>
              </div>
              {diffResult ? (
                <div className="mt-1 space-y-1">
                  {diffStale ? (
                    <p role="alert" className="border border-warn/50 bg-warn/5 px-2 py-1 text-[10px] text-warn">
                      This comparison belongs to an older draft revision.
                    </p>
                  ) : null}
                  <p className="font-mono text-[9px] text-muted">
                    {revisionLabel(diffResult.left)} → {revisionLabel(diffResult.right)} · {diffResult.changes.length} change(s)
                  </p>
                  {diffResult.changes.length === 0 ? (
                    <p className="text-[10px] text-muted">No changed items.</p>
                  ) : (
                    <ul className="divide-y divide-rule border border-rule">
                      {diffResult.changes.slice(0, DIFF_CHANGE_LIMIT).map((change) => (
                        <li key={change.index} className="px-2 py-1">
                          <div className="font-mono text-[9px] text-muted">#{change.index}</div>
                          <div className="truncate text-[10px]">
                            before: {change.before === null || change.before === undefined ? "—" : studioValueLabel(change.before)}
                          </div>
                          <div className="truncate text-[10px]">
                            after: {change.after === null || change.after === undefined ? "—" : studioValueLabel(change.after)}
                          </div>
                        </li>
                      ))}
                    </ul>
                  )}
                  {diffResult.changes.length > DIFF_CHANGE_LIMIT ? (
                    <p className="text-[10px] text-muted">
                      Showing {DIFF_CHANGE_LIMIT} of {diffResult.changes.length} changed items.
                    </p>
                  ) : null}
                </div>
              ) : null}
            </div>
          </section>

          <section className="border border-rule bg-card">
            <div className="flex h-10 flex-wrap items-center gap-2 border-b border-rule px-3">
              <Eye className="h-3.5 w-3.5 text-muted" />
              <h2 className="text-xs font-semibold">Context preview</h2>
              <span className="border border-warn px-1.5 py-0.5 font-mono text-[9px] uppercase text-warn">Not sent</span>
            </div>
            <div className="space-y-2 p-3">
              <p className="text-[10px] text-muted">
                Renders the active draft as rebuild context with an optional token budget. Read-only: no model runs, no
                command starts, and nothing leaves this device.
              </p>
              <form
                className="flex items-end gap-1"
                onSubmit={(event) => {
                  event.preventDefault();
                  previewContext();
                }}
              >
                <label className="min-w-0 flex-1 text-[10px] text-muted">
                  Token budget
                  <Input
                    type="number"
                    min={1}
                    max={CONTEXT_MAX_TOKENS}
                    step={1}
                    value={contextBudget}
                    onChange={(event) => setContextBudget(event.target.value)}
                    aria-label="Context token budget"
                    className="mt-0.5 h-7"
                  />
                </label>
                <Button type="submit" size="sm" variant="outline" disabled={busy}>
                  Preview context
                </Button>
              </form>
              {contextStale ? (
                <p role="alert" className="border border-warn/50 bg-warn/5 px-2 py-1 text-[10px] text-warn">
                  This preview belongs to revision {revisionLabel(contextPreview?.revision)}; the active draft has changed.
                </p>
              ) : null}
              {!contextPreview ? (
                <p className="border border-rule px-3 py-4 text-xs text-muted">
                  No context preview yet. Previewing estimates tokens for the current draft revision.
                </p>
              ) : (
                <div className="space-y-1.5">
                  <dl className="grid grid-cols-2 gap-x-3 gap-y-1 text-[10px]">
                    <div><dt className="text-muted">runtime</dt><dd className="font-mono">{contextPreview.preview.runtime.mode}</dd></div>
                    <div><dt className="text-muted">estimated tokens</dt><dd className="font-mono">{contextPreview.preview.budget.estimated_tokens}</dd></div>
                    <div><dt className="text-muted">budget</dt><dd className="font-mono">{contextPreview.preview.budget.limit_tokens ?? "—"}</dd></div>
                    <div><dt className="text-muted">truncated</dt><dd className="font-mono">{contextPreview.preview.budget.truncated ? "yes" : "no"}</dd></div>
                    <div><dt className="text-muted">dropped items</dt><dd className="font-mono">{contextPreview.preview.budget.dropped.length}</dd></div>
                    <div><dt className="text-muted">included items</dt><dd className="font-mono">{contextPreview.preview.selection.included} / {contextPreview.preview.selection.total}</dd></div>
                    <div><dt className="text-muted">estimated cost</dt><dd className="break-words font-mono">{costLabel(contextPreview.preview)}</dd></div>
                  </dl>
                  <p className="break-words text-[10px] text-muted">{contextPreview.preview.runtime.reason}</p>
                  {contextPreview.preview.notice ? (
                    <p className="border border-warn/50 bg-warn/5 px-2 py-1 text-[10px] text-warn">
                      {contextPreview.preview.notice}
                    </p>
                  ) : null}
                  {contextPreview.preview.context_text ? (
                    <details>
                      <summary className="cursor-pointer text-[10px] font-medium text-muted">Context text</summary>
                      <pre className="mt-1 max-h-72 overflow-auto whitespace-pre-wrap break-words border border-rule bg-paper p-2 font-mono text-[9px] text-ink/85">{contextPreview.preview.context_text}</pre>
                    </details>
                  ) : (
                    <p className="text-[10px] text-muted">
                      {contextPreview.preview.runtime.mode === "native"
                        ? "Native resume loads provider history; the archived items are reference only."
                        : "The preview has no context text."}
                    </p>
                  )}
                  {contextPreview.preview.loss.length > 0 ? (
                    <div>
                      <div className="text-[10px] font-medium text-muted">Not carried</div>
                      <ul className="mt-0.5 list-disc space-y-0.5 pl-4 text-[10px] text-muted">
                        {contextPreview.preview.loss.map((line, index) => (
                          <li key={index}>{line}</li>
                        ))}
                      </ul>
                    </div>
                  ) : null}
                </div>
              )}
            </div>
          </section>

          <section className="border border-rule bg-card">
            <div className="flex h-10 items-center gap-2 border-b border-rule px-3">
              <Layers className="h-3.5 w-3.5 text-muted" />
              <h2 className="text-xs font-semibold">Compose sessions</h2>
            </div>
            <div className="space-y-2 p-3">
              <p className="text-[10px] text-muted">
                Capture another session and concatenate revisions in order. Compose runs locally; it accepts no remote
                target and sends nothing.
              </p>
              <form
                className="flex gap-1"
                onSubmit={(event) => {
                  event.preventDefault();
                  addComposeSource();
                }}
              >
                <Input
                  value={composeInput}
                  onChange={(event) => setComposeInput(event.target.value)}
                  placeholder="provider/sessionId"
                  aria-label="Session to compose"
                  className="h-7"
                />
                <Button type="submit" size="sm" variant="outline" disabled={busy || !composeInput.trim()}>Add</Button>
              </form>
              <Button size="sm" variant="outline" onClick={addActiveRevision} disabled={!draft}>Add active draft</Button>
              {composeParts.length === 0 ? (
                <p className="text-[10px] text-muted">No revisions queued. The order below is the concatenation order.</p>
              ) : (
                <ul className="divide-y divide-rule border border-rule">
                  {composeParts.map((part, index) => (
                    <li key={`${part.revision}-${index}`} className="flex items-center gap-1 px-2 py-1.5">
                      <span className="min-w-0 flex-1">
                        <span className="block truncate text-[10px]">{part.source}</span>
                        <span className="block truncate font-mono text-[9px] text-muted">
                          {composeSummary(part.source, part.revision, part.itemCount)}
                        </span>
                      </span>
                      <button type="button" aria-label="Move composition part up" onClick={() => moveComposePart(index, -1)} disabled={index === 0}><ArrowUp className="h-3 w-3" /></button>
                      <button type="button" aria-label="Move composition part down" onClick={() => moveComposePart(index, 1)} disabled={index === composeParts.length - 1}><ArrowDown className="h-3 w-3" /></button>
                      <button
                        type="button"
                        aria-label="Remove composition part"
                        onClick={() => setComposeParts((current) => current.filter((_, partIndex) => partIndex !== index))}
                      >
                        <Trash2 className="h-3 w-3" />
                      </button>
                    </li>
                  ))}
                </ul>
              )}
              <Button size="sm" variant="primary" onClick={composeDraft} disabled={busy || composeParts.length === 0}>
                Compose into {active} draft
              </Button>
              <p className="text-[10px] text-muted">The composed result is a local draft revision until you save a version.</p>
            </div>
          </section>
        </aside>
      </div>

      <Dialog open={confirm !== null} onOpenChange={(open) => { if (!open) setConfirm(null); }}>
        <DialogContent>
          {confirm?.kind === "fork" ? (
            <>
              <DialogHeader>
                <DialogTitle>Create local branch?</DialogTitle>
                <DialogDescription>
                  A new session is written to this device from revision {revisionLabel(confirm.revision)} (
                  {confirm.itemCount} item(s)). The parent revision, saved views, and checkpoints stay unchanged. No
                  provider command runs, and nothing is uploaded or shared.
                </DialogDescription>
              </DialogHeader>
              <div className="flex justify-end gap-1">
                <Button variant="outline" onClick={() => setConfirm(null)}>Cancel</Button>
                <Button variant="primary" onClick={confirmFork} disabled={busy}>Create branch</Button>
              </div>
            </>
          ) : confirm?.kind === "save" ? (
            <>
              <DialogHeader>
                <DialogTitle>Replace saved view &quot;{confirm.name}&quot;?</DialogTitle>
                <DialogDescription>
                  The saved head is {revisionLabel(confirm.head)} and this draft is {revisionLabel(confirm.revision)}.
                  Saving moves the named view head to the draft. The previous revision stays addressable in history;
                  other views are unchanged.
                </DialogDescription>
              </DialogHeader>
              <div className="flex justify-end gap-1">
                <Button variant="outline" onClick={() => setConfirm(null)}>Cancel</Button>
                <Button variant="primary" onClick={confirmSaveHead} disabled={busy}>Replace head</Button>
              </div>
            </>
          ) : null}
        </DialogContent>
      </Dialog>
    </div>
  );
}
