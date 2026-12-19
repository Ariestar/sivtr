import { resource, Text, View } from "nsh";
import { navigate } from "../app/router";
import { getSessionPage, type SessionPage } from "../lib/sivtr";
import type { Session } from "../lib/types";
import { Badge } from "../ui/badge";
import { Button } from "../ui/button";
import { EmptyState, Skeleton } from "../ui/empty-state";
import { Icon } from "../ui/icon";
import { Panel, PanelBody, PanelHeader } from "../ui/panel";

const WORKFLOW = [
  {
    step: "01",
    title: "Choose a session",
    description: "Pick a recent session below or browse the library to capture its local history.",
  },
  {
    step: "02",
    title: "Edit, branch, or compose",
    description: "Keep, exclude, reorder, mask fields, compare branches, or place sessions side by side.",
  },
  {
    step: "03",
    title: "Save or distribute",
    description: "Save a named version locally, prepare a frozen cloud upload, or build a fixed share snapshot.",
  },
];

function errorText(error: unknown): string {
  if (error instanceof Error && error.message) return error.message;
  return "Could not load recent sessions.";
}

function LandingRow(props: { session: Session }) {
  const title = () => props.session.title || props.session.id;
  return (
    <View
      class="flex-row flex-wrap items-center gap-x-4 gap-y-2 border-b border-rule px-4 py-3 last:border-b-0 hover:bg-surface/60"
      accessibilityLabel={title()}
    >
      <View class="min-w-0 flex-1 shrink gap-0.5">
        <View class="min-w-0 flex-row items-center gap-2">
          <Text class="min-w-0 flex-1 shrink truncate text-[13px] font-medium text-ink">{title()}</Text>
          <Badge label={props.session.provider} />
        </View>
        <View class="mt-0.5 min-w-0 flex-row items-center gap-x-2">
          <Text
            class="min-w-0 flex-1 shrink truncate font-mono text-[11px] text-muted"
            style={{ numberOfLines: 1 }}
          >
            {props.session.id}
          </Text>
          <Text class="shrink-0 font-mono text-[11px] text-muted">·</Text>
          <Text class="shrink-0 font-mono text-[11px] tabular-nums text-muted">
            {`${props.session.records} records`}
          </Text>
          <If when={props.session.updatedAt}>
            <View class="shrink-0 flex-row items-center gap-x-2">
              <Text class="font-mono text-[11px] text-muted">·</Text>
              <Text class="font-mono text-[11px] tabular-nums text-muted">
                {props.session.updatedAt.slice(0, 10)}
              </Text>
            </View>
          </If>
        </View>
      </View>
      <Button
        variant="outline"
        size="sm"
        testID={`studio-open-${props.session.id}`}
        accessibilityLabel={`Open ${title()} in Studio`}
        onPress={() => navigate({ name: "studio", source: props.session.id })}
      >
        <Text class="text-xs font-medium">Open in Studio</Text>
      </Button>
    </View>
  );
}

export function StudioLanding() {
  const recent = resource<SessionPage>(async () => getSessionPage({ sort: "recent", limit: 12 }));
  const sessions = () => recent()?.sessions ?? [];
  const total = () => recent()?.total;

  return (
    <View class="gap-4" testID="studio-landing">
      <Panel>
        <PanelHeader icon="Clapperboard" title="Session Studio" meta="local workspace" />
        <PanelBody class="gap-4 p-4">
          <Text class="max-w-2xl text-[13px] leading-5 text-muted">
            Turn any captured session into a local working draft. Shape it for Branch, Cloud, or Share without changing
            the original capture — editing stays local, and no provider is launched.
          </Text>
          <View class="grid grid-cols-1 border-y border-rule sm:grid-cols-3">
            <Each of={WORKFLOW} key={(entry) => entry.step}>
              {(entry, index) => (
                <View
                  class={
                    index() > 0
                      ? "min-w-0 flex-1 gap-0.5 border-t border-rule px-3 py-3 sm:border-t-0 sm:border-l sm:border-rule"
                      : "min-w-0 flex-1 gap-0.5 px-3 py-3"
                  }
                >
                  <Text class="font-mono text-[11px] tabular-nums text-muted">{entry().step}</Text>
                  <Text class="mt-0.5 text-[13px] font-medium text-ink">{entry().title}</Text>
                  <Text class="mt-0.5 text-[11px] leading-5 text-muted">{entry().description}</Text>
                </View>
              )}
            </Each>
          </View>
          <View class="flex-row items-center gap-1.5">
            <Icon name="ShieldCheck" size={14} tone="muted" />
            <Text class="min-w-0 flex-1 text-[11px] leading-5 text-muted">
              Local editing only · captured sources stay unchanged · no provider launch or automatic upload.
            </Text>
          </View>
        </PanelBody>
      </Panel>

      <Panel>
        <PanelHeader
          icon="Database"
          title="Recent sessions"
          meta={total() !== undefined ? `${total()} total` : undefined}
          actions={
            <Button variant="outline" size="sm" onPress={() => navigate({ name: "library" })}>
              <Text class="text-xs font-medium">Browse library</Text>
            </Button>
          }
        />
        <If
          when={recent.error()}
          else={
            <If
              when={recent()}
              else={
                <View accessibilityLabel="Loading recent sessions">
                  <Each of={[0, 1, 2, 3]} key={(row) => row}>
                    {(row) => (
                      <View class="flex-row items-center gap-4 border-b border-rule px-4 py-3 last:border-b-0">
                        <View class="min-w-0 flex-1 gap-1.5">
                          <Skeleton width="50%" height={14} />
                          <Skeleton width="33%" height={10} />
                        </View>
                        <Skeleton width={112} height={28} />
                      </View>
                    )}
                  </Each>
                </View>
              }
            >
              {(page) => (
                <If
                  when={page().sessions.length > 0}
                  else={
                    <EmptyState
                      icon="LibraryBig"
                      title="No sessions yet"
                      description="Capture terminal or agent sessions, then return here to open one in Studio."
                      action={
                        <Button variant="outline" size="sm" onPress={() => navigate({ name: "library" })}>
                          <Text class="text-xs font-medium">Browse library</Text>
                        </Button>
                      }
                    />
                  }
                >
                  <View>
                    <Each of={sessions()} key={(session) => session.id}>
                      {(session) => <LandingRow session={session()} />}
                    </Each>
                  </View>
                </If>
              )}
            </If>
          }
        >
          {(error) => (
            <View class="flex-row flex-wrap items-center gap-3 px-4 py-6" role="alert">
              <Text class="min-w-0 flex-1 text-xs text-danger">{errorText(error())}</Text>
              <Button variant="outline" size="sm" onPress={recent.refetch}>
                <Icon name="RefreshCw" size={14} tone="ink" />
                <Text class="text-xs font-medium">Retry</Text>
              </Button>
            </View>
          )}
        </If>
      </Panel>
    </View>
  );
}
