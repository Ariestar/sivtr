import { linkedSignal, Text, View } from "nsh";
import { Input as BaseInput } from "nsh/base";
import { Modal } from "../ui/dialog";
import { Button } from "../ui/button";
import { cn } from "../lib/utils";
import type { PendingFieldAction } from "./studio-workbench-state";

const HEX_KEY = /^[0-9a-fA-F]{64}$/;

export type StudioFieldActionDialogProps = {
  pending: PendingFieldAction | null;
  busy: boolean;
  onCancel: () => void;
  onConfirm: (key?: string) => void;
};

export function StudioFieldActionDialog(props: StudioFieldActionDialogProps) {
  // The key lives only in this local signal for the current confirmation and
  // clears whenever a different action/confirmation opens.
  const keyText = linkedSignal(() => {
    props.pending;
    return "";
  });

  const confirmation = () => props.pending?.action.confirmation;
  const requiresKey = () => confirmation()?.requiresKey === true;
  const keyReady = () => !requiresKey() || HEX_KEY.test(keyText());
  const title = () => confirmation()?.title ?? props.pending?.action.label ?? "";
  const description = () => confirmation()?.description ?? props.pending?.action.description ?? "";
  const confirmLabel = () => confirmation()?.confirmLabel ?? props.pending?.action.label ?? "Confirm";

  function submit() {
    const pending = props.pending;
    if (!pending || props.busy || !keyReady()) return;
    const supplied = requiresKey() ? keyText() : undefined;
    keyText.set("");
    props.onConfirm(supplied);
  }

  return (
    <Modal
      open={props.pending !== null && Boolean(confirmation())}
      title={title()}
      description={description()}
      onOpenChange={(open) => {
        if (!open) props.onCancel();
      }}
      footer={
        <View class="flex-row gap-2">
          <Button variant="outline" disabled={props.busy} onPress={props.onCancel}>
            <Text class="text-[13px] font-medium">Cancel</Text>
          </Button>
          <Button
            variant="primary"
            disabled={props.busy || !keyReady()}
            busy={props.busy}
            onPress={submit}
          >
            <Text class="text-[13px] font-medium">{confirmLabel()}</Text>
          </Button>
        </View>
      }
    >
      <View class="gap-3" testID="studio-field-action-dialog">
        <If when={props.pending}>
          {(pending) => (
            <Text class="text-[11px] leading-5 text-muted">
              {`Target: item #${pending().context.position}, ${pending().context.fields.length} field(s) on revision `}
              <Text class="font-mono">{pending().context.revision.slice(0, 12)}</Text>
              {". The current revision and captured source stay stored and addressable."}
            </Text>
          )}
        </If>
        <If when={requiresKey()}>
          <View class="gap-1">
            <Text class="text-[11px] leading-5 text-muted">
              Field key (64 hexadecimal characters = 32 raw bytes)
            </Text>
            <BaseInput
              masked={true}
              value={keyText()}
              onChange={(event) => keyText.set(event.value)}
              onSubmit={() => submit()}
              autoComplete="off"
              autoCorrect={false}
              autoCapitalize="none"
              accessibilityLabel="Field key (64 hexadecimal characters)"
              placeholder="64 hex characters"
              maxLength={64}
              class={cn(
                "h-8 w-full min-w-0 rounded-md border border-rule bg-card px-2.5 font-mono text-[12px] text-ink placeholder:text-muted caret-accent focus:border-accent",
              )}
            />
            <Text class="text-[11px] leading-5 text-muted">
              {keyText().length > 0 && !keyReady()
                ? `Enter exactly 64 hexadecimal characters (${keyText().length}/64).`
                : "Kept only for this request in memory: cleared on submit, never stored, logged, or placed in a URL."}
            </Text>
          </View>
        </If>
      </View>
    </Modal>
  );
}
