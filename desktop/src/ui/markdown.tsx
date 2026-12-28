import { computed, Text, View } from "nsh";
import { Link } from "nsh/base";
import {
  mathToUnicode,
  parseMarkdown,
  type MarkdownBlock,
  type MarkdownInline,
} from "../console/markdown";
import { cn } from "../lib/utils";

function InlineNodes(props: { nodes: MarkdownInline[] }) {
  return (
    <Each of={props.nodes} key={(node, index) => `${index}:${node.type}`}>
      {(node) => <InlineNode node={node()} />}
    </Each>
  );
}

function InlineNode(props: { node: MarkdownInline }) {
  switch (props.node.type) {
    case "text":
      return <Text>{props.node.text}</Text>;
    case "strong":
      return (
        <Text class="font-semibold text-ink">
          <InlineNodes nodes={props.node.children} />
        </Text>
      );
    case "em":
      return (
        <Text style={{ fontStyle: "italic" }}>
          <InlineNodes nodes={props.node.children} />
        </Text>
      );
    case "del":
      return (
        <Text style={{ textDecorationLine: "line-through" }}>
          <InlineNodes nodes={props.node.children} />
        </Text>
      );
    case "code":
      return (
        <Text class="rounded bg-surface px-1 font-mono text-[12px] text-ink">
          {props.node.text}
        </Text>
      );
    case "link":
      return (
        <Link href={props.node.href} openWith="system" class="text-ink underline">
          <InlineNodes nodes={props.node.children} />
        </Link>
      );
    case "math":
      return (
        <Text class="font-mono text-[12px] text-ink">
          {mathToUnicode(props.node.text)}
        </Text>
      );
    case "break":
      return <Text>{"\n"}</Text>;
  }
}

function Blocks(props: { blocks: MarkdownBlock[] }) {
  return (
    <Each of={props.blocks} key={(block, index) => `${index}:${block.type}`}>
      {(block) => <BlockView block={block()} />}
    </Each>
  );
}

function headingClass(level: number): string {
  switch (level) {
    case 1:
      return "text-[18px] font-semibold leading-6 text-ink";
    case 2:
      return "text-[16px] font-semibold leading-6 text-ink";
    case 3:
      return "text-[14px] font-semibold leading-5 text-ink";
    default:
      return "text-[13px] font-semibold leading-5 text-ink";
  }
}

function BlockView(props: { block: MarkdownBlock }) {
  switch (props.block.type) {
    case "paragraph":
      return (
        <Text class="text-[13px] leading-5 text-ink">
          <InlineNodes nodes={props.block.children} />
        </Text>
      );
    case "heading":
      return (
        <Text class={headingClass(props.block.level)}>
          <InlineNodes nodes={props.block.children} />
        </Text>
      );
    case "math":
      return (
        <View class="items-center gap-1 rounded-md border border-rule bg-surface px-3 py-2">
          <Text class="text-center font-mono text-[13px] leading-6 text-ink">
            {mathToUnicode(props.block.text)}
          </Text>
        </View>
      );
    case "code":
      return (
        <View class="gap-1 rounded-md border border-rule bg-surface px-2.5 py-2">
          <If when={props.block.lang.length > 0}>
            <Text class="font-mono text-[10px] uppercase tracking-[0.08em] text-muted">
              {props.block.lang}
            </Text>
          </If>
          <Text class="font-mono text-[11px] leading-4 text-ink">{props.block.text}</Text>
        </View>
      );
    case "blockquote":
      return (
        <View class="gap-1 border-l-2 border-rule pl-3">
          <Blocks blocks={props.block.children} />
        </View>
      );
    case "list":
      return (
        <View class="gap-1">
          <Each of={props.block.items} key="index">
            {(item, index) => (
              <View class="flex-row items-start gap-2">
                <Text class="mt-0.5 w-5 shrink-0 text-right font-mono text-[11px] text-muted">
                  {props.block.type === "list" && props.block.ordered ? `${props.block.start + index()}.` : "•"}
                </Text>
                <View class="min-w-0 flex-1 gap-1">
                  <Blocks blocks={item()} />
                </View>
              </View>
            )}
          </Each>
        </View>
      );
    case "hr":
      return <View class="my-1 w-full bg-rule" style={{ height: 1 }} />;
    case "table":
      return (
        <View class="rounded-md border border-rule">
          <View class="flex-row bg-surface">
            <Each of={props.block.header} key="index">
              {(cell, index) => {
                const align = () => props.block.type === "table" ? props.block.align[index()] ?? null : null;
                return (
                  <View class="min-w-0 flex-1 border-r border-rule/60 px-2 py-1.5 last:border-r-0">
                    <Text
                      class="text-[12px] font-semibold leading-4 text-ink"
                      style={{ textAlign: align() ?? "left" }}
                    >
                      <InlineNodes nodes={cell()} />
                    </Text>
                  </View>
                );
              }}
            </Each>
          </View>
          <Each of={props.block.rows} key="index">
            {(row) => (
              <View class="flex-row border-t border-rule">
                <Each of={row()} key="index">
                  {(cell, cellIndex) => {
                    const align = () => props.block.type === "table" ? props.block.align[cellIndex()] ?? null : null;
                    return (
                      <View class="min-w-0 flex-1 border-r border-rule/60 px-2 py-1.5 last:border-r-0">
                        <Text
                          class="text-[12px] leading-4 text-ink"
                          style={{ textAlign: align() ?? "left" }}
                        >
                          <InlineNodes nodes={cell()} />
                        </Text>
                      </View>
                    );
                  }}
                </Each>
              </View>
            )}
          </Each>
        </View>
      );
  }
}

/** Renders Markdown blocks with inline math converted to Unicode. */
export function MarkdownView(props: {
  text: string;
  class?: string;
  testID?: string;
}) {
  const blocks = computed(() => parseMarkdown(props.text));
  return (
    <View class={cn("gap-2", props.class)} testID={props.testID}>
      <Blocks blocks={blocks()} />
    </View>
  );
}
