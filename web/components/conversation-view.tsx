"use client";

import { useMemo, useState } from "react";
import {
  conversationCss,
  conversationHtml,
  type ConversationFilter,
} from "@/lib/conversation-view";
import type { SessionRecord } from "@/lib/types";

/**
 * The conversation body is rendered by the same server-rendered component the
 * public share page uses, so the DOM, labels and tokens cannot drift apart.
 * React only owns the filter state.
 */
export function ConversationView({ records }: { records: SessionRecord[] }) {
  const [filter, setFilter] = useState<ConversationFilter>("all");
  const html = useMemo(() => conversationHtml(records, filter), [records, filter]);

  return (
    <>
      <style>{conversationCss}</style>
      <div
        onClick={(event) => {
          const target = (event.target as HTMLElement).closest<HTMLElement>("[data-filter]");
          if (target?.dataset.filter) setFilter(target.dataset.filter as ConversationFilter);
        }}
        dangerouslySetInnerHTML={{ __html: html }}
      />
    </>
  );
}
