"use client";

import { Eye } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { revisionLabel, type StudioContext } from "@/lib/studio";

export const CONTEXT_MAX_TOKENS = 1_000_000;

export type StudioContextPanelProps = {
  contextBudget: string;
  onContextBudgetChange: (value: string) => void;
  contextPreview: { revision: string; preview: StudioContext } | null;
  stale: boolean;
  busy: boolean;
  onPreviewContext: () => void;
};

function costLabel(preview: StudioContext) {
  const { cost } = preview;
  if (cost.priced && cost.cost_microdollars !== null) {
    return `$${(cost.cost_microdollars / 1_000_000).toFixed(4)}`;
  }
  if (!cost.model) return "—";
  return cost.note ?? "unpriced";
}

export function StudioContextPanel({
  contextBudget,
  onContextBudgetChange,
  contextPreview,
  stale,
  busy,
  onPreviewContext,
}: StudioContextPanelProps) {
  return (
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
            onPreviewContext();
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
              onChange={(event) => onContextBudgetChange(event.target.value)}
              aria-label="Context token budget"
              className="mt-0.5 h-7"
            />
          </label>
          <Button type="submit" size="sm" variant="outline" disabled={busy}>
            Preview context
          </Button>
        </form>
        {stale ? (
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
  );
}
