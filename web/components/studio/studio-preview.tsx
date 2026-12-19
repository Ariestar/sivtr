"use client";

import { Eye } from "lucide-react";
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
    <section className="border border-rule bg-card">
      <div className="flex h-10 flex-wrap items-center gap-2 border-b border-rule px-3">
        <Eye className="h-3.5 w-3.5 text-muted" />
        <h2 className="text-xs font-semibold">Preview</h2>
        <span className="border border-warn px-1.5 py-0.5 font-mono text-[9px] uppercase text-warn">Not sent</span>
        <span className="ml-auto font-mono text-[10px] text-muted">{revisionLabel(revision)}</span>
      </div>
      <div className="space-y-2 p-3">
        <p className="text-[11px] text-muted">{DESTINATION_PREVIEW[destination]}</p>
        <p className="font-mono text-[10px] text-muted">
          Projection of the daemon-returned items below. The original source revision stays unchanged, and this
          preview is not export bytes.
        </p>
        {previewItems.length === 0 ? (
          <p className="border border-rule px-3 py-4 text-xs text-muted">Nothing to preview.</p>
        ) : (
          previewItems.map((item, index) => (
            <article key={`${index}-${item.revision}-${item.index}`} className="border border-rule/70 bg-paper">
              <header className="flex flex-wrap items-center gap-2 border-b border-rule/70 px-2 py-1 text-[10px]">
                <span className="font-mono text-muted">#{index + 1}</span>
                <span className="min-w-0 truncate font-medium">{itemDisplayTitle(item)}</span>
                <span className="ml-auto shrink-0 font-mono text-muted">{item.kind} · {item.source || "—"}</span>
              </header>
              <pre className="max-h-64 overflow-auto whitespace-pre-wrap break-words p-2 font-mono text-[10px] text-ink/85">{previewText(item)}</pre>
            </article>
          ))
        )}
        {items.length > previewItems.length ? (
          <p className="text-[10px] text-muted">
            Showing the first {PREVIEW_ITEM_LIMIT} of {items.length} items in the preview.
          </p>
        ) : null}
      </div>
    </section>
  );
}
