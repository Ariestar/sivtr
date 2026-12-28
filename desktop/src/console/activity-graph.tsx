import {
  Canvas,
  computed,
  Text,
  token,
  View,
  type CanvasRenderingContext2D,
} from "nsh";
import type { Activity } from "../lib/attention";
import { cn } from "../lib/utils";
import { Icon, type IconName } from "../ui/icon";
import {
  activityColumnX,
  activityKindLabel,
  activityStateLabel,
  activityStateTone,
  layoutActivities,
  type ActivityGraphEdge,
  type ActivityGraphLayout,
  type ActivityGraphRow,
  type ActivityKind,
  type ActivityStateTone,
} from "./activity-layout";

const KIND_ICONS: Record<ActivityKind, IconName> = {
  agent: "Bot",
  subagent: "GitFork",
  terminal: "Terminal",
  tool: "Cpu",
  check: "CheckCircle2",
  other: "Activity",
};

const STATE_TEXT_CLASS: Record<ActivityStateTone, string> = {
  verified: "text-verified",
  warn: "text-warn",
  danger: "text-danger",
  muted: "text-muted",
};

type CanvasPalette = {
  rule: string;
  muted: string;
  ink: string;
  background: string;
  verified: string;
  warn: string;
  danger: string;
};

function activityTitle(row: ActivityGraphRow): string {
  const title = typeof row.activity.title === "string" ? row.activity.title.trim() : "";
  return title || row.id || "Untitled activity";
}

function activityMeta(activity: Activity): string {
  const parts: string[] = [];
  if (typeof activity.detail === "string" && activity.detail.trim()) {
    parts.push(activity.detail.trim());
  }
  if (typeof activity.participant === "string" && activity.participant.trim()) {
    parts.push(activity.participant.trim());
  }
  return parts.join(" · ");
}

function edgeStroke(edge: ActivityGraphEdge, palette: CanvasPalette): string {
  switch (edge.role) {
    case "wait":
      return palette.warn;
    case "return":
      return palette.ink;
    case "fork":
      return palette.muted;
    case "reference":
    case "parent":
      return palette.rule;
    default:
      return palette.muted;
  }
}

function drawActivityGraph(
  cx: CanvasRenderingContext2D,
  layout: ActivityGraphLayout,
  selectedId: string | undefined,
) {
  const { width, height } = cx.canvas;
  cx.clearRect(0, 0, width, height);
  if (layout.rows.length === 0) return;
  cx.lineCap = "round";
  cx.lineJoin = "round";

  const palette: CanvasPalette = {
    rule: token("rule"),
    muted: token("muted"),
    ink: token("ink"),
    background: token("background"),
    verified: token("verified"),
    warn: token("warn"),
    danger: token("danger"),
  };
  const rowHeight = layout.rowHeight;
  const xOf = (column: number) => activityColumnX(layout.mode, column);
  const midY = (row: number) => row * rowHeight + rowHeight / 2;

  // Stable lanes (graph) or indent guides and elbows (compact tree).
  cx.strokeStyle = palette.rule;
  cx.lineWidth = 1.5;
  for (const row of layout.rows) {
    const top = row.row * rowHeight;
    const bottom = top + rowHeight;
    const center = top + rowHeight / 2;
    for (const column of row.through) {
      const x = xOf(column);
      cx.beginPath();
      cx.moveTo(x, top);
      cx.lineTo(x, bottom);
      cx.stroke();
    }
    for (const column of row.top) {
      const x = xOf(column);
      cx.beginPath();
      cx.moveTo(x, top);
      cx.lineTo(x, center);
      cx.stroke();
    }
    for (const column of row.bottom) {
      const x = xOf(column);
      cx.beginPath();
      cx.moveTo(x, center);
      cx.lineTo(x, bottom);
      cx.stroke();
    }
    if (row.elbowFrom !== null) {
      cx.beginPath();
      cx.moveTo(xOf(row.elbowFrom), center);
      cx.lineTo(xOf(row.column), center);
      cx.stroke();
    }
  }

  // Fork, return and wait links, plus parent links that change lane.
  for (const edge of layout.edges) {
    if (!edge.drawn) continue;
    const x0 = xOf(edge.fromColumn);
    const y0 = midY(edge.fromRow);
    const x1 = xOf(edge.toColumn);
    const y1 = midY(edge.toRow);
    cx.strokeStyle = edgeStroke(edge, palette);
    cx.lineWidth = edge.role === "wait" ? 1.4 : 1.25;
    cx.beginPath();
    cx.moveTo(x0, y0);
    if (x0 === x1) {
      cx.lineTo(x1, y1);
    } else {
      const half = (y1 - y0) * 0.5;
      cx.bezierCurveTo(x0, y0 + half, x1, y1 - half, x1, y1);
    }
    cx.stroke();
  }

  // State-colored nodes with a selected ring.
  for (const row of layout.rows) {
    const x = xOf(row.column);
    const y = midY(row.row);
    const state = row.state;
    const selected = selectedId !== undefined && row.id === selectedId;
    const active =
      state === "running" || state === "waiting" || state === "failed";
    const fill =
      state === "running"
        ? palette.verified
        : state === "waiting"
          ? palette.warn
          : state === "failed"
            ? palette.danger
            : state === "completed"
              ? palette.muted
              : palette.background;
    if (active) {
      cx.globalAlpha = 0.22;
      cx.beginPath();
      cx.arc(x, y, 7, 0, Math.PI * 2);
      cx.fillStyle = fill;
      cx.fill();
      cx.globalAlpha = 1;
    }
    cx.beginPath();
    cx.arc(x, y, active ? 4 : 3.5, 0, Math.PI * 2);
    if (state === "cancelled" || state === "unknown") {
      cx.fillStyle = palette.background;
      cx.fill();
      cx.strokeStyle = palette.muted;
      cx.lineWidth = 1.4;
      cx.stroke();
    } else {
      cx.fillStyle = fill;
      cx.fill();
    }
    if (selected) {
      cx.beginPath();
      cx.arc(x, y, 8, 0, Math.PI * 2);
      cx.strokeStyle = palette.ink;
      cx.lineWidth = 1.2;
      cx.stroke();
    }
  }
}

