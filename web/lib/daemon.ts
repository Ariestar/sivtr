import { headers } from "next/headers";
import { connect } from "node:net";
import { execFile } from "node:child_process";
import { readFile } from "node:fs/promises";
import { homedir } from "node:os";
import { join } from "node:path";
import { promisify } from "node:util";
import { cliBinary } from "./sivtr-cli";

const execFileAsync = promisify(execFile);
const PROTOCOL_VERSION = 8;
const CALL_TIMEOUT_MS = 30_000;

type DaemonInfo = {
  port: number;
  token: string;
  protocol_version?: number;
  transport?: string;
  socket?: string | null;
};

async function sivtrHome(): Promise<string> {
  try {
    const scoped = (await headers()).get("x-sivtr-home");
    if (scoped) return scoped;
  } catch {
    // Not in a request context (build/script); fall back to the process home.
  }
  return process.env.SIVTR_HOME || join(homedir(), ".sivtr");
}

async function readDaemonInfo(home: string): Promise<DaemonInfo | null> {
  try {
    return JSON.parse(await readFile(join(home, "daemon.json"), "utf8")) as DaemonInfo;
  } catch {
    return null;
  }
}

const starting = new Map<string, Promise<DaemonInfo>>();

async function ensureDaemon(home: string, force = false): Promise<DaemonInfo> {
  const current = await readDaemonInfo(home);
  if (!force && current?.protocol_version === PROTOCOL_VERSION) return current;
  let pending = starting.get(home);
  if (!pending) {
    pending = (async () => {
      await execFileAsync(cliBinary(), ["serve", "start"], {
        cwd: process.cwd(),
        env: { ...process.env, SIVTR_HOME: home },
        timeout: 30_000,
      });
      const started = await readDaemonInfo(home);
      if (!started || started.protocol_version !== PROTOCOL_VERSION) {
        throw new Error("sivtr daemon did not publish the current local protocol");
      }
      return started;
    })().finally(() => {
      starting.delete(home);
    });
    starting.set(home, pending);
  }
  return pending;
}

function unwrapResponse(response: unknown): unknown {
  if (!response || typeof response !== "object" || Array.isArray(response)) {
    throw new Error("sivtr daemon returned an invalid response");
  }
  const value = response as Record<string, unknown>;
  if ("Error" in value) {
    const error = value.Error as { message?: string } | undefined;
    throw new Error(error?.message || "sivtr daemon returned an error");
  }
  for (const key of ["WebStats", "WebSessions", "WebSession", "WebSessionRecords", "WebJson", "Studio"]) {
    if (key in value) return value[key];
  }
  throw new Error("sivtr daemon returned an unrecognized response");
}

export async function daemonRequest<T>(request: unknown): Promise<T> {
  const home = await sivtrHome();
  try {
    return await requestOnce<T>(home, request);
  } catch (error) {
    if (!isConnectionError(error)) throw error;
    return requestOnce<T>(home, request, true);
  }
}

/**
 * Send a Session Studio operation. The daemon request is
 * `Studio { request: serde_json::Value }`; the response reuses the existing
 * `WebJson` envelope. Callers must pass an explicitly built, allowlisted
 * request, never a raw client body.
 */
export function studioRequest<T>(request: Record<string, unknown>): Promise<T> {
  return daemonRequest<T>({ Studio: { request } });
}

/**
 * Send one restricted Studio cloud-drive/organization-sync bridge request.
 * The daemon handles `StudioCloud` on its local control listener only; it is
 * never routed through the interactive Studio allowlist or the peer protocol.
 */
export function studioCloudRequest<T>(request: Record<string, unknown>): Promise<T> {
  return daemonRequest<T>({ StudioCloud: { request } });
}

async function requestOnce<T>(home: string, request: unknown, restart = false): Promise<T> {
  const info = await ensureDaemon(home, restart);
  const socket =
    (info.transport === "unix" || info.transport === "pipe") && info.socket
      ? connect({ path: info.socket })
      : connect({ host: "127.0.0.1", port: info.port });
  return new Promise<T>((resolve, reject) => {
    let buffer = "";
    let settled = false;
    const finish = (error: Error | null, value?: T) => {
      if (settled) return;
      settled = true;
      socket.destroy();
      if (error) reject(error);
      else resolve(value as T);
    };
    socket.setEncoding("utf8");
    socket.setTimeout(CALL_TIMEOUT_MS);
    socket.on("connect", () => {
      socket.write(`${JSON.stringify({
        token: info.token,
        protocol_version: PROTOCOL_VERSION,
        request,
      })}\n`);
    });
    socket.on("data", (chunk: string) => {
      buffer += chunk;
      const newline = buffer.indexOf("\n");
      if (newline < 0) return;
      try {
        finish(null, unwrapResponse(JSON.parse(buffer.slice(0, newline))) as T);
      } catch (error) {
        finish(error instanceof Error ? error : new Error(String(error)));
      }
    });
    socket.on("timeout", () => finish(new Error("sivtr daemon request timed out")));
    socket.on("error", (error) => finish(error));
    socket.on("close", () => {
      if (!settled) finish(new Error("sivtr daemon closed the local connection"));
    });
  });
}

function isConnectionError(error: unknown) {
  const code = (error as NodeJS.ErrnoException | undefined)?.code;
  return code === "ECONNREFUSED" || code === "ECONNRESET" || code === "EPIPE" || code === "ENOENT";
}
