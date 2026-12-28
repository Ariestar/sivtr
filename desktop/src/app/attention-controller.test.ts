import { expect, test } from 'nsh/test';
import { desk, inspectId } from './attention-state';
import {
  closePeek,
  focusThread,
  peek,
  peekActivity,
  peekOpen,
  promotePeek,
  railVisible,
  resetAttentionView,
  showSurface,
  surfaceActivityId,
  surfaceTerminalId,
  toggleRadar,
  workSurface,
} from './attention-controller';
import { replaceRoute, route } from './router';

function activity(id: string, kind: string) {
  return { id, thread: 'work-a', kind, title: id, state: 'running', seq: 1, detail: '' };
}

test('peek is peripheral and promotion chooses the right central surface', () => {
  resetAttentionView();
  desk.set({
    activities: [activity('term', 'terminal'), activity('review', 'tool')],
    requests: [],
    policies: {},
    tasks: [],
  });
  const target = route();
  peek('term');
  expect(peekOpen()).toBe(true);
  expect(peekActivity()?.id).toBe('term');
  expect(route()).toEqual(target);
  expect(workSurface()).toBe('conversation');

  promotePeek();
  expect(workSurface()).toBe('terminal');
  expect(surfaceTerminalId()).toBe('term');
  expect(peekOpen()).toBe(false);

  showSurface('changes');
  peek('review');
  promotePeek();
  expect(workSurface()).toBe('activity');
  expect(surfaceActivityId()).toBe('review');

  closePeek();
  expect(inspectId()).toBe('');
});

test('radar visibility is independent and reset returns to conversation', () => {
  resetAttentionView();
  expect(railVisible()).toBe(true);
  peek('review');
  toggleRadar();
  expect(railVisible()).toBe(false);
  expect(peekOpen()).toBe(false);
  toggleRadar();
  expect(railVisible()).toBe(true);
  showSurface('changes');
  resetAttentionView();
  expect(workSurface()).toBe('conversation');
  expect(surfaceActivityId()).toBe('');
  expect(surfaceTerminalId()).toBe('');
});

test('focusThread resets Surface/Peek and routes to that work', () => {
  resetAttentionView();
  showSurface('terminal');
  peek('review');
  replaceRoute({ name: 'home' });
  focusThread('work-b');
  expect(route()).toEqual({ name: 'threads', threadId: 'work-b' });
  expect(workSurface()).toBe('conversation');
  expect(peekOpen()).toBe(false);
});
