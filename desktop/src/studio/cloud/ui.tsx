import type { JSX } from "nsh";
import { Text, View } from "nsh";
import { Tooltip } from "nsh/base";
import { Badge } from "../../ui/badge";
import { Button, GlyphButton } from "../../ui/button";
import { Modal } from "../../ui/dialog";
import { Icon } from "../../ui/icon";
import { cn } from "../../lib/utils";
import type { CloudDetailRow } from "./model";

export type { CloudDetailRow } from "./model";

export type CloudTone = "verified" | "warn" | "danger" | "muted";

export function cloudToneClass(tone: CloudTone): string {
  switch (tone) {
    case "verified":
      return "border-verified/30 bg-verified/5 text-verified";
    case "warn":
      return "border-warn/30 bg-warn/5 text-warn";
    case "danger":
      return "border-danger/30 bg-danger/5 text-danger";
    default:
      return "border-rule bg-surface text-muted";
  }
}

function badgeVariant(tone: CloudTone): "verified" | "warning" | "danger" | "default" {
  switch (tone) {
    case "verified":
      return "verified";
    case "warn":
      return "warning";
    case "danger":
      return "danger";
    default:
      return "default";
  }
}

export function cloudErrorMessage(cause: unknown, fallback: string): string {
  return cause instanceof Error && cause.message ? cause.message : fallback;
}

export function CloudChip(props: { tone: CloudTone; label: string; title?: string }) {
  return (
    <If
      when={props.title}
      else={
        <Badge variant={badgeVariant(props.tone)}>
          <Text class="font-mono text-[10px] uppercase leading-4 tracking-[0.06em]">{props.label}</Text>
        </Badge>
      }
    >
      {(title) => (
        <View
          class="shrink-0 flex-row items-center"
          tooltip={
            <Tooltip class="rounded-sm border border-rule bg-card px-2 py-1 shadow-overlay">
              <Text class="text-[11px] text-ink">{title()}</Text>
            </Tooltip>
          }
        >
          <Badge variant={badgeVariant(props.tone)}>
            <Text class="font-mono text-[10px] uppercase leading-4 tracking-[0.06em]">{props.label}</Text>
          </Badge>
        </View>
      )}
    </If>
  );
}

export function CloudError(props: { message: string | null }) {
  return (
    <If when={props.message}>
      {(message) => (
        <View
          role="alert"
          class="flex-row items-start gap-2 border-l-2 border-danger bg-danger/5 px-2.5 py-1.5"
        >
          <Icon name="Info" size={12} tone="danger" class="mt-0.5 shrink-0" />
          <Text class="min-w-0 flex-1 text-[11px] leading-5 text-danger">{message()}</Text>
        </View>
      )}
    </If>
  );
}

export function CloudNotice(props: { message: string | null; onDismiss?: () => void }) {
  return (
    <If when={props.message}>
      {(message) => (
        <View class="flex-row items-start gap-2 rounded-sm bg-surface px-2.5 py-1.5">
          <Icon name="Info" size={12} tone="muted" class="mt-0.5 shrink-0" />
          <Text class="min-w-0 flex-1 text-[11px] leading-5 text-muted">{message()}</Text>
          <If when={props.onDismiss}>
            <GlyphButton
              icon="X"
              label="Dismiss notice"
              size={12}
              onPress={() => props.onDismiss?.()}
            />
          </If>
        </View>
      )}
    </If>
  );
}

export function CloudBanner(props: {
  tone: "warn" | "verified" | "danger";
  role?: "status" | "alert";
  children?: JSX.Element;
  class?: string;
}) {
  const toneClass = () => {
    switch (props.tone) {
      case "verified":
        return "border-verified bg-verified/5 text-verified";
      case "danger":
        return "border-danger bg-danger/5 text-danger";
      default:
        return "border-warn bg-warn/5 text-warn";
    }
  };
  return (
    <View
      role={props.role ?? "status"}
      class={cn("min-w-0 border-l-2 px-2.5 py-1.5", props.class)}
    >
      <Text class={cn("min-w-0 text-[11px] leading-5", toneClass())}>
        {props.children}
      </Text>
    </View>
  );
}

