/**
 * Public share page shell. The conversation body itself is the shared
 * server-rendered component in `web/lib/conversation-view.ts`, consumed by the
 * web session page too.
 */
import { sessionRecordFromDecoded, type DecodedRecord } from "../../../web/lib/conversation";
import {
  conversationCss,
  conversationHtml,
  conversationScript,
} from "../../../web/lib/conversation-view";
import { shareTokenCss } from "../../../web/lib/design-tokens";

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

function escapeHtml(value: string): string {
  return value
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

function recordIndex(record: DecodedRecord, fallback: number): number {
  const match = record.work_ref?.match(/\/(\d+)$/);
  // WorkRef indices are 1-based; the web view renders idx + 1.
  return match ? Math.max(0, Number(match[1]) - 1) : fallback;
}

function renderSession(session: SharedSession): string {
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
  return `<section class="session border border-rule bg-card">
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
    ${conversationHtml(records)}
  </div>
</section>`;
}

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
@media (max-width:640px){.shell{padding:8px}}
`;

export function renderShare(sessions: SharedSession[], expiresAt?: string | null): string {
  const title = sessions.length === 1 ? sessions[0].title || "Shared session" : `${sessions.length} shared sessions`;
  const expiry = expiresAt ? `<span>Link expires ${escapeHtml(expiresAt)}</span>` : "";
  return `<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><meta name="robots" content="noindex,nofollow"><title>${escapeHtml(String(title))} · sivtr</title><style>${TOKEN_CSS}${conversationCss}${SHELL_CSS}</style></head>
<body class="bg-paper text-ink"><main class="shell">
<header class="topbar border border-rule bg-card"><span class="brand">sivtr</span><span class="badge font-mono text-muted">Read-only</span></header>
<p class="share-note text-muted">Shared read-only conversation. The owner can revoke this link at any time. ${expiry}</p>
${sessions.map(renderSession).join("")}
</main><script>${conversationScript}</script></body></html>`;
}
