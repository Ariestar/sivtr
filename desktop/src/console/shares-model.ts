/** Pure row/projection helpers for the Shares console screen. */
import type { Capability } from "../lib/types";
import type { BadgeTone } from "./common";

export type ShareCounts = {
  active: number;
  expiring: number;
  expired: number;
  outgoing: number;
  incoming: number;
  totalBytes: number;
  total: number;
};

export function shareCounts(capabilities: readonly Capability[]): ShareCounts {
  let active = 0;
  let expiring = 0;
  let expired = 0;
  let outgoing = 0;
  let totalBytes = 0;
  for (const capability of capabilities) {
    if (capability.status === "active") active += 1;
    else if (capability.status === "expiring") expiring += 1;
    else if (capability.status === "expired") expired += 1;
    if (capability.direction === "outgoing") outgoing += 1;
    totalBytes += capability.size_bytes ?? 0;
  }
  return {
    active,
    expiring,
    expired,
    outgoing,
    incoming: capabilities.length - outgoing,
    totalBytes,
    total: capabilities.length,
  };
}

export function shareStatusVariant(status: Capability["status"]): BadgeTone {
  if (status === "active") return "verified";
  if (status === "expiring") return "warning";
  return "default";
}

export function shareStatusDotClass(status: Capability["status"]): string {
  if (status === "active") return "bg-verified";
  if (status === "expiring") return "bg-warn";
  return "bg-muted/40";
}

export function shareRecipient(capability: Pick<Capability, "target" | "name">): string {
  return capability.target ?? capability.name ?? "—";
}

export function shareModeText(
  capability: Pick<Capability, "transport" | "direction" | "fixed_snapshot" | "include_attachments">,
): string {
  const hosted =
    capability.transport === "hosted"
      ? capability.fixed_snapshot
        ? ", fixed snapshot"
        : ", live"
      : "";
  return `${capability.transport}, ${capability.direction}${hosted}${
    capability.include_attachments ? ", +attachments" : ""
  }`;
}

export function canRevokeShare(capability: Pick<Capability, "transport">): boolean {
  return capability.transport !== "peer";
}

export function shareRowActionLabel(capability: Pick<Capability, "direction">): string {
  return capability.direction === "incoming" ? "Detach" : "Revoke";
}

export function shareRowActionTitle(
  capability: Pick<Capability, "transport" | "direction">,
): string {
  if (capability.transport === "peer") return "Manage peer shares with sivtr share grants";
  return capability.direction === "incoming" ? "Detach share" : "Revoke share";
}

export function shareMobileMeta(
  capability: Pick<Capability, "scope" | "direction">,
): string {
  return `${capability.scope ?? "—"}, ${capability.direction}`;
}
