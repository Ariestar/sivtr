"use client";

import { useEffect, useMemo, useState } from "react";
import { Ban, Eye, EyeOff, Lock, Shield } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { PanelLabel } from "@/components/ui/panel";
import {
  studioItemJsonLength,
  studioItemStatus,
  studioJson,
  type StudioItem,
} from "@/lib/studio";
import { classifyFieldValue } from "@/lib/studio-protection";
import {
  defaultEditableField,
  fieldActionSupportsSelection,
  fieldActionTargets,
  itemDisplayTitle,
  itemRecordRef,
  visualFields,
  type StudioFieldAction,
  type StudioFieldActionContext,
} from "@/lib/studio-editor";
import { cn } from "@/lib/utils";

export type StudioInspectorProps = {
  item: StudioItem | null;
  /** 1-based display position in the active revision. 0 when no item is focused. */
  position: number;
  itemCount: number;
  revision: string;
  busy: boolean;
  fieldActions?: StudioFieldAction[];
  onReplaceField: (position: number, path: string, text: string) => void;
  onMaskFields: (position: number, paths: string[]) => void;
  onRunFieldAction: (action: StudioFieldAction, context: StudioFieldActionContext) => void;
};

const MAX_EDIT_TEXT = 90_000;

function PreviewValue({ text }: { text: string }) {
  if (classifyFieldValue(text) === "encrypted") return <>encrypted envelope · key required to decrypt</>;
  const compact = text.replace(/\s+/g, " ").trim();
  if (!compact) return <>(empty)</>;
  return <>{compact.length > 72 ? `${compact.slice(0, 72)}…` : compact}</>;
}

