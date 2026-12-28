import { computed, signal } from 'nsh';
import { desk, focusMode, inspectId, registerViewAdapter } from './attention-state';
import { currentThreadId, navigate } from './router';

/** The object temporarily focused in the central Surface of the current work. */
export type WorkSurface = 'conversation' | 'activity' | 'terminal' | 'changes' | 'graph';

export const workSurface = signal<WorkSurface>('conversation');
/** Activity promoted into the central Surface. */
export const surfaceActivityId = signal('');
/** Owned terminal opened in the central Surface. Empty means the terminal chooser. */
export const surfaceTerminalId = signal('');
/** Radar is peripheral; closing it must never dismiss the current work. */
export const railVisible = signal(true);
/** Narrow-window rail is an overlay; opening a central surface dismisses it. */
export const narrowRail = signal(false);

export const peekActivity = computed(() => {
  const id = inspectId();
  return id ? desk().activities.find(activity => activity.id === id) ?? null : null;
});
export const peekOpen = computed(() => inspectId().length > 0);

/** Open a Thread as the one foreground work and give it a fresh local view. */
export function focusThread(threadId: string): void {
  const target = threadId.trim();
  if (!target) return;
  workSurface.set('conversation');
  surfaceActivityId.set('');
  surfaceTerminalId.set('');
  inspectId.set('');
  focusMode.set(false);
  narrowRail.set(false);
  if (currentThreadId() !== target) navigate({ name: 'threads', threadId: target });
}

/** Focus a central object (or return to Conversation) without discarding the live graph. */
export function showSurface(surface: WorkSurface): void {
  workSurface.set(surface);
  if (surface !== 'activity') surfaceActivityId.set('');
  if (surface !== 'terminal') surfaceTerminalId.set('');
  inspectId.set('');
  narrowRail.set(false);
}

/** Promote an owned terminal into a central focus view. */
export function openTerminal(activityId = ''): void {
  surfaceTerminalId.set(activityId);
  workSurface.set('terminal');
  surfaceActivityId.set('');
  inspectId.set('');
  narrowRail.set(false);
}

/** Look at an activity beside the work; do not replace the central object. */
export function peek(id: string): void {
  if (!id) return;
  inspectId.set(id);
  railVisible.set(true);
  focusMode.set(false);
}

export function closePeek(): void {
  inspectId.set('');
}

export function toggleRadar(): void {
  railVisible.update(value => !value);
  if (!railVisible()) inspectId.set('');
}

/** Promote the side view into the central Surface. */
export function promotePeek(): void {
  const activity = peekActivity();
  if (!activity) return;
  if (activity.kind === 'terminal') {
    openTerminal(activity.id);
    return;
  }
  surfaceActivityId.set(activity.id);
  workSurface.set('activity');
  surfaceTerminalId.set('');
  inspectId.set('');
  narrowRail.set(false);
}

/** Clear Thread-specific central/peek state when the foreground work changes. */
export function resetAttentionView(): void {
  workSurface.set('conversation');
  surfaceActivityId.set('');
  surfaceTerminalId.set('');
  inspectId.set('');
  narrowRail.set(false);
}

registerViewAdapter({
  capture: () => ({
    workSurface: workSurface(),
    surfaceActivityId: surfaceActivityId(),
    surfaceTerminalId: surfaceTerminalId(),
    railVisible: railVisible(),
    narrowRail: narrowRail(),
  }),
  restore: value => {
    if (!value || typeof value !== 'object') return;
    const view = value as Partial<{
      workSurface: WorkSurface;
      surfaceActivityId: string;
      surfaceTerminalId: string;
      railVisible: boolean;
      narrowRail: boolean;
    }>;
    if (view.workSurface && ['conversation', 'activity', 'terminal', 'changes', 'graph'].includes(view.workSurface)) {
      workSurface.set(view.workSurface);
    }
    surfaceActivityId.set(typeof view.surfaceActivityId === 'string' ? view.surfaceActivityId : '');
    surfaceTerminalId.set(typeof view.surfaceTerminalId === 'string' ? view.surfaceTerminalId : '');
    railVisible.set(view.railVisible !== false);
    narrowRail.set(view.narrowRail === true);
  },
  reset: () => resetAttentionView(),
});
