"use client";

import { useQuery } from "@tanstack/react-query";
import { StatusStamp } from "@/components/status-stamp";
import { cloudStateIndex, sessionCloudState } from "@/lib/session-state";
import { fetchJson } from "@/lib/utils";
import type { CloudStatus, SessionState } from "@/lib/types";

export function SessionStatus({ id, state: initialState }: { id: string; state: SessionState }) {
  const { data, isError } = useQuery<{ cloudStatus: CloudStatus | null }>({
    queryKey: ["cloud"],
    queryFn: () => fetchJson<{ cloudStatus: CloudStatus | null }>("/api/cloud"),
    staleTime: 60_000,
  });
  const enrichment = data
    ? { status: data.cloudStatus, available: true }
    : isError
      ? { status: null, available: false }
      : undefined;
  return <StatusStamp state={enrichment ? sessionCloudState(id, cloudStateIndex(enrichment)) : initialState} />;
}
