import { Text, View } from "nsh";
import { Popover } from "nsh/base";
import { syncStatusSummary } from "../console/cloud-model";
import { cloudState, syncBusy, syncNowFromShell } from "./cloud-state";
import { libraryFocusedRowId } from "./library-state";
import { navigate } from "./router";
import { Button } from "../ui/button";
import { Icon, type IconName, type IconTone } from "../ui/icon";
import { cn } from "../lib/utils";

function statusIcon(label: string, pending: number): { icon: IconName; tone: IconTone; spin: boolean } {
  if (label === "Checking cloud") return { icon: "LoaderCircle", tone: "muted", spin: true };
  if (label === "Cloud unavailable") return { icon: "CloudOff", tone: "muted", spin: false };
  if (label === "Local only") return { icon: "HardDrive", tone: "muted", spin: false };
  if (pending > 0) return { icon: "TriangleAlert", tone: "warn", spin: false };
  return { icon: "CheckCircle2", tone: "verified", spin: false };
}

function SummaryLine(props: { label: string; value: string }) {
  return (
    <View class="flex-row items-center justify-between gap-3">
      <Text class="text-[12px] text-muted">{props.label}</Text>
      <Text class="font-mono text-[11px] tabular-nums text-ink">{props.value}</Text>
    </View>
  );
}

/** Compact toolbar sync control: status label plus a native popover with queue details. */
export function SyncStatus() {
  const summary = () => syncStatusSummary(cloudState());
  const meta = () => statusIcon(summary().label, summary().pending);
  const trigger = () => (
    <View
      testID="cloud-chip"
      role="button"
      accessibilityLabel={`Cloud status: ${summary().label}. Open sync details`}
      class={cn(
        "h-8 shrink-0 flex-row items-center gap-1.5 rounded-md px-2 hover:bg-surface active:opacity-80",
        summary().pending > 0 ? "text-warn" : "text-muted",
      )}
    >
      <Icon
        name={meta().icon}
        size={14}
        tone={meta().tone}
        class={meta().spin ? "animate-spin" : undefined}
      />
      <Text class={cn("text-[12px] font-medium", summary().pending > 0 ? "text-warn" : "text-muted")}>
        {summary().label}
      </Text>
    </View>
  );
  return (
    <Popover
      placement="bottom"
      align="end"
      offset={6}
      popupClass="w-[300px] rounded-lg border border-rule bg-popover p-3.5 shadow-overlay"
      onOpenChange={(event) => {
        if (event.open) libraryFocusedRowId.set(null);
      }}
      trigger={trigger()}
    >
      <View class="gap-3">
        <View class="gap-1">
          <Text class="text-[13px] font-semibold text-ink">Cloud sync</Text>
          <Text class="text-[12px] leading-4 text-muted">
            {summary().connected
              ? (summary().remote ?? "remote configured")
              : summary().available
                ? "This device is local-only. Configure a remote in Settings or Cloud."
                : "Cloud status is unavailable. Local sessions stay available."}
          </Text>
        </View>
        <View class="gap-1.5 border-t border-rule pt-2.5">
          <SummaryLine label="Changed locally" value={String(summary().changed)} />
          <SummaryLine label="Missing locally" value={String(summary().missing)} />
          <SummaryLine label="Cloud only" value={String(summary().cloudOnly)} />
          <SummaryLine
            label="Generation"
            value={summary().connected ? String(summary().generation) : "—"}
          />
        </View>
        <View class="flex-row items-center gap-2 border-t border-rule pt-3">
          <Button
            variant="primary"
            size="sm"
            testID="sync-button"
            disabled={syncBusy()}
            busy={syncBusy()}
            onPress={() => {
              void syncNowFromShell();
            }}
          >
            <Icon
              name="RefreshCw"
              size={13}
              tone="accent-ink"
              class={syncBusy() ? "animate-spin" : undefined}
            />
            <Text class="text-[13px] font-medium">Sync now</Text>
          </Button>
          <Button
            variant="outline"
            size="sm"
            testID="cloud-open"
            onPress={() => navigate({ name: "cloud" })}
          >
            <Text class="text-[13px] font-medium">Open Cloud</Text>
          </Button>
        </View>
      </View>
    </Popover>
  );
}
