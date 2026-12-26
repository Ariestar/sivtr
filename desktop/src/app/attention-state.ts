import { signal, untracked } from 'nsh';
import { loadDesk, type Desk } from '../lib/attention';
import { currentThreadId, navigate, replaceRoute, route, type AppRoute } from './router';
import { selectedTurns, type SelectedTurn } from './selection-state';

export const desk = signal<Desk>({ activities: [], requests: [], policies: {}, tasks: [] });
export const deskError = signal('');
export const focusMode = signal(false);
export const inspectId = signal('');
export const returnStack = signal<{ route: AppRoute; activity: string; focus: boolean; selection: SelectedTurn[] }[]>([]);
let generation = 0;
let lastSnapshot = '';

/** Don't rerender the workspace (or move its scroll anchor) on an unchanged poll. */
export async function refreshDesk(): Promise<void> {
  const thread = untracked(currentThreadId);
  const ticket = ++generation;
  try {
    const next = await loadDesk(thread);
    if (ticket !== generation || thread !== currentThreadId()) return;
    const snapshot = JSON.stringify(next);
    if (snapshot !== lastSnapshot) {
      desk.set(next);
      lastSnapshot = snapshot;
    }
    deskError.set('');
  } catch (error) {
    if (ticket === generation) deskError.set(error instanceof Error ? error.message : String(error));
  }
}

export function interrupt(next: AppRoute, activity = '') {
  const current = route();
  if (current.name === 'inbox' && next.name === 'inbox') return;
  if (next.name === 'threads' && current.name === 'threads' && next.threadId === current.threadId && activity === inspectId()) return;
  returnStack.update((stack) => [...stack.slice(-31), {
    route: current, activity: inspectId(), focus: focusMode(), selection: selectedTurns(),
  }]);
  selectedTurns.set([]);
  focusMode.set(false);
  inspectId.set(activity);
  replaceRoute(next);
}

export function returnToFocus() {
  const stack = returnStack();
  const saved = stack[stack.length - 1];
  if (!saved) { navigate({ name: 'home' }); return; }
  returnStack.set(stack.slice(0, -1));
  replaceRoute(saved.route);
  inspectId.set(saved.activity);
  focusMode.set(saved.focus);
  selectedTurns.set(saved.selection);
}
