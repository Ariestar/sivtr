"use client";

import { useCallback, useEffect, useState } from "react";
import { Cloud, RefreshCw } from "lucide-react";
import { Button } from "@/components/ui/button";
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
    <div className="space-y-3">
      <section className="border border-rule bg-card">
        <div className="flex min-h-10 flex-wrap items-center gap-2 border-b border-rule px-3 py-1.5">
          <Cloud className="h-3.5 w-3.5 text-muted" />
          <h2 className="text-xs font-semibold">Cloud drive</h2>
          <CloudChip tone={configured === false ? "warn" : configured ? "verified" : "muted"}>
            {configured === false ? "Not configured" : configured ? "Configured" : "Checking"}
          </CloudChip>
          {configured && remote ? (
            <code className="min-w-0 break-all font-mono text-[10px] text-muted">{remote}</code>
          ) : null}
          <Button size="sm" variant="ghost" className="ml-auto" onClick={refreshAll}>
            <RefreshCw className="h-3 w-3" /> Refresh cloud panels
          </Button>
        </div>
        <div className="space-y-1.5 p-3">
          <p className="text-[11px] text-muted">
            Studio Cloud draft {revisionLabel(draftRevision)} · source{" "}
            <code className="break-all font-mono text-[10px]">{source || "—"}</code>. Uploads, pulls, version
            restores, policy changes, and organization sync writes each require an explicit confirmation and are
            checked against the exact preview and expected head.
          </p>
          {configured === false && !error ? (
            <p role="status" className="border border-warn/50 bg-warn/5 px-2 py-1.5 text-[10px] text-warn">
              Cloud sync is not configured on this device. Nothing can be uploaded, pulled, or synchronized until{" "}
              <code className="font-mono">cloud.toml</code> is configured (run <code className="font-mono">sivtr sync init</code>).
              No action below reports a fake success.
            </p>
          ) : null}
          <CloudError message={error} />
        </div>
      </section>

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
