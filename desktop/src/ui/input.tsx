import type { InputRef } from "nsh";
import { Input as BaseInput } from "nsh/base";
import { cn } from "../lib/utils";

export type TextInputProps = {
  value: string;
  onChange: (value: string) => void;
  placeholder?: string;
  onSubmit?: (text: string) => void;
  disabled?: boolean;
  readonly?: boolean;
  multiline?: boolean;
  autoFocus?: boolean;
  maxLength?: number;
  class?: string;
  testID?: string;
  accessibilityLabel?: string;
  autoCapitalize?: "none" | "sentences" | "words" | "characters";
  autoCorrect?: boolean;
  ref?: InputRef | ((ref: InputRef) => void);
};

/** Controlled 32px text field wrapping the native Input with native styling. */
export function TextInput(props: TextInputProps) {
  return (
    <BaseInput
      ref={props.ref}
      value={props.value}
      onChange={(event) => props.onChange(event.value)}
      onSubmit={props.onSubmit ? (event) => props.onSubmit?.(event.text) : undefined}
      placeholder={props.placeholder}
      disabled={props.disabled}
      readonly={props.readonly}
      multiline={props.multiline}
      autoFocus={props.autoFocus}
      maxLength={props.maxLength}
      testID={props.testID}
      accessibilityLabel={props.accessibilityLabel}
      autoCapitalize={props.autoCapitalize ?? "none"}
      autoCorrect={props.autoCorrect ?? false}
      class={cn(
        "w-full min-w-0 rounded-md border border-rule bg-card px-2.5 text-[13px] text-ink placeholder:text-muted caret-accent focus:border-accent disabled:opacity-50",
        props.multiline ? "min-h-[88px] py-2" : "h-8",
        props.class,
      )}
    />
  );
}
