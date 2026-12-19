export type SessionState = "loading" | "synced" | "changed" | "local" | "unavailable";

export type LibraryState = "active" | "archived" | "trashed";

export type Turn = {
  role: "user" | "assistant" | "action" | "record";
  at: string;
  text: string;
};

export type PartCategory = "user" | "assistant" | "thinking" | "skill" | "tool-call" | "tool-output" | "shell" | "error";

export type ConversationPart = {
  seq: number;
  at: string;
  kind: "message" | "action";
  category: PartCategory;
  role: string;
  actor: string;
  target: string;
  title: string;
  input: string;
  output: string;
  status: string;
  exitCode: number | null;
};

export type SessionRecord = {
  idx: number;
  workRef: string;
  title: string;
  at: string;
  outcome: string;
  exitCode: number | null;
  parts: ConversationPart[];
};

export type Session = {
  id: string;
  callNumber: string;
  title: string;
  provider: string;
  workspace: string;
  project: string;
  sourcePath: string;
  records: number;
  duration: string;
  state: SessionState;
  libraryState: LibraryState;
  revision: number | null;
  source: string;
  cloudGeneration: number | null;
  updatedAt: string;
  startedAt: string | null;
  endedAt: string | null;
  starred: boolean;
  sizeBytes: number;
  inputTokens: number;
  outputTokens: number;
  cacheReadTokens: number;
  models: string[];
  preview: string;
  parentSessionId: string | null;
  relation: string | null;
  turns: Turn[];
  recordEntries: SessionRecord[];
};

export type ShareSummary = {
  id: string;
  direction: "outgoing" | "incoming";
  transport: "hosted" | "device" | "peer";
  name: string | null;
  scope: string | null;
  target: string | null;
  status: "active" | "expiring" | "expired";
  expires_at: string | null;
  created_at: string;
  size_bytes: number | null;
  revision: number;
  updated_at: string | null;
  live: boolean;
  fixed_snapshot: boolean;
  content_hash?: string | null;
  include_attachments: boolean;
};

export type Capability = ShareSummary;

export type ProviderStat = {
  key: string;
  sessions: number;
  records: number;
};

export type ProjectStat = {
  key: string;
  sessions: number;
  records: number;
};

export type LibraryStats = {
  activeDays: number;
  sessions: number;
  records: number;
  workspaces: number;
  secretFindings: number;
  starredSessions: number;
  totalDurationMs: number;
  providers: ProviderStat[];
  projects: ProjectStat[];
  usage: {
    inputTokens: number;
    outputTokens: number;
    cacheReadTokens: number;
    requests: number;
    costMicrodollars: number;
  };
};

export type CloudStatus = {
  generation: number;
  localSessions: number;
  remoteSessions: number;
  missing: string[];
  changed: string[];
  remote: string | null;
  deviceId: string | null;
  createdAt: string | null;
  logicalBytes?: number;
  storedBytes?: number;
  uniqueChunks?: number;
};

export type CloudEnrichment = {
  status: CloudStatus | null;
  available: boolean;
};
