import { NextResponse } from "next/server";
import { existsSync, readFileSync, statSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { getLibraryStats } from "@/lib/sivtr";

function fileSize(path: string) {
  try {
    return statSync(path).size;
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code === "ENOENT") return 0;
    throw error;
  }
}

export async function GET() {
  const home = process.env.SIVTR_HOME || join(homedir(), ".sivtr");
  const archiveDb = join(home, "cache", "archive.db");
  const archiveBytes = [archiveDb, `${archiveDb}-wal`, `${archiveDb}-shm`]
    .reduce((total, path) => total + fileSize(path), 0);
  const stats = await getLibraryStats();
  let cloudText = "";
  try {
    cloudText = readFileSync(join(home, "cloud.toml"), "utf8");
  } catch {
    // The cloud config is optional until the first sync init.
  }
  const setting = (key: string) =>
    new RegExp(`^\\s*${key}\\s*=\\s*"([^"]*)"`, "m").exec(cloudText)?.[1] ?? null;
  return NextResponse.json({
    home,
    archiveDb,
    archiveBytes,
    configPath: join(home, "config.toml"),
    cloudConfigPath: join(home, "cloud.toml"),
    hasConfig: existsSync(join(home, "config.toml")),
    hasCloud: existsSync(join(home, "cloud.toml")),
    s3: {
      region: setting("s3_region") ?? process.env.SIVTR_S3_REGION ?? process.env.AWS_REGION ?? null,
      endpoint: setting("s3_endpoint") ?? process.env.SIVTR_S3_ENDPOINT ?? process.env.AWS_ENDPOINT_URL ?? null,
      hasAccessKey: Boolean(process.env.AWS_ACCESS_KEY_ID),
      hasSecretKey: Boolean(process.env.AWS_SECRET_ACCESS_KEY),
      hasSessionToken: Boolean(process.env.AWS_SESSION_TOKEN),
    },
    cloudSettings: {
      credentialProfile: setting("credential_profile"),
      s3Region: setting("s3_region"),
      s3Endpoint: setting("s3_endpoint"),
    },
    stats,
  });
}
