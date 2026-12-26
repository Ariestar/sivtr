/** Pure presentation helpers for the Session detail console screen. */
import type { Capability, Session } from "../lib/types";
import type { SessionAttachment } from "../lib/sivtr";
import { formatBytes } from "../lib/utils";
import { compactNumber, formatDateTime } from "./common";

export const RECORD_PAGE_SIZE = 20;

export type SessionFact = { label: string; value: string; title?: string };

export function sessionFacts(session: Session): SessionFact[] {
  const facts: SessionFact[] = [
    { label: "Provider", value: session.provider },
    { label: "Workspace", value: session.workspace, title: session.workspace },
  ];
  if (session.project && session.project !== "—") {
    facts.push({ label: "Project", value: session.project, title: session.project });
  }
  if (session.startedAt) {
    facts.push({
      label: "Started",
      value: formatDateTime(session.startedAt),
      title: session.startedAt,
    });
  }
  if (session.endedAt) {
    facts.push({
      label: "Ended",
      value: formatDateTime(session.endedAt),
      title: session.endedAt,
    });
  }
  if (session.duration !== "—") {
    facts.push({ label: "Duration", value: session.duration });
  }
  if (session.records > 0) {
    facts.push({ label: "Records", value: String(session.records) });
  }
  if (session.sizeBytes > 0) {
    facts.push({ label: "Size", value: formatBytes(session.sizeBytes) });
  }
  if (session.models.length > 0) {
    const models = session.models.join(", ");
    facts.push({ label: "Models", value: models, title: models });
  }
  const tokens = session.inputTokens + session.outputTokens + session.cacheReadTokens;
  if (tokens > 0) {
    facts.push({ label: "Tokens", value: compactNumber.format(tokens) });
  }
  if (session.cloudGeneration) {
    facts.push({ label: "Cloud generation", value: `G${session.cloudGeneration}` });
  }
  if (session.starred) {
    facts.push({ label: "Starred", value: "yes" });
  }
  return facts;
}

export function splitSessionRef(id: string): { provider: string; sessionId: string } | null {
  const separator = id.indexOf("/");
  if (separator <= 0 || separator === id.length - 1) return null;
  return { provider: id.slice(0, separator), sessionId: id.slice(separator + 1) };
}

export function nativeSessionId(session: Pick<Session, "id" | "provider">): string {
  const prefix = `${session.provider}/`;
  return session.id.startsWith(prefix) ? session.id.slice(prefix.length) : session.id;
}

export function sessionScope(id: string): string {
  const separator = id.indexOf("/");
  return `session:${separator >= 0 ? id.slice(separator + 1) : id}`;
}

export function decodeSessionId(value: string): string {
  try {
    return decodeURIComponent(value);
  } catch {
    return value;
  }
}

export type ImageAttachment = SessionAttachment & { dataUrl: string };

export function imageAttachments(
  attachments: readonly SessionAttachment[],
  limit = 24,
): ImageAttachment[] {
  return attachments
    .slice(0, limit)
    .filter((attachment) => attachment.media_type.startsWith("image/"))
    .map((attachment) => ({
      ...attachment,
      dataUrl: `data:${attachment.media_type};base64,${attachment.data}`,
    }));
}

export function relevantSessionShares(
  capabilities: readonly Capability[],
  session: Pick<Session, "id" | "provider">,
): Capability[] {
  const scope = sessionScope(session.id);
  const providerScope = `provider:${session.provider}`;
  return capabilities.filter(
    (capability) =>
      capability.scope === scope ||
      capability.scope === providerScope ||
      capability.scope === "all",
  );
}

export function shareSubtitle(
  capability: Pick<Capability, "transport" | "target" | "scope" | "direction">,
): string {
  if (capability.transport === "hosted") return capability.target ?? "—";
  return `${capability.scope ?? "—"}, ${capability.direction}`;
}

export function sessionShareActionLabel(
  capability: Pick<Capability, "transport" | "direction" | "status">,
): string {
  if (capability.transport === "peer") return "Peer";
  if (capability.direction === "incoming") return "Detach";
  if (capability.status === "expired") return "Clear";
  return "Revoke";
}

export function sessionRelevantSharesSummary(
  state: { error: boolean; count: number },
): string {
  if (state.error) return "Could not load shares.";
  if (state.count === 0) return "No shares for this session.";
  return `${state.count} ${state.count === 1 ? "share" : "shares"}`;
}

export function sessionSharePayload(input: {
  sessionId: string;
  mode: "hosted" | "device";
  recipient: string;
  expiresIn: string;
  includeAttachments: boolean;
}): Record<string, unknown> {
  const payload: Record<string, unknown> = {
    scope: sessionScope(input.sessionId),
    mode: input.mode,
    expiresIn: input.expiresIn,
    includeAttachments: input.includeAttachments,
  };
  if (input.mode === "device") payload.recipient = input.recipient.trim();
  return payload;
}

export function offloadedNotice(freedBytes: number): string {
  return `Removed from local archive${freedBytes ? ` (${Math.round(freedBytes / 1024)} KB)` : ""}`;
}

export function recordLoadFooter(loaded: number, total: number): string {
  return `${loaded} / ${total} records`;
}

export function sessionIdLine(session: Pick<Session, "callNumber" | "provider" | "records" | "updatedAt">): string {
  const parts = [session.callNumber, session.provider, `${session.records} ${session.records === 1 ? "record" : "records"}`];
  if (session.updatedAt && session.updatedAt !== "—") parts.push(`updated ${session.updatedAt}`);
  return parts.join(" · ");
}
