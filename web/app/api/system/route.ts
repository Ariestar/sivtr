import { NextResponse } from "next/server";
import { existsSync, statSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { getLibraryStats } from "@/lib/sivtr";

export async function GET() {
  const home = process.env.SIVTR_HOME || join(homedir(), ".sivtr");
  const archiveDb = join(home, "cache", "archive.db");
  const archiveBytes = [archiveDb, `${archiveDb}-wal`, `${archiveDb}-shm`]
    .filter((path) => existsSync(path))
    .reduce((total, path) => total + statSync(path).size, 0);
  const stats = await getLibraryStats();
  return NextResponse.json({
    home,
    archiveDb,
    archiveBytes,
    configPath: join(home, "config.toml"),
    cloudConfigPath: join(home, "cloud.toml"),
    hasConfig: existsSync(join(home, "config.toml")),
    hasCloud: existsSync(join(home, "cloud.toml")),
    stats,
  });
}
