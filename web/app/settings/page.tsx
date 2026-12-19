"use client";

import { useEffect, useRef, useState, type ReactNode } from "react";
import Link from "next/link";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import {
  Cloud,
  Cpu,
  Database,
  KeyRound,
  Keyboard,
  Layers3,
  RefreshCw,
  SlidersHorizontal,
  Terminal,
  Trash2,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import { ConfirmDialog } from "@/components/ui/confirm-dialog";
import { Input } from "@/components/ui/input";
import { Panel, PanelHeader } from "@/components/ui/panel";
import { Select } from "@/components/ui/select";
import { Skeleton } from "@/components/ui/skeleton";
import { cn, fetchJson, formatBytes } from "@/lib/utils";
import type { AppConfig } from "@/lib/app-config";
import type { CloudStatus } from "@/lib/types";

type SystemInfo = {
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

type OffloadedSession = {
  provider: string;
  session_id: string;
  title: string | null;
  size_bytes: number;
  offloaded_at: string;
};

type StorageInfo = {
  storage: {
    total_bytes: number;
    reclaimable_bytes: number;
    archive: { database_bytes: number; reclaimable_bytes: number };
    cache: { bm25_bytes: number; listing_bytes: number };
    offloaded_sessions?: OffloadedSession[];
  };
};

const defaults: AppConfig = {
  editor: { command: "" },
  sync: { maxAgeSecs: 15 },
  hotkey: { chord: "alt+y" },
  theme: { mode: "auto" },
  mcp: { idleExitSecs: 60 },
  embedding: { endpoint: "", model: "text-embedding-3-small", apiKeyEnv: "OPENAI_API_KEY", batchSize: 64 },
  ptyProxy: { enabled: true },
};

const sections = [
  { href: "#settings-cloud", label: "Cloud" },
  { href: "#settings-storage", label: "Object storage" },
  { href: "#settings-credentials", label: "Credentials" },
  { href: "#settings-capture", label: "Capture" },
  { href: "#settings-editor", label: "Editor & hotkey" },
  { href: "#settings-mcp", label: "MCP & embedding" },
  { href: "#settings-diagnostics", label: "Local archive" },
];

function DetailRow({ label, value }: { label: string; value: ReactNode }) {
  return (
    <div className="grid grid-cols-[100px_minmax(0,1fr)] items-start gap-3 px-4 py-2.5 sm:grid-cols-[140px_minmax(0,1fr)]">
      <span className="text-[11px] leading-5 text-muted">{label}</span>
      <span className="min-w-0 break-all font-mono text-[11px] leading-5 text-ink">{value}</span>
    </div>
  );
}

function Field({
  label,
  htmlFor,
  help,
  children,
}: {
  label: string;
  htmlFor?: string;
  help?: string;
  children: ReactNode;
}) {
  return (
    <div className="grid gap-1.5 px-4 py-3 sm:grid-cols-[172px_minmax(0,1fr)] sm:items-start sm:gap-4">
      <div className="min-w-0">
        <label htmlFor={htmlFor} className="text-xs font-medium leading-5 text-ink">{label}</label>
        {help ? <p className="mt-0.5 text-[11px] leading-4 text-muted">{help}</p> : null}
      </div>
      <div className="min-w-0 max-w-md">{children}</div>
    </div>
  );
}

export default function SettingsPage() {
  const queryClient = useQueryClient();
  const configQuery = useQuery<{ config: AppConfig }>({
    queryKey: ["config"],
    queryFn: () => fetchJson<{ config: AppConfig }>("/api/config"),
  });
  const system = useQuery<SystemInfo>({
    queryKey: ["system"],
    queryFn: () => fetchJson<SystemInfo>("/api/system"),
    staleTime: 30_000,
  });
  const storage = useQuery<StorageInfo>({
    queryKey: ["storage"],
    queryFn: () => fetchJson<StorageInfo>("/api/storage"),
    staleTime: 30_000,
  });
  const cloud = useQuery<{ cloudStatus: CloudStatus | null }>({
    queryKey: ["cloud"],
    queryFn: () => fetchJson<{ cloudStatus: CloudStatus | null }>("/api/cloud"),
    staleTime: 60_000,
  });
  const [form, setForm] = useState<AppConfig>(defaults);
  const formRef = useRef(form);
  formRef.current = form;
  const loadedConfig = useRef<AppConfig | null>(null);
  const [credentialForm, setCredentialForm] = useState({ profile: "default", accessKeyId: "", secretAccessKey: "", sessionToken: "" });
  const [confirmAction, setConfirmAction] = useState<"vacuum" | "prune-cache" | null>(null);
  useEffect(() => {
    const incoming = configQuery.data?.config;
    if (!incoming) return;
    const loaded = loadedConfig.current;
    const edited = loaded
      ? JSON.stringify(formRef.current) !== JSON.stringify(loaded)
      : JSON.stringify(formRef.current) !== JSON.stringify(defaults);
    if (!edited) {
      setForm(incoming);
      loadedConfig.current = incoming;
    }
  }, [configQuery.data]);
  const dirty = configQuery.data ? JSON.stringify(form) !== JSON.stringify(configQuery.data.config) : false;
  const selectedProfile = credentialForm.profile.trim() || "default";
  const credentials = useQuery<{ profile: string; configured: boolean }>({
    queryKey: ["cloud-credentials", selectedProfile],
    queryFn: () => fetchJson<{ profile: string; configured: boolean }>(`/api/cloud/credentials?profile=${encodeURIComponent(selectedProfile)}`),
  });
  const effectiveProfile = system.data?.cloudSettings.credentialProfile ?? null;
  const effectiveCredentials = useQuery<{ profile: string; configured: boolean }>({
    queryKey: ["cloud-credentials", effectiveProfile ?? "none"],
    queryFn: () => effectiveProfile
      ? fetchJson<{ profile: string; configured: boolean }>(`/api/cloud/credentials?profile=${encodeURIComponent(effectiveProfile)}`)
      : Promise.resolve({ profile: "none", configured: false }),
    enabled: Boolean(effectiveProfile),
  });
  const status = cloud.data?.cloudStatus ?? null;
  const remote = status?.remote ?? "";
  const isS3 = remote.startsWith("s3://");
  const s3Parts = isS3 ? remote.slice(5).split("/") : [];
  const bucket = s3Parts[0] ?? "";
  const prefix = s3Parts.slice(1).join("/");
  const credentialSource = isS3
    ? effectiveProfile
      ? effectiveCredentials.isLoading ? "checking…" : effectiveCredentials.data?.configured ? "OS keychain" : "profile missing"
      : system.data?.s3.hasAccessKey && system.data?.s3.hasSecretKey ? "environment" : "not configured"
    : "not required";

  const save = useMutation({
    mutationFn: (submitted: AppConfig) => fetchJson<{ config: AppConfig }>("/api/config", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ config: submitted }),
    }),
    onSuccess: (data, submitted) => {
      loadedConfig.current = data.config;
      if (JSON.stringify(formRef.current) === JSON.stringify(submitted)) setForm(data.config);
      toast.success("Settings saved");
      queryClient.invalidateQueries({ queryKey: ["config"] });
    },
    onError: (error) => toast.error(error instanceof Error ? error.message : "Save failed"),
  });
  const sync = useMutation({
    mutationFn: () => fetchJson<Record<string, unknown>>("/api/sync", { method: "POST" }),
    onSuccess: () => {
      toast.success("Sync complete");
      queryClient.invalidateQueries({ queryKey: ["cloud"] });
      queryClient.invalidateQueries({ queryKey: ["system"] });
      queryClient.invalidateQueries({ queryKey: ["storage"] });
    },
    onError: (error) => toast.error(error instanceof Error ? error.message : "Sync failed"),
  });
  const saveCredentials = useMutation({
    mutationFn: (submitted: typeof credentialForm) => fetchJson<{ profile: string; configured: boolean }>("/api/cloud/credentials", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify(submitted),
    }),
    onSuccess: (_data, submitted) => {
      toast.success("S3 credentials stored in the OS keychain");
      setCredentialForm((current) =>
        current.profile === submitted.profile
          && current.accessKeyId === submitted.accessKeyId
          && current.secretAccessKey === submitted.secretAccessKey
          && current.sessionToken === submitted.sessionToken
          ? { ...current, accessKeyId: "", secretAccessKey: "", sessionToken: "" }
          : current,
      );
      queryClient.invalidateQueries({ queryKey: ["cloud-credentials"] });
    },
    onError: (error) => toast.error(error instanceof Error ? error.message : "Could not save credentials"),
  });
  const deleteCredentials = useMutation({
    mutationFn: () => fetchJson<{ profile: string; configured: boolean }>("/api/cloud/credentials", {
      method: "DELETE",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ profile: credentialForm.profile }),
    }),
    onSuccess: () => {
      toast.success("S3 credentials removed");
      queryClient.invalidateQueries({ queryKey: ["cloud-credentials"] });
    },
    onError: (error) => toast.error(error instanceof Error ? error.message : "Could not delete credentials"),
  });
  const storageAction = useMutation({
    mutationFn: (action: "vacuum" | "prune-cache") => fetchJson<{ output: string }>("/api/storage", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ action }),
    }),
    onSuccess: () => {
      toast.success("Storage action complete");
      queryClient.invalidateQueries({ queryKey: ["system"] });
      queryClient.invalidateQueries({ queryKey: ["storage"] });
    },
    onError: (error) => toast.error(error instanceof Error ? error.message : "Storage action failed"),
  });
  const restore = useMutation({
    mutationFn: (target: OffloadedSession) => fetchJson<{ output: unknown }>("/api/session/restore", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ provider: target.provider, sessionId: target.session_id }),
    }),
    onSuccess: () => {
      toast.success("Restored from cloud");
      queryClient.invalidateQueries({ queryKey: ["storage"] });
      queryClient.invalidateQueries({ queryKey: ["sessions"] });
      queryClient.invalidateQueries({ queryKey: ["library-sessions"] });
      queryClient.invalidateQueries({ queryKey: ["cloud"] });
    },
    onError: (error) => toast.error(error instanceof Error ? error.message : "Restore failed"),
  });

  const update = <K extends keyof AppConfig>(section: K, value: AppConfig[K]) => setForm((current) => ({ ...current, [section]: value }));
  const numberFromInput = (raw: string, fallback: number, minimum = 0) => {
    if (!raw.trim()) return fallback;
    const value = Number(raw);
    return Number.isSafeInteger(value) && value >= minimum ? value : fallback;
  };

  const configStatus = configQuery.isError && !configQuery.data
    ? "Configuration could not load"
    : configQuery.isLoading
      ? "Loading configuration…"
      : dirty
        ? "Unsaved changes"
        : "Configuration loaded";
  const configStatusClass = configQuery.isError && !configQuery.data
    ? "text-danger"
    : dirty
      ? "font-medium text-ink"
      : "text-muted";
  const confirmCopy = confirmAction === "vacuum"
    ? {
        title: "Vacuum archive database?",
        description: "Rebuilds the local archive database to reclaim unused space. Large archives may take a moment.",
        confirmLabel: "Vacuum archive",
      }
    : {
        title: "Delete cache files?",
        description: "Deletes the listing and BM25 cache files. They are rebuilt as needed by later searches and syncs.",
        confirmLabel: "Prune caches",
      };

  return (
    <>
      <div className="grid grid-cols-1 gap-4 lg:grid-cols-[220px_minmax(0,1fr)]">
        <Panel className="self-start lg:sticky lg:top-0">
          <div className="hidden h-11 items-center gap-2 border-b border-rule px-4 lg:flex">
            <SlidersHorizontal className="h-3.5 w-3.5 text-muted" aria-hidden="true" />
            <h2 className="text-sm font-semibold text-ink">Sections</h2>
          </div>
          <nav aria-label="Settings sections" className="scroll-pane flex gap-1 overflow-x-auto p-2 lg:flex-col lg:overflow-visible">
            {sections.map((item) => (
              <a
                key={item.href}
                href={item.href}
                className="flex h-8 shrink-0 items-center whitespace-nowrap rounded-md px-2.5 text-xs text-muted transition-colors hover:bg-surface hover:text-ink focus-visible:bg-surface focus-visible:outline-none"
              >
                {item.label}
              </a>
            ))}
          </nav>
        </Panel>

        <div className="min-w-0 space-y-4">
          <div className="sticky top-0 z-20 flex flex-wrap items-center justify-between gap-2 border border-rule bg-card px-4 py-2.5">
            <span role="status" className={cn("text-xs", configStatusClass)}>{configStatus}</span>
            <div className="flex items-center gap-2">
              {configQuery.isError && !configQuery.data ? (
                <Button size="sm" variant="outline" onClick={() => void configQuery.refetch()}>Retry</Button>
              ) : null}
              <Button size="sm" variant="primary" disabled={!dirty || save.isPending} onClick={() => save.mutate(form)}>
                {save.isPending ? "Saving…" : "Save settings"}
              </Button>
            </div>
          </div>

          <Panel id="settings-cloud" className="scroll-mt-16">
            <PanelHeader icon={Cloud} title="Cloud" />
            <div className="divide-y divide-rule">
              <DetailRow label="Remote" value={cloud.isLoading ? "checking…" : cloud.isError ? "unavailable" : status?.remote ?? "not configured"} />
              <DetailRow label="Generation" value={status ? `#${status.generation}` : "—"} />
              <DetailRow label="Device" value={status?.deviceId ?? "—"} />
              <DetailRow label="Config" value={system.data?.cloudConfigPath ?? "—"} />
            </div>
            <div className="flex flex-wrap gap-2 border-t border-rule px-4 py-3">
              <Button size="sm" variant="outline" disabled={sync.isPending || !status} onClick={() => sync.mutate()}>
                <RefreshCw className={cn("h-3.5 w-3.5", sync.isPending && "animate-spin")} aria-hidden="true" /> Sync now
              </Button>
              <Button size="sm" variant="outline" asChild><Link href="/cloud">Open cloud</Link></Button>
            </div>
          </Panel>

          <Panel id="settings-storage" className="scroll-mt-16">
            <PanelHeader icon={Layers3} title="Object storage" />
            <div className="divide-y divide-rule">
              <DetailRow label="Backend" value={isS3 ? "S3-compatible" : remote ? "Local folder" : "not configured"} />
              <DetailRow label="Bucket" value={isS3 ? bucket : "—"} />
              <DetailRow label="Prefix" value={isS3 ? (prefix || "—") : "—"} />
              <DetailRow label="Region" value={isS3 ? (system.data?.s3.region ?? "auto") : "not required"} />
              <DetailRow label="Endpoint" value={isS3 ? (system.data?.s3.endpoint ?? "AWS default") : "not required"} />
              <DetailRow label="Credentials" value={credentialSource} />
            </div>
            {isS3 ? (
              <p className="border-t border-rule px-4 py-3 text-[11px] leading-5 text-muted">
                Credentials are read from the OS keychain or the server environment. Secrets are never returned to this page.
              </p>
            ) : null}
          </Panel>

          <Panel id="settings-credentials" className="scroll-mt-16">
            <PanelHeader icon={KeyRound} title="Credentials" />
            <p className="border-b border-rule px-4 py-2.5 text-[11px] leading-5 text-muted">
              S3 credentials are stored in the OS keychain. Secrets are never returned to this page.
            </p>
            <form onSubmit={(event) => event.preventDefault()} className="divide-y divide-rule">
              <Field label="Profile" htmlFor="field-profile">
                <Input id="field-profile" name="profile" value={credentialForm.profile} disabled={saveCredentials.isPending} onChange={(event) => setCredentialForm({ ...credentialForm, profile: event.target.value })} className="w-40" />
              </Field>
              <Field label="Access key" htmlFor="field-access-key">
                <Input id="field-access-key" name="accessKeyId" value={credentialForm.accessKeyId} disabled={saveCredentials.isPending} onChange={(event) => setCredentialForm({ ...credentialForm, accessKeyId: event.target.value })} autoComplete="off" />
              </Field>
              <Field label="Secret key" htmlFor="field-secret-key">
                <Input id="field-secret-key" name="secretAccessKey" type="password" value={credentialForm.secretAccessKey} disabled={saveCredentials.isPending} onChange={(event) => setCredentialForm({ ...credentialForm, secretAccessKey: event.target.value })} autoComplete="new-password" />
              </Field>
              <Field label="Session token" htmlFor="field-session-token">
                <Input id="field-session-token" name="sessionToken" value={credentialForm.sessionToken} disabled={saveCredentials.isPending} onChange={(event) => setCredentialForm({ ...credentialForm, sessionToken: event.target.value })} autoComplete="off" placeholder="optional" />
              </Field>
              <div className="flex flex-wrap items-center gap-2 px-4 py-3">
                <Button type="button" size="sm" variant="primary" disabled={saveCredentials.isPending || !credentialForm.accessKeyId.trim() || !credentialForm.secretAccessKey.trim()} onClick={() => saveCredentials.mutate(credentialForm)}>{saveCredentials.isPending ? "Saving…" : "Save credentials"}</Button>
                <Button type="button" size="sm" variant="outline" className="border-danger/40 text-danger hover:bg-danger/5" disabled={deleteCredentials.isPending || !credentials.data?.configured} onClick={() => deleteCredentials.mutate()}><Trash2 className="h-3.5 w-3.5" aria-hidden="true" /> Remove</Button>
                <span className="font-mono text-[11px] text-muted">{credentials.data?.configured ? "configured in OS keychain" : "not configured"}</span>
              </div>
            </form>
          </Panel>

          <Panel id="settings-capture" className="scroll-mt-16">
            <PanelHeader icon={Terminal} title="Capture & sync" />
            <div className="divide-y divide-rule">
              <Field label="Terminal capture" htmlFor="field-capture" help="Routes shell sessions through the pty proxy so commands are recorded. Restart the shell after changing.">
                <span className="flex items-center gap-2">
                  <input id="field-capture" type="checkbox" name="capture" checked={form.ptyProxy.enabled} onChange={(event) => update("ptyProxy", { enabled: event.target.checked })} className="h-4 w-4 accent-current" />
                  <span className="text-xs text-muted" aria-hidden="true">{form.ptyProxy.enabled ? "Enabled" : "Disabled"}</span>
                </span>
              </Field>
              <Field label="Max age" htmlFor="field-max-age" help="Seconds a source sync stays fresh, so rapid successive searches skip re-scanning.">
                <Input id="field-max-age" name="maxAgeSecs" type="number" min={0} value={form.sync.maxAgeSecs} onChange={(event) => update("sync", { maxAgeSecs: numberFromInput(event.target.value, defaults.sync.maxAgeSecs) })} className="w-28" />
              </Field>
            </div>
          </Panel>

          <Panel id="settings-editor" className="scroll-mt-16">
            <PanelHeader icon={Keyboard} title="Editor & hotkey" />
            <div className="divide-y divide-rule">
              <Field label="Editor" htmlFor="field-editor" help="Editor command used when opening files; leave blank to auto-detect.">
                <Input id="field-editor" name="editor" value={form.editor.command} onChange={(event) => update("editor", { command: event.target.value })} placeholder="auto-detect" />
              </Field>
              <Field label="Hotkey" htmlFor="field-hotkey">
                <Input id="field-hotkey" name="hotkey" value={form.hotkey.chord} onChange={(event) => update("hotkey", { chord: event.target.value })} className="w-48" />
              </Field>
              <Field label="TUI theme" htmlFor="field-theme">
                <Select id="field-theme" name="themeMode" value={form.theme.mode} onChange={(event) => update("theme", { mode: event.target.value as AppConfig["theme"]["mode"] })} className="w-32">
                  <option value="auto">auto</option>
                  <option value="dark">dark</option>
                  <option value="light">light</option>
                </Select>
              </Field>
            </div>
          </Panel>

          <Panel id="settings-mcp" className="scroll-mt-16">
            <PanelHeader icon={Cpu} title="MCP & embedding" />
            <div className="divide-y divide-rule">
              <Field label="MCP idle" htmlFor="field-mcp-idle" help="Seconds without activity before the MCP server exits.">
                <Input id="field-mcp-idle" name="mcpIdleSecs" type="number" min={0} value={form.mcp.idleExitSecs} onChange={(event) => update("mcp", { idleExitSecs: numberFromInput(event.target.value, defaults.mcp.idleExitSecs) })} className="w-28" />
              </Field>
              <Field label="Endpoint" htmlFor="field-embedding-endpoint">
                <Input id="field-embedding-endpoint" name="embeddingEndpoint" value={form.embedding.endpoint} onChange={(event) => update("embedding", { ...form.embedding, endpoint: event.target.value })} placeholder="OpenAI-compatible /embeddings endpoint" />
              </Field>
              <Field label="Model" htmlFor="field-embedding-model">
                <Input id="field-embedding-model" name="embeddingModel" value={form.embedding.model} onChange={(event) => update("embedding", { ...form.embedding, model: event.target.value })} />
              </Field>
              <Field label="Key env" htmlFor="field-embedding-key-env" help="Environment variable that holds the embeddings API key.">
                <Input id="field-embedding-key-env" name="embeddingKeyEnv" value={form.embedding.apiKeyEnv} onChange={(event) => update("embedding", { ...form.embedding, apiKeyEnv: event.target.value })} />
              </Field>
              <Field label="Batch" htmlFor="field-embedding-batch">
                <Input id="field-embedding-batch" name="embeddingBatchSize" type="number" min={1} value={form.embedding.batchSize} onChange={(event) => update("embedding", { ...form.embedding, batchSize: numberFromInput(event.target.value, defaults.embedding.batchSize, 1) })} className="w-28" />
              </Field>
            </div>
          </Panel>

          <Panel id="settings-diagnostics" className="scroll-mt-16">
            <PanelHeader icon={Database} title="Local archive" meta={system.data ? formatBytes(system.data.archiveBytes) : undefined} />
            <div className="divide-y divide-rule">
              {system.isLoading ? (
                <div className="space-y-2 p-4"><Skeleton className="h-3 w-full" /><Skeleton className="h-3 w-full" /></div>
              ) : (
                <>
                  <DetailRow label="Archive" value={system.data?.archiveDb ?? "—"} />
                  <DetailRow label="Home" value={system.data?.home ?? "—"} />
                  <DetailRow label="Size" value={system.data ? formatBytes(system.data.archiveBytes) : "—"} />
                  <DetailRow label="Records" value={system.data ? String(system.data.stats.records) : "—"} />
                  <DetailRow label="Workspaces" value={system.data ? String(system.data.stats.workspaces) : "—"} />
                  <DetailRow label="Reclaimable" value={storage.data ? formatBytes(storage.data.storage.reclaimable_bytes) : "—"} />
                </>
              )}
            </div>
            <div className="flex flex-wrap items-center gap-2 border-t border-rule px-4 py-3">
              <Button size="sm" variant="outline" disabled={storageAction.isPending} onClick={() => setConfirmAction("vacuum")}>Vacuum archive</Button>
              <Button size="sm" variant="outline" disabled={storageAction.isPending} onClick={() => setConfirmAction("prune-cache")}><Trash2 className="h-3.5 w-3.5" aria-hidden="true" /> Prune caches</Button>
            </div>
            <div className="border-t border-rule">
              <div className="flex items-center justify-between gap-2 px-4 pb-2 pt-3">
                <h3 className="text-[13px] font-semibold text-ink">Offloaded sessions</h3>
                <span className="font-mono text-[11px] tabular text-muted">{storage.data?.storage.offloaded_sessions?.length ?? 0}</span>
              </div>
              {storage.isLoading ? (
                <div className="space-y-2 px-4 pb-4"><Skeleton className="h-3 w-full" /><Skeleton className="h-3 w-full" /></div>
              ) : storage.isError ? (
                <div className="flex items-center justify-between gap-3 px-4 pb-4">
                  <span className="text-[11px] leading-5 text-danger">Could not load offloaded sessions.</span>
                  <Button size="sm" variant="outline" onClick={() => void storage.refetch()}>Retry</Button>
                </div>
              ) : (storage.data?.storage.offloaded_sessions?.length ?? 0) === 0 ? (
                <p className="px-4 pb-4 text-[11px] leading-5 text-muted">No sessions are offloaded. Sessions removed from the local archive while their cloud copy stays appear here.</p>
              ) : (
                <div className="divide-y divide-rule border-t border-rule">
                  {storage.data?.storage.offloaded_sessions?.map((session) => (
                    <div key={`${session.provider}/${session.session_id}`} className="flex items-center gap-3 px-4 py-3">
                      <div className="min-w-0 flex-1">
                        <div className="truncate text-[13px] font-medium text-ink" title={session.title || "Untitled session"}>{session.title || "Untitled session"}</div>
                        <div className="mt-0.5 truncate font-mono text-[11px] text-muted">{session.provider}/{session.session_id}</div>
                      </div>
                      <span className="shrink-0 font-mono text-[11px] tabular text-muted">{formatBytes(session.size_bytes)}</span>
                      <Button size="sm" variant="outline" disabled={restore.isPending} onClick={() => restore.mutate(session)}>Restore</Button>
                    </div>
                  ))}
                </div>
              )}
            </div>
          </Panel>
        </div>
      </div>

      <ConfirmDialog
        open={confirmAction !== null}
        onOpenChange={(open) => { if (!open && !storageAction.isPending) setConfirmAction(null); }}
        title={confirmCopy.title}
        description={confirmCopy.description}
        confirmLabel={confirmCopy.confirmLabel}
        pendingLabel="Working…"
        destructive={confirmAction === "prune-cache"}
        pending={storageAction.isPending}
        onConfirm={() => {
          if (confirmAction) {
            storageAction.mutate(confirmAction, { onSettled: () => setConfirmAction(null) });
          }
        }}
      />
    </>
  );
}
