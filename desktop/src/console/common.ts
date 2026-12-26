/** Small pure formatting/error helpers shared by the native console screens. */

export type BadgeTone = "default" | "verified" | "warning" | "danger";

export function errorText(error: unknown): string {
  if (error instanceof Error && error.message) return error.message;
  const text = String(error ?? "");
  return text || "Unexpected error";
}

export function errorTextOr(error: unknown, fallback: string): string {
  if (error instanceof Error && error.message) return error.message;
  if (typeof error === "string" && error.trim()) return error;
  return fallback;
}

export function remoteKind(remote: string | null | undefined): string {
  if (!remote) return "not connected";
  if (remote.startsWith("file://")) return "local folder";
  if (remote.startsWith("s3://")) return "object storage";
  return "cloud library";
}

export function dateLabel(value: string | null | undefined): string {
  return value ? value.slice(0, 10) : "—";
}

export function formatDateTime(value: string | null | undefined): string {
  if (!value) return "—";
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return "—";
  return date.toLocaleString("en-GB", {
    month: "short",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
  });
}

export function updatedLabel(value: string): string {
  const match = /^\d{4}-(.+)$/.exec(value);
  return match ? match[1] : value;
}

export function plural(count: number, singular: string, pluralForm = `${singular}s`): string {
  return `${count} ${count === 1 ? singular : pluralForm}`;
}

export const compactNumber = new Intl.NumberFormat("en", {
  notation: "compact",
  maximumFractionDigits: 1,
});
