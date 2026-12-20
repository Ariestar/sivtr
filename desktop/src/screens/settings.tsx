import type { JSX, ScrollRef } from "nsh";
import { computed, resource, Scroll, signal, Text, untracked, View } from "nsh";
import {
  cloudStatus,
  requestThreadRefresh,
  threadRefreshVersion,
} from "../app/thread-state";
import { currentSpaceId, navigate } from "../app/router";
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
  s3Target,
  type ConfirmAction,
  type CredentialForm,
  type SettingsSectionKey,
  type StorageInfo,
  type SystemInfo,
} from "../console/settings-model";
import { defaultAppConfig, readAppConfig, writeAppConfig, type AppConfig } from "../lib/app-config";
import {
  applyCloudSetup,
  credentialStatus as fetchCredentialStatus,
  deleteCloudCredentials,
  generateCloudLibraryKey,
  getCloudSetupStatus,
  getCloudStatus,
  getSystemInfo,
  importCloudLibraryKey,
  saveCloudCredentials,
  storageAction,
  storageStatus,
  testCloudConnection,
} from "../lib/sivtr";
import { threadCall } from "../lib/thread";
import { cn, formatBytes } from "../lib/utils";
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
    const data = { config: await readAppConfig() };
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
    () => `settings-system:${threadRefreshVersion()}`,
    async () => getSystemInfo<SystemInfo>(),
  );
  const storage = resource(
    () => `settings-storage:${threadRefreshVersion()}`,
    async () => (await storageStatus()) as unknown as StorageInfo,
  );
  const cloud = resource(
    () => `settings-cloud:${threadRefreshVersion()}`,
    async () => {
      const current = await getCloudStatus();
      cloudStatus.set(current);
      return { cloudStatus: current };
    },
  );

  type CloudForm = {
    remote: string;
    credentialProfile: string;
    s3Region: string;
    s3Endpoint: string;
    includeAttachments: boolean;
  };
  const cloudForm = signal<CloudForm>({
    remote: "",
    credentialProfile: "",
    s3Region: "",
    s3Endpoint: "",
    includeAttachments: true,
  });
  const cloudFormTouched = signal(false);
  const cloudImportPath = signal("");
  const cloudAction = signal<"apply" | "test" | "generate" | "import" | null>(null);
  const cloudSetup = resource(
    () => `settings-cloud-setup:${threadRefreshVersion()}`,
    async () => {
      const data = await getCloudSetupStatus();
      if (!untracked(() => cloudFormTouched())) {
        cloudForm.set({
          remote: data.remote ?? "",
          credentialProfile: data.credential_profile ?? "",
          s3Region: data.s3_region ?? "",
          s3Endpoint: data.s3_endpoint ?? "",
          includeAttachments: data.include_attachments,
        });
      }
      return data;
    },
  );

  const credentialForm = signal<CredentialForm>({ ...DEFAULT_CREDENTIAL_FORM });
  const selectedProfile = computed(() => credentialProfileOrDefault(credentialForm().profile));
  const credentials = resource(selectedProfile, async (profile) =>
    fetchCredentialStatus(profile),
  );
  const effectiveProfile = computed(
    () => cloudSetup()?.credential_profile ?? system()?.cloudSettings.credentialProfile ?? null,
  );
  const effectiveCredentials = resource(
    () => effectiveProfile(),
    async (profile) => fetchCredentialStatus(profile ?? "default"),
  );

  // --- Derived state --------------------------------------------------------
  const status = computed(() => cloud()?.cloudStatus ?? null);
  const remote = computed(() => cloudSetup()?.remote ?? status()?.remote ?? "");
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
      const savedConfig = await writeAppConfig(submitted);
      saved.set(savedConfig);
      if (configsEqual(form(), submitted)) applyConfigToForm(savedConfig);
      config.mutate({ config: savedConfig });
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
      await threadCall({ op: "thread_sync", direction: "both" });
      toast.success("Sync complete");
      requestThreadRefresh();
    } catch (error) {
      toast.error(errorTextOr(error, "Sync failed"));
    } finally {
      syncPending.set(false);
    }
  }

  function updateCloudForm(updater: (current: CloudForm) => CloudForm) {
    cloudFormTouched.set(true);
    cloudForm.update(updater);
  }

  async function applyCloudForm() {
    if (cloudAction()) return;
    const input = cloudForm();
    if (!input.remote.trim()) {
      toast.info("Enter a cloud remote (file://path or s3://bucket/prefix)");
      return;
    }
    cloudAction.set("apply");
    try {
      const generatesKey = cloudSetup()?.key_configured !== true;
      const result = await applyCloudSetup({
        remote: input.remote,
        credentialProfile: input.credentialProfile,
        s3Region: input.s3Region,
        s3Endpoint: input.s3Endpoint,
        includeAttachments: input.includeAttachments,
        generateKeyIfMissing: generatesKey,
      });
      cloudFormTouched.set(false);
      toast.success(
        generatesKey
          ? `Cloud initialized · library key generated (${result.key_fingerprint ?? ""})`
          : "Cloud connection saved",
      );
      requestThreadRefresh();
      cloudSetup.refetch();
      cloud.refetch();
      system.refetch();
    } catch (error) {
      toast.error(errorTextOr(error, "Could not save cloud setup"));
    } finally {
      cloudAction.set(null);
    }
  }

  async function testCloudForm() {
    if (cloudAction()) return;
    const input = cloudForm();
    if (!input.remote.trim()) {
      toast.info("Enter a cloud remote first");
      return;
    }
    cloudAction.set("test");
    try {
      const probe = await testCloudConnection({
        remote: input.remote,
        credentialProfile: input.credentialProfile,
        s3Region: input.s3Region,
        s3Endpoint: input.s3Endpoint,
      });
      toast.success(
        `Connection OK · ${probe.objects} object(s), ${formatBytes(probe.stored_bytes)}`,
      );
    } catch (error) {
      toast.error(errorTextOr(error, "Cloud connection failed"));
    } finally {
      cloudAction.set(null);
    }
  }

  async function generateLibraryKey() {
    if (cloudAction()) return;
    cloudAction.set("generate");
    try {
      const result = await generateCloudLibraryKey();
      toast.success(`Library key generated · ${result.key_fingerprint ?? ""}`);
      requestThreadRefresh();
      cloudSetup.refetch();
    } catch (error) {
      toast.error(errorTextOr(error, "Could not generate library key"));
    } finally {
      cloudAction.set(null);
    }
  }

  async function importLibraryKey() {
    if (cloudAction()) return;
    const path = cloudImportPath().trim();
    if (!path) {
      toast.info("Enter the path to a 32-byte library key file");
      return;
    }
    cloudAction.set("import");
    try {
      const result = await importCloudLibraryKey(path);
      cloudImportPath.set("");
      toast.success(`Library key imported · ${result.key_fingerprint ?? ""}`);
      requestThreadRefresh();
      cloudSetup.refetch();
    } catch (error) {
      toast.error(errorTextOr(error, "Could not import library key"));
    } finally {
      cloudAction.set(null);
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
      await saveCloudCredentials(
        submitted.profile,
        submitted.accessKeyId,
        submitted.secretAccessKey,
        submitted.sessionToken,
      );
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
      await deleteCloudCredentials(credentialForm().profile);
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
      await storageAction(action);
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
          <View class="grid grid-cols-1 lg:grid-cols-[minmax(0,1fr)_200px]">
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
                {/* Cloud & sync */}
                <View
                  class={SECTION_CLASS}
                  onLayout={({ bounds }) => recordSectionOffset("cloud", bounds.origin.y)}
                >
                  <View class="gap-4">
                    <SectionHeading icon="Cloud" title="Cloud & sync" />
                    <View>
                      <DetailRow label="Remote" value={remoteValue()} />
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
                      <DetailRow
                        label="Generation"
                        value={status() ? `#${status()?.generation}` : "—"}
                      />
                      <DetailRow
                        label="Device"
                        value={cloudSetup()?.device_id ?? status()?.deviceId ?? "—"}
                      />
                      <DetailRow
                        label="Config"
                        value={cloudSetup()?.config_path ?? system()?.cloudConfigPath ?? "—"}
                      />
                      <DetailRow label="Credentials" value={credentialSource()} />
                    </View>
                    <View class="gap-1">
                      <Text class="text-[12px] font-semibold text-ink">Connection</Text>
                      <FieldRow label="Remote" help="file://path or s3://bucket/prefix">
                        <TextInput
                          value={cloudForm().remote}
                          onChange={(value) =>
                            updateCloudForm((current) => ({ ...current, remote: value }))
                          }
                          placeholder="s3://bucket/prefix or file:///path"
                          accessibilityLabel="Cloud remote"
                          testID="cloud-remote"
                        />
                      </FieldRow>
                      <FieldRow
                        label="Credential profile"
                        help="OS keychain profile for S3 credentials; leave blank to use the environment."
                      >
                        <TextInput
                          value={cloudForm().credentialProfile}
                          onChange={(value) =>
                            updateCloudForm((current) => ({
                              ...current,
                              credentialProfile: value,
                            }))
                          }
                          placeholder="default"
                          accessibilityLabel="Credential profile"
                          testID="cloud-credential-profile"
                          class="w-48"
                        />
                      </FieldRow>
                      <FieldRow label="S3 region" help="S3-compatible remotes only.">
                        <TextInput
                          value={cloudForm().s3Region}
                          onChange={(value) =>
                            updateCloudForm((current) => ({ ...current, s3Region: value }))
                          }
                          placeholder="auto"
                          accessibilityLabel="S3 region"
                          testID="cloud-s3-region"
                          class="w-48"
                        />
                      </FieldRow>
                      <FieldRow label="S3 endpoint" help="S3-compatible remotes only.">
                        <TextInput
                          value={cloudForm().s3Endpoint}
                          onChange={(value) =>
                            updateCloudForm((current) => ({ ...current, s3Endpoint: value }))
                          }
                          placeholder="AWS default"
                          accessibilityLabel="S3 endpoint"
                          testID="cloud-s3-endpoint"
                        />
                      </FieldRow>
                      <FieldRow
                        label="Attachments"
                        help="Include image and attachment payloads in the encrypted cloud copy and device snapshots."
                      >
                        <CheckRow
                          checked={cloudForm().includeAttachments}
                          onChange={(checked) =>
                            updateCloudForm((current) => ({
                              ...current,
                              includeAttachments: checked,
                            }))
                          }
                          label="Include attachments"
                          text={cloudForm().includeAttachments ? "Enabled" : "Disabled"}
                          testID="cloud-include-attachments"
                        />
                      </FieldRow>
                    </View>
                    <View class="flex-row flex-wrap gap-2">
                      <Button
                        size="sm"
                        variant="primary"
                        disabled={cloudAction() !== null}
                        busy={cloudAction() === "apply"}
                        onPress={() => {
                          void applyCloudForm();
                        }}
                        testID="cloud-apply"
                      >
                        <Text class="text-[13px] font-medium">
                          {cloudAction() === "apply" ? "Saving…" : "Save & connect"}
                        </Text>
                      </Button>
                      <Button
                        size="sm"
                        variant="outline"
                        disabled={cloudAction() !== null}
                        busy={cloudAction() === "test"}
                        onPress={() => {
                          void testCloudForm();
                        }}
                        testID="cloud-test"
                      >
                        <Text class="text-[13px] font-medium">Test connection</Text>
                      </Button>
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
                        onPress={() =>
                          navigate({ name: "space", spaceId: currentSpaceId(), view: "replica" })
                        }
                      >
                        <Text class="text-[13px] font-medium">Open replica</Text>
                      </Button>
                    </View>

                    <View class="gap-1">
                      <Text class="text-[12px] font-semibold text-ink">Library key</Text>
                      <View>
                        <DetailRow
                          label="Key"
                          value={
                            cloudSetup()?.key_configured
                              ? `configured · ${cloudSetup()?.key_fingerprint ?? ""}`
                              : "not configured"
                          }
                        />
                        <DetailRow
                          label="Key file"
                          value={cloudSetup()?.key_file ?? "—"}
                        />
                      </View>
                      <Text class="text-[12px] leading-5 text-muted">
                        Generate a key on this device, or import an existing 32-byte key file to
                        share the same encrypted library across devices. Key bytes never return to
                        this page.
                      </Text>
                      <View class="flex-row flex-wrap items-center gap-2">
                        <Button
                          size="sm"
                          variant="outline"
                          disabled={cloudAction() !== null || cloudSetup()?.key_configured === true}
                          busy={cloudAction() === "generate"}
                          onPress={() => {
                            void generateLibraryKey();
                          }}
                          testID="cloud-key-generate"
                        >
                          <Text class="text-[13px] font-medium">Generate key</Text>
                        </Button>
                        <TextInput
                          value={cloudImportPath()}
                          onChange={cloudImportPath.set}
                          placeholder="path to existing key file"
                          accessibilityLabel="Library key file path"
                          testID="cloud-key-import-path"
                          class="min-w-0 flex-1"
                        />
                        <Button
                          size="sm"
                          variant="outline"
                          disabled={
                            cloudAction() !== null ||
                            cloudSetup()?.key_configured === true ||
                            !cloudImportPath().trim()
                          }
                          busy={cloudAction() === "import"}
                          onPress={() => {
                            void importLibraryKey();
                          }}
                          testID="cloud-key-import"
                        >
                          <Text class="text-[13px] font-medium">Import key</Text>
                        </Button>
                      </View>
                    </View>
                  </View>
                </View>

                {/* S3 credentials */}
                <View class={SECTION_CLASS}>
                  <View class="gap-3">
                    <SectionHeading icon="KeyRound" title="S3 credentials" />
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
                  </View>
                </View>
              </View>
            </View>
            <View class="border-t border-rule bg-surface/50 lg:border-l lg:border-t-0">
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
