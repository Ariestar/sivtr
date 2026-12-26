/**
 * Public share page shell. The conversation body comes from the bundled
 * server-rendered view in `conversation-view.ts`; the Worker keeps its own copy
 * so hosted share pages stay self-contained from the native desktop console.
 */
import { sessionRecordFromDecoded, type DecodedRecord } from "./conversation";
import {
  conversationCss,
  conversationHtml,
  conversationScript,
} from "./conversation-view";
import { shareTokenCss } from "./design-tokens";

export type SharedAttachment = {
  media_type: string;
  name: string | null;
  at: string | null;
  data: string;
};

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
  attachments?: SharedAttachment[];
};

function escapeHtml(value: string): string {
  return value
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

function recordIndex(record: DecodedRecord, fallback: number): number {
  const match = record.work_ref?.match(/\/(\d+)$/);
  // WorkRef indices are 1-based; the conversation view renders idx + 1.
  return match ? Math.max(0, Number(match[1]) - 1) : fallback;
}

function renderSession(session: SharedSession, index: number): string {
  // Older bundles were serialized with string ordering (10 before 2); sort by
  // the numeric record index so existing links render in turn order.
  const records = (session.records ?? [])
    .map((record, position) => ({ record, idx: recordIndex(record, position) }))
    .sort((left, right) => left.idx - right.idx)
    .map(({ record, idx }) =>
      sessionRecordFromDecoded(session.provider, session.session_id, idx, record),
    );
  const title = session.title || records[0]?.title || session.session_id;
  const project = session.project || session.cwd || "";
  const recordWord = records.length === 1 ? "record" : "records";
  const images = (session.attachments ?? []).filter((attachment) =>
    attachment.media_type.startsWith("image/"),
  );
  const imageHtml = images.length
    ? `<div class="attachments">${images
        .map(
          (image, imageIndex) =>
            `<img src="data:${escapeHtml(image.media_type)};base64,${image.data}" alt="${escapeHtml(
              image.name ?? `Attachment ${imageIndex + 1}`,
            )}" loading="lazy" />`,
        )
        .join("")}</div>`
    : "";
  return `<section class="session border border-rule bg-card" id="session-${index}" data-session data-search="${escapeHtml(
    [title, session.provider, project, session.session_id].join(" "),
  )}">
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
    <div class="conversation-title text-ink">Conversation</div>
    ${imageHtml}
    ${conversationHtml(records)}
  </div>
</section>`;
}

const SHARE_SCRIPT = `
const search = document.getElementById("share-search");
const count = document.getElementById("share-search-count");
const sections = Array.from(document.querySelectorAll("[data-session]"));
const updateCount = () => {
  if (!count) return;
  const query = (search && search.value ? search.value : "").trim().toLowerCase();
  let shown = 0;
  for (const section of sections) {
    const match = !query || section.textContent.toLowerCase().includes(query);
    section.hidden = !match;
    if (match) shown += 1;
  }
  count.textContent = query ? shown + " of " + sections.length + " sessions" : sections.length + " sessions";
};
if (search) search.addEventListener("input", updateCount);
updateCount();
for (const button of document.querySelectorAll("[data-copy-link]")) {
  button.addEventListener("click", async () => {
    const label = button.textContent;
    try {
      await navigator.clipboard.writeText(location.href);
      button.textContent = "Copied";
      setTimeout(() => { button.textContent = label; }, 1200);
    } catch {
      window.prompt("Copy this link", location.href);
    }
  });
}
for (const button of document.querySelectorAll("[data-download]")) {
  button.addEventListener("click", () => {
    const html = "<!doctype html>\\n" + document.documentElement.outerHTML;
    const url = URL.createObjectURL(new Blob([html], { type: "text/html" }));
    const anchor = document.createElement("a");
    anchor.href = url;
    anchor.download = "sivtr-share.html";
    anchor.click();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
  });
}
`;

const TOKEN_CSS = shareTokenCss();

const SHELL_CSS = `
*{box-sizing:border-box}
body{margin:0;background:rgb(var(--paper));color:rgb(var(--ink));font:14px/1.5 Inter,ui-sans-serif,system-ui,-apple-system,"Segoe UI",sans-serif}
.bg-paper{background:rgb(var(--paper))}.bg-card{background:rgb(var(--card))}
.text-ink{color:rgb(var(--ink))}.text-muted{color:rgb(var(--muted))}
.border{border:1px solid rgb(var(--rule))}.border-b{border-bottom:1px solid rgb(var(--rule))}
.border-rule{border-color:rgb(var(--rule))}
.font-mono{font-family:"IBM Plex Mono",ui-monospace,SFMono-Regular,Menlo,Consolas,monospace}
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
.attachments{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:8px;margin-bottom:12px}
.attachments img{max-width:100%;max-height:420px;object-fit:contain;border:1px solid var(--rule);background:var(--paper)}
.topbar-actions{display:flex;align-items:center;gap:8px}
.button{font:inherit;font-size:10px;color:rgb(var(--ink));background:rgb(var(--card));border:1px solid rgb(var(--rule));border-radius:4px;padding:3px 8px;cursor:pointer}
.button:hover{background:rgb(var(--surface))}
.session-index{padding:10px 14px;margin-bottom:10px}
.index-title{font-size:10px;text-transform:uppercase;letter-spacing:.06em;margin-bottom:6px}
.session-index ol{margin:0;padding-left:18px;font-size:12px;line-height:1.8}
.session-index a{text-decoration:none}
.session-index a:hover{text-decoration:underline}
.share-tools{display:flex;align-items:center;gap:10px;margin:0 0 10px}
.search{flex:1;min-width:0;font:inherit;font-size:12px;padding:6px 10px;border:1px solid rgb(var(--rule));border-radius:4px;background:rgb(var(--card));color:rgb(var(--ink))}
[hidden]{display:none!important}
@media (max-width:640px){.shell{padding:8px}}
`;

export function renderShare(sessions: SharedSession[], expiresAt?: string | null): string {
  const title = sessions.length === 1 ? sessions[0].title || "Shared session" : `${sessions.length} shared sessions`;
  const expiry = expiresAt ? `<span>Link expires ${escapeHtml(expiresAt)}</span>` : "";
  const index =
    sessions.length > 1
      ? `<nav class="session-index border border-rule bg-card" aria-label="Shared sessions">
  <div class="index-title text-muted">Sessions</div>
  <ol>${sessions
    .map((session, position) => {
      const label = session.title || session.session_id;
      return `<li><a href="#session-${position}" class="text-ink">${position + 1}. ${escapeHtml(label)}</a></li>`;
    })
    .join("")}</ol>
</nav>`
      : "";
  return `<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><meta name="robots" content="noindex,nofollow"><title>${escapeHtml(String(title))} · sivtr</title><style>${TOKEN_CSS}${conversationCss}${SHELL_CSS}</style></head>
<body class="bg-paper text-ink"><main class="shell">
<header class="topbar border border-rule bg-card"><span class="brand">sivtr</span><div class="topbar-actions"><span class="badge font-mono text-muted">Read-only</span><button type="button" class="button" data-copy-link>Copy link</button><button type="button" class="button" data-download>Download</button></div></header>
<p class="share-note text-muted">Shared read-only conversation. The owner can revoke this link at any time. ${expiry}</p>
${index}
<div class="share-tools"><input id="share-search" type="search" class="search" placeholder="Search sessions and messages…" autocomplete="off" /><span id="share-search-count" class="font-mono text-muted"></span></div>
${sessions.map(renderSession).join("")}
</main><script>${conversationScript}</script><script>${SHARE_SCRIPT}</script></body></html>`;
}
