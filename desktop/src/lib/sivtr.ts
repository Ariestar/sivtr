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

export type CloudSetupStatus = {
  configured: boolean;
  remote: string | null;
  key_file: string;
  key_configured: boolean;
  key_fingerprint: string | null;
  credential_profile: string | null;
  s3_region: string | null;
  s3_endpoint: string | null;
  include_attachments: boolean;
  device_id: string;
  config_path: string;
};

export type CloudProbe = {
  objects: number;
  stored_bytes: number;
  write_ok: boolean;
  read_ok: boolean;
  delete_ok: boolean;
};

export function getCloudSetupStatus(): Promise<CloudSetupStatus> {
  return daemonRequest<CloudSetupStatus>("CloudSetupStatus");
}

export function applyCloudSetup(input: {
  remote: string;
  credentialProfile?: string;
  s3Region?: string;
  s3Endpoint?: string;
  includeAttachments: boolean;
  generateKeyIfMissing: boolean;
}): Promise<CloudSetupStatus> {
  return daemonRequest<CloudSetupStatus>({
    CloudSetupApply: {
      remote: input.remote,
      credential_profile: input.credentialProfile?.trim() || null,
      s3_region: input.s3Region?.trim() || null,
      s3_endpoint: input.s3Endpoint?.trim() || null,
      include_attachments: input.includeAttachments,
      generate_key_if_missing: input.generateKeyIfMissing,
    },
  });
}

export function testCloudConnection(input: {
  remote: string;
  credentialProfile?: string;
  s3Region?: string;
  s3Endpoint?: string;
}): Promise<CloudProbe> {
  return daemonRequest<CloudProbe>({
    CloudTest: {
      remote: input.remote,
      credential_profile: input.credentialProfile?.trim() || null,
      s3_region: input.s3Region?.trim() || null,
      s3_endpoint: input.s3Endpoint?.trim() || null,
    },
  });
}

export function generateCloudLibraryKey(): Promise<CloudSetupStatus> {
  return daemonRequest<CloudSetupStatus>("CloudKeyGenerate");
}

export function importCloudLibraryKey(path: string): Promise<CloudSetupStatus> {
  return daemonRequest<CloudSetupStatus>({ CloudKeyImport: { path } });
}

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
