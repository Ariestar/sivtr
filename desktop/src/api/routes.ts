import { jsonResponse } from "./http";
import { mutationRejection, profileField, readJsonObject, stringField } from "./api-request";
import { readAppConfig, writeAppConfig, type AppConfig } from "../lib/app-config";
import { daemonRequest } from "../lib/daemon";
import {
  credentialStatus,
  deleteCloudCredentials,
  getCloudStatus,
  saveCloudCredentials,
  storageAction,
  storageStatus,
} from "../lib/sivtr";

type JsonObject = Record<string, unknown>;

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function object(value: unknown): JsonObject | null {
  return value !== null && typeof value === "object" && !Array.isArray(value) ? value as JsonObject : null;
}

function text(value: unknown, fallback: string) {
  return typeof value === "string" ? value : fallback;
}

function integer(value: unknown, fallback: number, minimum = 0) {
  const number = typeof value === "number" ? value : Number(value);
  if (!Number.isFinite(number)) return fallback;
  const floored = Math.floor(number);
  return Number.isSafeInteger(floored) && floored >= minimum ? floored : fallback;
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

export async function handleCloudGet(): Promise<Response> {
  try {
    return jsonResponse({ cloudStatus: await getCloudStatus() });
  } catch (error) {
    return jsonResponse({ error: errorMessage(error) }, 500);
  }
}

export async function handleCredentialsGet(request: Request): Promise<Response> {
  const profile = new URL(request.url).searchParams.get("profile");
  const name = profile === null ? "default" : profile.trim();
  if (!name) return jsonResponse({ error: "A profile is required" }, 400);
  try {
    return jsonResponse(await credentialStatus(name));
  } catch (error) {
    return jsonResponse({ error: errorMessage(error) }, 500);
  }
}

export async function handleCredentialsPost(request: Request): Promise<Response> {
  const rejection = mutationRejection(request);
  if (rejection) return rejection;
  const body = await readJsonObject(request);
  const profile = profileField(body);
  const accessKeyId = stringField(body, "accessKeyId");
  const secretAccessKey = stringField(body, "secretAccessKey");
  const sessionToken = body?.sessionToken;
  if (!profile || !accessKeyId || !secretAccessKey
    || (sessionToken !== undefined && typeof sessionToken !== "string")) {
    return jsonResponse({ error: "profile, accessKeyId and secretAccessKey are required" }, 400);
  }
  try {
    return jsonResponse(await saveCloudCredentials(profile, accessKeyId, secretAccessKey, sessionToken));
  } catch (error) {
    return jsonResponse({ error: errorMessage(error) }, 500);
  }
}

export async function handleCredentialsDelete(request: Request): Promise<Response> {
  const rejection = mutationRejection(request);
  if (rejection) return rejection;
  const body = await readJsonObject(request);
  const profile = stringField(body, "profile");
  if (!profile) return jsonResponse({ error: "A profile is required" }, 400);
  try {
    return jsonResponse(await deleteCloudCredentials(profile));
  } catch (error) {
    return jsonResponse({ error: errorMessage(error) }, 500);
  }
}

export async function handleConfigGet(): Promise<Response> {
  try {
    return jsonResponse({ config: await readAppConfig() });
  } catch (error) {
    return jsonResponse({ error: errorMessage(error) }, 500);
  }
}

export async function handleConfigPost(request: Request): Promise<Response> {
  const rejection = mutationRejection(request);
  if (rejection) return rejection;
  const body = await readJsonObject(request);
  const config = parseConfig(body?.config);
  if (!config) return jsonResponse({ error: "Invalid configuration" }, 400);
  try {
    await writeAppConfig(config);
    return jsonResponse({ config });
  } catch (error) {
    return jsonResponse({ error: errorMessage(error) }, 500);
  }
}

export async function handleStorageGet(): Promise<Response> {
  try {
    return jsonResponse({ storage: await storageStatus() });
  } catch (error) {
    return jsonResponse({ error: errorMessage(error) }, 500);
  }
}

export async function handleStoragePost(request: Request): Promise<Response> {
  const rejection = mutationRejection(request);
  if (rejection) return rejection;
  const body = await readJsonObject(request);
  const action = body?.action;
  if (action !== "vacuum" && action !== "prune-cache") {
    return jsonResponse({ error: "Unsupported storage action" }, 400);
  }
  try {
    return jsonResponse({ output: await storageAction(action) });
  } catch (error) {
    return jsonResponse({ error: errorMessage(error) }, 500);
  }
}

export async function handleSystemGet(): Promise<Response> {
  try {
    return jsonResponse(await daemonRequest("WebSystem"));
  } catch (error) {
    return jsonResponse({ error: errorMessage(error) }, 500);
  }
}
