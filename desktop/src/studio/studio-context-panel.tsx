import { Scroll, Text, View } from "nsh";
import { revisionLabel, type StudioContext } from "../lib/studio";
import { Badge } from "../ui/badge";
import { Button } from "../ui/button";
import { TextInput } from "../ui/input";
import { Disclosure, WarnNote } from "./studio-parts";

export const CONTEXT_MAX_TOKENS = 1_000_000;

export type StudioContextPanelProps = {
  contextBudget: string;
  onContextBudgetChange: (value: string) => void;
  contextPreview: { revision: string; preview: StudioContext } | null;
  stale: boolean;
  busy: boolean;
  onPreviewContext: () => void;
};

function costLabel(preview: StudioContext): string {
  const { cost } = preview;
  if (cost.priced && cost.cost_microdollars !== null) {
    return `$${(cost.cost_microdollars / 1_000_000).toFixed(4)}`;
  }
  if (!cost.model) return "—";
  return cost.note ?? "unpriced";
}

function Metric(props: { label: string; value: string }) {
  return (
    <View class="min-w-0 gap-0.5">
      <Text class="text-muted text-[11px] leading-5">{props.label}</Text>
      <Text class="font-mono text-[11px] leading-5 text-ink">{props.value}</Text>
    </View>
  );
}

export function StudioContextPanel(props: StudioContextPanelProps) {
  return (
    <View class="gap-3" testID="studio-context-panel">
      <View class="flex-row flex-wrap items-center gap-2">
        <Badge variant="warning" label="Not sent" />
        <Text class="font-mono text-[11px] text-muted">Context preview</Text>
      </View>
      <Text class="text-[11px] leading-5 text-muted">
        Renders the active draft as rebuild context with an optional token budget. Read-only: no model runs, no
        command starts, and nothing leaves this device.
      </Text>
      <View class="flex-row items-end gap-1.5">
        <View class="min-w-0 flex-1 gap-1">
          <Text class="text-[11px] leading-5 text-muted">Token budget</Text>
          <TextInput
            value={props.contextBudget}
            onChange={props.onContextBudgetChange}
            onSubmit={() => props.onPreviewContext()}
            accessibilityLabel="Context token budget"
            maxLength={7}
            class="font-mono text-[11px]"
          />
        </View>
        <Button variant="outline" disabled={props.busy} onPress={props.onPreviewContext}>
          <Text class="text-xs font-medium">Preview context</Text>
        </Button>
      </View>
      <If when={props.stale}>
        <WarnNote>
          {`This preview belongs to revision ${revisionLabel(props.contextPreview?.revision)}; the active draft has changed.`}
        </WarnNote>
      </If>
      <If
        when={props.contextPreview}
        else={
          <View class="border-y border-rule py-5">
            <Text class="text-center text-xs text-muted">
              No context preview yet. Previewing estimates tokens for the current draft revision.
            </Text>
          </View>
        }
      >
        {(current) => (
          <View class="gap-2.5 border-t border-rule pt-3">
            <View class="grid grid-cols-2 gap-x-3 gap-y-1.5">
              <Metric label="runtime" value={current().preview.runtime.mode} />
              <Metric label="estimated tokens" value={String(current().preview.budget.estimated_tokens)} />
              <Metric label="budget" value={String(current().preview.budget.limit_tokens ?? "—")} />
              <Metric label="truncated" value={current().preview.budget.truncated ? "yes" : "no"} />
              <Metric label="dropped items" value={String(current().preview.budget.dropped.length)} />
              <Metric
                label="included items"
                value={`${current().preview.selection.included} / ${current().preview.selection.total}`}
              />
              <Metric label="estimated cost" value={costLabel(current().preview)} />
            </View>
            <Text class="text-[11px] leading-5 text-muted">
              {current().preview.runtime.reason}
            </Text>
            <If when={current().preview.notice}>
              <WarnNote>{current().preview.notice}</WarnNote>
            </If>
            <If
              when={current().preview.context_text}
              else={
                <Text class="text-[11px] leading-5 text-muted">
                  {current().preview.runtime.mode === "native"
                    ? "Native resume loads provider history; the archived items are reference only."
                    : "The preview has no context text."}
                </Text>
              }
            >
              <Disclosure
                label="Context text"
                header={<Text class="text-xs font-medium text-muted">Context text</Text>}
                contentClass="mt-2"
              >
                <Scroll class="max-h-72 shrink-0 rounded-sm bg-surface" contentClass="p-2">
                  <Text class="font-mono text-[11px] leading-5 text-ink/85">
                    {current().preview.context_text ?? ""}
                  </Text>
                </Scroll>
              </Disclosure>
            </If>
            <If when={current().preview.loss.length > 0}>
              <View class="gap-1 border-t border-rule pt-2.5">
                <Text class="text-xs font-medium text-ink">Not carried</Text>
                <Each of={current().preview.loss} key={(line, index) => index}>
                  {(line) => (
                    <Text class="text-[11px] leading-5 text-muted">{`• ${line()}`}</Text>
                  )}
                </Each>
              </View>
            </If>
          </View>
        )}
      </If>
    </View>
  );
}
