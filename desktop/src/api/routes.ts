import { jsonResponse } from "./http";
import { mutationRejection, profileField, readJsonObject, stringField } from "./api-request";
import { readAppConfig, writeAppConfig, type AppConfig } from "../lib/app-config";
import { daemonRequest } from "../lib/daemon";
import {
  createCapability,
  createHostedShare,
  credentialStatus,
  deleteCloudCredentials,
  getCapabilities,
  getCloudCatalog,
  getCloudStatus,
  getSession,
  getSessionRecordPage,
  invalidateCloudStatus,
  offloadSession,
  restoreSession,
  revokeCapability,
  saveCloudCredentials,
  searchSessions,
  storageAction,
  storageStatus,
  syncNow,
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

export async function handleCloudCatalogGet(request: Request): Promise<Response> {
  const url = new URL(request.url);
  const query = url.searchParams.get("query") ?? undefined;
  const limit = Number(url.searchParams.get("limit") ?? 50);
  try {
    return jsonResponse({
      sessions: await getCloudCatalog(query, Number.isFinite(limit) ? limit : 50),
    });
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

export async function handleSearchGet(request: Request): Promise<Response> {
  try {
    const query = new URL(request.url).searchParams.get("q") ?? "";
    return jsonResponse({ matches: await searchSessions(query) });
  } catch (error) {
    return jsonResponse({ error: errorMessage(error) }, 500);
  }
}

export async function handleSessionGet(request: Request): Promise<Response> {
  try {
    const id = new URL(request.url).searchParams.get("id");
    if (!id) return jsonResponse({ error: "Missing session id" }, 400);
    const session = await getSession(id);
    if (!session) return jsonResponse({ error: "Session not found" }, 404);
    return jsonResponse({ session });
  } catch (error) {
    return jsonResponse({ error: errorMessage(error) }, 500);
  }
}

export async function handleSessionOffloadPost(request: Request): Promise<Response> {
  const rejection = mutationRejection(request);
  if (rejection) return rejection;
  const body = await readJsonObject(request);
  const provider = stringField(body, "provider");
  const sessionId = stringField(body, "sessionId");
  if (!provider || !sessionId) {
    return jsonResponse({ error: "provider and sessionId are required" }, 400);
  }
  try {
    return jsonResponse({ output: await offloadSession(provider, sessionId) });
  } catch (error) {
    return jsonResponse({ error: errorMessage(error) }, 500);
  }
}

export async function handleSessionRestorePost(request: Request): Promise<Response> {
  const rejection = mutationRejection(request);
  if (rejection) return rejection;
  const body = await readJsonObject(request);
  const provider = stringField(body, "provider");
  const sessionId = stringField(body, "sessionId");
  if (!provider || !sessionId) {
    return jsonResponse({ error: "provider and sessionId are required" }, 400);
  }
  try {
    return jsonResponse({ output: await restoreSession(provider, sessionId) });
  } catch (error) {
    return jsonResponse({ error: errorMessage(error) }, 500);
  }
}

const MAX_PAGE = 20;

export async function handleSessionRecordsGet(request: Request): Promise<Response> {
  const params = new URL(request.url).searchParams;
  const id = params.get("id");
  const rawOffset = params.get("offset");
  const offset = rawOffset === null ? 0 : Number(rawOffset);
  if (!Number.isSafeInteger(offset) || offset < 0) {
    return jsonResponse({ error: "offset must be a non-negative safe integer" }, 400);
  }
  const rawLimit = params.get("limit");
  const limit = rawLimit === null ? 20 : Number(rawLimit);
  if (!Number.isSafeInteger(limit) || limit < 1) {
    return jsonResponse({ error: "limit must be a positive safe integer" }, 400);
  }
  if (!id) return jsonResponse({ error: "A session id is required" }, 400);
  const separator = id.indexOf("/");
  if (separator <= 0) {
    return jsonResponse({ error: "A session id must have the form provider/sessionId" }, 400);
  }
  try {
    const page = await getSessionRecordPage(
      id.slice(0, separator),
      id.slice(separator + 1),
      offset,
      Math.min(MAX_PAGE, limit),
    );
    if (!page) return jsonResponse({ error: "Session not found" }, 404);
    return jsonResponse(page);
  } catch (error) {
    return jsonResponse({ error: errorMessage(error) }, 500);
  }
}

export async function handleSharesGet(): Promise<Response> {
  try {
    return jsonResponse({ capabilities: await getCapabilities() });
  } catch (error) {
    return jsonResponse({ error: errorMessage(error) }, 500);
  }
}

export async function handleSharesPost(request: Request): Promise<Response> {
  const rejection = mutationRejection(request);
  if (rejection) return rejection;
  const body = await readJsonObject(request);
  const scope = stringField(body, "scope");
  const rawRecipient = body?.recipient;
  if (rawRecipient !== undefined && (typeof rawRecipient !== "string" || !rawRecipient.trim())) {
    return jsonResponse({ error: "recipient must be a non-empty string" }, 400);
  }
  const recipient = typeof rawRecipient === "string" ? rawRecipient.trim() : null;
  const rawMode = body?.mode;
  if (rawMode !== undefined && typeof rawMode !== "string") {
    return jsonResponse({ error: "mode must be device or hosted" }, 400);
  }
  const mode = rawMode === undefined ? (recipient ? "device" : "hosted") : rawMode.trim();
  const expiresIn = stringField(body, "expiresIn");
  const includeAttachments = body?.includeAttachments !== false;
  if (!scope) {
    return jsonResponse({ error: "A valid scope is required" }, 400);
  }
  if (mode === "device" && !recipient) {
    return jsonResponse({ error: "Device shares require a recipient" }, 400);
  }
  if (mode !== "device" && mode !== "hosted") {
    return jsonResponse({ error: "mode must be device or hosted" }, 400);
  }
  try {
    return jsonResponse(
      mode === "hosted"
        ? await createHostedShare(scope, expiresIn ?? undefined, includeAttachments)
        : await createCapability(scope, recipient!, expiresIn ?? undefined, includeAttachments),
    );
  } catch (error) {
    return jsonResponse({ error: errorMessage(error) }, 500);
  }
}

export async function handleSharesDelete(request: Request): Promise<Response> {
  const rejection = mutationRejection(request);
  if (rejection) return rejection;
  const body = await readJsonObject(request);
  const id = stringField(body, "id");
  if (!id) {
    return jsonResponse({ error: "A non-empty capability id is required" }, 400);
  }
  try {
    await revokeCapability(id);
    return jsonResponse({ revoked: id });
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

export async function handleSyncPost(): Promise<Response> {
  invalidateCloudStatus();
  try {
    return jsonResponse(await syncNow());
  } catch (error) {
    return jsonResponse({ error: errorMessage(error) }, 500);
  } finally {
    invalidateCloudStatus();
  }
}

export async function handleSystemGet(): Promise<Response> {
  try {
    return jsonResponse(await daemonRequest("WebSystem"));
  } catch (error) {
    return jsonResponse({ error: errorMessage(error) }, 500);
  }
}
