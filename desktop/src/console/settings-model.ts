/** Pure configuration, credential and archive helpers for the Settings screen. */
import type { AppConfig } from "../lib/app-config";

export type SystemInfo = {
  home: string;
  archiveDb: string;
  archiveBytes: number;
  configPath: string;
  cloudConfigPath: string;
  hasConfig: boolean;
  hasCloud: boolean;
  s3: {
    region: string | null;
    endpoint: string | null;
    hasAccessKey: boolean;
    hasSecretKey: boolean;
    hasSessionToken: boolean;
  };
  cloudSettings: {
    credentialProfile: string | null;
    s3Region: string | null;
    s3Endpoint: string | null;
  };
  stats: {
    records: number;
    workspaces: number;
  };
};

export type OffloadedSession = {
  provider: string;
  session_id: string;
  title: string | null;
  size_bytes: number;
  offloaded_at: string;
};

export type StorageInfo = {
  storage: {
    total_bytes: number;
    reclaimable_bytes: number;
    archive: { database_bytes: number; reclaimable_bytes: number };
    cache: { bm25_bytes: number; listing_bytes: number };
    offloaded_sessions?: OffloadedSession[];
  };
};

export type CredentialStatus = { profile: string; configured: boolean };

export type CredentialForm = {
  profile: string;
  accessKeyId: string;
  secretAccessKey: string;
  sessionToken: string;
};

export const DEFAULT_CREDENTIAL_FORM: CredentialForm = {
  profile: "default",
  accessKeyId: "",
  secretAccessKey: "",
  sessionToken: "",
};

export const SETTINGS_SECTIONS = [
  { key: "cloud", label: "Cloud" },
  { key: "storage", label: "Object storage" },
  { key: "credentials", label: "Credentials" },
  { key: "capture", label: "Capture" },
  { key: "editor", label: "Editor & hotkey" },
  { key: "mcp", label: "MCP & embedding" },
  { key: "diagnostics", label: "Local archive" },
] as const;

export type SettingsSectionKey = (typeof SETTINGS_SECTIONS)[number]["key"];

export function cloneConfig(config: AppConfig): AppConfig {
  return {
    editor: { command: config.editor.command },
    sync: { maxAgeSecs: config.sync.maxAgeSecs },
    hotkey: { chord: config.hotkey.chord },
    theme: { mode: config.theme.mode },
    mcp: { idleExitSecs: config.mcp.idleExitSecs },
    embedding: {
      endpoint: config.embedding.endpoint,
      model: config.embedding.model,
      apiKeyEnv: config.embedding.apiKeyEnv,
      batchSize: config.embedding.batchSize,
    },
    ptyProxy: { enabled: config.ptyProxy.enabled },
  };
}

export function configsEqual(a: AppConfig, b: AppConfig): boolean {
  return JSON.stringify(a) === JSON.stringify(b);
}

export function s3Target(remote: string | null | undefined): {
  isS3: boolean;
  bucket: string;
  prefix: string;
} {
  const value = remote ?? "";
  if (!value.startsWith("s3://")) return { isS3: false, bucket: "", prefix: "" };
  const parts = value.slice(5).split("/");
  return {
    isS3: true,
    bucket: parts[0] ?? "",
    prefix: parts.slice(1).join("/"),
  };
}

export function credentialSourceText(input: {
  isS3: boolean;
  effectiveProfile: string | null;
  effectiveLoading: boolean;
  effectiveConfigured: boolean;
  hasAccessKey: boolean;
  hasSecretKey: boolean;
}): string {
  if (!input.isS3) return "not required";
  if (input.effectiveProfile) {
    if (input.effectiveLoading) return "checking…";
    return input.effectiveConfigured ? "OS keychain" : "profile missing";
  }
  return input.hasAccessKey && input.hasSecretKey ? "environment" : "not configured";
}

export function configStatusInfo(input: {
  error: boolean;
  hasData: boolean;
  loading: boolean;
  dirty: boolean;
}): { text: string; className: string; tone: "danger" | "muted" | "ink" } {
  if (input.error && !input.hasData) {
    return { text: "Configuration could not load", className: "text-danger", tone: "danger" };
  }
  if (input.loading && !input.hasData) {
    return { text: "Loading configuration…", className: "text-muted", tone: "muted" };
  }
  if (input.dirty) {
    return { text: "Unsaved changes", className: "font-medium text-ink", tone: "ink" };
  }
  return { text: "Configuration loaded", className: "text-muted", tone: "muted" };
}

export function isValidIntegerText(raw: string, minimum = 0): boolean {
  const trimmed = raw.trim();
  if (!/^\d+$/.test(trimmed)) return false;
  const value = Number(trimmed);
  return Number.isSafeInteger(value) && value >= minimum;
}

export function numberFromInput(raw: string, fallback: number, minimum = 0): number {
  if (!raw.trim()) return fallback;
  const value = Number(raw);
  return Number.isSafeInteger(value) && value >= minimum ? value : fallback;
}

export type ConfirmAction = "vacuum" | "prune-cache";

export function confirmCopyFor(action: ConfirmAction): {
  title: string;
  description: string;
  confirmLabel: string;
  destructive: boolean;
} {
  if (action === "vacuum") {
    return {
      title: "Vacuum archive database?",
      description:
        "Rebuilds the local archive database to reclaim unused space. Large archives may take a moment.",
      confirmLabel: "Vacuum archive",
      destructive: false,
    };
  }
  return {
    title: "Delete cache files?",
    description:
      "Deletes the listing and BM25 cache files. They are rebuilt as needed by later searches and syncs.",
    confirmLabel: "Prune caches",
    destructive: true,
  };
}

export function credentialStatusLabel(input: {
  error: boolean;
  loading: boolean;
  configured: boolean;
}): string {
  if (input.error) return "status unavailable";
  if (input.loading) return "checking…";
  return input.configured ? "configured in OS keychain" : "not configured";
}

export function credentialProfileOrDefault(profile: string | null | undefined): string {
  const trimmed = profile?.trim();
  return trimmed || "default";
}

export function offloadedSessions(storage: StorageInfo | undefined): OffloadedSession[] {
  return storage?.storage.offloaded_sessions ?? [];
}

export function offloadedRowId(session: Pick<OffloadedSession, "provider" | "session_id">): string {
  return `${session.provider}/${session.session_id}`;
}
