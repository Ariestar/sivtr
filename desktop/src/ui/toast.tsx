import { signal, Text, View } from "nsh";
import { Icon, type IconName, type IconTone } from "./icon";
import { cn } from "../lib/utils";

export type ToastTone = "success" | "error" | "info";

export type ToastItem = {
  id: number;
  message: string;
  tone: ToastTone;
};

export const toasts = signal<ToastItem[]>([]);

let nextToastId = 1;

export function dismissToast(id: number) {
  toasts.update((list) => list.filter((item) => item.id !== id));
}

function pushToast(message: string, tone: ToastTone) {
  const id = nextToastId;
  nextToastId += 1;
  toasts.update((list) => [...list.slice(-4), { id, message, tone }]);
  setTimeout(() => dismissToast(id), tone === "error" ? 6000 : 4000);
}

/** Sonner-style global toast helpers used by ported screen actions. */
export const toast = {
  success(message: string) {
    pushToast(message, "success");
  },
  error(message: string) {
    pushToast(message, "error");
  },
  info(message: string) {
    pushToast(message, "info");
  },
  dismiss(id: number) {
    dismissToast(id);
  },
};

function toneMeta(tone: ToastTone): { icon: IconName; tone: IconTone; border: string } {
  switch (tone) {
    case "success":
      return { icon: "CheckCircle2", tone: "verified", border: "border-verified/40" };
    case "error":
      return { icon: "TriangleAlert", tone: "danger", border: "border-danger/40" };
    default:
      return { icon: "Info", tone: "muted", border: "border-rule" };
  }
}

/** Renders active toasts above the shell; place once at the end of the app root. */
export function ToastHost() {
  return (
    <View
      class="gap-2"
      accessibilityLiveRegion="polite"
      style={{ position: "absolute", right: 16, bottom: 16, zIndex: 50, maxWidth: 360 }}
    >
      <Each of={toasts()} key={(item) => item.id}>
        {(item) => (
          <View
            class={cn(
              "flex-row items-start gap-2 rounded-md border bg-card px-3 py-2.5 shadow-overlay",
              toneMeta(item().tone).border,
            )}
            accessibilityLabel={`${item().tone}: ${item().message}`}
            onPress={() => dismissToast(item().id)}
          >
            <Icon
              name={toneMeta(item().tone).icon}
              size={14}
              tone={toneMeta(item().tone).tone}
              class="mt-0.5"
            />
            <Text class="min-w-0 flex-1 shrink text-xs leading-5 text-ink">{item().message}</Text>
          </View>
        )}
      </Each>
    </View>
  );
}
