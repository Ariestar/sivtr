import { clsx, type ClassValue } from "clsx";
import { twMerge } from "tailwind-merge";

export function cn(...inputs: ClassValue[]) {
  return twMerge(clsx(inputs));
}

export async function fetchJson<T>(input: RequestInfo | URL, init?: RequestInit): Promise<T> {
  const response = await fetch(input, init);
  if (!response.ok) {
    let detail = "";
    try {
      const body = (await response.json()) as { error?: unknown };
      if (typeof body.error === "string") detail = `: ${body.error}`;
    } catch {
      // The response body is optional; the status code still identifies the failure.
    }
    throw new Error(`Request failed (${response.status})${detail}`);
  }
  return response.json() as Promise<T>;
}

const compactNumber = new Intl.NumberFormat("en", { notation: "compact", maximumFractionDigits: 1 });

export function workspaceLabel(value: string) {
  const parts = value.replace(/\\/g, "/").split("/").filter(Boolean);
  if (parts.length === 0) return value || "—";
  return parts.join("/");
}

export function workspaceKey(value: string) {
  const normalized = value.replace(/\\/g, "/").replace(/\/+$/, "");
  return normalized
    .replace(/^([a-zA-Z]):/, (_, drive: string) => `${drive.toLowerCase()}:`)
    .toLowerCase();
}

export function tokenLabel(total: number) {
  return total > 0 ? compactNumber.format(total) : "—";
}

export function durationLabel(value: string) {
  const hoursMinutes = /^(\d+)h(\d+)m$/.exec(value);
  if (hoursMinutes) {
    const hours = Number(hoursMinutes[1]);
    return hours >= 24 ? `${Math.floor(hours / 24)}d ${hours % 24}h` : `${hours}h ${hoursMinutes[2]}m`;
  }
  const hoursOnly = /^(\d+)h$/.exec(value);
  if (hoursOnly) {
    const hours = Number(hoursOnly[1]);
    return hours >= 24 ? `${Math.floor(hours / 24)}d ${hours % 24}h` : value;
  }
  return value;
}

export function sessionTime(value: string | null) {
  if (!value) return 0;
  const parsed = new Date(value);
  return Number.isNaN(parsed.getTime()) ? 0 : parsed.getTime();
}

export function formatBytes(bytes: number) {
  const units = ["B", "KB", "MB", "GB"];
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  return `${value.toFixed(unit === 0 ? 0 : 1)} ${units[unit]}`;
}
