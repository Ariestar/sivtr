"use client";

import { useCallback, useEffect, useState } from "react";
import { Cloud, RefreshCw } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Panel, PanelHeader } from "@/components/ui/panel";
import {
  revisionLabel,
  studioCloudApi,
  type DriveStatusReport,
} from "@/lib/studio-cloud";
import {
  CloudChip,
  CloudError,
  cloudErrorMessage,
} from "@/components/studio/studio-cloud-ui";
import { StudioCloudFrozen } from "@/components/studio/studio-cloud-frozen";
import { StudioCloudDrive } from "@/components/studio/studio-cloud-drive";
import { StudioCloudOrg } from "@/components/studio/studio-cloud-org";

export type StudioCloudPanelProps = {
  source: string;
  draftRevision: string;
};

export function StudioCloudPanel({ source, draftRevision }: StudioCloudPanelProps) {
  const [configured, setConfigured] = useState<boolean | null>(null);
  const [remote, setRemote] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [refreshToken, setRefreshToken] = useState(0);

  const loadConfig = useCallback(async () => {
    try {
      const status = await studioCloudApi<DriveStatusReport>({ op: "drive_status" });
      setConfigured(status.cloud.configured === true);
      setRemote(status.cloud.remote ?? null);
      setError(null);
    } catch (cause) {
      setConfigured(false);
      setRemote(null);
      setError(cloudErrorMessage(cause, "Could not check the cloud configuration"));
    }
  }, []);

  useEffect(() => {
    void loadConfig();
  }, [loadConfig, refreshToken]);

  function refreshAll() {
    setRefreshToken((value) => value + 1);
  }

  return (
    <div className="space-y-4">
      <Panel>
        <PanelHeader
          icon={Cloud}
          title="Cloud drive"
          actions={
            <>
              <CloudChip tone={configured === false ? "warn" : configured ? "verified" : "muted"}>
                {configured === false ? "Not configured" : configured ? "Configured" : "Checking"}
              </CloudChip>
              <Button size="sm" variant="ghost" className="h-7" onClick={refreshAll}>
                <RefreshCw className="h-3 w-3" aria-hidden="true" /> Refresh cloud panels
              </Button>
            </>
          }
        />
        <div className="space-y-2.5 p-4">
          <p className="text-xs leading-5 text-muted">
            Studio Cloud draft {revisionLabel(draftRevision)} · source{" "}
            <code className="break-all font-mono text-[11px]">{source || "—"}</code>. Uploads, pulls, version restores,
            policy changes, and organization sync writes each require an explicit confirmation and are checked against
            the exact preview and expected head.
          </p>
          {configured && remote ? (
            <p className="min-w-0 break-all font-mono text-[11px] text-muted">{remote}</p>
          ) : null}
          {configured === false && !error ? (
            <p role="status" className="border-l-2 border-warn bg-warn/5 px-2.5 py-1.5 text-[11px] leading-5 text-warn">
              Cloud sync is not configured on this device. Nothing can be uploaded, pulled, or synchronized until{" "}
              <code className="font-mono">cloud.toml</code> is configured (run <code className="font-mono">sivtr sync init</code>).
              No action below reports a fake success.
            </p>
          ) : null}
          <CloudError message={error} />
        </div>
      </Panel>

      <StudioCloudFrozen
        draftRevision={draftRevision}
        configured={configured}
        refreshToken={refreshToken}
        onChanged={() => void loadConfig()}
      />

      <StudioCloudDrive
        source={source}
        configured={configured}
        refreshToken={refreshToken}
        onChanged={() => void loadConfig()}
      />

      <StudioCloudOrg
        configured={configured}
        refreshToken={refreshToken}
        onChanged={() => void loadConfig()}
      />
    </div>
  );
}
