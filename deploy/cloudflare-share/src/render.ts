/**
 * Public share page. The conversation data projection is shared with the web
 * session page through `web/lib/conversation.ts`; this module only lays it out
 * with the web app's design tokens and record/part card structure.
 */
import {
  PART_LABELS,
  sessionRecordFromDecoded,
  statusTone,
  type DecodedRecord,
} from "../../../web/lib/conversation";

export type SharedSession = {
  provider: string;
  session_id: string;
  title: string | null;
  project: string;
  cwd: string | null;
  started_at: string | null;
  ended_at: string | null;
  record_count: number;
  records: DecodedRecord[];
};

type Filter = "all" | "message" | "tool" | "thinking" | "shell" | "error";

const FILTERS: { key: Filter; label: string }[] = [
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

function icon(name: string, className = "icon"): string {
  return `<svg class="${className}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${ICONS[name] ?? ICONS["tool-call"]}</svg>`;
}

function escapeHtml(value: string): string {
  return value
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

function filterOf(category: string): Exclude<Filter, "all"> {
  if (category === "user" || category === "assistant") return "message";
  if (category === "thinking") return "thinking";
  if (category === "shell") return "shell";
  if (category === "error") return "error";
  return "tool";
}

function statusIcon(tone: "success" | "failure" | "pending"): string {
  return icon(tone, `icon ${tone === "failure" ? "text-danger" : tone === "success" ? "text-verified" : "text-muted"}`);
}

function renderPart(part: ReturnType<typeof sessionRecordFromDecoded>["parts"][number]): string {
  const category = part.category;
  const tone = statusTone(part.status, part.exitCode);
  const statusLabel = part.status && part.status !== "—" ? part.status : "";
  return `<details class="part border-b border-rule" data-part data-category="${escapeHtml(category)}" data-group="${filterOf(category)}">
  <summary class="part-summary">
    ${icon("chevron", "icon chevron")}
    ${icon(category, `icon label-${category}`)}
    <span class="part-label label-${category}">${escapeHtml(PART_LABELS[category])}</span>
    <span class="part-target font-mono text-muted">${escapeHtml(part.target)}</span>
    ${part.title ? `<span class="part-title text-muted">${escapeHtml(part.title)}</span>` : ""}
    <span class="part-time font-mono text-muted">${escapeHtml(part.at)}</span>
    <span class="part-status font-mono text-muted">${statusIcon(tone)}${escapeHtml(statusLabel)}</span>
  </summary>
  ${part.input ? `<pre class="pre-input bg-surface font-mono text-ink">${escapeHtml(part.input)}</pre>` : ""}
  ${part.output ? `<pre class="pre-output border border-rule bg-card font-mono text-ink">${escapeHtml(part.output)}</pre>` : ""}
</details>`;
}

function renderRecord(record: ReturnType<typeof sessionRecordFromDecoded>, defaultOpen: boolean): string {
  const tone = statusTone(record.outcome, record.exitCode);
  return `<details class="record border-b border-rule" data-record${defaultOpen ? " open" : ""}>
  <summary class="record-summary">
    ${icon("chevron", "icon chevron")}
    <span class="record-index font-mono text-muted">#${record.idx + 1}</span>
    <span class="record-title-wrap"><span class="record-title text-ink">${escapeHtml(record.title)}</span><span class="record-ref font-mono text-muted">${escapeHtml(record.workRef)}</span></span>
    <span class="record-time font-mono text-muted">${escapeHtml(record.at)}</span>
    ${record.outcome !== "unknown" ? `<span class="record-status font-mono text-muted">${statusIcon(tone)}${escapeHtml(record.outcome)}</span>` : ""}
  </summary>
  <div class="record-body border-l border-rule">
    ${record.parts.map(renderPart).join("")}
  </div>
</details>`;
}

function renderSession(session: SharedSession): string {
  const records = (session.records ?? []).map((record, index) =>
    sessionRecordFromDecoded(session.provider, session.session_id, index, record),
  );
  const counts: Record<Exclude<Filter, "all">, number> = {
    message: 0,
    tool: 0,
    thinking: 0,
    shell: 0,
    error: 0,
  };
  for (const record of records) {
    for (const part of record.parts) counts[filterOf(part.category)] += 1;
  }
  const totalParts = Object.values(counts).reduce((sum, value) => sum + value, 0);
  const title = session.title || records[0]?.title || session.session_id;
  const project = session.project || session.cwd || "";
  const recordWord = records.length === 1 ? "record" : "records";
  return `<section class="session border border-rule bg-card" data-conversation>
  <header class="session-head border-b border-rule">
    <div class="session-title-wrap">
      <h1 class="session-title text-ink">${escapeHtml(title)}</h1>
      <div class="session-meta font-mono text-muted">
        <span>${escapeHtml(session.provider)}</span>
        ${project ? `<span>${escapeHtml(project)}</span>` : ""}
        <span>${records.length} ${recordWord}</span>
      </div>
    </div>
    <span class="badge font-mono text-muted">Read-only</span>
  </header>
  <div class="session-body">
    <div class="conversation-title text-ink">${records.length} ${recordWord}</div>
    <div class="filterbar border-b border-rule">
      ${FILTERS.filter((option) => option.key === "all" || counts[option.key] > 0)
        .map((option) => `<button type="button" class="filter" data-filter="${option.key}" aria-pressed="${option.key === "all"}">${option.label} <span class="font-mono tabular">${option.key === "all" ? totalParts : counts[option.key]}</span></button>`)
        .join("")}
      <span class="filter-total font-mono text-muted">${totalParts} / ${totalParts} parts</span>
    </div>
    <div class="records">
      ${records.map((record, index) => renderRecord(record, index === 0)).join("") || '<p class="empty text-muted">No records in this share.</p>'}
    </div>
  </div>
</section>`;
}

const STYLE = `
:root{color-scheme:light;--paper:250 250 250;--card:255 255 255;--surface:244 244 245;--ink:10 10 10;--muted:115 115 115;--verified:63 63 70;--danger:185 28 28;--rule:229 229 229}
@media (prefers-color-scheme:dark){:root{color-scheme:dark;--paper:0 0 0;--card:0 0 0;--surface:10 10 10;--ink:250 250 250;--muted:138 138 138;--verified:212 212 212;--danger:248 113 113;--rule:38 38 38}}
*{box-sizing:border-box}
body{margin:0;background:rgb(var(--paper));color:rgb(var(--ink));font:14px/1.5 Inter,ui-sans-serif,system-ui,-apple-system,"Segoe UI",sans-serif}
.bg-paper{background:rgb(var(--paper))}.bg-card{background:rgb(var(--card))}.bg-surface{background:rgb(var(--surface))}
.text-ink{color:rgb(var(--ink))}.text-muted{color:rgb(var(--muted))}.text-danger{color:rgb(var(--danger))}.text-verified{color:rgb(var(--verified))}
.border{border:1px solid rgb(var(--rule))}.border-b{border-bottom:1px solid rgb(var(--rule))}.border-t{border-top:1px solid rgb(var(--rule))}.border-l{border-left:1px solid rgb(var(--rule))}
.border-rule{border-color:rgb(var(--rule))}
.font-mono{font-family:"IBM Plex Mono",ui-monospace,SFMono-Regular,Menlo,Consolas,monospace}
.tabular{font-variant-numeric:tabular-nums}
.shell{max-width:1000px;margin:0 auto;padding:16px}
.topbar{display:flex;align-items:center;justify-content:space-between;padding:10px 14px;margin-bottom:10px}
.brand{font-weight:600;letter-spacing:.02em}
.badge{font-size:10px;border:1px solid rgb(var(--rule));padding:2px 6px;border-radius:4px}
.share-note{font-size:11px;margin:0 0 12px}
.session{margin-bottom:12px}
.session-head{display:flex;align-items:flex-start;justify-content:space-between;gap:12px;padding:10px 14px}
.session-title{margin:0;font-size:13px;font-weight:600}
.session-meta{display:flex;flex-wrap:wrap;gap:12px;margin-top:4px;font-size:10px}
.session-body{padding:12px 14px}
.conversation-title{font-size:12px;font-weight:600;margin-bottom:8px}
.filterbar{display:flex;flex-wrap:wrap;align-items:center;gap:4px;padding-bottom:8px;margin-bottom:4px}
.filter{display:inline-flex;align-items:center;gap:4px;height:24px;padding:0 8px;font-size:10px;background:transparent;border:1px solid rgb(var(--rule));border-radius:4px;color:rgb(var(--muted));cursor:pointer}
.filter[aria-pressed="true"]{background:rgb(var(--ink));border-color:rgb(var(--ink));color:rgb(var(--paper))}
.filter-total{margin-left:auto;font-size:10px}
.record{padding:6px 0}
.record-summary,.part-summary{display:flex;align-items:flex-start;gap:8px;cursor:pointer;list-style:none}
.record-summary::-webkit-details-marker,.part-summary::-webkit-details-marker{display:none}
.record-index{width:26px;flex:none;font-size:10px;padding-top:2px}
.record-title-wrap{min-width:0;flex:1}
.record-title{display:block;font-weight:500;overflow-wrap:anywhere}
.record-ref{display:block;font-size:10px;margin-top:2px;overflow-wrap:anywhere}
.record-time,.record-status,.part-time,.part-status{font-size:10px;flex:none}
.record-status,.part-status{display:inline-flex;align-items:center;gap:4px}
.record-body{margin-left:20px;padding-left:12px;margin-top:4px}
.part{padding:5px 0}
.part-summary{flex-wrap:wrap;font-size:10px;align-items:center}
.part-label{font-weight:500}
.part-target,.part-title{overflow-wrap:anywhere}
.part-title{max-width:45%}
.part-time,.part-status{margin-left:auto}
.part-status{margin-left:0}
.icon{width:12px;height:12px;flex:none}
.chevron{transition:transform .12s ease;color:rgb(var(--muted));margin-top:2px}
details[open]>.record-summary .chevron,details[open]>.part-summary .chevron{transform:rotate(90deg)}
.label-user,.label-assistant,.label-shell{color:rgb(var(--ink))}
.label-thinking,.label-tool-call,.label-tool-output,.label-skill{color:rgb(var(--muted))}
.label-error{color:rgb(var(--danger))}
.pre-input,.pre-output{margin:6px 0 0;padding:8px;border-radius:4px;font-size:10px;line-height:1.5;white-space:pre-wrap;overflow-wrap:anywhere;max-height:360px;overflow:auto}
.empty{padding:16px 0;font-size:12px}
@media (max-width:640px){.shell{padding:8px}.part-title{max-width:100%}.record-time{display:none}}
`;

const SCRIPT = `
for (const root of document.querySelectorAll("[data-conversation]")) {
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
    const total = root.querySelector(".filter-total");
    if (total) total.textContent = \`\${parts.filter((part) => !part.hidden).length} / \${parts.length} parts\`;
  };
  for (const button of buttons) button.addEventListener("click", () => apply(button.dataset.filter || "all"));
}
`;

export function renderShare(sessions: SharedSession[], expiresAt?: string | null): string {
  const title = sessions.length === 1 ? sessions[0].title || "Shared session" : `${sessions.length} shared sessions`;
  const expiry = expiresAt ? `<span>Link expires ${escapeHtml(expiresAt)}</span>` : "";
  return `<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><meta name="robots" content="noindex,nofollow"><title>${escapeHtml(String(title))} · sivtr</title><style>${STYLE}</style></head>
<body class="bg-paper text-ink"><main class="shell">
<header class="topbar border border-rule bg-card"><span class="brand">sivtr</span><span class="badge font-mono text-muted">Read-only</span></header>
<p class="share-note text-muted">Shared read-only conversation. The owner can revoke this link at any time. ${expiry}</p>
${sessions.map(renderSession).join("")}
</main><script>${SCRIPT}</script></body></html>`;
}
