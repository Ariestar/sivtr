import {
  Canvas,
  computed,
  Text,
  token,
  View,
  type CanvasRenderingContext2D,
} from "nsh";
import {
  buildVersionGraph,
  shortHash,
  versionParentsText,
  versionRelationLabel,
} from "../console/thread-model";
import type { ThreadVersion } from "../lib/thread";
import { Badge } from "../ui/badge";
import { Button } from "../ui/button";
import { Icon } from "../ui/icon";

export const VERSION_ROW_HEIGHT = 136;
const VERSION_LANE_WIDTH = 18;

function drawVersionGraph(
  cx: CanvasRenderingContext2D,
  graph: ReturnType<typeof buildVersionGraph>,
  activeId: string | undefined,
  rowHeight: number,
) {
  const { width, height } = cx.canvas;
  cx.clearRect(0, 0, width, height);
  cx.lineCap = "round";
  cx.lineJoin = "round";
  const line = token("rule");
  const ink = token("ink");
  const muted = token("muted");
  const background = token("background");
  const laneX = (lane: number) => lane * VERSION_LANE_WIDTH + VERSION_LANE_WIDTH / 2;

  for (let index = 0; index < graph.rows.length; index += 1) {
    const row = graph.rows[index];
    if (!row) continue;
    const top = index * rowHeight;
    const mid = top + rowHeight / 2;
    const bottom = top + rowHeight;

    cx.strokeStyle = line;
    cx.lineWidth = 1.5;
    for (const lane of row.through) {
      cx.beginPath();
      cx.moveTo(laneX(lane), top);
      cx.lineTo(laneX(lane), bottom);
      cx.stroke();
    }
    for (const lane of row.top) {
      cx.beginPath();
      cx.moveTo(laneX(lane), top);
      cx.lineTo(laneX(lane), mid);
      cx.stroke();
    }
    for (const lane of row.bottom) {
      cx.beginPath();
      cx.moveTo(laneX(lane), mid);
      cx.lineTo(laneX(lane), bottom);
      cx.stroke();
    }
    for (const edge of row.edges) {
      const fromX = laneX(edge.from);
      const toX = laneX(edge.to);
      if (fromX === toX) continue;
      cx.beginPath();
      cx.moveTo(fromX, mid);
      cx.bezierCurveTo(fromX, mid + 10, toX, mid - 10, toX, mid);
      cx.stroke();
    }

    const x = laneX(row.lane);
    const active = activeId === row.version.id;
    const head = row.version.is_head === true;
    cx.beginPath();
    cx.arc(x, mid, active ? 4.5 : head ? 4 : 3.5, 0, Math.PI * 2);
    if (head || active) {
      cx.fillStyle = ink;
      cx.fill();
    } else {
      cx.fillStyle = background;
      cx.fill();
      cx.strokeStyle = muted;
      cx.lineWidth = 1.5;
      cx.stroke();
    }
    if (active) {
      cx.beginPath();
      cx.arc(x, mid, 7.5, 0, Math.PI * 2);
      cx.strokeStyle = ink;
      cx.lineWidth = 1.2;
      cx.stroke();
    }
  }
}

