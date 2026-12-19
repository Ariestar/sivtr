"use client";

import { Eye } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import {
  revisionLabel,
  studioItemBody,
  type StudioDestination,
  type StudioItem,
} from "@/lib/studio";
import { itemDisplayTitle } from "@/lib/studio-editor";

const PREVIEW_ITEM_LIMIT = 80;
const PREVIEW_TEXT_LIMIT = 3_000;

const DESTINATION_PREVIEW: Record<StudioDestination, string> = {
  branch: "Branch preview — a local named view on this device. Saving does not create a repository branch, push to a remote, or upload anything.",
  cloud: "Cloud preview — nothing has been uploaded. Saving writes a local named view only; no cloud target is contacted.",
  share: "Share preview — no link exists and nothing has been sent. Saving writes a local named view only.",
};

function previewText(item: StudioItem) {
  const body = studioItemBody(item);
  if (!body) return "No text projection for this item; inspect the raw value.";
  return body.length > PREVIEW_TEXT_LIMIT
    ? `${body.slice(0, PREVIEW_TEXT_LIMIT)}\n… [truncated for preview]`
    : body;
}

export type StudioPreviewProps = {
  destination: StudioDestination;
  revision: string;
  items: StudioItem[];
};

export function StudioPreview({ destination, revision, items }: StudioPreviewProps) {
  const previewItems = items.slice(0, PREVIEW_ITEM_LIMIT);
  return (
    <div className="space-y-3">
      <h2 className="sr-only">Preview</h2>
      <div className="flex flex-wrap items-center gap-2">
        <span className="inline-flex items-center gap-1.5 text-xs font-medium text-ink">
          <Eye className="h-3.5 w-3.5 text-muted" aria-hidden="true" /> Preview
        </span>
        <Badge variant="warning">Not sent</Badge>
        <span className="ml-auto font-mono text-[11px] tabular text-muted">
          {revisionLabel(revision)} · {items.length} item(s)
        </span>
      </div>
      <p className="text-xs leading-5 text-muted">{DESTINATION_PREVIEW[destination]}</p>
      <p className="font-mono text-[11px] leading-5 text-muted">
        Projection of the daemon-returned items below. The original source revision stays unchanged, and this preview is
        not export bytes.
      </p>
      {previewItems.length === 0 ? (
        <p className="border-y border-rule px-3 py-6 text-center text-xs text-muted">Nothing to preview.</p>
      ) : (
        <div className="divide-y divide-rule border-y border-rule">
          {previewItems.map((item, index) => (
            <article key={`${index}-${item.revision}-${item.index}`} className="py-3">
              <header className="flex flex-wrap items-center gap-2 text-[11px]">
                <span className="font-mono text-[11px] tabular text-muted">#{index + 1}</span>
                <span className="min-w-0 truncate text-xs font-medium text-ink">{itemDisplayTitle(item)}</span>
                <span className="ml-auto shrink-0 font-mono text-[11px] text-muted">
                  {item.kind} · {item.source || "—"}
                </span>
              </header>
              <pre className="mt-1.5 max-h-64 overflow-auto whitespace-pre-wrap break-words rounded-sm bg-surface px-3 py-2 font-mono text-[11px] leading-5 text-ink/85">
                {previewText(item)}
              </pre>
            </article>
          ))}
        </div>
      )}
      {items.length > previewItems.length ? (
        <p className="text-[11px] text-muted">
          Showing the first {PREVIEW_ITEM_LIMIT} of {items.length} items in the preview.
        </p>
      ) : null}
    </div>
  );
}
