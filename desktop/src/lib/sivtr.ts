import { daemonRequest } from "./daemon";

export type CloudStatus = {
  remote: string | null;
  generation: number;
  threads: number;
  tombstones: number;
  deviceId: string | null;
};

type RawCloudStatus = {
  remote?: string | null;
  generation?: number;
  threads?: number;
  tombstones?: number;
  device_id?: string | null;
};

export async function getCloudStatus(): Promise<CloudStatus | null> {
  const raw = await daemonRequest<RawCloudStatus | null>({
    CloudStatus: { remote: null, key_file: null },
  });
  if (!raw) return null;
  return {
    remote: raw.remote ?? null,
    generation: raw.generation ?? 0,
    threads: raw.threads ?? 0,
    tombstones: raw.tombstones ?? 0,
    deviceId: raw.device_id ?? null,
  };
}

export function getSystemInfo<T>(): Promise<T> {
  return daemonRequest<T>("SystemInfo");
}

export function storageStatus() {
  return daemonRequest<Record<string, unknown>>("StorageStatus");
}

export async function storageAction(action: "vacuum" | "prune-cache") {
  return daemonRequest<Record<string, unknown>>({
    StorageAction: {
      action,
      dry_run: false,
      include_bm25: action === "prune-cache",
      apply: action === "prune-cache",
    },
  });
}

export async function credentialStatus(profile = "default") {
  return daemonRequest<{ profile: string; configured: boolean }>({
    CredentialsStatus: { profile },
  });
}

export async function saveCloudCredentials(
  profile: string,
  accessKeyId: string,
  secretAccessKey: string,
  sessionToken?: string,
) {
  return daemonRequest<{ profile: string; configured: boolean }>({
    CredentialsSet: {
      profile,
      access_key_id: accessKeyId,
      secret_access_key: secretAccessKey,
      session_token: sessionToken?.trim() || null,
    },
  });
}

export async function deleteCloudCredentials(profile = "default") {
  return daemonRequest<{ profile: string; configured: boolean }>({
    CredentialsDelete: { profile },
  });
}
