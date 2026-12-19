import { Text, View } from "nsh";
import { Tab, Tabs as BaseTabs } from "nsh/base";
import { navigate } from "../app/router";
import {
  STUDIO_DESTINATIONS,
  revisionLabel,
  type StudioDestination,
  type StudioFork,
} from "../lib/studio";
import { Button, GlyphButton, IconButton } from "../ui/button";
import { TextInput } from "../ui/input";
import { Icon, type IconName } from "../ui/icon";
import { ToolbarDivider, Tip } from "./studio-parts";

export type StudioDraftHeaderProps = {
  source: string;
  seedRevision: string | null;
  active: StudioDestination;
  draftName: string;
  draftRevision: string;
  viewHead: string | null;
  canStep: boolean;
  canFork: boolean;
  busy: boolean;
  actionError: string | null;
  notice: string | null;
  branchResult: StudioFork | null;
  branchesOpen: boolean;
  onToggleBranches: () => void;
  onRefreshViews: () => void;
  onSelectDestination: (destination: StudioDestination) => void;
  onRenameDraft: (name: string) => void;
  onRequestSaveVersion: () => void;
  onHistoryStep: (kind: "undo" | "redo") => void;
  onRequestFork: () => void;
  onDismissError: () => void;
  onDismissNotice: () => void;
  onDismissBranchResult: () => void;
};

function destinationIcon(destination: StudioDestination): IconName {
  if (destination === "branch") return "GitBranch";
  if (destination === "cloud") return "Cloud";
  return "Share2";
}

const INDEPENDENT_DRAFTS_HELP =
  "Branch, Cloud, and Share are independent drafts. Switching tabs keeps each draft's items, revision, and saved view head; edits only affect the active draft.";

