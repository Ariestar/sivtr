import { connect } from "node:net";
import { execFile } from "node:child_process";
import { readFile } from "node:fs/promises";
import { homedir } from "node:os";
import { join } from "node:path";
import { promisify } from "node:util";
import { cliBinary } from "./sivtr-cli";

const execFileAsync = promisify(execFile);
const PROTOCOL_VERSION = 4;
const CALL_TIMEOUT_MS = 30_000;

type DaemonInfo = {
  port: number;
  token: string;
  protocol_version?: number;
  transport?: string;
  socket?: string | null;
};

function sivtrHome() {
  return process.env.SIVTR_HOME || join(homedir(), ".sivtr");
}

async function readDaemonInfo(): Promise<DaemonInfo | null> {
  try {
    return JSON.parse(await readFile(join(sivtrHome(), "daemon.json"), "utf8")) as DaemonInfo;
  } catch {
    return null;
  }
}

let starting: Promise<DaemonInfo> | null = null;

async function ensureDaemon(force = false): Promise<DaemonInfo> {
  const current = await readDaemonInfo();
  if (!force && current?.protocol_version === PROTOCOL_VERSION) return current;
  if (!starting) {
    starting = (async () => {
      await execFileAsync(cliBinary(), ["serve", "start"], {
        cwd: process.cwd(),
        timeout: 30_000,
      });
      const started = await readDaemonInfo();
      if (!started || started.protocol_version !== PROTOCOL_VERSION) {
        throw new Error("sivtr daemon did not publish the current local protocol");
      }
      return started;
    })().finally(() => {
      starting = null;
    });
  }
  return starting;
}

function unwrapResponse(response: unknown): unknown {
  if (!response || typeof response !== "object" || Array.isArray(response)) return response;
  const value = response as Record<string, unknown>;
  if ("Error" in value) {
    const error = value.Error as { message?: string } | undefined;
    throw new Error(error?.message || "sivtr daemon returned an error");
  }
  for (const key of ["WebStats", "WebSessions", "WebSessionRecords", "WebJson"]) {
    if (key in value) return value[key];
  }
  return response;
}

export async function daemonRequest<T>(request: unknown): Promise<T> {
  try {
    return await requestOnce<T>(request);
  } catch (error) {
    if (!isConnectionError(error)) throw error;
    return requestOnce<T>(request, true);
  }
}

async function requestOnce<T>(request: unknown, restart = false): Promise<T> {
  const info = await ensureDaemon(restart);
  const socket = info.transport === "unix" && info.socket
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
