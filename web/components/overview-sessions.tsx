"use client";

import { useMemo } from "react";
import { useQuery } from "@tanstack/react-query";
import { SessionTable } from "@/components/session-table";
import { cloudStateIndex, sessionCloudState } from "@/lib/session-state";
import { fetchJson } from "@/lib/utils";
import type { CloudEnrichment, CloudStatus, Session } from "@/lib/types";

export function OverviewSessions({ sessions, initialCloud }: { sessions: Session[]; initialCloud?: CloudEnrichment }) {
  const cloud = useQuery<{ cloudStatus: CloudStatus | null }>({
    queryKey: ["cloud"],
    queryFn: () => fetchJson<{ cloudStatus: CloudStatus | null }>("/api/cloud"),
    initialData: initialCloud?.available ? { cloudStatus: initialCloud.status } : undefined,
    staleTime: 60_000,
  });
  const enrichment = useMemo<CloudEnrichment | undefined>(() => {
    if (cloud.data) return { status: cloud.data.cloudStatus, available: true };
    if (cloud.isError) return { status: null, available: false };
    return initialCloud;
  }, [cloud.data, cloud.isError, initialCloud]);
  const stateIndex = useMemo(() => cloudStateIndex(enrichment), [enrichment]);
  const enriched = useMemo(
    () => sessions.map((session) => ({ ...session, state: sessionCloudState(session.id, stateIndex) })),
    [sessions, stateIndex],
  );
  return <SessionTable sessions={enriched} compact emptyTitle="No recent sessions" emptyDescription="Captured terminal and agent sessions will appear here." />;
}
