import type { JSX, ScrollRef } from "nsh";
import { computed, resource, Scroll, signal, Text, untracked, View } from "nsh";
import { loadCloudState, refreshVersion } from "../app/cloud-state";
import { navigate } from "../app/router";
import { errorTextOr } from "../console/common";
import {
  CheckRow,
  DetailRow,
  FieldRow,
  MaskedInput,
} from "../console/controls";
import {
  DEFAULT_CREDENTIAL_FORM,
  SETTINGS_SECTIONS,
  cloneConfig,
  configStatusInfo,
  configsEqual,
  confirmCopyFor,
  credentialProfileOrDefault,
  credentialSourceText,
  credentialStatusLabel,
  isValidIntegerText,
  offloadedRowId,
  offloadedSessions,
  s3Target,
  type ConfirmAction,
  type CredentialForm,
  type CredentialStatus,
  type OffloadedSession,
  type SettingsSectionKey,
  type StorageInfo,
  type SystemInfo,
} from "../console/settings-model";
import { defaultAppConfig, type AppConfig } from "../lib/app-config";
import type { CloudStatus } from "../lib/types";
import { cn, fetchJson, formatBytes } from "../lib/utils";
import { Button } from "../ui/button";
import { ConfirmDialog } from "../ui/dialog";
import { Skeleton } from "../ui/empty-state";
import { Icon, type IconName } from "../ui/icon";
import { TextInput } from "../ui/input";
import { Select } from "../ui/select";
import { toast } from "../ui/toast";

const THEME_OPTIONS = [
  { value: "auto", title: "auto" },
  { value: "dark", title: "dark" },
  { value: "light", title: "light" },
];

const SECTION_CLASS = "border-b border-rule px-4 py-5 last:border-b-0 sm:px-5";

function LoadingRows(props: { class?: string }) {
  return (
    <View class={cn("gap-2 py-1", props.class)}>
      <Skeleton class="h-3 w-full" />
      <Skeleton class="h-3 w-full" />
    </View>
  );
}

function SectionHeading(props: {
  icon: IconName;
  title: string;
  meta?: string;
  actions?: JSX.Element;
}) {
  return (
    <View class="flex-row flex-wrap items-center justify-between gap-2">
      <View class="flex-row items-center gap-2">
        <Icon name={props.icon} size={14} tone="muted" />
        <Text class="text-[13px] font-semibold text-ink">{props.title}</Text>
        <If when={props.meta}>
          {(meta) => (
            <Text class="text-[11px] tabular-nums text-muted">{meta()}</Text>
          )}
        </If>
      </View>
      {props.actions}
    </View>
  );
}

