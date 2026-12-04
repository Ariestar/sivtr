/**
 * Framework-free conversation presentation shared by the web session page and
 * the public share page. Both surfaces render this exact HTML and CSS, so the
 * record/part cards and filter controls cannot drift apart.
 */
import { PART_LABELS, statusTone, type StatusTone } from "./conversation";
import type { ConversationPart, PartCategory, SessionRecord } from "./types";

export type ConversationFilter = "all" | "message" | "tool" | "thinking" | "shell" | "error";

const FILTERS: { key: ConversationFilter; label: string }[] = [
  { key: "all", label: "All" },
  { key: "message", label: "Messages" },
  { key: "tool", label: "Tools" },
  { key: "thinking", label: "Thinking" },
  { key: "shell", label: "Shell" },
  { key: "error", label: "Errors" },
];

const ICONS: Record<string, string> = {
  chevron: '<path d="m9 6 6 6-6 6"/>',
  user: '<circle cx="12" cy="7" r="4"/><path d="M20 21a8 8 0 1 0-16 0"/>',
  assistant: '<rect x="4" y="7" width="16" height="12" rx="3"/><path d="M12 3v4M8 12h.01M16 12h.01"/>',
  thinking: '<path d="M9 3a3 3 0 0 0-3 3v1a3 3 0 0 0 0 6v1a3 3 0 0 0 3 3h1V3H9Zm6 0a3 3 0 0 1 3 3v1a3 3 0 0 1 0 6v1a3 3 0 0 1-3 3h-1V3h1Z"/>',
  skill: '<path d="m12 3 1.9 5.1L19 10l-5.1 1.9L12 17l-1.9-5.1L5 10l5.1-1.9L12 3Z"/>',
  "tool-call": '<path d="M14.7 6.3a4 4 0 0 0-5 5L4 17l3 3 5.7-5.7a4 4 0 0 0 5-5l-3 3-3-3 3-3Z"/>',
  "tool-output": '<path d="M14 3H6v18h12V7l-4-4Z"/><path d="M14 3v4h4"/>',
  shell: '<path d="m5 8 4 4-4 4M12 16h7"/>',
  error: '<circle cx="12" cy="12" r="9"/><path d="m9 9 6 6M15 9l-6 6"/>',
  success: '<circle cx="12" cy="12" r="9"/><path d="m8 12 3 3 5-6"/>',
  pending: '<circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/>',
};