export function StudioInspector({
  item,
  position,
  itemCount,
  revision,
  busy,
  fieldActions,
  onReplaceField,
  onMaskFields,
  onRunFieldAction,
}: StudioInspectorProps) {
  const fields = useMemo(() => (item ? visualFields(item) : []), [item]);
  const [activePath, setActivePath] = useState<string | null>(null);
  const [draftText, setDraftText] = useState("");
  const [checkedPaths, setCheckedPaths] = useState<Set<string>>(() => new Set());
  const [localError, setLocalError] = useState<string | null>(null);

  useEffect(() => {
    const preferred = defaultEditableField(fields);
    setActivePath(preferred?.path ?? null);
    setDraftText(preferred?.text ?? "");
    setCheckedPaths(new Set());
    setLocalError(null);
  }, [item, position, fields]);

  const activeField = fields.find((field) => field.path === activePath) ?? null;
  const checkedFields = fields.filter((field) => checkedPaths.has(field.path));
  const checkedProtected = checkedFields.some((field) => classifyFieldValue(field.text) !== "plain");
  const activeProtection = activeField ? classifyFieldValue(activeField.text) : "plain";
  const activeEncrypted = activeProtection === "encrypted";

  function chooseActive(path: string) {
    const field = fields.find((entry) => entry.path === path);
    if (!field) return;
    setActivePath(field.path);
    setDraftText(field.text);
    setLocalError(null);
  }

  function toggleChecked(path: string) {
    setCheckedPaths((current) => {
      const next = new Set(current);
      if (next.has(path)) next.delete(path);
      else next.add(path);
      return next;
    });
  }

  function saveActiveText() {
    if (!item || !activeField || busy) return;
    if (draftText.length > MAX_EDIT_TEXT) {
      setLocalError(`Field text is too long; keep it under ${MAX_EDIT_TEXT} characters.`);
      return;
    }
    if (draftText === activeField.text) return;
    setLocalError(null);
    onReplaceField(position, activeField.path, draftText);
  }

  function maskSelected() {
    if (!item || busy) return;
    const paths = checkedFields.map((field) => field.path);
    if (paths.length === 0) {
      setLocalError("Select at least one field checkbox to mask.");
      return;
    }
    if (checkedProtected) {
      setLocalError("Only plain fields can be masked; masked, hidden, and encrypted fields keep their marker.");
      return;
    }
    setLocalError(null);
    onMaskFields(position, paths);
  }

  function maskActive() {
    if (!item || !activeField || busy) return;
    if (activeProtection !== "plain") {
      setLocalError("Only plain fields can be masked; this field already has a protection marker.");
      return;
    }
    setLocalError(null);
    onMaskFields(position, [activeField.path]);
  }

  function runAction(action: StudioFieldAction) {
    if (!item || busy) return;
    if (!fieldActionSupportsSelection(action, item, checkedFields)) {
      setLocalError("Select fields that this action supports.");
      return;
    }
    setLocalError(null);
    onRunFieldAction(action, {
      revision,
      position,
      item,
      fields: fieldActionTargets(checkedFields, position),
      fieldsByName: checkedFields,
    });
  }

  return (
    <div className="space-y-4">
      <h2 className="sr-only">Inspector</h2>
      {!item ? (
        <p className="text-xs leading-5 text-muted">
          Focus an item to inspect its provenance, edit message text, select visual fields, or mask them.
        </p>
      ) : (
        <div className="space-y-4">
          <div className="flex items-center justify-between gap-2">
            <PanelLabel>Metadata</PanelLabel>
            <span className="font-mono text-[11px] tabular text-muted">
              item {position} / {itemCount}
            </span>
          </div>

          <dl className="divide-y divide-rule border-y border-rule text-[11px] leading-5">
            <div className="grid grid-cols-[116px_minmax(0,1fr)] items-start gap-3 py-1.5">
              <dt className="text-muted">display position</dt>
              <dd className="min-w-0 font-mono text-ink">#{position} (1-based)</dd>
            </div>
            <div className="grid grid-cols-[116px_minmax(0,1fr)] items-start gap-3 py-1.5">
              <dt className="text-muted">title</dt>
              <dd className="min-w-0 break-words text-ink">{itemDisplayTitle(item)}</dd>
            </div>
            <div className="grid grid-cols-[116px_minmax(0,1fr)] items-start gap-3 py-1.5">
              <dt className="text-muted">item index</dt>
              <dd className="min-w-0 font-mono text-ink">{item.index}</dd>
            </div>
            <div className="grid grid-cols-[116px_minmax(0,1fr)] items-start gap-3 py-1.5">
              <dt className="text-muted">kind</dt>
              <dd className="min-w-0 font-mono text-ink">{item.kind}</dd>
            </div>
            <div className="grid grid-cols-[116px_minmax(0,1fr)] items-start gap-3 py-1.5">
              <dt className="text-muted">source</dt>
              <dd className="min-w-0 break-all font-mono text-ink">{item.source || "—"}</dd>
            </div>
            <div className="grid grid-cols-[116px_minmax(0,1fr)] items-start gap-3 py-1.5">
              <dt className="text-muted">origin revision</dt>
              <dd className="min-w-0 break-all font-mono text-ink">{item.revision || "—"}</dd>
            </div>
            {itemRecordRef(item) ? (
              <div className="grid grid-cols-[116px_minmax(0,1fr)] items-start gap-3 py-1.5">
                <dt className="text-muted">record reference</dt>
                <dd className="min-w-0 break-all font-mono text-ink">{itemRecordRef(item)}</dd>
              </div>
            ) : null}
            <div className="grid grid-cols-[116px_minmax(0,1fr)] items-start gap-3 py-1.5">
              <dt className="text-muted">status</dt>
              <dd className="min-w-0 font-mono text-ink">{studioItemStatus(item)}</dd>
            </div>
            <div className="grid grid-cols-[116px_minmax(0,1fr)] items-start gap-3 py-1.5">
              <dt className="text-muted">value size</dt>
              <dd className="min-w-0 font-mono text-ink">{studioItemJsonLength(item)} bytes</dd>
            </div>
          </dl>

          {localError ? (
            <p role="alert" className="border-l-2 border-danger bg-danger/5 px-2.5 py-1.5 text-[11px] leading-5 text-danger">
              {localError}
            </p>
          ) : null}

          <div className="space-y-2 border-t border-rule pt-3">
            <div className="flex items-center justify-between gap-2">
              <h3 className="text-[13px] font-semibold text-ink">Visible fields</h3>
              <span className="font-mono text-[11px] tabular text-muted">{fields.length} editable</span>
            </div>
            <p className="text-[11px] leading-5 text-muted">
              Pick a field to edit its text directly, or tick checkboxes to mask several fields at once. Identity and
              metadata fields are not editable. Masking writes <code className="font-mono">[masked]</code>, hiding writes{" "}
              <code className="font-mono">[hidden]</code>, and encryption writes a{" "}
              <code className="font-mono">sivtr-field-v1:</code> envelope; each creates a derived revision while earlier
              revisions and the captured source keep their original bytes.
            </p>
            {fields.length === 0 ? (
              <p className="border-y border-rule py-3 text-[11px] leading-5 text-muted">
                No editable string fields were found in this item. Its structure and metadata stay protected.
              </p>
            ) : (
              <ul className="max-h-64 divide-y divide-rule overflow-y-auto border-y border-rule">
                {fields.map((field) => {
                  const activeFieldRow = field.path === activePath;
                  const protection = classifyFieldValue(field.text);
                  return (
                    <li
                      key={field.path}
                      className={cn("flex items-start gap-2 py-2", activeFieldRow && "bg-surface")}
                    >
                      <input
                        type="checkbox"
                        checked={checkedPaths.has(field.path)}
                        onChange={() => toggleChecked(field.path)}
                        aria-label={`Select field ${field.label} for masking or field actions`}
                        className="mt-0.5"
                      />
                      <button
                        type="button"
                        onClick={() => chooseActive(field.path)}
                        aria-pressed={activeFieldRow}
                        className="min-w-0 flex-1 text-left"
                      >
                        <span className="flex flex-wrap items-center gap-1.5">
                          <span className="truncate text-xs font-medium text-ink">{field.label}</span>
                          {protection === "masked" ? (
                            <Badge className="gap-0.5" title="Masked with [masked] by an edit">
                              <EyeOff className="h-2.5 w-2.5" aria-hidden="true" /> masked
                            </Badge>
                          ) : protection === "hidden" ? (
                            <Badge variant="warning" className="gap-0.5" title="Hidden with [hidden] by field_hide">
                              <Ban className="h-2.5 w-2.5" aria-hidden="true" /> hidden
                            </Badge>
                          ) : protection === "encrypted" ? (
                            <Badge
                              className="gap-0.5 border-accent/40 bg-accent/10 text-accent"
                              title="Encrypted envelope (sivtr-field-v1); the key is not stored"
                            >
                              <Lock className="h-2.5 w-2.5" aria-hidden="true" /> encrypted
                            </Badge>
                          ) : null}
                        </span>
                        <span className="block truncate font-mono text-[11px] text-muted">
                          <PreviewValue text={field.text} />
                        </span>
                        <span className="block truncate font-mono text-[11px] text-muted/80">{field.path}</span>
                      </button>
                    </li>
                  );
                })}
              </ul>
            )}
            {fields.length > 0 ? (
              <div className="flex flex-wrap items-center gap-1.5">
                <Button
                  type="button"
                  variant="outline"
                  onClick={maskSelected}
                  disabled={busy || checkedFields.length === 0 || checkedProtected}
                  title={checkedProtected ? "Only plain fields can be masked; protected fields keep their marker" : "Write [masked] into the selected fields in this draft"}
                >
                  <Shield className="h-3.5 w-3.5" aria-hidden="true" /> Mask selected ({checkedFields.length})
                </Button>
                <Button
                  type="button"
                  variant="ghost"
                  onClick={() => setCheckedPaths(new Set())}
                  disabled={checkedFields.length === 0}
                >
                  Clear checks
                </Button>
              </div>
            ) : null}
          </div>

          {activeField ? (
            <form
              className="space-y-2 border-t border-rule pt-3"
              onSubmit={(event) => {
                event.preventDefault();
                saveActiveText();
              }}
            >
              <div className="flex items-center gap-1.5">
                <Eye className="h-3.5 w-3.5 text-muted" aria-hidden="true" />
                <h3 className="text-[13px] font-semibold text-ink">Edit field text</h3>
                <span className="ml-auto truncate font-mono text-[11px] text-muted" title={activeField.path}>
                  {activeField.path}
                </span>
              </div>
              <p className="text-[11px] leading-5 text-muted">
                {activeField.label}.{" "}
                {activeEncrypted
                  ? "This field holds an encrypted envelope. Use Decrypt fields with the matching key; plain text editing is disabled so the envelope is not overwritten. Earlier revisions still hold the original value."
                  : "Plain text only; saving writes a derived value into the draft and leaves the captured source and earlier revisions unchanged."}
              </p>
              <textarea
                value={activeEncrypted ? "[encrypted field]" : draftText}
                onChange={(event) => setDraftText(event.target.value)}
                aria-label={`Edit text for ${activeField.label}`}
                rows={5}
                maxLength={MAX_EDIT_TEXT}
                disabled={activeEncrypted}
                className="min-h-24 w-full rounded-md border border-rule bg-card px-2.5 py-2 text-xs leading-relaxed text-ink placeholder:text-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent focus-visible:ring-offset-1 focus-visible:ring-offset-paper disabled:cursor-not-allowed disabled:opacity-60"
              />
              <div className="flex flex-wrap items-center justify-between gap-2">
                <span className="font-mono text-[11px] tabular text-muted">
                  {draftText.length} / {MAX_EDIT_TEXT} · {activeField.group}
                </span>
                <div className="flex flex-wrap items-center gap-1.5">
                  <Button
                    type="button"
                    size="sm"
                    variant="outline"
                    className="h-7"
                    onClick={maskActive}
                    disabled={busy || activeProtection !== "plain"}
                    title={activeProtection === "plain" ? "Replace this plain field with [masked] in the draft" : "Only plain fields can be masked"}
                  >
                    <Shield className="h-3.5 w-3.5" aria-hidden="true" /> Mask field
                  </Button>
                  <Button
                    type="submit"
                    size="sm"
                    variant="outline"
                    className="h-7"
                    disabled={busy || activeEncrypted || draftText === activeField.text}
                  >
                    Save text
                  </Button>
                </div>
              </div>
            </form>
          ) : null}

          {fieldActions && fieldActions.length > 0 ? (
            <div className="space-y-2 border-t border-rule pt-3">
              <h3 className="text-[13px] font-semibold text-ink">Field actions</h3>
              <p className="text-[11px] leading-5 text-muted">
                Extra actions run on the checked fields. Only actions plugged into this workbench appear here.
              </p>
              <div className="flex flex-wrap gap-1.5">
                {fieldActions.map((action) => {
                  const supported = fieldActionSupportsSelection(action, item, checkedFields);
                  return (
                    <Button
                      key={action.id}
                      type="button"
                      size="sm"
                      variant="outline"
                      className="h-7"
                      onClick={() => runAction(action)}
                      disabled={busy || !supported}
                      title={action.description ?? action.label}
                    >
                      {action.label}
                      {checkedFields.length > 0 ? ` (${checkedFields.length})` : ""}
                    </Button>
                  );
                })}
              </div>
            </div>
          ) : null}

          <details className="border-t border-rule pt-3">
            <summary className="cursor-pointer text-xs font-medium text-muted">Raw item value</summary>
            <pre className="mt-2 max-h-56 overflow-auto whitespace-pre-wrap break-words rounded-sm bg-surface p-2 font-mono text-[11px] leading-5 text-ink/85">
              {studioJson(item.value)}
            </pre>
          </details>
        </div>
      )}
    </div>
  );
}
