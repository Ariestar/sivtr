import { readFileSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { webTokenCss } from "../lib/design-tokens";

const target = fileURLToPath(new URL("../app/tokens.generated.css", import.meta.url));
const expected = `/* Generated from lib/design-tokens.json by scripts/sync-design-tokens.ts. */\n${webTokenCss()}`;

if (process.argv.includes("--check")) {
  const current = readFileSync(target, "utf8");
  if (current !== expected) {
    console.error("tokens.generated.css is stale; run `bun scripts/sync-design-tokens.ts`");
    process.exit(1);
  }
} else {
  writeFileSync(target, expected);
}