export function CloudDetails(props: { rows: CloudDetailRow[]; columns?: 2 | 3 }) {
  return (
    <If when={props.rows.length > 0}>
      <View
        class={cn(
          "grid grid-cols-1 gap-x-3 gap-y-1.5 sm:grid-cols-2",
          props.columns === 3 && "sm:grid-cols-3",
        )}
      >
        <Each of={props.rows} key={(row) => row.label}>
          {(row) => (
            <View class="min-w-0">
              <Text class="text-[11px] leading-5 text-muted">{row().label}</Text>
              <Text
                class={cn(
                  "min-w-0 text-[11px] leading-5 text-ink",
                  row().mono !== false && "font-mono",
                )}
              >
                {row().value}
              </Text>
            </View>
          )}
        </Each>
      </View>
    </If>
  );
}

export function Tip(props: { text: string; class?: string; children?: JSX.Element }) {
  return (
    <View
      class={cn("shrink-0", props.class)}
      tooltip={
        <Tooltip class="rounded-sm border border-rule bg-card px-2 py-1 shadow-overlay">
          <Text class="text-[11px] text-ink">{props.text}</Text>
        </Tooltip>
      }
    >
      {props.children}
    </View>
  );
}

export function CloudCheck(props: {
  checked: boolean;
  onChange: (checked: boolean) => void;
  label: string;
  disabled?: boolean;
}) {
  return (
    <View
      role="checkbox"
      accessibilityLabel={props.label}
      accessibilityState={{ checked: props.checked }}
      disabled={props.disabled}
      onPress={() => props.onChange(!props.checked)}
      class={cn(
        "flex-row items-center gap-2 py-1.5 active:opacity-80",
        props.disabled && "opacity-50",
      )}
    >
      <View
        class={cn(
          "h-3.5 w-3.5 shrink-0 items-center justify-center rounded-sm border",
          props.checked ? "border-accent bg-accent" : "border-rule bg-card",
        )}
      >
        <If when={props.checked}>
          <Icon name="Check" size={10} tone="accent-ink" />
        </If>
      </View>
      <Text class="min-w-0 flex-1 text-[11px] leading-5 text-muted">{props.label}</Text>
    </View>
  );
}

export type CloudConfirmSpec = {
  title: string;
  description: string;
  confirmLabel: string;
  details?: CloudDetailRow[];
  extra?: () => JSX.Element;
  onConfirm: () => void;
};

export function CloudConfirmDialog(props: {
  spec: CloudConfirmSpec | null;
  busy: boolean;
  onCancel: () => void;
}) {
  return (
    <If when={props.spec}>
      {(spec) => (
        <Modal
          open={true}
          title={spec().title}
          description={spec().description}
          role="alertdialog"
          onOpenChange={(open) => {
            if (!open) props.onCancel();
          }}
          footer={
            <View class="flex-row gap-2">
              <Button variant="outline" disabled={props.busy} onPress={props.onCancel}>
                <Text class="text-xs font-medium">Cancel</Text>
              </Button>
              <Button variant="primary" disabled={props.busy} onPress={() => spec().onConfirm()}>
                <Text class="text-xs font-medium">{spec().confirmLabel}</Text>
              </Button>
            </View>
          }
        >
          <View class="gap-3">
            <If when={(spec().details?.length ?? 0) > 0}>
              <View class="rounded-sm bg-surface px-3 py-2">
                <CloudDetails rows={spec().details ?? []} />
              </View>
            </If>
            <If when={spec().extra}>
              {() => spec().extra?.()}
            </If>
          </View>
        </Modal>
      )}
    </If>
  );
}
