import { Text, View } from "nsh";
import { Tooltip } from "nsh/base";
import type { SessionState } from "../lib/types";
import { cn } from "../lib/utils";
import { Icon, type IconName, type IconTone } from "./icon";

type StampMeta = {
  label: string;
  description: string;
  icon: IconName;
  tone: IconTone;
  className: string;
  spin?: boolean;
};

const STAMPS: Record<SessionState, StampMeta> = {
  loading: {
    label: "CHECK",
    description: "checking cloud state",
    icon: "LoaderCircle",
    tone: "muted",
    className: "border-rule bg-surface text-muted",
    spin: true,
  },
  synced: {
    label: "BOTH",
    description: "synced locally and in cloud",
    icon: "CheckCircle2",
    tone: "verified",
    className: "border-verified/30 bg-verified/5 text-verified",
  },
  changed: {
    label: "BOTH*",
    description: "local changes pending upload",
    icon: "TriangleAlert",
    tone: "warn",
    className: "border-warn/30 bg-warn/5 text-warn",
  },
  local: {
    label: "LOCAL",
    description: "local only",
    icon: "HardDrive",
    tone: "muted",
    className: "border-rule bg-surface text-muted",
  },
  unavailable: {
    label: "N/A",
    description: "cloud state unavailable",
    icon: "CloudOff",
    tone: "muted",
    className: "border-rule bg-surface text-muted",
  },
};

export function StatusStamp(props: { state: SessionState }) {
  const meta = (): StampMeta => STAMPS[props.state] ?? STAMPS.unavailable;
  return (
    <View
      accessibilityLabel={meta().description}
      tooltip={
        <Tooltip class="rounded-sm border border-rule bg-card px-2 py-1 shadow-overlay">
          <Text class="text-[11px] text-ink">{meta().description}</Text>
        </Tooltip>
      }
      class={cn(
        "shrink-0 flex-row items-center gap-1 rounded-sm border px-1.5 py-0.5",
        meta().className,
      )}
    >
      <Icon
        name={meta().icon}
        size={12}
        tone={meta().tone}
        class={meta().spin ? "animate-spin" : undefined}
      />
      <Text class="font-mono text-[10px] uppercase leading-4 tracking-[0.06em]">{meta().label}</Text>
    </View>
  );
}
