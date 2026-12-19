import type { ReactNode } from "react";
import Link from "next/link";
import { notFound } from "next/navigation";
import { ArrowLeft, Clapperboard, Image as ImageIcon, Info, MessageSquare, ShieldCheck } from "lucide-react";
import { SessionConversation } from "@/components/session-conversation";
import { SessionFacts } from "@/components/session-facts";
import { SessionStorageActions } from "@/components/session-storage-actions";
import { ShareActions } from "@/components/share-actions";
import { SessionStatus } from "@/components/session-status";
import { Button } from "@/components/ui/button";
import { Panel, PanelHeader } from "@/components/ui/panel";
import { getSession, getSessionAttachments } from "@/lib/sivtr";

function ProvenanceRow({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="grid grid-cols-[76px_minmax(0,1fr)] items-start gap-2">
      <dt className="font-mono text-[10px] uppercase leading-5 tracking-[0.06em] text-muted">{label}</dt>
      <dd className="min-w-0 break-all font-mono text-[11px] leading-5 text-ink">{children}</dd>
    </div>
  );
}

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
    <div className="grid grid-cols-1 gap-4 xl:grid-cols-[minmax(0,1fr)_360px]">
      <Panel className="min-w-0">
        <div className="flex flex-wrap items-start justify-between gap-3 border-b border-rule px-4 py-3">
          <div className="flex min-w-0 items-start gap-2">
            <Button asChild variant="ghost" size="icon" className="-ml-1.5 shrink-0">
              <Link href="/library" aria-label="Back to library"><ArrowLeft className="h-4 w-4" /></Link>
            </Button>
            <div className="min-w-0">
              <h1 className="break-words text-lg font-semibold leading-snug text-ink">{session.title}</h1>
              <div className="mt-1 flex flex-wrap items-center gap-x-2 gap-y-1 font-mono text-[11px] text-muted">
                <span className="whitespace-nowrap tabular text-ink">{session.callNumber}</span>
                <span aria-hidden="true">·</span>
                <span>{session.provider}</span>
                <span aria-hidden="true">·</span>
                <span>{session.records} {session.records === 1 ? "record" : "records"}</span>
                {session.updatedAt && session.updatedAt !== "—" ? (
                  <>
                    <span aria-hidden="true">·</span>
                    <span>updated {session.updatedAt}</span>
                  </>
                ) : null}
              </div>
            </div>
          </div>
          <div className="flex shrink-0 items-center gap-2">
            <SessionStatus id={session.id} state={session.state} />
            <Button asChild variant="primary" aria-label="Open session in Studio">
              <Link
                href={`/studio?source=${encodeURIComponent(session.id)}`}
                title="Open in Studio"
              >
                <Clapperboard className="h-3.5 w-3.5" aria-hidden="true" /> Open Studio
              </Link>
            </Button>
          </div>
        </div>
        <SessionFacts session={session} />
        {images.length > 0 && (
          <div className="border-b border-rule p-4">
            <div className="mb-2.5 flex items-center gap-2 text-[13px] font-semibold text-ink">
              <ImageIcon className="h-3.5 w-3.5 text-muted" aria-hidden="true" /> Images
              <span className="font-mono text-[11px] font-normal tabular text-muted">{images.length}</span>
            </div>
            <div className="grid grid-cols-2 gap-2 sm:grid-cols-3">
              {images.map((image, index) => (
                <img
                  key={`${image.at ?? ""}-${index}`}
                  src={`data:${image.media_type};base64,${image.data}`}
                  alt={image.name ?? `Session image ${index + 1}`}
                  className="max-h-56 w-full rounded-sm border border-rule bg-surface object-contain"
                />
              ))}
            </div>
          </div>
        )}
        <div className="p-4">
          <div className="mb-2.5 flex items-center gap-2 text-[13px] font-semibold text-ink">
            <MessageSquare className="h-3.5 w-3.5 text-muted" aria-hidden="true" /> Conversation
          </div>
          <SessionConversation id={session.id} />
        </div>
      </Panel>

      <aside className="min-w-0">
        <Panel>
          <PanelHeader icon={Info} title="Details" />
          <div className="divide-y divide-rule">
            <section className="px-4 py-4">
              <h2 className="text-[13px] font-semibold text-ink">Provenance</h2>
              <p className="mt-1.5 flex items-start gap-1.5 font-mono text-[11px] leading-5 text-muted">
                <ShieldCheck className="mt-0.5 h-3.5 w-3.5 shrink-0" aria-hidden="true" />
                <span>managed / server-decrypted</span>
              </p>
              <dl className="mt-3 space-y-2.5">
                <ProvenanceRow label="session">{decodeURIComponent(id)}</ProvenanceRow>
                <ProvenanceRow label="source path">{session.sourcePath}</ProvenanceRow>
                <ProvenanceRow label="revision">{session.revision ?? "—"}</ProvenanceRow>
                {session.parentSessionId && (
                  <ProvenanceRow label="lineage">{session.relation ?? "child"} · {session.parentSessionId}</ProvenanceRow>
                )}
              </dl>
            </section>
            <section className="px-4 py-4">
              <h2 className="text-[13px] font-semibold text-ink">Sharing</h2>
              <p className="mt-0.5 text-[11px] leading-4 text-muted">Scoped read-only links and device transfers for this session.</p>
              <div className="mt-3">
                <ShareActions session={session} />
              </div>
            </section>
            <section className="px-4 py-4">
              <h2 className="text-[13px] font-semibold text-ink">Local storage</h2>
              <div className="mt-2">
                <SessionStorageActions provider={session.provider} sessionId={nativeId} />
              </div>
            </section>
          </div>
        </Panel>
      </aside>
    </div>
  );
}
