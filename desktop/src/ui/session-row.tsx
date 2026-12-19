import type { PressEvent, ViewRef } from "nsh";
import { Text, View } from "nsh";
import type { Session } from "../lib/types";
import { cn, workspaceLabel } from "../lib/utils";
import { updatedLabel } from "../console/common";
import { Icon } from "./icon";
import { StatusStamp } from "./status-stamp";

function LibraryStateChip(props: { state: Session["libraryState"] }) {
  return (
    <View class="shrink-0 rounded-full border border-rule bg-surface px-1.5 py-0.5">
      <Text class="text-[11px] leading-4 text-muted">{props.state}</Text>
    </View>
  );
}

/** Native Library list row: title, provenance meta, cloud state and selection wash. */
export function SessionRow(props: {
  session: Session;
  selected?: boolean;
  onPress: (event: PressEvent) => void;
  onFocus?: () => void;
  onBlur?: () => void;
  testID?: string;
  rowRef?: ViewRef | ((node: ViewRef) => void);
}) {
  return (
    <View
      ref={props.rowRef}
      testID={props.testID ?? `library-session-${props.session.id}`}
      role="option"
      accessibilityLabel={props.session.title}
      accessibilityState={{ selected: props.selected === true }}
      focusable
      onPress={props.onPress}
      onFocus={props.onFocus}
      onBlur={props.onBlur}
      class={cn(
        "mx-1.5 my-0.5 flex-row items-start gap-2 rounded-md px-2.5 py-2 active:opacity-90",
        props.selected === true ? "bg-selection" : "hover:bg-surface",
      )}
    >
      <View class="min-w-0 flex-1 gap-0.5">
        <View class="flex-row items-start gap-1.5">
          <If when={props.session.starred}>
            <Icon name="Star" size={12} tone="muted" class="mt-0.5" accessibilityLabel="Starred" />
          </If>
          <Text class="min-w-0 flex-1 shrink line-clamp-2 text-[13px] font-medium leading-5 text-ink">
            {props.session.title}
          </Text>
          <If when={props.session.libraryState !== "active"}>
            <LibraryStateChip state={props.session.libraryState} />
          </If>
        </View>
        <Text class="truncate text-[12px] leading-4 text-muted">
          {`${props.session.provider} · ${workspaceLabel(props.session.workspace)} · ${props.session.records} ${props.session.records === 1 ? "record" : "records"}`}
        </Text>
      </View>
      <View class="shrink-0 items-end gap-1">
        <StatusStamp state={props.session.state} />
        <Text class="whitespace-nowrap text-[11px] tabular-nums text-muted">
          {updatedLabel(props.session.updatedAt)}
        </Text>
      </View>
    </View>
  );
}