export function StudioDraftHeader(props: StudioDraftHeaderProps) {
  return (
    <View class="shrink-0 border-b border-rule bg-background" testID="studio-draft-header">
      <View class="h-11 flex-row items-center gap-2 px-3">
        <Tip text="Back to session" class="shrink-0">
          <View
            class="h-7 w-7 shrink-0 flex-row items-center justify-center rounded-md active:opacity-70 hover:bg-surface"
            accessibilityLabel="Back to session"
            role="link"
            onPress={() => navigate({ name: "session", id: props.source })}
          >
            <Icon name="ArrowLeft" size={14} tone="muted" />
          </View>
        </Tip>

        <Tip text={props.source || "—"} class="min-w-0 flex-1 flex-row items-center gap-2">
          <Text class="min-w-0 shrink truncate font-mono text-[11px] text-ink">
            {props.source || "—"}
          </Text>
          <Text class="hidden shrink-0 text-[11px] text-muted md:inline">
            {`Captured ${revisionLabel(props.seedRevision)}`}
          </Text>
        </Tip>

        <BaseTabs
          orientation="horizontal"
          accessibilityLabel="Studio destinations"
          indicatorClass="inset-y-0.5 rounded-sm bg-card shadow-sm"
          class="shrink-0 flex-row rounded-md border border-rule bg-surface p-0.5"
        >
          <Each of={STUDIO_DESTINATIONS} key={(destination) => destination.key}>
            {(destination) => (
              <Tab
                testID={`studio-dest-${destination().key}`}
                selected={destination().key === props.active}
                accessibilityLabel={destination().description}
                onPress={() => props.onSelectDestination(destination().key)}
                class="h-7 flex-row items-center gap-1.5 rounded-sm px-2.5 text-[12px] font-medium text-muted selected:text-ink"
              >
                <Icon
                  name={destinationIcon(destination().key)}
                  size={13}
                  tone={destination().key === props.active ? "ink" : "muted"}
                />
                <Text class="text-[12px] font-medium">{destination().label}</Text>
              </Tab>
            )}
          </Each>
        </BaseTabs>

        <If when={props.busy}>
          <View class="flex-row items-center gap-1" role="status">
            <Icon name="LoaderCircle" size={12} tone="muted" class="animate-spin" />
            <Text class="hidden text-[11px] text-muted sm:inline">Working…</Text>
          </View>
        </If>
        <Text class="hidden shrink-0 font-mono text-[11px] tabular-nums text-muted lg:inline">
          {`Draft ${revisionLabel(props.draftRevision)} · Head ${revisionLabel(props.viewHead)}`}
        </Text>
      </View>

      <View class="flex-row flex-wrap items-center gap-2 border-t border-rule/60 bg-surface/30 px-3 py-1.5">
        <View class="flex-row items-center gap-1.5">
          <Text class="text-[11px] text-muted">Version</Text>
          <TextInput
            value={props.draftName}
            onChange={props.onRenameDraft}
            accessibilityLabel="Version name"
            class="h-7 w-44 text-[12px] sm:w-56"
          />
        </View>
        <Button
          size="sm"
          variant="primary"
          disabled={props.busy}
          onPress={props.onRequestSaveVersion}
          accessibilityLabel="Save version"
        >
          <Icon name="Save" size={13} tone="accent-ink" />
          <Text class="text-[12px] font-medium">Save version</Text>
        </Button>

        <ToolbarDivider />
        <Tip
          text={props.canStep ? "Move the saved view head back" : "Save the working revision before undoing"}
        >
          <IconButton
            icon="Undo2"
            label="Undo"
            variant="ghost"
            class="h-7 w-7"
            iconSize={14}
            disabled={props.busy || !props.canStep}
            onPress={() => props.onHistoryStep("undo")}
          />
        </Tip>
        <Tip
          text={props.canStep ? "Move the saved view head forward" : "Save the working revision before redoing"}
        >
          <IconButton
            icon="Redo2"
            label="Redo"
            variant="ghost"
            class="h-7 w-7"
            iconSize={14}
            disabled={props.busy || !props.canStep}
            onPress={() => props.onHistoryStep("redo")}
          />
        </Tip>

        <ToolbarDivider />
        <Tip text="Create a new local archive session from the active draft revision">
          <Button
            size="sm"
            variant="outline"
            disabled={props.busy || !props.canFork}
            onPress={props.onRequestFork}
            accessibilityLabel="Create local branch"
          >
            <Icon name="GitBranch" size={13} tone="ink" />
            <Text class="text-[12px] font-medium">Create local branch</Text>
          </Button>
        </Tip>

        <Tip
          text={INDEPENDENT_DRAFTS_HELP}
          class="min-w-0 flex-1 shrink flex-row items-center gap-1.5"
        >
          <Icon name="Info" size={12} tone="muted" />
          <Text class="min-w-0 flex-1 shrink truncate text-[11px] text-muted">
            Independent drafts — edits affect the active destination only
          </Text>
        </Tip>

        <Tip text="Refresh saved views">
          <Button
            size="sm"
            variant="ghost"
            disabled={props.busy}
            onPress={props.onRefreshViews}
            accessibilityLabel="Refresh saved views"
          >
            <Icon name="RefreshCw" size={13} tone="muted" />
            <Text class="text-[12px] font-medium">Views</Text>
          </Button>
        </Tip>
        <Tip text="Open the branch graph, compare branches, merge selected turns and inspect checkpoint links">
          <Button
            size="sm"
            variant={props.branchesOpen ? "default" : "ghost"}
            testID="studio-toggle-branches"
            disabled={props.busy}
            onPress={props.onToggleBranches}
            accessibilityLabel="Branch graph"
          >
            <Icon
              name="GitFork"
              size={13}
              tone={props.branchesOpen ? "accent-ink" : "muted"}
            />
            <Text class="text-[12px] font-medium">Branch graph</Text>
          </Button>
        </Tip>
      </View>

      <If when={props.actionError}>
        {(error) => (
          <View
            role="alert"
            class="flex-row items-center gap-2 border-t border-rule bg-danger/5 px-3 py-1.5"
          >
            <Icon name="TriangleAlert" size={12} tone="danger" />
            <Text class="min-w-0 flex-1 text-[12px] leading-5 text-danger">{error()}</Text>
            <GlyphButton icon="X" label="Dismiss error" tone="danger" onPress={props.onDismissError} />
          </View>
        )}
      </If>
      <If when={props.notice}>
        {(notice) => (
          <View class="flex-row items-center gap-2 border-t border-rule bg-surface/40 px-3 py-1.5">
            <Icon name="Info" size={12} tone="muted" />
            <Text class="min-w-0 flex-1 text-[12px] leading-5 text-muted">{notice()}</Text>
            <GlyphButton icon="X" label="Dismiss notice" onPress={props.onDismissNotice} />
          </View>
        )}
      </If>
      <If when={props.branchResult}>
        {(result) => (
          <View class="flex-row flex-wrap items-center gap-2 border-t border-rule bg-verified/5 px-3 py-1.5">
            <Icon name="GitBranch" size={12} tone="verified" />
            <Text class="min-w-0 flex-1 text-[12px] leading-5 text-ink">
              {"Local branch session "}
              <Text class="font-mono text-[11px]">{result().session_id}</Text>
              {" was created from "}
              <Text class="font-mono text-[11px]">{revisionLabel(result().revision)}</Text>
              {". It was written to the local archive; nothing was uploaded, shared, or sent to a provider by this action."}
            </Text>
            <View
              class="shrink-0 flex-row items-center rounded-sm px-1 py-0.5 active:opacity-70"
              role="link"
              accessibilityLabel="Open branch"
              onPress={() => navigate({ name: "studio", source: result().session_id })}
            >
              <Text class="text-[12px] font-medium text-accent underline underline-offset-2">
                Open branch
              </Text>
            </View>
            <GlyphButton icon="X" label="Dismiss branch result" onPress={props.onDismissBranchResult} />
          </View>
        )}
      </If>
    </View>
  );
}