import { mkdir, readFile, rename, writeFile } from "node:fs/promises";
import { homedir } from "node:os";
import { dirname, join } from "node:path";

export type AppConfig = {
  editor: { command: string };
  sync: { maxAgeSecs: number };
  hotkey: { chord: string };
  theme: { mode: "auto" | "dark" | "light" };
  mcp: { idleExitSecs: number };
  embedding: { endpoint: string; model: string; apiKeyEnv: string; batchSize: number };
  ptyProxy: { enabled: boolean };
};

export const defaultAppConfig: AppConfig = {
  editor: { command: "" },
  sync: { maxAgeSecs: 15 },
  hotkey: { chord: "alt+y" },
  theme: { mode: "auto" },
  mcp: { idleExitSecs: 60 },
  embedding: { endpoint: "", model: "text-embedding-3-small", apiKeyEnv: "OPENAI_API_KEY", batchSize: 64 },
  ptyProxy: { enabled: true },
};

function configPath() {
  return join(process.env.SIVTR_HOME || join(homedir(), ".sivtr"), "config.toml");
}

function section(text: string, name: string) {
  const marker = `[${name}]`;
  const start = text.indexOf(marker);
  if (start < 0) return "";
  const body = text.slice(start + marker.length);
  const next = body.search(/\n\s*\[/);
  return next < 0 ? body : body.slice(0, next);
}

function stringValue(body: string, key: string, fallback: string) {
  const match = new RegExp(`^\\s*${key}\\s*=\\s*"([^"]*)"`, "m").exec(body);
  return match?.[1] ?? fallback;
}

function numberValue(body: string, key: string, fallback: number) {
  const match = new RegExp(`^\\s*${key}\\s*=\\s*(\\d+)`, "m").exec(body);
  return match ? Number(match[1]) : fallback;
}

function boolValue(body: string, key: string, fallback: boolean) {
  const match = new RegExp(`^\\s*${key}\\s*=\\s*(true|false)`, "m").exec(body);
  return match ? match[1] === "true" : fallback;
}

export async function readAppConfig(): Promise<AppConfig> {
  let text = "";
  try {
    text = await readFile(configPath(), "utf8");
  } catch {
    return structuredClone(defaultAppConfig);
  }
  const editor = section(text, "editor");
  const sync = section(text, "sync");
  const hotkey = section(text, "hotkey");
  const theme = section(text, "theme");
  const mcp = section(text, "mcp");
  const embedding = section(text, "embedding");
  const ptyProxy = section(text, "pty_proxy");
  return {
    editor: { command: stringValue(editor, "command", defaultAppConfig.editor.command) },
    sync: { maxAgeSecs: numberValue(sync, "max_age_secs", defaultAppConfig.sync.maxAgeSecs) },
    hotkey: { chord: stringValue(hotkey, "chord", defaultAppConfig.hotkey.chord) },
    theme: { mode: (stringValue(theme, "mode", defaultAppConfig.theme.mode) as AppConfig["theme"]["mode"]) },
    mcp: { idleExitSecs: numberValue(mcp, "idle_exit_secs", defaultAppConfig.mcp.idleExitSecs) },
    embedding: {
      endpoint: stringValue(embedding, "endpoint", defaultAppConfig.embedding.endpoint),
      model: stringValue(embedding, "model", defaultAppConfig.embedding.model),
      apiKeyEnv: stringValue(embedding, "api_key_env", defaultAppConfig.embedding.apiKeyEnv),
      batchSize: numberValue(embedding, "batch_size", defaultAppConfig.embedding.batchSize),
    },
    ptyProxy: { enabled: boolValue(ptyProxy, "enabled", defaultAppConfig.ptyProxy.enabled) },
  };
}

function tomlString(value: string) {
  return JSON.stringify(value);
}

export async function writeAppConfig(config: AppConfig) {
  const text = [
    "[editor]",
    `command = ${tomlString(config.editor.command)}`,
    "",
    "[sync]",
    `max_age_secs = ${Math.max(0, Math.floor(config.sync.maxAgeSecs))}`,
    "",
    "[hotkey]",
    `chord = ${tomlString(config.hotkey.chord)}`,
    "",
    "[theme]",
    `mode = ${tomlString(config.theme.mode)}`,
    "",
    "[mcp]",
    `idle_exit_secs = ${Math.max(0, Math.floor(config.mcp.idleExitSecs))}`,
    "",
    "[embedding]",
    `endpoint = ${tomlString(config.embedding.endpoint)}`,
    `model = ${tomlString(config.embedding.model)}`,
    `api_key_env = ${tomlString(config.embedding.apiKeyEnv)}`,
    `batch_size = ${Math.max(1, Math.floor(config.embedding.batchSize))}`,
    "",
    "[pty_proxy]",
    `enabled = ${config.ptyProxy.enabled}`,
    "",
  ].join("\n");
  const path = configPath();
  await mkdir(dirname(path), { recursive: true });
  const temporary = `${path}.web.tmp`;
  await writeFile(temporary, text, "utf8");
  await rename(temporary, path);
}
