import { Text, View } from "nsh";
import { Tab, Tabs as BaseTabs } from "nsh/base";
import { navigate } from "../app/router";
import {
  STUDIO_DESTINATIONS,
  revisionLabel,
  type StudioDestination,
  type StudioFork,
} from "../lib/studio";
import { Badge } from "../ui/badge";
import { Button, GlyphButton } from "../ui/button";
import { TextInput } from "../ui/input";
import { Panel, PanelHeader, PanelLabel } from "../ui/panel";
import { Icon, type IconName } from "../ui/icon";
import { ToolbarDivider, Tip } from "./studio-parts";

export type StudioDraftHeaderProps = {
  source: string;
  seedRevision: string | null;
  active: StudioDestination;
  destinationRevisions: Partial<Record<StudioDestination, string>>;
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
  // destinationRevisions is kept on the contract for parity with the previous
  // header; tabs deliberately show labels only (no revision hashes).
  void props.destinationRevisions;
  return (
    <Panel testID="studio-draft-header">
      <PanelHeader
        actions={
          <Button
            size="sm"
            variant="outline"
            disabled={props.busy}
            onPress={props.onRefreshViews}
            accessibilityLabel="Refresh saved views"
          >
            <Icon name="RefreshCw" size={14} tone="ink" />
            <Text class="text-xs font-medium">Views</Text>
          </Button>
        }
      >
        <View class="min-w-0 flex-1 shrink flex-row items-center gap-2">
          <Tip text="Back to session" class="shrink-0">
            <View
              class="h-7 w-7 shrink-0 flex-row items-center justify-center rounded-md active:opacity-70"
              accessibilityLabel="Back to session"
              role="link"
              onPress={() => navigate({ name: "session", id: props.source })}
            >
              <Icon name="ArrowLeft" size={14} tone="muted" />
            </View>
          </Tip>
          <PanelLabel class="hidden sm:inline">Source</PanelLabel>
          <Tip text={props.source || "—"} class="min-w-0 flex-1 shrink flex-row items-center">
            <Text class="min-w-0 flex-1 shrink truncate font-mono text-[11px] text-ink">
              {props.source || "—"}
            </Text>
          </Tip>
          <Text class="hidden shrink-0 font-mono text-[11px] tabular-nums text-muted sm:inline">
            {`Captured ${revisionLabel(props.seedRevision)}`}
          </Text>
        </View>
      </PanelHeader>

      <BaseTabs
        orientation="horizontal"
        accessibilityLabel="Studio destinations"
        indicatorClass="bottom-0 h-[2px] bg-accent"
        class="flex-row border-b border-rule px-4"
      >
        <Each of={STUDIO_DESTINATIONS} key={(destination) => destination.key}>
          {(destination) => (
            <Tab
              testID={`studio-dest-${destination().key}`}
              selected={destination().key === props.active}
              accessibilityLabel={destination().description}
              onPress={() => props.onSelectDestination(destination().key)}
              class="h-10 flex-row items-center gap-1.5 px-3 text-xs font-medium text-muted selected:text-ink"
            >
              <Icon
                name={destinationIcon(destination().key)}
                size={14}
                tone={destination().key === props.active ? "ink" : "muted"}
              />
              <Text class="text-xs font-medium">{destination().label}</Text>
            </Tab>
          )}
        </Each>
      </BaseTabs>
      <View class="flex-row flex-wrap items-center gap-1.5 border-b border-rule bg-surface/40 px-4 py-1.5">
        <Tip text={INDEPENDENT_DRAFTS_HELP} class="min-w-0 flex-1 shrink flex-row items-center gap-1.5">
          <Icon name="Info" size={14} tone="muted" />
          <Text class="min-w-0 flex-1 shrink truncate text-[11px] text-muted">
            Independent drafts — edits affect the active destination only
          </Text>
        </Tip>
      </View>

      <View class="flex-row flex-wrap items-center gap-1.5 px-4 py-2">
        <View class="flex-row items-center gap-1.5">
          <Text class="hidden text-[11px] text-muted sm:inline">Version</Text>
          <TextInput
            value={props.draftName}
            onChange={props.onRenameDraft}
            accessibilityLabel="Version name"
            class="h-7 w-44 text-xs sm:w-56"
          />
        </View>
        <Button
          size="sm"
          variant="primary"
          disabled={props.busy}
          onPress={props.onRequestSaveVersion}
          accessibilityLabel="Save version"
        >
          <Icon name="Save" size={14} tone="accent-ink" />
          <Text class="text-xs font-medium">Save version</Text>
        </Button>
        <ToolbarDivider />
        <Tip
          text={props.canStep ? "Move the saved view head back" : "Save the working revision before undoing"}
        >
          <Button
            size="sm"
            variant="outline"
            disabled={props.busy || !props.canStep}
            onPress={() => props.onHistoryStep("undo")}
            accessibilityLabel="Undo"
          >
            <Icon name="Undo2" size={14} tone="ink" />
            <Text class="text-xs font-medium">Undo</Text>
          </Button>
        </Tip>
        <Tip
          text={props.canStep ? "Move the saved view head forward" : "Save the working revision before redoing"}
        >
          <Button
            size="sm"
            variant="outline"
            disabled={props.busy || !props.canStep}
            onPress={() => props.onHistoryStep("redo")}
            accessibilityLabel="Redo"
          >
            <Icon name="Redo2" size={14} tone="ink" />
            <Text class="text-xs font-medium">Redo</Text>
          </Button>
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
            <Icon name="GitBranch" size={14} tone="ink" />
            <Text class="text-xs font-medium">Create local branch</Text>
          </Button>
        </Tip>
        <Tip text="Open the multi-parent branch graph, compare branches, merge selected turns and inspect checkpoint links">
          <Button
            size="sm"
            variant="outline"
            testID="studio-toggle-branches"
            class={props.branchesOpen ? "border-ink bg-surface" : undefined}
            onPress={props.onToggleBranches}
            accessibilityLabel="Branch graph"
          >
            <Icon name="GitFork" size={14} tone="ink" />
            <Text class="text-xs font-medium">Branch graph</Text>
          </Button>
        </Tip>
        <If when={props.busy}>
          <View class="flex-row items-center gap-1" role="status">
            <Icon name="LoaderCircle" size={12} tone="muted" class="animate-spin" />
            <Text class="text-[11px] text-muted">Working…</Text>
          </View>
        </If>
        <Text class="ml-auto shrink-0 font-mono text-[11px] tabular-nums text-muted">
          {`Draft ${revisionLabel(props.draftRevision)} · Head ${revisionLabel(props.viewHead)}`}
        </Text>
      </View>

      <If when={props.actionError}>
        <View
          role="alert"
          class="flex-row items-start gap-2 border-t border-rule bg-danger/5 px-4 py-2"
        >
          <Badge variant="danger" label="Error" class="mt-0.5" />
          <Text class="min-w-0 flex-1 text-[11px] leading-5 text-danger">
            {props.actionError}
          </Text>
          <GlyphButton icon="X" label="Dismiss error" tone="danger" onPress={props.onDismissError} />
        </View>
      </If>
      <If when={props.notice}>
        <View class="flex-row items-start gap-2 border-t border-rule bg-surface/50 px-4 py-2">
          <Icon name="Info" size={14} tone="muted" class="mt-0.5" />
          <Text class="min-w-0 flex-1 text-[11px] leading-5 text-muted">
            {props.notice}
          </Text>
          <GlyphButton icon="X" label="Dismiss notice" tone="muted" onPress={props.onDismissNotice} />
        </View>
      </If>
      <If when={props.branchResult}>
        {(result) => (
          <View class="flex-row flex-wrap items-start gap-2 border-t border-rule bg-verified/5 px-4 py-2">
            <Badge variant="verified" label="Local branch" class="mt-0.5" />
            <Text class="min-w-0 flex-1 text-[11px] leading-5 text-ink">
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
              <Text class="text-xs font-medium text-accent underline underline-offset-2">Open branch</Text>
            </View>
            <GlyphButton icon="X" label="Dismiss branch result" onPress={props.onDismissBranchResult} />
          </View>
        )}
      </If>
    </Panel>
  );
}
