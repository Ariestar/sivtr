import { signal, untracked } from 'nsh';
import { loadDesk, type Desk } from '../lib/attention';
import { currentThreadId, navigate, replaceRoute, route, type AppRoute } from './router';
import { referenceHandoff, selectedTurns, type ReferenceHandoff, type SelectedTurn } from './selection-state';
import { rememberRoomScroll, roomScrollTop } from './thread-state';

export const roomPages = new Map<string, number>();
export const roomVersions = new Map<string, string>();
export const roomPositionKey = (thread: string, version?: string) => `${thread}:${version ?? 'head'}`;

type ViewAdapter = { capture: () => unknown; restore: (value: unknown) => void; reset: () => void };
let viewAdapter: ViewAdapter = { capture: () => undefined, restore: () => {}, reset: () => {} };
export function registerViewAdapter(adapter: ViewAdapter): void { viewAdapter = adapter; }

export type ReturnEntry = {
  route: AppRoute;
  activity: string;
  focus: boolean;
  selection: SelectedTurn[];
  handoff: ReferenceHandoff | null;
  scroll?: number;
  version?: string;
  page?: number;
  view?: unknown;
};

export const desk = signal<Desk>({ activities: [], requests: [], policies: {}, tasks: [] });
export const deskError = signal('');
export const focusMode = signal(false);
export const inspectId = signal('');
export const returnStack = signal<ReturnEntry[]>([]);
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
  const scroll =
    current.name === 'threads' && current.threadId
      ? roomScrollTop(current.threadId)
      : undefined;
  const thread = current.name === 'threads' ? current.threadId : undefined;
  const version = thread ? roomVersions.get(thread) : undefined;
  const page = thread ? roomPages.get(roomPositionKey(thread, version)) ?? 1 : undefined;
  returnStack.update((stack) => [...stack.slice(-31), {
    route: current, activity: inspectId(), focus: focusMode(), selection: selectedTurns(), handoff: referenceHandoff(), scroll, version, page, view: viewAdapter.capture(),
  }]);
  viewAdapter.reset();
  referenceHandoff.set(null);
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
  if (
    saved.scroll !== undefined &&
    saved.route.name === 'threads' &&
    saved.route.threadId
  ) {
    const threadId = saved.route.threadId;
    if (saved.version) roomVersions.set(threadId, saved.version);
    else roomVersions.delete(threadId);
    roomPages.set(roomPositionKey(threadId, saved.version), saved.page ?? 1);
    rememberRoomScroll(threadId, saved.scroll);
  }
  replaceRoute(saved.route);
  viewAdapter.restore(saved.view);
  inspectId.set(saved.activity);
  focusMode.set(saved.focus);
  referenceHandoff.set(saved.handoff);
  selectedTurns.set(saved.selection);
}
