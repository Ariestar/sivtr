"use client";

import { useEffect, useRef, useState, type ReactNode } from "react";
import Link from "next/link";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import { Cloud, Database, FileStack, FolderGit2, HardDrive, KeyRound, Layers3, RefreshCw, ShieldCheck, Trash2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Skeleton } from "@/components/ui/skeleton";
import { fetchJson, formatBytes } from "@/lib/utils";
import type { AppConfig } from "@/lib/app-config";
import type { CloudStatus, LibraryStats } from "@/lib/types";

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
  stats: LibraryStats;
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
    cache: { legacy_bytes: number; bm25_bytes: number; listing_bytes: number };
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

function Detail({ Icon, label, value }: { Icon: typeof Cloud; label: string; value: string }) {
  return (
    <div className="grid grid-cols-[24px_88px_minmax(0,1fr)] items-start gap-2 px-3 py-2.5">
      <Icon className="mt-0.5 h-3.5 w-3.5 text-muted" aria-hidden="true" />
      <span className="text-[10px] text-muted">{label}</span>
      <span className="break-all font-mono text-[10px] text-ink">{value}</span>
    </div>
  );
}

function Field({ label, children }: { label: string; children: ReactNode }) {
  return <label className="grid grid-cols-[120px_minmax(0,1fr)] items-center gap-2 px-3 py-2"><span className="text-[10px] text-muted">{label}</span>{children}</label>;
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

  return (
    <div className="max-w-4xl space-y-3">
      <nav aria-label="Settings sections" className="scroll-pane flex gap-1 overflow-x-auto border border-rule bg-card p-1">
        {[
          { href: "#settings-cloud", label: "Cloud" },
          { href: "#settings-storage", label: "Storage" },
          { href: "#settings-credentials", label: "Credentials" },
          { href: "#settings-capture", label: "Capture" },
          { href: "#settings-editor", label: "Editor" },
          { href: "#settings-mcp", label: "MCP" },
          { href: "#settings-diagnostics", label: "Diagnostics" },
        ].map((item) => (
          <a key={item.href} href={item.href} className="shrink-0 rounded-sm px-2 py-1 text-[10px] text-muted hover:bg-surface hover:text-ink">{item.label}</a>
        ))}
      </nav>
      <div className="flex items-center justify-between">
        <span className="text-[10px] text-muted">{configQuery.isError && !configQuery.data ? "Configuration could not load" : configQuery.isLoading ? "Loading configuration…" : dirty ? "Unsaved changes" : "Configuration loaded"}</span>
        <div className="flex items-center gap-2">
          {configQuery.isError && !configQuery.data ? <Button size="sm" variant="outline" onClick={() => void configQuery.refetch()}>Retry</Button> : null}
          <Button size="sm" variant="primary" disabled={!dirty || save.isPending} onClick={() => save.mutate(form)}>{save.isPending ? "Saving…" : "Save settings"}</Button>
        </div>
      </div>

      <section id="settings-cloud" className="scroll-mt-4 border border-rule bg-card">
        <div className="flex h-10 items-center gap-2 border-b border-rule px-3"><Cloud className="h-3.5 w-3.5 text-muted" /><h2 className="text-xs font-semibold">Cloud</h2></div>
        <div className="divide-y divide-rule">
          <Detail Icon={Cloud} label="Remote" value={cloud.isLoading ? "checking…" : cloud.isError ? "unavailable" : status?.remote ?? "not configured"} />
          <Detail Icon={Layers3} label="Generation" value={status ? `#${status.generation}` : "—"} />
          <Detail Icon={KeyRound} label="Device" value={status?.deviceId ?? "—"} />
          <Detail Icon={Database} label="Config" value={system.data?.cloudConfigPath ?? "—"} />
        </div>
        <div className="flex gap-2 border-t border-rule p-3">
          <Button size="sm" variant="outline" disabled={sync.isPending || !status} onClick={() => sync.mutate()}><RefreshCw className={`h-3.5 w-3.5 ${sync.isPending ? "animate-spin" : ""}`} /> Sync now</Button>
          <Button size="sm" variant="outline" asChild><Link href="/cloud">Open cloud</Link></Button>
        </div>
      </section>

      <section id="settings-storage" className="scroll-mt-4 border border-rule bg-card">
        <div className="flex h-10 items-center gap-2 border-b border-rule px-3"><Cloud className="h-3.5 w-3.5 text-muted" /><h2 className="text-xs font-semibold">Storage backend</h2></div>
        <div className="divide-y divide-rule">
          <Detail Icon={Cloud} label="Backend" value={isS3 ? "S3-compatible" : remote ? "Local folder" : "not configured"} />
          <Detail Icon={Layers3} label="Bucket" value={isS3 ? bucket : "—"} />
          <Detail Icon={FolderGit2} label="Prefix" value={isS3 ? (prefix || "—") : "—"} />
          <Detail Icon={Cloud} label="Region" value={isS3 ? (system.data?.s3.region ?? "auto") : "not required"} />
          <Detail Icon={Cloud} label="Endpoint" value={isS3 ? (system.data?.s3.endpoint ?? "AWS default") : "not required"} />
          <Detail Icon={KeyRound} label="Credentials" value={credentialSource} />
        </div>
        {isS3 ? <p className="border-t border-rule px-3 py-2 text-[10px] text-muted">Credentials are read from the OS keychain or the server environment. Secrets are never returned to this page.</p> : null}
      </section>

      <section id="settings-credentials" className="scroll-mt-4 border border-rule bg-card">
        <div className="flex h-10 items-center gap-2 border-b border-rule px-3"><KeyRound className="h-3.5 w-3.5 text-muted" /><h2 className="text-xs font-semibold">S3 credentials</h2></div>
        <form onSubmit={(event) => event.preventDefault()}>
          <Field label="Profile"><Input name="profile" value={credentialForm.profile} disabled={saveCredentials.isPending} onChange={(event) => setCredentialForm({ ...credentialForm, profile: event.target.value })} className="h-8 w-40 text-xs" /></Field>
          <Field label="Access key"><Input name="accessKeyId" value={credentialForm.accessKeyId} disabled={saveCredentials.isPending} onChange={(event) => setCredentialForm({ ...credentialForm, accessKeyId: event.target.value })} autoComplete="off" className="h-8 text-xs" /></Field>
          <Field label="Secret key"><Input name="secretAccessKey" type="password" value={credentialForm.secretAccessKey} disabled={saveCredentials.isPending} onChange={(event) => setCredentialForm({ ...credentialForm, secretAccessKey: event.target.value })} autoComplete="new-password" className="h-8 text-xs" /></Field>
          <Field label="Session token"><Input name="sessionToken" value={credentialForm.sessionToken} disabled={saveCredentials.isPending} onChange={(event) => setCredentialForm({ ...credentialForm, sessionToken: event.target.value })} autoComplete="off" placeholder="optional" className="h-8 text-xs" /></Field>
          <div className="flex items-center gap-2 border-t border-rule p-3">
            <Button type="button" size="sm" variant="outline" disabled={saveCredentials.isPending || !credentialForm.accessKeyId.trim() || !credentialForm.secretAccessKey.trim()} onClick={() => saveCredentials.mutate(credentialForm)}>{saveCredentials.isPending ? "Saving…" : "Save credentials"}</Button>
            <Button type="button" size="sm" variant="outline" disabled={deleteCredentials.isPending || !credentials.data?.configured} onClick={() => deleteCredentials.mutate()}><Trash2 className="h-3.5 w-3.5" /> Remove</Button>
            <span className="font-mono text-[10px] text-muted">{credentials.data?.configured ? "configured in OS keychain" : "not configured"}</span>
          </div>
        </form>
      </section>

      <section id="settings-capture" className="scroll-mt-4 border border-rule bg-card">
        <div className="flex h-10 items-center gap-2 border-b border-rule px-3"><Layers3 className="h-3.5 w-3.5 text-muted" /><h2 className="text-xs font-semibold">Capture & sync</h2></div>
        <Field label="Capture"><input type="checkbox" name="capture" checked={form.ptyProxy.enabled} onChange={(event) => update("ptyProxy", { enabled: event.target.checked })} className="h-4 w-4 accent-current" /></Field>
        <Field label="Max age"><Input name="maxAgeSecs" type="number" min={0} value={form.sync.maxAgeSecs} onChange={(event) => update("sync", { maxAgeSecs: numberFromInput(event.target.value, defaults.sync.maxAgeSecs) })} className="h-8 w-28" /></Field>
      </section>

      <section id="settings-editor" className="scroll-mt-4 border border-rule bg-card">
        <div className="flex h-10 items-center gap-2 border-b border-rule px-3"><HardDrive className="h-3.5 w-3.5 text-muted" /><h2 className="text-xs font-semibold">Editor & hotkey</h2></div>
        <Field label="Editor"><Input name="editor" value={form.editor.command} onChange={(event) => update("editor", { command: event.target.value })} placeholder="auto-detect" className="h-8 text-xs" /></Field>
        <Field label="Hotkey"><Input name="hotkey" value={form.hotkey.chord} onChange={(event) => update("hotkey", { chord: event.target.value })} className="h-8 w-48 text-xs" /></Field>
        <Field label="TUI theme"><select name="themeMode" value={form.theme.mode} onChange={(event) => update("theme", { mode: event.target.value as AppConfig["theme"]["mode"] })} className="h-8 w-32 rounded-md border border-rule bg-paper px-2 text-xs"><option value="auto">auto</option><option value="dark">dark</option><option value="light">light</option></select></Field>
      </section>

      <section id="settings-mcp" className="scroll-mt-4 border border-rule bg-card">
        <div className="flex h-10 items-center gap-2 border-b border-rule px-3"><KeyRound className="h-3.5 w-3.5 text-muted" /><h2 className="text-xs font-semibold">MCP & embedding</h2></div>
        <Field label="MCP idle"><Input name="mcpIdleSecs" type="number" min={0} value={form.mcp.idleExitSecs} onChange={(event) => update("mcp", { idleExitSecs: numberFromInput(event.target.value, defaults.mcp.idleExitSecs) })} className="h-8 w-28" /></Field>
        <Field label="Endpoint"><Input name="embeddingEndpoint" value={form.embedding.endpoint} onChange={(event) => update("embedding", { ...form.embedding, endpoint: event.target.value })} placeholder="OpenAI-compatible /embeddings endpoint" className="h-8 text-xs" /></Field>
        <Field label="Model"><Input name="embeddingModel" value={form.embedding.model} onChange={(event) => update("embedding", { ...form.embedding, model: event.target.value })} className="h-8 text-xs" /></Field>
        <Field label="Key env"><Input name="embeddingKeyEnv" value={form.embedding.apiKeyEnv} onChange={(event) => update("embedding", { ...form.embedding, apiKeyEnv: event.target.value })} className="h-8 text-xs" /></Field>
        <Field label="Batch"><Input name="embeddingBatchSize" type="number" min={1} value={form.embedding.batchSize} onChange={(event) => update("embedding", { ...form.embedding, batchSize: numberFromInput(event.target.value, defaults.embedding.batchSize, 1) })} className="h-8 w-28" /></Field>
      </section>

      <section id="settings-diagnostics" className="scroll-mt-4 border border-rule bg-card">
        <div className="flex h-10 items-center gap-2 border-b border-rule px-3"><Database className="h-3.5 w-3.5 text-muted" /><h2 className="text-xs font-semibold">Storage & diagnostics</h2></div>
        {system.isLoading ? <div className="space-y-2 p-3"><Skeleton className="h-3 w-full" /><Skeleton className="h-3 w-full" /></div> : (
          <div className="divide-y divide-rule">
            <Detail Icon={Database} label="Archive" value={system.data?.archiveDb ?? "—"} />
            <Detail Icon={HardDrive} label="Size" value={system.data ? formatBytes(system.data.archiveBytes) : "—"} />
            <Detail Icon={FileStack} label="Records" value={system.data ? String(system.data.stats.records) : "—"} />
            <Detail Icon={FolderGit2} label="Workspaces" value={system.data ? String(system.data.stats.workspaces) : "—"} />
            <Detail Icon={ShieldCheck} label="Reclaimable" value={storage.data ? formatBytes(storage.data.storage.reclaimable_bytes) : "—"} />
          </div>
        )}
        <div className="flex flex-wrap gap-2 border-t border-rule p-3">
          <Button size="sm" variant="outline" disabled={storageAction.isPending} onClick={() => { if (window.confirm("Vacuum the archive database?")) storageAction.mutate("vacuum"); }}>Vacuum archive</Button>
          <Button size="sm" variant="outline" disabled={storageAction.isPending} onClick={() => { if (window.confirm("Delete legacy and BM25 cache files?")) storageAction.mutate("prune-cache"); }}><Trash2 className="h-3.5 w-3.5" /> Prune caches</Button>
          <span className="self-center font-mono text-[10px] text-muted">{system.data?.home ?? ""}</span>
        </div>
      </section>

      <section className="border border-rule bg-card">
        <div className="flex h-10 items-center justify-between border-b border-rule px-3">
          <div className="flex items-center gap-2"><HardDrive className="h-3.5 w-3.5 text-muted" /><h2 className="text-xs font-semibold">Offloaded sessions</h2></div>
          <span className="font-mono text-[10px] text-muted">{storage.data?.storage.offloaded_sessions?.length ?? 0}</span>
        </div>
        {storage.isLoading ? (
          <div className="space-y-2 p-3"><Skeleton className="h-3 w-full" /><Skeleton className="h-3 w-full" /></div>
        ) : storage.isError ? (
          <div className="flex items-center justify-between gap-3 p-3">
            <span className="text-[11px] text-danger">Could not load offloaded sessions.</span>
            <Button size="sm" variant="outline" onClick={() => void storage.refetch()}>Retry</Button>
          </div>
        ) : (storage.data?.storage.offloaded_sessions?.length ?? 0) === 0 ? (
          <p className="p-3 text-[11px] text-muted">No sessions are offloaded. Sessions removed from the local archive while their cloud copy stays appear here.</p>
        ) : (
          <div className="divide-y divide-rule">
            {storage.data?.storage.offloaded_sessions?.map((session) => (
              <div key={`${session.provider}/${session.session_id}`} className="flex items-center gap-3 px-3 py-2.5">
                <div className="min-w-0 flex-1">
                  <div className="truncate text-xs text-ink">{session.title || "Untitled session"}</div>
                  <div className="mt-0.5 truncate font-mono text-[10px] text-muted">{session.provider}/{session.session_id}</div>
                </div>
                <span className="font-mono text-[10px] tabular text-muted">{formatBytes(session.size_bytes)}</span>
                <Button size="sm" variant="outline" disabled={restore.isPending} onClick={() => restore.mutate(session)}>Restore</Button>
              </div>
            ))}
          </div>
        )}
      </section>
    </div>
  );
}
