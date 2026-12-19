/**
 * Reusable isolated fixture for non-mock Studio integration tests.
 *
 * It creates its own temp root, redirects SIVTR_HOME, HOME, USERPROFILE, and
 * every agent provider home into that root (including QODER_HOME and
 * QODER_CN_HOME), pins SIVTR_BIN to this repository's compiled binary, and
 * disables daemon capture/relay so tests start only their own daemon and make
 * no outbound network calls.
 */
import { spawn, spawnSync, type ChildProcessWithoutNullStreams } from "node:child_process";
import {
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { homedir, tmpdir } from "node:os";
import { dirname, isAbsolute, join, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";

// Directory-valued provider roots. On Windows `dirs::home_dir()` and friends
// use known folders that ignore HOME/USERPROFILE, so every provider that
// supports an override must be listed here to stay inside the temp root.
export const AGENT_HOME_DIR_VARS = [
  "XDG_CONFIG_HOME",
  "XDG_DATA_HOME",
  "XDG_CACHE_HOME",
  "XDG_STATE_HOME",
  "CLAUDE_CONFIG_DIR",
  "CODEX_HOME",
  "COMMANDCODE_HOME",
  "CURSOR_HOME",
  "DSH_HOME",
  "GEMINI_HOME",
  "GOOSE_PATH_ROOT",
  "GROK_HOME",
  "HERMES_HOME",
  "OPENCLAW_STATE_DIR",
  "OPENCLAW_HOME",
  "OPENCODE_HOME",
  "PI_CODING_AGENT_DIR",
  "PI_CODING_AGENT_SESSION_DIR",
  "QODER_HOME",
  "QODER_CN_HOME",
  "QWEN_HOME",
  "T3_HOME",
  "ZCODE_HOME",
  "AIDER_DIR",
  "KIMI_DIR",
  "KIMI_WORK_DIR",
  "KIRO_SESSIONS_DIR",
  "OPENHANDS_CONVERSATIONS_DIR",
  "POOLSIDE_DIR",
  "ROOCODE_DIR",
  "TRAE_DIR",
  "TRAEX_SESSIONS_DIR",
  "VSCODE_COPILOT_DIR",
  "WINDSURF_DIR",
  "ZED_DIR",
] as const;

// File-valued provider overrides: variable name and relative file path under
// the isolated temp root.
export const AGENT_HOME_FILE_VARS = [
  { name: "OPENCLAW_CONFIG_PATH", path: "openclaw_config/openclaw.json" },
  { name: "OPENCODE_DB", path: "opencode/opencode.db" },
  { name: "SIVTR_T3_DB", path: "t3/userdata/statev2.sqlite" },
] as const;

export const AGENT_HOME_VARS = [
  ...AGENT_HOME_DIR_VARS,
  ...AGENT_HOME_FILE_VARS.map((entry) => entry.name),
] as const;

export function isInsideRoot(root: string, value: string | undefined): boolean {
  if (!value) return false;
  const resolvedRoot = resolve(root);
  const resolvedValue = resolve(value);
  return (
    resolvedValue.startsWith(resolvedRoot + sep) && resolvedValue !== resolvedRoot
  );
}

export function isolatedProviderPaths(root: string): Array<{ name: string; path: string }> {
  const paths: Array<{ name: string; path: string }> = [];
  for (const name of AGENT_HOME_DIR_VARS) {
    paths.push({ name, path: join(root, name.toLowerCase()) });
  }
  for (const entry of AGENT_HOME_FILE_VARS) {
    const segments = entry.path.split(/[\\/]/);
    if (
      !entry.path ||
      isAbsolute(entry.path) ||
      segments.some((segment) => !segment || segment === "." || segment === "..")
    ) {
      throw new Error(`unsafe isolated file override path for ${entry.name}: ${entry.path}`);
    }
    paths.push({ name: entry.name, path: join(root, entry.path) });
  }
  for (const entry of paths) {
    if (!isInsideRoot(root, entry.path)) {
      throw new Error(`isolated ${entry.name} escaped the temp root: ${entry.path}`);
    }
  }
  const unique = new Set(paths.map((entry) => resolve(entry.path)));
  if (unique.size !== paths.length) {
    throw new Error("isolated provider overrides must not share a path");
  }
  return paths;
}

const SENSITIVE_ENV_KEYS = [
  "AWS_ACCESS_KEY_ID",
  "AWS_SECRET_ACCESS_KEY",
  "AWS_SESSION_TOKEN",
  "AWS_REGION",
  "SIVTR_S3_REGION",
  "SIVTR_S3_ENDPOINT",
  "SIVTR_WEB_TENANTS",
  "CODEX_THREAD_ID",
] as const;

export function repoRoot(): string {
  return resolve(dirname(fileURLToPath(import.meta.url)), "..", "..");
}

export function repoBinary(): string {
  const name = process.platform === "win32" ? "sivtr.exe" : "sivtr";
  const candidate = join(repoRoot(), "target", "debug", name);
  if (!existsSync(candidate)) {
    throw new Error(`compiled repository binary is missing: ${candidate}`);
  }
  const configured = process.env.SIVTR_BIN;
  if (configured && resolve(configured) !== resolve(candidate)) {
    throw new Error(
      `SIVTR_BIN must point to this repository's compiled binary (${candidate}); got ${configured}`,
    );
  }
  return candidate;
}

type DaemonInfo = {
  pid: number;
  port: number;
  token: string;
  protocol_version?: number;
};

export class StudioFixture {
  readonly root: string;
  readonly sivtrHome: string;
  readonly binary: string;
  private readonly savedEnv = new Map<string, string | undefined>();
  private cleaned = false;

  constructor() {
    this.binary = repoBinary();
    this.root = mkdtempSync(join(tmpdir(), "sivtr-web-studio-"));
    const rootResolved = resolve(this.root);
    const tempResolved = resolve(tmpdir());
    if (!rootResolved.startsWith(tempResolved + sep) || rootResolved === resolve(homedir())) {
      throw new Error(`unsafe isolated studio root: ${this.root}`);
    }
    this.sivtrHome = join(this.root, "sivtr");
    mkdirSync(this.sivtrHome, { recursive: true });
    writeFileSync(join(this.sivtrHome, "config.toml"), "[capture]\nenabled = false\n");

    this.setEnv("SIVTR_HOME", this.sivtrHome);
    this.setEnv("HOME", this.root);
    this.setEnv("USERPROFILE", this.root);
    this.setEnv("SIVTR_BIN", this.binary);
    this.setEnv("SIVTR_DAEMON_OFFLINE", "1");
    this.setEnv("SIVTR_DEVICE_NAME", "studio-test");
    const providerPaths = isolatedProviderPaths(this.root);
    for (const entry of providerPaths) {
      this.setEnv(entry.name, entry.path);
    }
    for (const name of SENSITIVE_ENV_KEYS) {
      this.deleteEnv(name);
    }

    if (!isInsideRoot(this.root, process.env.SIVTR_HOME)) {
      throw new Error("isolated SIVTR_HOME escaped the temp root");
    }
    if (process.env.HOME !== this.root || process.env.USERPROFILE !== this.root) {
      throw new Error("isolated HOME/USERPROFILE escaped the temp root");
    }
    for (const entry of providerPaths) {
      if (!isInsideRoot(this.root, process.env[entry.name])) {
        throw new Error(`isolated ${entry.name} escaped the temp root`);
      }
      if (resolve(process.env[entry.name]!) !== resolve(entry.path)) {
        throw new Error(`isolated ${entry.name} was not applied under the temp root`);
      }
    }
    for (const name of AGENT_HOME_VARS) {
      if (!isInsideRoot(this.root, process.env[name])) {
        throw new Error(`isolated ${name} escaped the temp root`);
      }
    }
  }

  private setEnv(key: string, value: string) {
    if (!this.savedEnv.has(key)) this.savedEnv.set(key, process.env[key]);
    process.env[key] = value;
  }

  private deleteEnv(key: string) {
    if (!this.savedEnv.has(key)) this.savedEnv.set(key, process.env[key]);
    delete process.env[key];
  }

  private restoreEnv() {
    for (const [key, value] of this.savedEnv) {
      if (value === undefined) delete process.env[key];
      else process.env[key] = value;
    }
    this.savedEnv.clear();
  }

  run(args: string[], input?: string) {
    const result = spawnSync(this.binary, args, {
      cwd: this.root,
      env: process.env,
      input,
      encoding: "utf8",
      timeout: 30_000,
      windowsHide: true,
    });
    if (result.error) throw result.error;
    return {
      status: result.status,
      stdout: result.stdout,
      stderr: result.stderr,
    };
  }

  cli(args: string[], input?: string): string {
    const result = this.run(args, input);
    if (result.status !== 0) {
      throw new Error(
        `sivtr ${args.join(" ")} failed with ${result.status}: ${result.stderr}`,
      );
    }
    return result.stdout;
  }

  cliJson(args: string[], input?: string): any {
    return JSON.parse(this.cli(args, input));
  }

  studio(request: unknown): any {
    return this.cliJson(["studio"], JSON.stringify(request));
  }

  seedHistory(shell: "bash" | "zsh" | "fish" | "powershell", name: string, text: string): string {
    const path = join(this.root, `${name}.history`);
    writeFileSync(path, text);
    const report = this.cliJson([
      "import",
      "history",
      "--shell",
      shell,
      "--path",
      path,
      "--json",
    ]);
    if (typeof report.session_id !== "string") {
      throw new Error("history import returned no session_id");
    }
    return report.session_id;
  }

  startDaemon(): DaemonInfo {
    this.controlDaemon(["serve", "start"]);
    return this.daemonInfo();
  }

  private controlDaemon(args: string[]) {
    // Ignore stdio so a detached daemon cannot keep a parent pipe open after
    // the control process exits on Windows.
    const result = spawnSync(this.binary, args, {
      cwd: this.root,
      env: process.env,
      stdio: "ignore",
      timeout: 30_000,
      windowsHide: true,
    });
    if (result.error) throw result.error;
    if (result.status !== 0) {
      throw new Error(`sivtr ${args.join(" ")} failed with ${result.status}`);
    }
  }

  daemonInfo(): DaemonInfo {
    return JSON.parse(readFileSync(join(this.sivtrHome, "daemon.json"), "utf8")) as DaemonInfo;
  }

  stopDaemon() {
    try {
      this.controlDaemon(["serve", "stop"]);
    } catch {
      // Fall back to terminating the isolated daemon recorded below.
    }
    this.killStaleDaemon();
  }

  restartDaemon(): DaemonInfo {
    this.stopDaemon();
    return this.startDaemon();
  }

  private killStaleDaemon() {
    try {
      const info = this.daemonInfo();
      try {
        process.kill(info.pid);
      } catch {
        // The daemon already exited.
      }
    } catch {
      // No daemon control file remains.
    }
    rmSync(join(this.sivtrHome, "daemon.json"), { force: true });
  }

  cleanup() {
    if (this.cleaned) return;
    this.cleaned = true;
    try {
      this.stopDaemon();
    } finally {
      this.restoreEnv();
      rmSync(this.root, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
    }
  }
}

export async function withStudioFixture(
  run: (fixture: StudioFixture) => Promise<void>,
): Promise<void> {
  const fixture = new StudioFixture();
  try {
    await run(fixture);
  } finally {
    fixture.cleanup();
  }
}

export class McpStdioClient {
  private readonly child: ChildProcessWithoutNullStreams;
  private buffer = "";
  private stderr = "";
  private nextId = 1;
  private readonly pending = new Map<
    number,
    {
      resolve: (value: any) => void;
      reject: (error: Error) => void;
      timer: ReturnType<typeof setTimeout>;
    }
  >();

  private constructor(binary: string, cwd: string) {
    this.child = spawn(binary, ["mcp", "serve", "--idle-exit", "0"], {
      cwd,
      env: process.env,
      stdio: ["pipe", "pipe", "pipe"],
      windowsHide: true,
    });
    this.child.stdout.setEncoding("utf8");
    this.child.stderr.setEncoding("utf8");
    this.child.stderr.on("data", (chunk: string) => {
      this.stderr += chunk;
    });
    this.child.stdout.on("data", (chunk: string) => {
      this.buffer += chunk;
      for (;;) {
        const newline = this.buffer.indexOf("\n");
        if (newline < 0) break;
        const line = this.buffer.slice(0, newline).replace(/\r$/, "");
        this.buffer = this.buffer.slice(newline + 1);
        if (!line.trim()) continue;
        const message = JSON.parse(line);
        if (typeof message.id !== "number") continue;
        const waiter = this.pending.get(message.id);
        if (!waiter) continue;
        this.pending.delete(message.id);
        clearTimeout(waiter.timer);
        waiter.resolve(message);
      }
    });
    this.child.once("exit", (code) => {
      for (const waiter of this.pending.values()) {
        clearTimeout(waiter.timer);
        waiter.reject(new Error(`MCP exited with ${code}: ${this.stderr}`));
      }
      this.pending.clear();
    });
  }

  static async start(fixture: StudioFixture): Promise<McpStdioClient> {
    const client = new McpStdioClient(fixture.binary, fixture.root);
    try {
      const initialized = await client.request("initialize", {
        protocolVersion: "2025-03-26",
        capabilities: {},
        clientInfo: { name: "studio-web-integration", version: "1.0.0" },
      });
      if (!initialized.result?.capabilities?.tools) {
        throw new Error(`MCP initialize returned no tools: ${JSON.stringify(initialized)}`);
      }
      client.child.stdin.write(
        `${JSON.stringify({ jsonrpc: "2.0", method: "notifications/initialized" })}\n`,
      );
      return client;
    } catch (error) {
      client.child.kill();
      throw error;
    }
  }

  private request(method: string, params: unknown, timeoutMs = 15_000): Promise<any> {
    const id = this.nextId++;
    const response = new Promise<any>((resolvePromise, rejectPromise) => {
      const timer = setTimeout(() => {
        this.pending.delete(id);
        rejectPromise(new Error(`MCP ${method} timed out; stderr: ${this.stderr}`));
      }, timeoutMs);
      this.pending.set(id, { resolve: resolvePromise, reject: rejectPromise, timer });
    });
    this.child.stdin.write(
      `${JSON.stringify({ jsonrpc: "2.0", id, method, params })}\n`,
    );
    return response;
  }

  async callTool(name: string, args: unknown): Promise<any> {
    const response = await this.request("tools/call", { name, arguments: args });
    if (response.error) {
      throw new Error(`MCP tool failed: ${JSON.stringify(response.error)}`);
    }
    const result = response.result;
    if (result?.isError === true) {
      throw new Error(`MCP tool failed: ${JSON.stringify(result)}`);
    }
    return JSON.parse(result.content[0].text);
  }

  async callToolError(name: string, args: unknown): Promise<string> {
    const response = await this.request("tools/call", { name, arguments: args });
    if (response.error) {
      return String(response.error.message ?? "");
    }
    if (response.result?.isError === true) {
      return String(response.result.content?.[0]?.text ?? "");
    }
    throw new Error(`expected MCP tool error: ${JSON.stringify(response)}`);
  }

  async close(): Promise<void> {
    if (this.child.exitCode !== null) return;
    const exited = new Promise<void>((resolveExit, rejectExit) => {
      const timer = setTimeout(() => {
        this.child.kill();
        rejectExit(new Error(`MCP did not exit; stderr: ${this.stderr}`));
      }, 5_000);
      this.child.once("exit", (code) => {
        clearTimeout(timer);
        if (code === 0) resolveExit();
        else rejectExit(new Error(`MCP exited with ${code}: ${this.stderr}`));
      });
    });
    this.child.stdin.end();
    await exited;
  }
}