function ActivityRowItem(props: {
  row: ActivityGraphRow;
  layout: ActivityGraphLayout;
  selected: boolean;
  compact: boolean;
  onSelect: (id: string) => void;
}) {
  const row = () => props.row;
  const layout = () => props.layout;
  const selected = () => props.selected;
  const compact = () => props.compact;
  const title = () => activityTitle(row());
  const meta = () => activityMeta(row().activity);
  const stateClass = () => STATE_TEXT_CLASS[activityStateTone(row().state)];
  const rowClass = () =>
    cn(
      "w-full min-w-0 border-b border-rule/70 last:border-b-0 active:opacity-85",
      selected() ? "bg-selection" : "hover:bg-surface/60",
      compact()
        ? "flex-row items-center gap-1.5"
        : "flex-col justify-center gap-0.5",
    );

  return (
    <View
      testID={`activity-row-${row().id}`}
      role="button"
      accessibilityLabel={`${title()}, ${activityKindLabel(row().kind)}, ${activityStateLabel(row().state)}`}
      accessibilityState={{ selected: selected() }}
      onPress={() => props.onSelect(row().id)}
      class={rowClass()}
      style={{
        height: layout().rowHeight,
        paddingLeft: layout().gutterWidth + 4,
        paddingRight: compact() ? 8 : 10,
        overflow: "hidden",
      }}
    >
      <If
        when={compact()}
        else={
          <>
            <View class="min-w-0 flex-row items-center gap-1.5">
              <Icon
                name={KIND_ICONS[row().kind]}
                size={12}
                tone={selected() ? "ink" : "muted"}
              />
              <Text
                class={cn(
                  "min-w-0 flex-1 shrink truncate text-[13px] leading-4",
                  selected() ? "font-semibold text-ink" : "font-medium text-ink",
                )}
              >
                {title()}
              </Text>
            </View>
            <View class="min-w-0 flex-row items-center gap-1.5">
              <Text class="shrink-0 text-[11px] leading-4 text-muted">
                {activityKindLabel(row().kind)}
              </Text>
              <Text class={cn("shrink-0 text-[11px] leading-4", stateClass())}>
                {activityStateLabel(row().state)}
              </Text>
              <If when={Boolean(meta())}>
                <Text class="min-w-0 flex-1 shrink truncate text-[11px] leading-4 text-muted">
                  {meta()}
                </Text>
              </If>
            </View>
          </>
        }
      >
        <Icon
          name={KIND_ICONS[row().kind]}
          size={12}
          tone={selected() ? "ink" : "muted"}
        />
        <Text
          class={cn(
            "min-w-0 flex-1 shrink truncate text-[12px] leading-4",
            selected() ? "font-semibold text-ink" : "text-ink",
          )}
        >
          {title()}
        </Text>
        <Text class={cn("shrink-0 text-[11px] leading-4", stateClass())}>
          {activityStateLabel(row().state)}
        </Text>
      </If>
    </View>
  );
}

/** Native git-lane activity graph (or compact tree) sized for the 290px rail. */
export function ActivityGraph(props: {
  activities: Activity[];
  selected?: string;
  onSelect: (id: string) => void;
  compact?: boolean;
}) {
  let previousLanes = new Map<string, number>();
  const layout = computed(() => {
    const next = layoutActivities(props.activities ?? [], {
      compact: Boolean(props.compact), previousLanes,
    });
    previousLanes = new Map(next.rows.map(row => [row.id, row.lane]));
    return next;
  });
  const selectedId = () => props.selected;
  const compact = () => Boolean(props.compact);

  return (
    <View testID="activity-graph" class="min-w-0 w-full flex-col">
      <If
        when={layout().rows.length > 0}
        else={
          <Text
            testID="activity-graph-empty"
            class="px-3 py-3 text-[12px] leading-5 text-muted"
          >
            No activity yet
          </Text>
        }
      >
        <View testID="activity-graph-rows" class="relative w-full min-w-0">
          <Each of={layout().rows} key={(row) => row.id}>
            {(row) => (
              <ActivityRowItem
                row={row()}
                layout={layout()}
                selected={selectedId() === row().id}
                compact={compact()}
                onSelect={props.onSelect}
              />
            )}
          </Each>
          <Canvas
            testID="activity-graph-canvas"
            style={{
              position: "absolute",
              left: 0,
              top: 0,
              width: layout().gutterWidth,
              height: layout().rows.length * layout().rowHeight,
              pointerEvents: "none",
              zIndex: 5,
            }}
            draw={(cx) => {
              drawActivityGraph(cx, layout(), selectedId());
            }}
          />
        </View>
      </If>
    </View>
  );
}
