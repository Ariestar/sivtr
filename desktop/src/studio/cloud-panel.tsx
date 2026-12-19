import { resource, signal, Text, View } from "nsh";
import { revisionLabel, studioCloudApi, type DriveStatusReport } from "../lib/studio-cloud";
import { Button } from "../ui/button";
import { Icon } from "../ui/icon";
import { Panel, PanelHeader } from "../ui/panel";
import { StudioCloudDrive } from "./cloud/drive";
import { StudioCloudFrozen } from "./cloud/frozen";
import { StudioCloudOrg } from "./cloud/org";
import {
  CloudBanner,
  CloudChip,
  CloudError,
  cloudErrorMessage,
} from "./cloud/ui";

export function StudioCloudPanel(props: { source: string; draftRevision: string }) {
  const configured = signal<boolean | null>(null);
  const remote = signal<string | null>(null);
  const error = signal<string | null>(null);
  const refreshToken = signal(0);

  async function loadConfig() {
    try {
      const status = await studioCloudApi<DriveStatusReport>({ op: "drive_status" });
      configured.set(status.cloud.configured === true);
      remote.set(status.cloud.remote ?? null);
      error.set(null);
    } catch (cause) {
      configured.set(false);
      remote.set(null);
      error.set(cloudErrorMessage(cause, "Could not check the cloud configuration"));
    }
  }

  resource(
    () => refreshToken(),
    async () => {
      await loadConfig();
      return true;
    },
  );

  function refreshAll() {
    refreshToken.update((value) => value + 1);
  }

  return (
    <View class="gap-4" testID="studio-cloud-panel">
      <Panel testID="studio-cloud-header">
        <PanelHeader
          icon="Cloud"
          title="Cloud drive"
          actions={
            <View class="flex-row items-center gap-2">
              <CloudChip
                tone={configured() === false ? "warn" : configured() ? "verified" : "muted"}
                label={
                  configured() === false
                    ? "Not configured"
                    : configured()
                      ? "Configured"
                      : "Checking"
                }
              />
              <Button size="sm" variant="ghost" class="h-7" onPress={refreshAll}>
                <Icon name="RefreshCw" size={12} tone="ink" />
                <Text class="text-xs font-medium">Refresh cloud panels</Text>
              </Button>
            </View>
          }
        />
        <View class="gap-2.5 p-4">
          <Text class="text-xs leading-5 text-muted">
            {`Studio Cloud draft ${revisionLabel(props.draftRevision)} · source `}
            <Text class="font-mono text-[11px]">{props.source || "—"}</Text>
            {". Uploads, pulls, version restores, policy changes, and organization sync writes each require an explicit confirmation and are checked against the exact preview and expected head."}
          </Text>
          <If when={configured() === true ? remote() : null}>
            {(value) => (
              <Text class="min-w-0 font-mono text-[11px] text-muted">{value()}</Text>
            )}
          </If>
          <If when={configured() === false && !error()}>
            <CloudBanner tone="warn" role="status">
              {"Cloud sync is not configured on this device. Nothing can be uploaded, pulled, or synchronized until "}
              <Text class="font-mono">cloud.toml</Text>
              {" is configured (run "}
              <Text class="font-mono">sivtr sync init</Text>
              {"). No action below reports a fake success."}
            </CloudBanner>
          </If>
          <CloudError message={error()} />
        </View>
      </Panel>

      <StudioCloudFrozen
        draftRevision={props.draftRevision}
        configured={configured()}
        refreshToken={refreshToken()}
        onChanged={() => void loadConfig()}
      />

      <StudioCloudDrive
        source={props.source}
        configured={configured()}
        refreshToken={refreshToken()}
        onChanged={() => void loadConfig()}
      />

      <StudioCloudOrg
        configured={configured()}
        refreshToken={refreshToken()}
        onChanged={() => void loadConfig()}
      />
    </View>
  );
}
