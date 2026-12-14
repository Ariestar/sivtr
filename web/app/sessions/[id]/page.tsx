import Link from "next/link";
import { notFound } from "next/navigation";
import { ArrowLeft, Clapperboard, Database, HardDrive, Image as ImageIcon, KeyRound } from "lucide-react";
import { SessionConversation } from "@/components/session-conversation";
import { SessionFacts } from "@/components/session-facts";
import { SessionStorageActions } from "@/components/session-storage-actions";
import { ShareActions } from "@/components/share-actions";
import { SessionStatus } from "@/components/session-status";
import { Button } from "@/components/ui/button";
import { getSession, getSessionAttachments } from "@/lib/sivtr";

export default async function SessionPage({ params }: { params: Promise<{ id: string }> }) {
  const { id } = await params;
  const session = await getSession(decodeURIComponent(id));
  if (!session) notFound();
  const nativeId = session.id.startsWith(`${session.provider}/`)
    ? session.id.slice(session.provider.length + 1)
    : session.id;
  const attachments = (await getSessionAttachments(session.provider, nativeId)).slice(0, 24);
  const images = attachments.filter((attachment) => attachment.media_type.startsWith("image/"));

  return (
    <div className="grid grid-cols-1 gap-3 xl:grid-cols-[minmax(0,1.3fr)_minmax(300px,.7fr)]">
      <section className="min-w-0 border border-rule bg-card">
        <div className="flex h-10 items-center justify-between gap-3 border-b border-rule px-3">
          <div className="flex min-w-0 items-center gap-2">
            <Button asChild variant="ghost" size="icon"><Link href="/library" aria-label="Back to library"><ArrowLeft className="h-3.5 w-3.5" /></Link></Button>
            <span className="truncate text-xs font-semibold">{session.title}</span>
            <span className="hidden shrink-0 font-mono text-[10px] text-muted sm:inline">{session.callNumber}</span>
          </div>
          <div className="flex shrink-0 items-center gap-2">
            <Button asChild variant="outline" size="sm">
              <Link
                href={`/studio?source=${encodeURIComponent(session.id)}`}
                aria-label="Open session in Studio"
                title="Open in Studio"
              >
                <Clapperboard className="h-3.5 w-3.5" /> Studio
              </Link>
            </Button>
            <SessionStatus id={session.id} state={session.state} />
          </div>
        </div>
        <SessionFacts session={session} />
        {images.length > 0 && (
          <div className="border-t border-rule p-3">
            <div className="mb-2 flex items-center gap-2 text-xs font-semibold"><ImageIcon className="h-3.5 w-3.5 text-muted" /> Images ({images.length})</div>
            <div className="grid grid-cols-2 gap-2">
              {images.map((image, index) => (
                <img
                  key={`${image.at ?? ""}-${index}`}
                  src={`data:${image.media_type};base64,${image.data}`}
                  alt={image.name ?? `Session image ${index + 1}`}
                  className="max-h-56 w-full border border-rule bg-raised object-contain"
                />
              ))}
            </div>
          </div>
        )}
        <div className="p-3">
          <div className="mb-2 flex items-center gap-2 text-xs font-semibold"><Database className="h-3.5 w-3.5 text-muted" /> Conversation</div>
          <SessionConversation id={session.id} />
        </div>
      </section>

      <aside className="min-w-0 space-y-3">
        <section className="border border-rule bg-card">
          <div className="flex h-10 items-center gap-2 border-b border-rule px-3"><Database className="h-3.5 w-3.5 text-muted" /><h2 className="text-xs font-semibold">Provenance</h2></div>
          <dl className="divide-y divide-rule p-3 text-[10px]">
            <div><dt className="text-muted">session</dt><dd className="mt-1 break-all font-mono text-ink">{decodeURIComponent(id)}</dd></div>
            <div className="pt-2"><dt className="text-muted">source path</dt><dd className="mt-1 break-all font-mono text-ink">{session.sourcePath}</dd></div>
            <div className="pt-2"><dt className="text-muted">revision</dt><dd className="mt-1 font-mono text-ink">{session.revision ?? "—"}</dd></div>
            {session.parentSessionId && (
              <div className="pt-2"><dt className="text-muted">lineage</dt><dd className="mt-1 break-all font-mono text-ink">{session.relation ?? "child"} · {session.parentSessionId}</dd></div>
            )}
          </dl>
        </section>
        <section className="border border-rule bg-card">
          <div className="flex h-10 items-center gap-2 border-b border-rule px-3"><KeyRound className="h-3.5 w-3.5 text-muted" /><h2 className="text-xs font-semibold">Sharing</h2></div>
          <div className="p-3"><ShareActions session={session} /></div>
        </section>
        <section className="border border-rule bg-card">
          <div className="flex h-10 items-center gap-2 border-b border-rule px-3"><HardDrive className="h-3.5 w-3.5 text-muted" /><h2 className="text-xs font-semibold">Local storage</h2></div>
          <div className="p-3"><SessionStorageActions provider={session.provider} sessionId={session.id.startsWith(`${session.provider}/`) ? session.id.slice(session.provider.length + 1) : session.id} /></div>
        </section>
      </aside>
    </div>
  );
}
