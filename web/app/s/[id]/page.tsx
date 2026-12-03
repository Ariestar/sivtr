import type { Metadata } from "next";
import Link from "next/link";
import { notFound } from "next/navigation";
import { CalendarClock, Cloud, FileStack, FolderGit2 } from "lucide-react";
import { ConversationView } from "@/components/conversation-view";
import { Badge } from "@/components/ui/badge";
import { getShareView, type SharedSession } from "@/lib/share-view";

export const dynamic = "force-dynamic";

export async function generateMetadata({ params }: { params: Promise<{ id: string }> }): Promise<Metadata> {
  const { id } = await params;
  return {
    title: `sivtr — shared session ${id}`,
    robots: { index: false, follow: false },
  };
}

function SessionHeader({ session }: { session: SharedSession }) {
  return (
    <div className="border-b border-rule px-3 py-3">
      <div className="flex flex-wrap items-start justify-between gap-2">
        <div className="min-w-0">
          <h1 className="text-sm font-semibold text-ink">{session.title}</h1>
          <div className="mt-1 flex flex-wrap items-center gap-x-3 gap-y-1 text-[10px] text-muted">
            <span className="inline-flex items-center gap-1 font-mono"><Cloud className="h-3 w-3" />{session.provider}</span>
            {session.project ? <span className="inline-flex items-center gap-1"><FolderGit2 className="h-3 w-3" />{session.project}</span> : null}
            <span className="inline-flex items-center gap-1"><FileStack className="h-3 w-3" />{session.record_count} records</span>
            {session.ended_at ? <span className="inline-flex items-center gap-1"><CalendarClock className="h-3 w-3" />{session.ended_at}</span> : null}
          </div>
        </div>
        <Badge variant="verified">Read-only</Badge>
      </div>
    </div>
  );
}

export default async function SharedSessionPage({ params }: { params: Promise<{ id: string }> }) {
  const { id } = await params;
  const view = await getShareView(id).catch(() => ({ status: "not_found" as const }));

  if (view.status !== "ok") {
    notFound();
  }

  return (
    <div className="space-y-3">
      <header className="flex items-center justify-between border border-rule bg-card px-3 py-2">
        <Link href="/" className="flex items-center gap-2 text-sm font-semibold text-ink">
          <span className="grid h-5 w-5 place-items-center rounded-sm border border-rule font-mono text-[10px]">S</span>
          sivtr
        </Link>
        <span className="font-mono text-[10px] text-muted">shared conversation · read-only</span>
      </header>
      {view.sessions.map((session) => (
        <section key={`${session.provider}/${session.session_id}`} className="border border-rule bg-card">
          <SessionHeader session={session} />
          <div className="px-3 py-2">
            <ConversationView records={session.records} />
          </div>
        </section>
      ))}
      {view.sessions.length === 0 ? (
        <div className="border border-rule bg-card p-6 text-center text-xs text-muted">This capability does not include any session.</div>
      ) : null}
    </div>
  );
}
