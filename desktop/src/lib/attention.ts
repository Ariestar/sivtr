import { threadCall } from './thread';

export type Activity = {
  id: string;
  thread: string;
  parent?: string;
  kind: string;
  title: string;
  state: string;
  detail?: string;
  seq: number;
  revision?: number;
  edges?: { kind: string; target: string }[];
  job?: string;
  participant?: string;
  version?: string;
};
export type AttentionRequest = {
  id: string; thread: string; activity: string; kind: string; question: string;
  detail?: string; options: { id: string; name: string; kind: string }[];
};
export type Policy = 'background' | 'quiet' | 'watch';
export type Task = { id: string; title: string; done: boolean; threads: string[] };
export type Desk = {
  activities: Activity[]; requests: AttentionRequest[]; tasks: Task[];
  policies: Record<string, Policy>;
};
export const loadDesk = (thread?: string) => threadCall<Desk>({ op: 'attention_snapshot', thread });
export const answer = (request: string, option: string) => threadCall({ op: 'attention_answer', request, option });
export const setPolicy = (thread: string, policy: Policy) => threadCall({ op: 'attention_policy', thread, policy });
export const editTask = (input: { id?: string; title?: string; thread?: string; done?: boolean; unlink?: boolean }) =>
  threadCall<{ id: string }>({ op: 'attention_task', ...input });
