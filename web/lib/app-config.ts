import { randomUUID } from "node:crypto";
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

function sectionRange(text: string, name: string) {
  const header = new RegExp(`^[ \\t]*\\[${name}\\][ \\t]*(?:#.*)?$`, "m").exec(text);
  if (!header) return null;
  const start = header.index + header[0].length;
  const rest = text.slice(start);
  const next = /\n[ \t]*\[[^\]]+\][ \t]*(?:#.*)?$/m.exec(rest);
  return { start, end: next ? start + next.index : text.length };
}

function section(text: string, name: string) {
  const range = sectionRange(text, name);
  return range ? text.slice(range.start, range.end) : "";
}

function stringValue(body: string, key: string, fallback: string) {
  const match = new RegExp(`^\\s*${key}\\s*=\\s*("(?:[^"\\\\]|\\\\.)*"|'[^']*')`, "m").exec(body);
  if (!match) return fallback;
  const token = match[1];
  if (token.startsWith("'")) return token.slice(1, -1);
  try {
    return JSON.parse(token) as string;
  } catch {
    return fallback;
  }
}

function numberValue(body: string, key: string, fallback: number) {
  const match = new RegExp(`^\\s*${key}\\s*=\\s*(\\d[\\d_]*)`, "m").exec(body);
  return match ? Number(match[1].replaceAll("_", "")) : fallback;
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

function integerText(value: number, fallback: number, minimum = 0) {
  const integer = Math.floor(value);
  return String(Number.isSafeInteger(integer) && integer >= minimum ? integer : fallback);
}

type SectionValue = [key: string, value: string];

function replaceSection(text: string, name: string, values: SectionValue[]) {
  const range = sectionRange(text, name);
  if (!range) {
    const separator = text.length === 0 ? "" : text.endsWith("\n") ? "\n" : "\n\n";
    return `${text}${separator}[${name}]\n${values.map(([key, value]) => `${key} = ${value}`).join("\n")}\n`;
  }
  let body = text.slice(range.start, range.end);
  for (const [key, value] of values) {
    const line = new RegExp(`^(\\s*${key}\\s*=\\s*)(?:"(?:[^"\\\\]|\\\\.)*"|[^\\n#]*?)(\\s*(?:#.*)?)$`, "m");
    if (line.test(body)) body = body.replace(line, (_match, prefix, suffix) => `${prefix}${value}${suffix}`);
    else body = `${body}${body.length === 0 ? "\n" : body.endsWith("\n") ? "" : "\n"}${key} = ${value}\n`;
  }
  return text.slice(0, range.start) + body + text.slice(range.end);
}

export async function writeAppConfig(config: AppConfig) {
  const path = configPath();
  let text = "";
  try {
    text = await readFile(path, "utf8");
  } catch {
    // The first save creates the configuration file.
  }
  text = replaceSection(text, "editor", [["command", tomlString(config.editor.command)]]);
  text = replaceSection(text, "sync", [["max_age_secs", integerText(config.sync.maxAgeSecs, defaultAppConfig.sync.maxAgeSecs)]]);
  text = replaceSection(text, "hotkey", [["chord", tomlString(config.hotkey.chord)]]);
  text = replaceSection(text, "theme", [["mode", tomlString(config.theme.mode)]]);
  text = replaceSection(text, "mcp", [["idle_exit_secs", integerText(config.mcp.idleExitSecs, defaultAppConfig.mcp.idleExitSecs)]]);
  text = replaceSection(text, "embedding", [
    ["endpoint", tomlString(config.embedding.endpoint)],
    ["model", tomlString(config.embedding.model)],
    ["api_key_env", tomlString(config.embedding.apiKeyEnv)],
    ["batch_size", integerText(config.embedding.batchSize, defaultAppConfig.embedding.batchSize, 1)],
  ]);
  text = replaceSection(text, "pty_proxy", [["enabled", String(config.ptyProxy.enabled)]]);
  await mkdir(dirname(path), { recursive: true });
  const temporary = `${path}.${randomUUID()}.web.tmp`;
  await writeFile(temporary, text, "utf8");
  await rename(temporary, path);
}