function escapeHtml(value: string): string {
  return value
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

function icon(name: string, extra = ""): string {
  return `<svg class="conversation-icon${extra ? ` ${extra}` : ""}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${ICONS[name] ?? ICONS["tool-call"]}</svg>`;
}

function filterOf(category: PartCategory): Exclude<ConversationFilter, "all"> {
  if (category === "user" || category === "assistant") return "message";
  if (category === "thinking") return "thinking";
  if (category === "shell") return "shell";
  if (category === "error") return "error";
  return "tool";
}

function statusIcon(tone: StatusTone): string {
  const name = tone === "failure" ? "error" : tone === "success" ? "success" : "pending";
  return `<span class="conversation-status conversation-status-${tone}">${icon(name)}<span class="sr-only">${tone}</span></span>`;
}

function countFilters(records: SessionRecord[]) {
  const counts: Record<Exclude<ConversationFilter, "all">, number> = {
    message: 0,
    tool: 0,
    thinking: 0,
    shell: 0,
    error: 0,
  };
  let total = 0;
  for (const record of records) {
    for (const part of record.parts) {
      counts[filterOf(part.category)] += 1;
      total += 1;
    }
  }
  return { counts, total };
}

function renderPart(part: ConversationPart): string {
  const meta = PART_LABELS[part.category];
  const tone = statusTone(part.status, part.exitCode);
  return `<details class="conversation-part" data-part data-category="${escapeHtml(part.category)}" data-group="${filterOf(part.category)}">
  <summary class="conversation-part-summary">
    ${icon("chevron", "conversation-chevron")}
    ${icon(part.category, "conversation-part-icon")}
    <span class="conversation-part-label">${escapeHtml(meta)}</span>
    <span class="conversation-mono conversation-muted conversation-part-target">${escapeHtml(part.target)}</span>
    ${part.title ? `<span class="conversation-part-title conversation-muted">${escapeHtml(part.title)}</span>` : ""}
    <span class="conversation-mono conversation-muted conversation-part-time">${escapeHtml(part.at)}</span>
    ${statusIcon(tone)}
  </summary>
  ${part.input ? `<pre class="conversation-pre conversation-pre-input conversation-mono">${escapeHtml(part.input)}</pre>` : ""}
  ${part.output ? `<pre class="conversation-pre conversation-pre-output conversation-mono">${escapeHtml(part.output)}</pre>` : ""}
</details>`;
}

function renderRecord(record: SessionRecord, defaultOpen: boolean): string {
  const tone = statusTone(record.outcome, record.exitCode);
  return `<details class="conversation-record" data-record${defaultOpen ? " open" : ""}>
  <summary class="conversation-record-summary">
    ${icon("chevron", "conversation-chevron")}
    <span class="conversation-record-index conversation-mono conversation-muted">#${record.idx + 1}</span>
    <span class="conversation-record-titles"><span class="conversation-record-title">${escapeHtml(record.title)}</span><span class="conversation-record-ref conversation-mono conversation-muted">${escapeHtml(record.workRef)}</span></span>
    <span class="conversation-record-time conversation-mono conversation-muted">${escapeHtml(record.at)}</span>
    ${record.outcome !== "unknown" ? `<span class="conversation-record-status conversation-mono conversation-muted">${statusIcon(tone)}${escapeHtml(record.outcome)}</span>` : ""}
  </summary>
  <div class="conversation-record-body">
    ${record.parts.map(renderPart).join("")}
  </div>
</details>`;
}

/** Exact conversation markup used by both the web page and the public share page. */
export function conversationHtml(records: SessionRecord[], filter: ConversationFilter = "all"): string {
  if (records.length === 0) {
    return `<div class="conversation-empty conversation-muted">${icon("tool-call", "conversation-empty-icon")}<span>No records yet.</span></div>`;
  }
  const { counts, total } = countFilters(records);
  const visibleParts = filter === "all" ? total : counts[filter];
  const visibleRecords = records
    .map((record) => ({
      ...record,
      parts: filter === "all" ? record.parts : record.parts.filter((part) => filterOf(part.category) === filter),
    }))
    .filter((record) => filter === "all" || record.parts.length > 0);

  const buttons = FILTERS.filter((option) => option.key === "all" || counts[option.key] > 0)
    .map((option) => {
      const pressed = filter === option.key;
      const count = option.key === "all" ? total : counts[option.key];
      return `<button type="button" class="conversation-filter" data-filter="${option.key}" aria-pressed="${pressed}">${option.label} <span class="conversation-mono">${count}</span></button>`;
    })
    .join("");

  const body = visibleRecords.length === 0
    ? `<p class="conversation-empty conversation-muted">No parts match this filter in the loaded records.</p>`
    : visibleRecords.map((record, index) => renderRecord(record, index === 0)).join("");

  return `<div class="conversation-root"><div class="conversation-toolbar">${buttons}<span class="conversation-total conversation-mono conversation-muted">${visibleParts} / ${total} parts</span></div>${body}</div>`;
}

/** Styles for the shared conversation markup. Design tokens come from globals.css. */
export const conversationCss = `
.conversation-root{font-size:14px;line-height:1.5;color:rgb(var(--ink))}
.conversation-toolbar{display:flex;flex-wrap:wrap;align-items:center;gap:4px;border-bottom:1px solid rgb(var(--rule));padding-bottom:8px;margin-bottom:4px}
.conversation-filter{display:inline-flex;align-items:center;gap:4px;height:24px;padding:0 8px;font-size:10px;background:transparent;border:1px solid rgb(var(--rule));border-radius:4px;color:rgb(var(--muted));cursor:pointer}
.conversation-filter[aria-pressed="true"]{background:rgb(var(--ink));border-color:rgb(var(--ink));color:rgb(var(--paper))}
.conversation-total{margin-left:auto;font-size:10px}
.conversation-record{border-bottom:1px solid rgb(var(--rule)/.7);padding:8px 0}
.conversation-record-summary{display:flex;align-items:flex-start;gap:8px;font-size:11px;cursor:pointer;list-style:none}
.conversation-record-summary::-webkit-details-marker,.conversation-part-summary::-webkit-details-marker{display:none}
.conversation-record[open]>.conversation-record-summary .conversation-chevron,.conversation-part[open]>.conversation-part-summary .conversation-chevron{transform:rotate(90deg)}
.conversation-icon{width:12px;height:12px;flex:none}
.conversation-chevron{color:rgb(var(--muted));margin-top:2px;transition:transform .12s ease}
.conversation-record-index{width:28px;flex:none;padding-top:2px;font-size:10px}
.conversation-record-titles{min-width:0;flex:1}
.conversation-record-title{display:block;font-weight:500;color:rgb(var(--ink));overflow-wrap:anywhere}
.conversation-record-ref{display:block;margin-top:2px;font-size:10px;overflow-wrap:anywhere}
.conversation-record-time,.conversation-record-status{font-size:10px;flex:none}
.conversation-record-status{display:inline-flex;align-items:center;gap:4px}
.conversation-record-body{margin-left:20px;padding-left:12px;border-left:1px solid rgb(var(--rule));margin-top:4px}
.conversation-part{border-bottom:1px solid rgb(var(--rule)/.5);padding:6px 0}
.conversation-part-summary{display:flex;flex-wrap:wrap;align-items:center;gap:8px;font-size:10px;cursor:pointer;list-style:none}
.conversation-part-label{font-weight:500;color:rgb(var(--ink))}
.conversation-part-target,.conversation-part-title{overflow-wrap:anywhere}
.conversation-part-title{max-width:45%}
.conversation-part-time{margin-left:auto}
.conversation-status{display:inline-flex;align-items:center;gap:4px}
.conversation-status-success{color:rgb(var(--verified))}
.conversation-status-failure{color:rgb(var(--danger))}
.conversation-status-pending{color:rgb(var(--muted))}
.conversation-part[data-category="thinking"] .conversation-part-icon,.conversation-part[data-category="tool-call"] .conversation-part-icon,.conversation-part[data-category="tool-output"] .conversation-part-icon,.conversation-part[data-category="skill"] .conversation-part-icon{color:rgb(var(--muted))}
.conversation-part[data-category="error"] .conversation-part-icon{color:rgb(var(--danger))}
.conversation-pre{margin:6px 0 0;padding:8px;border-radius:4px;font-size:10px;line-height:1.5;white-space:pre-wrap;overflow-wrap:anywhere;max-height:360px;overflow:auto}
.conversation-pre-input{background:rgb(var(--surface));color:rgb(var(--ink)/.8)}
.conversation-pre-output{background:rgb(var(--card));border:1px solid rgb(var(--rule));color:rgb(var(--ink)/.8)}
.conversation-empty{display:flex;align-items:center;gap:8px;padding:24px 0;font-size:12px}
.conversation-empty-icon{color:rgb(var(--muted))}
.conversation-mono{font-family:"IBM Plex Mono",ui-monospace,SFMono-Regular,Menlo,Consolas,monospace}
.conversation-muted{color:rgb(var(--muted))}
.sr-only{position:absolute;width:1px;height:1px;padding:0;margin:-1px;overflow:hidden;clip:rect(0,0,0,0);white-space:nowrap;border:0}
@media (max-width:640px){.conversation-part-title{max-width:100%}.conversation-record-time{display:none}}
`;

/** Client-side filter wiring for the static public share page. */
export const conversationScript = `
for (const root of document.querySelectorAll(".conversation-root")) {
  const buttons = Array.from(root.querySelectorAll("[data-filter]"));
  const parts = Array.from(root.querySelectorAll("[data-part]"));
  const records = Array.from(root.querySelectorAll("[data-record]"));
  const apply = (filter) => {
    for (const button of buttons) button.setAttribute("aria-pressed", String(button.dataset.filter === filter));
    for (const part of parts) part.hidden = filter !== "all" && part.dataset.group !== filter;
    for (const record of records) {
      const visible = Array.from(record.querySelectorAll("[data-part]")).some((part) => !part.hidden);
      record.hidden = !visible;
    }
    const total = root.querySelector(".conversation-total");
    if (total) total.textContent = \`\${parts.filter((part) => !part.hidden).length} / \${parts.length} parts\`;
  };
  for (const button of buttons) button.addEventListener("click", () => apply(button.dataset.filter || "all"));
}
`;
