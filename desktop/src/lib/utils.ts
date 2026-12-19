export type ClassValue =
  | string
  | number
  | boolean
  | null
  | undefined
  | ClassValue[]
  | Record<string, boolean | null | undefined>;

function classNames(inputs: ClassValue[]): string[] {
  const result: string[] = [];
  for (const input of inputs) {
    if (!input) continue;
    if (typeof input === "string" || typeof input === "number") {
      result.push(String(input));
    } else if (Array.isArray(input)) {
      result.push(...classNames(input));
    } else if (typeof input === "object") {
      for (const key of Object.keys(input)) {
        if (input[key]) result.push(key);
      }
    }
  }
  return result;
}

/**
 * Joins class names. NSH resolves Tailwind classes natively and later classes
 * win, so no conflict-merging pass is needed (and no npm packages are used).
 */
export function cn(...inputs: ClassValue[]): string {
  return classNames(inputs).join(" ");
}

export type ApiTransport = (input: string | URL | Request, init?: RequestInit) => Promise<Response>;

let transport: ApiTransport | null = null;

/** Installed once by `src/api/index.ts`; keeps `fetchJson` free of import cycles. */
export function setApiTransport(next: ApiTransport): void {
  transport = next;
}

export async function fetchJson<T>(input: string | URL | Request, init?: RequestInit): Promise<T> {
  if (!transport) {
    throw new Error("Local sivtr API transport is not installed");
  }
  const response = await transport(input, init);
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
  return normalized || "/";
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
