import { Text, View, windowSize } from "nsh";
import type { Session } from "../lib/types";
import { workspaceLabel } from "../lib/utils";
import { Icon } from "./icon";
import { StatusStamp } from "./status-stamp";

function LibraryStateChip(props: { state: Session["libraryState"] }) {
  return (
    <View class="shrink-0 rounded-sm border border-rule bg-surface px-1.5 py-0.5">
      <Text class="font-mono text-[10px] uppercase leading-4 tracking-[0.06em] text-muted">
        {props.state}
      </Text>
    </View>
  );
}

/** Compact console row used by Overview and the Library table. */
export function SessionRow(props: {
  session: Session;
  onPress: () => void;
}) {
  return (
    <View
      testID={`session-row-${props.session.id}`}
      accessibilityLabel={`${props.session.callNumber} ${props.session.title}`}
      onPress={props.onPress}
      class="border-b border-rule/70 px-4 py-2.5 transition-colors hover:bg-surface active:opacity-90"
    >
      <View class="grid grid-cols-[minmax(0,1fr)_auto_14px] items-start gap-2 sm:grid-cols-[88px_minmax(0,1fr)_auto_14px] sm:items-center sm:gap-3">
        <Text class="hidden whitespace-nowrap font-mono text-[11px] tabular-nums text-muted sm:block">
          {props.session.callNumber}
        </Text>
        <View class="min-w-0 flex-1 shrink gap-0.5">
          <View class="flex-row items-start gap-1.5">
            <If when={props.session.starred}>
              <Icon name="Star" size={12} tone="ink" class="mt-0.5" />
            </If>
            <Text class="min-w-0 flex-1 shrink line-clamp-2 text-[13px] font-medium leading-5 text-ink">
              {props.session.title}
            </Text>
            <If when={props.session.libraryState !== "active"}>
              <LibraryStateChip state={props.session.libraryState} />
            </If>
          </View>
          <Text class="mt-0.5 truncate font-mono text-[11px] text-muted">
            {windowSize().width < 640 ? `${props.session.callNumber} · ` : ""}
            {props.session.provider} · {workspaceLabel(props.session.workspace)} · {props.session.records} {props.session.records === 1 ? "record" : "records"}
          </Text>
        </View>
        <StatusStamp state={props.session.state} />
        <Icon name="ArrowUpRight" size={14} tone="muted" class="hidden sm:block" />
      </View>
    </View>
  );
}
