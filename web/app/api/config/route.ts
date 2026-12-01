import { NextResponse } from "next/server";
import { mutationRejection, readJsonObject } from "@/lib/api-request";
import { readAppConfig, writeAppConfig, type AppConfig } from "@/lib/app-config";

type JsonObject = Record<string, unknown>;

function object(value: unknown): JsonObject | null {
  return value !== null && typeof value === "object" && !Array.isArray(value) ? value as JsonObject : null;
}

function text(value: unknown, fallback: string) {
  return typeof value === "string" ? value : fallback;
}

function integer(value: unknown, fallback: number, minimum = 0) {
  const number = typeof value === "number" ? value : Number(value);
  if (!Number.isFinite(number)) return fallback;
  const integer = Math.floor(number);
  return Number.isSafeInteger(integer) && integer >= minimum ? integer : fallback;
}

function parseConfig(value: unknown): AppConfig | null {
  const root = object(value);
  if (!root) return null;
  const editor = object(root.editor);
  const sync = object(root.sync);
  const hotkey = object(root.hotkey);
  const theme = object(root.theme);
  const mcp = object(root.mcp);
  const embedding = object(root.embedding);
  const ptyProxy = object(root.ptyProxy);
  if (!editor || !sync || !hotkey || !theme || !mcp || !embedding || !ptyProxy) return null;
  const mode = text(theme.mode, "auto");
  if (!["auto", "dark", "light"].includes(mode)) return null;
  return {
    editor: { command: text(editor.command, "") },
    sync: { maxAgeSecs: integer(sync.maxAgeSecs, 15) },
    hotkey: { chord: text(hotkey.chord, "alt+y") },
    theme: { mode: mode as AppConfig["theme"]["mode"] },
    mcp: { idleExitSecs: integer(mcp.idleExitSecs, 60) },
    embedding: {
      endpoint: text(embedding.endpoint, ""),
      model: text(embedding.model, "text-embedding-3-small"),
      apiKeyEnv: text(embedding.apiKeyEnv, "OPENAI_API_KEY"),
      batchSize: integer(embedding.batchSize, 64, 1),
    },
    ptyProxy: { enabled: ptyProxy.enabled !== false },
  };
}

export async function GET() {
  try {
    return NextResponse.json({ config: await readAppConfig() });
  } catch (error) {
    return NextResponse.json({ error: (error as Error).message }, { status: 500 });
  }
}

export async function POST(request: Request) {
  const rejection = mutationRejection(request);
  if (rejection) return rejection;
  const body = await readJsonObject(request);
  const config = parseConfig(body?.config);
  if (!config) return NextResponse.json({ error: "Invalid configuration" }, { status: 400 });
  try {
    await writeAppConfig(config);
    return NextResponse.json({ config });
  } catch (error) {
    return NextResponse.json({ error: (error as Error).message }, { status: 500 });
  }
}
