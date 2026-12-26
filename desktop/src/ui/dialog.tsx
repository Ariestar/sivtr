import type { JSX } from "nsh";
import { Text, View } from "nsh";
import { Dialog } from "nsh/base";
import { cn } from "../lib/utils";
import { Button } from "./button";

export { Dialog };

export type ModalProps = {
  open: boolean;
  title: string;
  description?: string;
  onOpenChange: (open: boolean) => void;
  children?: JSX.Element;
  footer?: JSX.Element;
  class?: string;
  role?: "dialog" | "alertdialog";
};

/** Native dialog surface over the NSH Dialog layer. */
export function Modal(props: ModalProps) {
  return (
    <Dialog
      open={props.open}
      onOpenChange={(event) => props.onOpenChange(event.open)}
      accessibilityLabel={props.title}
      accessibilityDescription={props.description}
      role={props.role ?? "dialog"}
      backdropClass="bg-ink/20"
      style={{ width: 520, maxWidth: "92%" }}
      class={cn("rounded-xl border border-rule bg-card p-5 shadow-overlay", props.class)}
    >
      <View class="gap-4">
        <View class="gap-1">
          <Text class="text-base font-semibold text-ink">{props.title}</Text>
          <If when={props.description}>
            {(description) => <Text class="text-[13px] leading-5 text-muted">{description()}</Text>}
          </If>
        </View>
        {props.children}
        <If when={props.footer}>
          {(footer) => <View class="flex-row justify-end gap-2">{footer()}</View>}
        </If>
      </View>
    </Dialog>
  );
}

export function ConfirmDialog(props: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  title: string;
  description: string;
  confirmLabel: string;
  confirmTestID?: string;
  pendingLabel?: string;
  cancelLabel?: string;
  destructive?: boolean;
  pending?: boolean;
  onConfirm: () => void;
  children?: JSX.Element;
}) {
  return (
    <Modal
      open={props.open}
      title={props.title}
      description={props.description}
      role="alertdialog"
      onOpenChange={(next) => {
        if (!next && props.pending) return;
        props.onOpenChange(next);
      }}
      footer={
        <View class="flex-row gap-2">
          <Button variant="outline" disabled={props.pending} onPress={() => props.onOpenChange(false)}>
            <Text class="text-[13px] font-medium">{props.cancelLabel ?? "Cancel"}</Text>
          </Button>
          <Button
            variant={props.destructive ? "danger-outline" : "primary"}
            disabled={props.pending}
            busy={props.pending}
            testID={props.confirmTestID}
            onPress={props.onConfirm}
          >
            <Text class="text-[13px] font-medium">
              {props.pending ? (props.pendingLabel ?? "Working…") : props.confirmLabel}
            </Text>
          </Button>
        </View>
      }
    >
      {props.children}
    </Modal>
  );
}
