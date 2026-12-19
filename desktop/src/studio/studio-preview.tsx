import { computed, Scroll, Text, View } from "nsh";
import {
  revisionLabel,
  studioItemBody,
  type StudioDestination,
  type StudioItem,
} from "../lib/studio";
import { itemDisplayTitle } from "../lib/studio-editor";
import { Badge } from "../ui/badge";
import { Icon } from "../ui/icon";

const PREVIEW_ITEM_LIMIT = 80;
const PREVIEW_TEXT_LIMIT = 3_000;

const DESTINATION_PREVIEW: Record<StudioDestination, string> = {
  branch: "Branch preview — a local named view on this device. Saving does not create a repository branch, push to a remote, or upload anything.",
  cloud: "Cloud preview — nothing has been uploaded. Saving writes a local named view only; no cloud target is contacted.",
  share: "Share preview — no link exists and nothing has been sent. Saving writes a local named view only.",
};

function previewText(item: StudioItem): string {
  const body = studioItemBody(item);
  if (!body) return "No text projection for this item; inspect the raw value.";
  return body.length > PREVIEW_TEXT_LIMIT
    ? `${body.slice(0, PREVIEW_TEXT_LIMIT)}\n… [truncated for preview]`
    : body;
}

export type StudioPreviewProps = {
  destination: StudioDestination;
  revision: string;
  items: StudioItem[];
};

export function StudioPreview(props: StudioPreviewProps) {
  const previewItems = computed(() => props.items.slice(0, PREVIEW_ITEM_LIMIT));
  return (
    <View class="gap-3" testID="studio-preview">
      <View class="flex-row flex-wrap items-center gap-2">
        <View class="flex-row items-center gap-1.5">
          <Icon name="Eye" size={14} tone="muted" />
          <Text class="text-[13px] font-medium text-ink">Preview</Text>
        </View>
        <Badge variant="warning" label="Not sent" />
        <Text class="ml-auto shrink-0 font-mono text-[11px] tabular-nums text-muted">
          {`${revisionLabel(props.revision)} · ${props.items.length} item(s)`}
        </Text>
      </View>
      <Text class="text-[12px] leading-5 text-muted">{DESTINATION_PREVIEW[props.destination]}</Text>
      <Text class="font-mono text-[11px] leading-5 text-muted">
        Projection of the daemon-returned items below. The original source revision stays unchanged, and this preview is
        not export bytes.
      </Text>
      <If
        when={previewItems().length > 0}
        else={
          <View class="border-t border-rule px-3 py-6">
            <Text class="text-center text-xs text-muted">Nothing to preview.</Text>
          </View>
        }
      >
        <View class="border-t border-rule">
          <Each of={previewItems()} key={(item, index) => `${index}-${item.revision}-${item.index}`}>
            {(item, index) => (
              <View class="gap-1.5 border-b border-rule py-3 last:border-b-0">
                <View class="flex-row flex-wrap items-center gap-2">
                  <Text class="font-mono text-[11px] tabular-nums text-muted">{`#${index() + 1}`}</Text>
                  <Text class="min-w-0 flex-1 shrink truncate text-[13px] font-medium text-ink">
                    {itemDisplayTitle(item())}
                  </Text>
                  <Text class="shrink-0 font-mono text-[11px] text-muted">
                    {`${item().kind} · ${item().source || "—"}`}
                  </Text>
                </View>
                <Scroll class="max-h-64 shrink-0 rounded-sm bg-surface" contentClass="px-3 py-2">
                  <Text class="font-mono text-[11px] leading-5 text-ink/85">
                    {previewText(item())}
                  </Text>
                </Scroll>
              </View>
            )}
          </Each>
        </View>
      </If>
      <If when={props.items.length > previewItems().length}>
        <Text class="text-[11px] text-muted">
          {`Showing the first ${PREVIEW_ITEM_LIMIT} of ${props.items.length} items in the preview.`}
        </Text>
      </If>
    </View>
  );
}
