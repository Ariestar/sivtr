import { execFile } from "node:child_process";
import { existsSync } from "node:fs";
import { join, resolve } from "node:path";
import { promisify } from "node:util";

const execFileAsync = promisify(execFile);

export function cliBinary() {
  if (process.env.SIVTR_BIN) return process.env.SIVTR_BIN;
  const root = resolve(process.cwd(), "..");
  const binary = process.platform === "win32" ? "sivtr.exe" : "sivtr";
  const local = join(root, "target", "debug", binary);
  return existsSync(local) ? local : binary;
}

export async function runSivtr(args: string[]) {
  try {
    const { stdout } = await execFileAsync(cliBinary(), args, {
      cwd: resolve(process.cwd(), ".."),
      maxBuffer: 32 * 1024 * 1024,
      timeout: 180_000,
    });
    return stdout;
  } catch (error) {
    const failure = error as Error & { stderr?: string };
    throw new Error(failure.stderr?.trim() || failure.message);
  }
}

export function parseJson<T>(text: string): T {
  const start = text.search(/[{[]/);
  if (start < 0) throw new Error("sivtr returned no JSON payload");
  return JSON.parse(text.slice(start)) as T;
}
