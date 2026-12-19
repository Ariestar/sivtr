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
    label: "Checking",
    description: "checking cloud state",
    icon: "LoaderCircle",
    tone: "muted",
    className: "text-muted",
    spin: true,
  },
  synced: {
    label: "Synced",
    description: "synced locally and in cloud",
    icon: "CheckCircle2",
    tone: "verified",
    className: "text-verified",
  },
  changed: {
    label: "Pending",
    description: "local changes pending upload",
    icon: "TriangleAlert",
    tone: "warn",
    className: "text-warn",
  },
  local: {
    label: "Local",
    description: "local only",
    icon: "HardDrive",
    tone: "muted",
    className: "text-muted",
  },
  unavailable: {
    label: "Unknown",
    description: "cloud state unavailable",
    icon: "CloudOff",
    tone: "muted",
    className: "text-muted",
  },
};

/** Quiet inline cloud-state indicator used on rows and in the reader header. */
export function StatusStamp(props: { state: SessionState }) {
  const meta = (): StampMeta => STAMPS[props.state] ?? STAMPS.unavailable;
  return (
    <View
      accessibilityLabel={meta().description}
      tooltip={
        <Tooltip class="rounded-md border border-rule bg-popover px-2 py-1 shadow-overlay">
          <Text class="text-[11px] text-ink">{meta().description}</Text>
        </Tooltip>
      }
      class={cn("shrink-0 flex-row items-center gap-1", meta().className)}
    >
      <Icon
        name={meta().icon}
        size={12}
        tone={meta().tone}
        class={meta().spin ? "animate-spin" : undefined}
      />
      <Text class={cn("text-[11px] leading-4", meta().className)}>{meta().label}</Text>
    </View>
  );
}
