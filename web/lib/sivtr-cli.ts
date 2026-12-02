import { existsSync } from "node:fs";
import { join, resolve } from "node:path";

export function cliBinary() {
  if (process.env.SIVTR_BIN) return process.env.SIVTR_BIN;
  const root = resolve(process.cwd(), "..");
  const binary = process.platform === "win32" ? "sivtr.exe" : "sivtr";
  const local = join(root, "target", "debug", binary);
  return existsSync(local) ? local : binary;
}