export function SettingsScreen() {
  // --- Resources ------------------------------------------------------------
  const form = signal<AppConfig>(cloneConfig(defaultAppConfig));
  const saved = signal<AppConfig | null>(null);
  const maxAgeText = signal(String(defaultAppConfig.sync.maxAgeSecs));
  const mcpIdleText = signal(String(defaultAppConfig.mcp.idleExitSecs));
  const batchSizeText = signal(String(defaultAppConfig.embedding.batchSize));

  function applyConfigToForm(configValue: AppConfig) {
    form.set(configValue);
    maxAgeText.set(String(configValue.sync.maxAgeSecs));
    mcpIdleText.set(String(configValue.mcp.idleExitSecs));
    batchSizeText.set(String(configValue.embedding.batchSize));
  }

  const config = resource(async () => {
    const data = await fetchJson<{ config: AppConfig }>("/api/config");
    const currentForm = untracked(() => form());
    const currentSaved = untracked(() => saved());
    const edited = currentSaved
      ? !configsEqual(currentForm, currentSaved)
      : !configsEqual(currentForm, defaultAppConfig);
    if (!edited) applyConfigToForm(data.config);
    saved.set(data.config);
    return data;
  });

  const system = resource(
    () => `settings-system:${refreshVersion()}`,
    async () => fetchJson<SystemInfo>("/api/system"),
  );
  const storage = resource(
    () => `settings-storage:${refreshVersion()}`,
    async () => fetchJson<StorageInfo>("/api/storage"),
  );
  const cloud = resource(
    () => `settings-cloud:${refreshVersion()}`,
    async () => fetchJson<{ cloudStatus: CloudStatus | null }>("/api/cloud"),
  );

  const credentialForm = signal<CredentialForm>({ ...DEFAULT_CREDENTIAL_FORM });
  const selectedProfile = computed(() => credentialProfileOrDefault(credentialForm().profile));
  const credentialsUrl = computed(
    () => `/api/cloud/credentials?profile=${encodeURIComponent(selectedProfile())}`,
  );
  const credentials = resource(credentialsUrl, async (url) =>
    fetchJson<CredentialStatus>(url),
  );
  const effectiveProfile = computed(() => system()?.cloudSettings.credentialProfile ?? null);
  const effectiveCredentials = resource(
    () => effectiveProfile(),
    async (profile) =>
      fetchJson<CredentialStatus>(
        `/api/cloud/credentials?profile=${encodeURIComponent(profile ?? "default")}`,
      ),
  );

  // --- Derived state --------------------------------------------------------
  const status = computed(() => cloud()?.cloudStatus ?? null);
  const remote = computed(() => status()?.remote ?? "");
  const s3 = computed(() => s3Target(remote()));
  const credentialSource = computed(() =>
    credentialSourceText({
      isS3: s3().isS3,
      effectiveProfile: effectiveProfile(),
      effectiveLoading: effectiveCredentials.loading(),
      effectiveConfigured: effectiveCredentials()?.configured === true,
      hasAccessKey: system()?.s3.hasAccessKey === true,
      hasSecretKey: system()?.s3.hasSecretKey === true,
    }),
  );
  const dirty = computed(() => {
    const currentSaved = saved();
    return currentSaved ? !configsEqual(form(), currentSaved) : false;
  });
  const configStatus = computed(() =>
    configStatusInfo({
      error: config.error() !== undefined,
      hasData: config() !== undefined,
      loading: config.loading(),
      dirty: dirty(),
    }),
  );
  const configErrorNoData = () => config.error() !== undefined && config() === undefined;
  const credentialStatus = computed(() =>
    credentialStatusLabel({
      error: credentials.error() !== undefined,
      loading: credentials.loading(),
      configured: credentials()?.configured === true,
    }),
  );
  const offloaded = computed(() => offloadedSessions(storage()));

  // --- Navigation -----------------------------------------------------------
  const scroller = signal<ScrollRef | undefined>(undefined);
  const sectionOffsets = signal<Partial<Record<SettingsSectionKey, number>>>({});
  const activeSection = signal<SettingsSectionKey>("cloud");

  function recordSectionOffset(key: SettingsSectionKey, y: number) {
    if (sectionOffsets()[key] === y) return;
    sectionOffsets.update((map) => ({ ...map, [key]: y }));
  }

  function jumpToSection(key: SettingsSectionKey) {
    activeSection.set(key);
    const y = sectionOffsets()[key] ?? 0;
    scroller()?.scrollTo({ y: Math.max(0, y - 56), animated: true });
  }

  // --- Mutations ------------------------------------------------------------
  const savePending = signal(false);
  const syncPending = signal(false);
  const saveCredPending = signal(false);
  const deleteCredPending = signal(false);
  const storagePending = signal(false);
  const restorePending = signal<string | null>(null);
  const confirmAction = signal<ConfirmAction | null>(null);
  const confirmCopy = computed(() => confirmCopyFor(confirmAction() ?? "vacuum"));

  function updateForm(updater: (current: AppConfig) => AppConfig) {
    form.update(updater);
  }

  function setNumberText(kind: "maxAge" | "mcpIdle" | "batch", raw: string) {
    if (kind === "maxAge") {
      maxAgeText.set(raw);
      if (isValidIntegerText(raw, 0)) {
        updateForm((current) => ({
          ...current,
          sync: { maxAgeSecs: Number(raw.trim()) },
        }));
      }
    } else if (kind === "mcpIdle") {
      mcpIdleText.set(raw);
      if (isValidIntegerText(raw, 0)) {
        updateForm((current) => ({
          ...current,
          mcp: { idleExitSecs: Number(raw.trim()) },
        }));
      }
    } else {
      batchSizeText.set(raw);
      if (isValidIntegerText(raw, 1)) {
        updateForm((current) => ({
          ...current,
          embedding: { ...current.embedding, batchSize: Number(raw.trim()) },
        }));
      }
    }
  }

  async function saveSettings() {
    if (savePending() || !dirty()) return;
    const submitted = form();
    savePending.set(true);
    try {
      const data = await fetchJson<{ config: AppConfig }>("/api/config", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ config: submitted }),
      });
      saved.set(data.config);
      if (configsEqual(form(), submitted)) applyConfigToForm(data.config);
      config.mutate({ config: data.config });
      toast.success("Settings saved");
    } catch (error) {
      toast.error(errorTextOr(error, "Save failed"));
    } finally {
      savePending.set(false);
    }
  }

  async function runSync() {
    if (syncPending() || !status()) return;
    syncPending.set(true);
    try {
      await fetchJson<Record<string, unknown>>("/api/thread", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ op: "thread_sync", direction: "both" }),
      });
      toast.success("Sync complete");
      await loadCloudState();
      refreshVersion.update((version) => version + 1);
    } catch (error) {
      toast.error(errorTextOr(error, "Sync failed"));
    } finally {
      syncPending.set(false);
    }
  }

  async function saveCredentials() {
    const submitted = credentialForm();
    if (
      saveCredPending() ||
      !submitted.accessKeyId.trim() ||
      !submitted.secretAccessKey.trim()
    ) {
      return;
    }
    saveCredPending.set(true);
    try {
      await fetchJson<CredentialStatus>("/api/cloud/credentials", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify(submitted),
      });
      toast.success("S3 credentials stored in the OS keychain");
      const current = credentialForm();
      if (
        current.profile === submitted.profile &&
        current.accessKeyId === submitted.accessKeyId &&
        current.secretAccessKey === submitted.secretAccessKey &&
        current.sessionToken === submitted.sessionToken
      ) {
        credentialForm.set({
          ...current,
          accessKeyId: "",
          secretAccessKey: "",
          sessionToken: "",
        });
      }
      credentials.refetch();
      if (effectiveProfile()) effectiveCredentials.refetch();
    } catch (error) {
      toast.error(errorTextOr(error, "Could not save credentials"));
    } finally {
      saveCredPending.set(false);
    }
  }

  async function deleteCredentials() {
    if (deleteCredPending()) return;
    deleteCredPending.set(true);
    try {
      await fetchJson<CredentialStatus>("/api/cloud/credentials", {
        method: "DELETE",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ profile: credentialForm().profile }),
      });
      toast.success("S3 credentials removed");
      credentials.refetch();
      if (effectiveProfile()) effectiveCredentials.refetch();
    } catch (error) {
      toast.error(errorTextOr(error, "Could not delete credentials"));
    } finally {
      deleteCredPending.set(false);
    }
  }

  async function runStorageAction(action: ConfirmAction) {
    if (storagePending()) return;
    storagePending.set(true);
    try {
      await fetchJson<{ output: string }>("/api/storage", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ action }),
      });
      toast.success("Storage action complete");
      storage.refetch();
      system.refetch();
    } catch (error) {
      toast.error(errorTextOr(error, "Storage action failed"));
    } finally {
      storagePending.set(false);
      confirmAction.set(null);
    }
  }

  async function restoreOffloaded(session: OffloadedSession) {
    if (restorePending() !== null) return;
    const key = offloadedRowId(session);
    restorePending.set(key);
    try {
      await fetchJson<{ output: unknown }>("/api/session/restore", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ provider: session.provider, sessionId: session.session_id }),
      });
      toast.success("Restored from cloud");
      await loadCloudState();
      refreshVersion.update((version) => version + 1);
    } catch (error) {
      toast.error(errorTextOr(error, "Restore failed"));
    } finally {
      restorePending.set(null);
    }
  }

  const remoteValue = () => {
    if (cloud.loading() && cloud() === undefined) return "checking…";
    if (cloud.error() !== undefined) return "unavailable";
    return status()?.remote ?? "not configured";
  };

  return (
    <>
      <Scroll
        ref={scroller}
        testID="settings-screen"
        class="min-h-0 flex-1"
        contentClass="grow"
      >
        <View class="mx-auto w-full max-w-[1120px]">
          <View class="grid grid-cols-1 lg:grid-cols-[200px_minmax(0,1fr)]">
            <View class="border-b border-rule bg-surface/50 lg:sticky lg:top-0 lg:self-start lg:border-b-0 lg:border-r">
              <View
                role="navigation"
                accessibilityLabel="Settings sections"
                class="flex-row flex-wrap gap-0.5 p-2 lg:flex-col"
              >
                <Each of={SETTINGS_SECTIONS} key={(item) => item.key}>
                  {(item) => (
                    <View
                      role="button"
                      accessibilityLabel={item().label}
                      accessibilityState={{ selected: activeSection() === item().key }}
                      onPress={() => jumpToSection(item().key)}
                      class={cn(
                        "h-8 shrink-0 flex-row items-center whitespace-nowrap rounded-md px-2.5 transition-colors active:opacity-80",
                        activeSection() === item().key
                          ? "bg-selection text-ink"
                          : "text-muted hover:bg-surface hover:text-ink",
                      )}
                    >
                      <Text class="text-[13px]">{item().label}</Text>
                    </View>
                  )}
                </Each>
              </View>
            </View>

            <View class="min-w-0">
              <View class="sticky top-0 z-20 flex-row flex-wrap items-center justify-between gap-2 border-b border-rule bg-background px-4 py-2.5 sm:px-5">
                <Text role="status" class={cn("text-[12px]", configStatus().className)}>
                  {configStatus().text}
                </Text>
                <View class="flex-row items-center gap-2">
                  <If when={configErrorNoData()}>
                    <Button size="sm" variant="outline" onPress={config.refetch}>
                      <Text class="text-[13px] font-medium">Retry</Text>
                    </Button>
                  </If>
                  <Button
                    size="sm"
                    variant="primary"
                    disabled={!dirty() || savePending()}
                    busy={savePending()}
                    onPress={() => {
                      void saveSettings();
                    }}
                    testID="settings-save"
                  >
                    <Text class="text-[13px] font-medium">
                      {savePending() ? "Saving…" : "Save settings"}
                    </Text>
                  </Button>
                </View>
              </View>

              <View>
                {/* Cloud */}
                <View
                  class={SECTION_CLASS}
                  onLayout={({ bounds }) => recordSectionOffset("cloud", bounds.origin.y)}
                >
                  <View class="gap-3">
                    <SectionHeading icon="Cloud" title="Cloud" />
                    <View>
                      <DetailRow label="Remote" value={remoteValue()} />
                      <DetailRow
                        label="Generation"
                        value={status() ? `#${status()?.generation}` : "—"}
                      />
                      <DetailRow label="Device" value={status()?.deviceId ?? "—"} />
                      <DetailRow
                        label="Config"
                        value={system()?.cloudConfigPath ?? "—"}
                      />
                    </View>
                    <View class="flex-row flex-wrap gap-2">
                      <Button
                        size="sm"
                        variant="outline"
                        disabled={syncPending() || !status()}
                        onPress={() => {
                          void runSync();
                        }}
                      >
                        <Icon
                          name="RefreshCw"
                          size={13}
                          tone="ink"
                          class={syncPending() ? "animate-spin" : undefined}
                        />
                        <Text class="text-[13px] font-medium">Sync now</Text>
                      </Button>
                      <Button
                        size="sm"
                        variant="outline"
                        onPress={() => navigate({ name: "cloud" })}
                      >
                        <Text class="text-[13px] font-medium">Open cloud</Text>
                      </Button>
                    </View>
                  </View>
                </View>

                {/* Object storage */}
                <View
                  class={SECTION_CLASS}
                  onLayout={({ bounds }) => recordSectionOffset("storage", bounds.origin.y)}
                >
                  <View class="gap-3">
                    <SectionHeading icon="Layers3" title="Object storage" />
                    <View>
                      <DetailRow
                        label="Backend"
                        value={
                          s3().isS3
                            ? "S3-compatible"
                            : remote()
                              ? "Local folder"
                              : "not configured"
                        }
                      />
                      <DetailRow label="Bucket" value={s3().isS3 ? s3().bucket : "—"} />
                      <DetailRow
                        label="Prefix"
                        value={s3().isS3 ? s3().prefix || "—" : "—"}
                      />
                      <DetailRow
                        label="Region"
                        value={
                          s3().isS3 ? (system()?.s3.region ?? "auto") : "not required"
                        }
                      />
                      <DetailRow
                        label="Endpoint"
                        value={
                          s3().isS3
                            ? (system()?.s3.endpoint ?? "AWS default")
                            : "not required"
                        }
                      />
                      <DetailRow label="Credentials" value={credentialSource()} />
                    </View>
                    <If when={s3().isS3}>
                      <Text class="text-[12px] leading-5 text-muted">
                        Credentials are read from the OS keychain or the server environment. Secrets are never returned to this page.
                      </Text>
                    </If>
                  </View>
                </View>

                {/* Credentials */}
                <View
                  class={SECTION_CLASS}
                  onLayout={({ bounds }) => recordSectionOffset("credentials", bounds.origin.y)}
                >
                  <View class="gap-3">
                    <SectionHeading icon="KeyRound" title="Credentials" />
                    <Text class="text-[12px] leading-5 text-muted">
                      S3 credentials are stored in the OS keychain. Secrets are never returned to this page.
                    </Text>
                    <View>
                      <FieldRow label="Profile">
                        <TextInput
                          value={credentialForm().profile}
                          onChange={(value) =>
                            credentialForm.update((current) => ({ ...current, profile: value }))
                          }
                          disabled={saveCredPending()}
                          accessibilityLabel="Profile"
                          testID="credential-profile"
                          class="w-40"
                        />
                      </FieldRow>
                      <FieldRow label="Access key">
                        <TextInput
                          value={credentialForm().accessKeyId}
                          onChange={(value) =>
                            credentialForm.update((current) => ({
                              ...current,
                              accessKeyId: value,
                            }))
                          }
                          disabled={saveCredPending()}
                          accessibilityLabel="Access key"
                          testID="credential-access-key"
                        />
                      </FieldRow>
                      <FieldRow label="Secret key">
                        <MaskedInput
                          value={credentialForm().secretAccessKey}
                          onChange={(value) =>
                            credentialForm.update((current) => ({
                              ...current,
                              secretAccessKey: value,
                            }))
                          }
                          disabled={saveCredPending()}
                          accessibilityLabel="Secret key"
                          testID="credential-secret-key"
                        />
                      </FieldRow>
                      <FieldRow label="Session token">
                        <TextInput
                          value={credentialForm().sessionToken}
                          onChange={(value) =>
                            credentialForm.update((current) => ({
                              ...current,
                              sessionToken: value,
                            }))
                          }
                          disabled={saveCredPending()}
                          placeholder="optional"
                          accessibilityLabel="Session token"
                          testID="credential-session-token"
                        />
                      </FieldRow>
                    </View>
                    <View class="flex-row flex-wrap items-center gap-2">
                      <Button
                        size="sm"
                        variant="primary"
                        disabled={
                          saveCredPending() ||
                          !credentialForm().accessKeyId.trim() ||
                          !credentialForm().secretAccessKey.trim()
                        }
                        busy={saveCredPending()}
                        onPress={() => {
                          void saveCredentials();
                        }}
                        testID="credentials-save"
                      >
                        <Text class="text-[13px] font-medium">
                          {saveCredPending() ? "Saving…" : "Save credentials"}
                        </Text>
                      </Button>
                      <Button
                        size="sm"
                        variant="danger-outline"
                        disabled={deleteCredPending() || credentials()?.configured !== true}
                        onPress={() => {
                          void deleteCredentials();
                        }}
                        testID="credentials-delete"
                      >
                        <Icon name="Trash2" size={13} tone="danger" />
                        <Text class="text-[13px] font-medium">Remove</Text>
                      </Button>
                      <Text class="font-mono text-[11px] text-muted">
                        {credentialStatus()}
                      </Text>
                    </View>
                  </View>
                </View>

                {/* Capture & sync */}
                <View
                  class={SECTION_CLASS}
                  onLayout={({ bounds }) => recordSectionOffset("capture", bounds.origin.y)}
                >
                  <View class="gap-1">
                    <SectionHeading icon="Terminal" title="Capture & sync" />
                    <View class="mt-2">
                      <FieldRow
                        label="Terminal capture"
                        help="Routes shell sessions through the pty proxy so commands are recorded. Restart the shell after changing."
                      >
                        <CheckRow
                          checked={form().ptyProxy.enabled}
                          onChange={(checked) =>
                            updateForm((current) => ({
                              ...current,
                              ptyProxy: { enabled: checked },
                            }))
                          }
                          label="Terminal capture"
                          text={form().ptyProxy.enabled ? "Enabled" : "Disabled"}
                          testID="settings-capture"
                        />
                      </FieldRow>
                      <FieldRow
                        label="Max age"
                        help="Seconds a source sync stays fresh, so rapid successive searches skip re-scanning."
                      >
                        <TextInput
                          value={maxAgeText()}
                          onChange={(value) => setNumberText("maxAge", value)}
                          accessibilityLabel="Max age"
                          testID="settings-max-age"
                          class="w-28"
                        />
                      </FieldRow>
                    </View>
                  </View>
                </View>

                {/* Editor & hotkey */}
                <View
                  class={SECTION_CLASS}
                  onLayout={({ bounds }) => recordSectionOffset("editor", bounds.origin.y)}
                >
                  <View class="gap-1">
                    <SectionHeading icon="Keyboard" title="Editor & hotkey" />
                    <View class="mt-2">
                      <FieldRow
                        label="Editor"
                        help="Editor command used when opening files; leave blank to auto-detect."
                      >
                        <TextInput
                          value={form().editor.command}
                          onChange={(value) =>
                            updateForm((current) => ({
                              ...current,
                              editor: { command: value },
                            }))
                          }
                          placeholder="auto-detect"
                          accessibilityLabel="Editor"
                          testID="settings-editor"
                        />
                      </FieldRow>
                      <FieldRow label="Hotkey">
                        <TextInput
                          value={form().hotkey.chord}
                          onChange={(value) =>
                            updateForm((current) => ({
                              ...current,
                              hotkey: { chord: value },
                            }))
                          }
                          accessibilityLabel="Hotkey"
                          testID="settings-hotkey"
                          class="w-48"
                        />
                      </FieldRow>
                      <FieldRow label="TUI theme">
                        <Select
                          value={form().theme.mode}
                          options={THEME_OPTIONS}
                          onChange={(value) => {
                            const mode: AppConfig["theme"]["mode"] =
                              value === "dark" || value === "light" ? value : "auto";
                            updateForm((current) => ({ ...current, theme: { mode } }));
                          }}
                          accessibilityLabel="TUI theme"
                          testID="settings-theme"
                          class="w-32"
                        />
                      </FieldRow>
                    </View>
                  </View>
                </View>

                {/* MCP & embedding */}
                <View
                  class={SECTION_CLASS}
                  onLayout={({ bounds }) => recordSectionOffset("mcp", bounds.origin.y)}
                >
                  <View class="gap-1">
                    <SectionHeading icon="Cpu" title="MCP & embedding" />
                    <View class="mt-2">
                      <FieldRow
                        label="MCP idle"
                        help="Seconds without activity before the MCP server exits."
                      >
                        <TextInput
                          value={mcpIdleText()}
                          onChange={(value) => setNumberText("mcpIdle", value)}
                          accessibilityLabel="MCP idle"
                          testID="settings-mcp-idle"
                          class="w-28"
                        />
                      </FieldRow>
                      <FieldRow label="Endpoint">
                        <TextInput
                          value={form().embedding.endpoint}
                          onChange={(value) =>
                            updateForm((current) => ({
                              ...current,
                              embedding: { ...current.embedding, endpoint: value },
                            }))
                          }
                          placeholder="OpenAI-compatible /embeddings endpoint"
                          accessibilityLabel="Endpoint"
                          testID="settings-embedding-endpoint"
                        />
                      </FieldRow>
                      <FieldRow label="Model">
                        <TextInput
                          value={form().embedding.model}
                          onChange={(value) =>
                            updateForm((current) => ({
                              ...current,
                              embedding: { ...current.embedding, model: value },
                            }))
                          }
                          accessibilityLabel="Model"
                          testID="settings-embedding-model"
                        />
                      </FieldRow>
                      <FieldRow
                        label="Key env"
                        help="Environment variable that holds the embeddings API key."
                      >
                        <TextInput
                          value={form().embedding.apiKeyEnv}
                          onChange={(value) =>
                            updateForm((current) => ({
                              ...current,
                              embedding: { ...current.embedding, apiKeyEnv: value },
                            }))
                          }
                          accessibilityLabel="Key env"
                          testID="settings-embedding-key-env"
                        />
                      </FieldRow>
                      <FieldRow label="Batch">
                        <TextInput
                          value={batchSizeText()}
                          onChange={(value) => setNumberText("batch", value)}
                          accessibilityLabel="Batch"
                          testID="settings-embedding-batch"
                          class="w-28"
                        />
                      </FieldRow>
                    </View>
                  </View>
                </View>

                {/* Local archive */}
                <View
                  class={SECTION_CLASS}
                  onLayout={({ bounds }) => recordSectionOffset("diagnostics", bounds.origin.y)}
                >
                  <View class="gap-3">
                    <SectionHeading
                      icon="Database"
                      title="Local archive"
                      meta={system() ? formatBytes(system()?.archiveBytes ?? 0) : undefined}
                    />
                    <If
                      when={system.loading() && system() === undefined}
                      else={
                        <View>
                          <DetailRow label="Archive" value={system()?.archiveDb ?? "—"} />
                          <DetailRow label="Home" value={system()?.home ?? "—"} />
                          <DetailRow
                            label="Size"
                            value={
                              system() ? formatBytes(system()?.archiveBytes ?? 0) : "—"
                            }
                          />
                          <DetailRow
                            label="Records"
                            value={system() ? String(system()?.stats.records ?? 0) : "—"}
                          />
                          <DetailRow
                            label="Workspaces"
                            value={system() ? String(system()?.stats.workspaces ?? 0) : "—"}
                          />
                          <DetailRow
                            label="Reclaimable"
                            value={
                              storage()
                                ? formatBytes(storage()?.storage.reclaimable_bytes ?? 0)
                                : "—"
                            }
                          />
                        </View>
                      }
                    >
                      <LoadingRows />
                    </If>
                    <View class="flex-row flex-wrap items-center gap-2">
                      <Button
                        size="sm"
                        variant="outline"
                        disabled={storagePending()}
                        onPress={() => confirmAction.set("vacuum")}
                        testID="storage-vacuum"
                      >
                        <Text class="text-[13px] font-medium">Vacuum archive</Text>
                      </Button>
                      <Button
                        size="sm"
                        variant="outline"
                        disabled={storagePending()}
                        onPress={() => confirmAction.set("prune-cache")}
                        testID="storage-prune"
                      >
                        <Icon name="Trash2" size={13} tone="ink" />
                        <Text class="text-[13px] font-medium">Prune caches</Text>
                      </Button>
                    </View>
                    <View class="border-t border-rule/70 pt-4">
                      <View class="flex-row items-center justify-between gap-2 pb-2">
                        <Text class="text-[13px] font-semibold text-ink">
                          Offloaded sessions
                        </Text>
                        <Text class="font-mono text-[11px] tabular-nums text-muted">
                          {offloaded().length}
                        </Text>
                      </View>
                      <If
                        when={storage.loading() && storage() === undefined}
                        else={
                          <If
                            when={storage.error() !== undefined}
                            else={
                              <If
                                when={offloaded().length === 0}
                                else={
                                  <View class="border-t border-rule/70">
                                    <Each
                                      of={offloaded()}
                                      key={(session) => offloadedRowId(session)}
                                    >
                                      {(session) => (
                                        <View class="flex-row items-center gap-3 border-b border-rule/70 py-2.5 last:border-b-0">
                                          <View class="min-w-0 flex-1">
                                            <Text class="truncate text-[13px] font-medium text-ink">
                                              {session().title || "Untitled session"}
                                            </Text>
                                            <Text class="mt-0.5 truncate font-mono text-[11px] text-muted">
                                              {offloadedRowId(session())}
                                            </Text>
                                          </View>
                                          <Text class="shrink-0 font-mono text-[11px] tabular-nums text-muted">
                                            {formatBytes(session().size_bytes)}
                                          </Text>
                                          <Button
                                            size="sm"
                                            variant="outline"
                                            disabled={restorePending() !== null}
                                            onPress={() => {
                                              void restoreOffloaded(session());
                                            }}
                                          >
                                            <Text class="text-[13px] font-medium">
                                              {restorePending() === offloadedRowId(session())
                                                ? "Restoring…"
                                                : "Restore"}
                                            </Text>
                                          </Button>
                                        </View>
                                      )}
                                    </Each>
                                  </View>
                                }
                              >
                                <Text class="text-[12px] leading-5 text-muted">
                                  No sessions are offloaded. Sessions removed from the local archive while their cloud copy stays appear here.
                                </Text>
                              </If>
                            }
                          >
                            <View class="flex-row items-center justify-between gap-3">
                              <Text class="min-w-0 text-[12px] leading-5 text-danger">
                                Could not load offloaded sessions.
                              </Text>
                              <Button size="sm" variant="outline" onPress={storage.refetch}>
                                <Text class="text-[13px] font-medium">Retry</Text>
                              </Button>
                            </View>
                          </If>
                        }
                      >
                        <LoadingRows />
                      </If>
                    </View>
                  </View>
                </View>
              </View>
            </View>
          </View>
        </View>
      </Scroll>

      <ConfirmDialog
        open={confirmAction() !== null}
        onOpenChange={(open) => {
          if (!open && storagePending()) return;
          if (!open) confirmAction.set(null);
        }}
        title={confirmCopy().title}
        description={confirmCopy().description}
        confirmLabel={confirmCopy().confirmLabel}
        pendingLabel="Working…"
        destructive={confirmCopy().destructive}
        pending={storagePending()}
        onConfirm={() => {
          const action = confirmAction();
          if (action) void runStorageAction(action);
        }}
      />
    </>
  );
}