/** Compact Git-lane Version graph for the Thread Room right rail. */
export function RoomVersionGraph(props: {
  versions: ThreadVersion[];
  loading: boolean;
  errorMessage: string;
  headVersion: string;
  viewingVersion?: string;
  actionBusy: string | null;
  onRetry: () => void;
  onView: (version: ThreadVersion) => void;
  onRestore: (version: ThreadVersion) => void;
  onFork: (version: ThreadVersion) => void;
}) {
  const versions = () => props.versions;
  const graph = computed(() => buildVersionGraph(versions()));
  const activeId = () => props.viewingVersion ?? props.headVersion;
  const graphWidth = () => Math.max(22, graph().laneCount * VERSION_LANE_WIDTH + 8);
  const graphHeight = () => graph().rows.length * VERSION_ROW_HEIGHT;

  return (
    <View testID="room-version-graph" class="min-w-0 w-full flex-col">
      <If when={props.errorMessage.length > 0 && versions().length === 0}>
        <View class="gap-2 px-3 py-3">
          <Text class="text-[11px] leading-4 text-danger">{props.errorMessage}</Text>
          <Button variant="outline" size="sm" onPress={props.onRetry}>
            <Text class="text-[11px] font-medium">Retry versions</Text>
          </Button>
        </View>
      </If>
      <If when={versions().length === 0 && props.errorMessage.length === 0}>
        <View class="px-3 py-3">
          <If when={props.loading}>
            <Text class="text-[11px] text-muted">Loading Versions…</Text>
          </If>
          <If when={!props.loading}>
            <Text class="text-[11px] text-muted">No Versions yet.</Text>
          </If>
        </View>
      </If>
      <If when={versions().length > 0}>
        <View testID="version-graph" class="relative w-full min-w-0">
          <Each of={graph().rows} key={(row) => row.version.id}>
            {(row) => (
              <View
                testID={`version-${row().version.id}`}
                class="gap-1 border-b border-rule/70 pr-2 hover:bg-surface/40 last:border-b-0"
                style={{
                  height: VERSION_ROW_HEIGHT,
                  paddingLeft: graphWidth() + 6,
                  paddingTop: 6,
                  paddingBottom: 6,
                  overflow: "hidden",
                }}
              >
                <View class="flex-row items-center gap-1.5">
                  <Text class="shrink-0 font-mono text-[11px] font-semibold text-ink">
                    {shortHash(row().version.id, 10)}
                  </Text>
                  <If
                    when={
                      row().version.is_head === true ||
                      row().version.id === props.headVersion
                    }
                  >
                    <Badge variant="verified" label="Head" />
                  </If>
                  <Badge
                    variant="default"
                    label={versionRelationLabel(row().version.relation)}
                  />
                </View>
                <View class="flex-row items-center gap-1.5">
                  <Text class="min-w-0 flex-1 shrink truncate text-[10px] text-muted">
                    {versionParentsText(row().version.parents ?? [])}
                  </Text>
                  <Text class="shrink-0 text-[10px] text-muted">
                    · {(row().version.turns ?? []).length} Turn(s)
                  </Text>
                </View>
                <Text class="min-w-0 truncate text-[11px] leading-4 text-ink">
                  {row().version.message || row().version.created_by}
                </Text>
                <View class="h-[22px] flex-row flex-wrap items-center gap-1 overflow-hidden">
                  <Each of={row().version.labels ?? []} key={(label) => label}>
                    {(label) => <Badge variant="default" label={label()} />}
                  </Each>
                  <Each
                    of={row().version.annotations ?? []}
                    key={(annotation) => `${annotation.kind}-${annotation.position}`}
                  >
                    {(annotation) => (
                      <Badge
                        variant="default"
                        label={`${annotation().kind}:${annotation().position}${annotation().label ? ` ${annotation().label}` : ""}`}
                      />
                    )}
                  </Each>
                </View>
                <View class="flex-row items-center gap-1.5">
                  <Button
                    variant="outline"
                    size="sm"
                    class="h-6 px-2"
                    testID={`view-version-${shortHash(row().version.id)}`}
                    onPress={() => props.onView(row().version)}
                  >
                    <Text class="text-[11px] font-medium">View</Text>
                  </Button>
                  <Button
                    variant="outline"
                    size="sm"
                    class="h-6 px-2"
                    testID={`restore-version-${shortHash(row().version.id)}`}
                    disabled={props.actionBusy !== null}
                    onPress={() => props.onRestore(row().version)}
                  >
                    <Text class="text-[11px] font-medium">Restore</Text>
                  </Button>
                  <Button
                    variant="ghost"
                    size="sm"
                    class="h-6 px-2"
                    testID={`fork-version-${shortHash(row().version.id)}`}
                    disabled={props.actionBusy !== null}
                    onPress={() => props.onFork(row().version)}
                  >
                    <Text class="text-[11px] font-medium">Fork</Text>
                  </Button>
                  <View class="flex-1" />
                  <Icon name="GitBranch" size={11} tone="muted" />
                </View>
              </View>
            )}
          </Each>
          <Canvas
            testID="version-graph-canvas"
            style={{
              position: "absolute",
              left: 0,
              top: 0,
              width: graphWidth(),
              height: graphHeight(),
              pointerEvents: "none",
              zIndex: 5,
            }}
            draw={(cx) => {
              drawVersionGraph(cx, graph(), activeId(), VERSION_ROW_HEIGHT);
            }}
          />
        </View>
      </If>
    </View>
  );
}
