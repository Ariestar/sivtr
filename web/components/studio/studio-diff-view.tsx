"use client";

import { useMemo } from "react";
import { revisionLabel, type StudioDiffChange } from "@/lib/studio";
import { explainDiffChanges } from "@/lib/studio-editor";

const DIFF_DISPLAY_LIMIT = 12;

export type StudioDiffViewProps = {
  left: string;
  right: string;
  changes: StudioDiffChange[];
  stale?: boolean;
  limit?: number;
};

const KIND_LABEL: Record<string, string> = {
  added: "Added",
  removed: "Removed",
  modified: "Modified",
  moved: "Moved",
};

export function StudioDiffView({
  left,
  right,
  changes,
  stale = false,
  limit = DIFF_DISPLAY_LIMIT,
}: StudioDiffViewProps) {
  const explained = useMemo(() => explainDiffChanges(changes), [changes]);
  const visible = explained.slice(0, limit);
  return (
    <div className="mt-1 space-y-1">
      {stale ? (
        <p role="alert" className="border border-warn/50 bg-warn/5 px-2 py-1 text-[10px] text-warn">
          This comparison belongs to an older draft revision.
        </p>
      ) : null}
      <p className="font-mono text-[9px] text-muted">
        {revisionLabel(left)} → {revisionLabel(right)} · {changes.length} change(s)
      </p>
      {changes.length === 0 ? (
        <p className="text-[10px] text-muted">No changed items.</p>
      ) : (
        <ul className="divide-y divide-rule border border-rule">
          {visible.map((entry) => (
            <li key={entry.index} className="px-2 py-1.5">
              <div className="flex items-center gap-1.5">
                <span className="font-mono text-[9px] text-muted">#{entry.index}</span>
                <span className="border border-rule px-1 text-[9px] uppercase text-muted">
                  {KIND_LABEL[entry.kind] ?? entry.kind}
                </span>
                <span className="min-w-0 flex-1 break-words text-[10px] text-ink">{entry.summary}</span>
              </div>
              {entry.fields.length > 0 ? (
                <ul className="mt-1 space-y-0.5 border-l-2 border-rule pl-2">
                  {entry.fields.map((field) => (
                    <li key={field.path} className="text-[10px]">
                      <div className="text-muted">{field.label}</div>
                      <div className="break-words font-mono text-[9px] text-muted">
                        <span className="line-through decoration-muted/60">{field.before}</span>
                        {" → "}
                        <span className="text-ink">{field.after}</span>
                      </div>
                    </li>
                  ))}
                </ul>
              ) : null}
              {entry.before || entry.after ? (
                <div className="mt-1 grid grid-cols-1 gap-x-3 gap-y-0.5 text-[9px] text-muted sm:grid-cols-2">
                  {entry.before ? (
                    <div className="min-w-0">
                      <span className="uppercase">before</span>{" "}
                      <span className="text-ink">{entry.before.title}</span>
                      <span className="block truncate font-mono">{entry.before.sourceRef}</span>
                    </div>
                  ) : null}
                  {entry.after ? (
                    <div className="min-w-0">
                      <span className="uppercase">after</span>{" "}
                      <span className="text-ink">{entry.after.title}</span>
                      <span className="block truncate font-mono">{entry.after.sourceRef}</span>
                    </div>
                  ) : null}
                </div>
              ) : null}
            </li>
          ))}
        </ul>
      )}
      {explained.length > visible.length ? (
        <p className="text-[10px] text-muted">
          Showing {visible.length} of {explained.length} changed items.
        </p>
      ) : null}
    </div>
  );
}
