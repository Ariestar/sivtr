import { daemonRequest } from "./daemon";
import { sessionRecordFromDecoded, type DecodedRecord } from "./sivtr";
import type { SessionRecord } from "./types";

type RawSharedSession = {
  provider: string;
  session_id: string;
  title: string;
  project: string;
  cwd?: string | null;
  started_at?: string | null;
  ended_at?: string | null;
  record_count: number;
  records: DecodedRecord[];
};

type RawShareView =
  | { status: "ok"; capability_id: string; scope: string; sessions: RawSharedSession[] }
  | { status: "not_found" }
  | { status: "expired" };

export type SharedSession = Omit<RawSharedSession, "records"> & {
  records: SessionRecord[];
};

export type ShareView =
  | { status: "ok"; capabilityId: string; scope: string; sessions: SharedSession[] }
  | { status: "not_found" }
  | { status: "expired" };

export async function getShareView(capabilityId: string): Promise<ShareView> {
  const view = await daemonRequest<RawShareView>({
    WebShareView: {
      capability_id: capabilityId,
      key_file: process.env.SIVTR_SHARE_KEY_FILE || null,
    },
  });
  if (view.status !== "ok") return { status: view.status };
  return {
    status: "ok",
    capabilityId: view.capability_id,
    scope: view.scope,
    sessions: view.sessions.map((session) => ({
      ...session,
      records: session.records.map((record, index) =>
        sessionRecordFromDecoded(session.provider, session.session_id, index, record),
      ),
    })),
  };
}
