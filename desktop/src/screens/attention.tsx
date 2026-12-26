import { computed, resource, signal, Text, View } from 'nsh';
import { desk, deskError, interrupt, refreshDesk, returnStack, returnToFocus } from '../app/attention-state';
import { navigate, route } from '../app/router';
import { RouteToolbar } from '../app/toolbar';
import { threadRefreshVersion } from '../app/thread-state';
import { answer, editTask, type AttentionRequest } from '../lib/attention';
import { listThreads, type ThreadSummary } from '../lib/thread';
import { Button } from '../ui/button';
import { TextInput } from '../ui/input';
import { ScrollArea } from '../ui/scroll';
import { toast } from '../ui/toast';
import { Icon } from '../ui/icon';

export function ReturnButton() {
  return <If when={returnStack().length > 0}>
    <Button testID="attention-return" variant="ghost" size="sm" onPress={returnToFocus}>
      <Icon name="Undo2" size={13} tone="muted" />
      <Text class="text-[12px] font-medium">Return to focus</Text>
    </Button>
  </If>;
}

function RequestRow(props: {item: AttentionRequest; title: string}) {
  const busy = signal(false);
  const expanded = signal(false);
  const permission = () => props.item.kind === 'permission';
  async function choose(option: string) {
    if (busy()) return;
    busy.set(true);
    try {
      await answer(props.item.id, option);
    } catch (e) {
      toast.error(e instanceof Error ? e.message : String(e));
    } finally {
      busy.set(false);
      await refreshDesk();
    }
  }
  return <View testID={`request-${props.item.id}`} class="gap-2 border-b border-rule py-4">
    <View class="flex-row gap-2 items-center">
      <Icon name={permission() ? 'Shield' : 'Activity'} tone="warn" size={15} />
      <Text class="min-w-0 flex-1 truncate text-[12px] text-muted">{props.title}</Text>
      <Text class="text-[11px] text-muted">{props.item.kind}</Text>
    </View>
    <Text class="text-[15px] font-semibold text-ink">{props.item.question}</Text>
    <If when={expanded() && !!props.item.detail}>
      <Text class="bg-surface p-3 font-mono text-[12px] leading-5 text-ink">{props.item.detail}</Text>
    </If>
    <View class="flex-row flex-wrap items-center gap-2">
      <If when={!!props.item.detail}>
        <Button testID={`request-details-${props.item.id}`} size="sm" variant="outline" onPress={() => expanded.set(!expanded())}>
          <Text class="text-[12px]">{expanded() ? 'Hide details' : 'Review details'}</Text>
        </Button>
      </If>
      <Button size="sm" variant="ghost" testID={`request-open-${props.item.id}`} onPress={() => interrupt({name:'threads', threadId:props.item.thread}, props.item.activity)}>
        <Text class="text-[12px]">Inspect activity</Text>
      </Button>
      <Each of={props.item.options} key={(option) => option.id}>
        {(option) => <Button size="sm" testID={`answer-${props.item.id}-${option().id}`}
          disabled={busy() || (option().kind.startsWith('allow') && !expanded())}
          variant={option().kind.startsWith('allow') ? 'outline' : 'ghost'}
          onPress={() => { void choose(option().id); }}>
          <Text class="text-[12px] font-medium">{permission() ? option().kind.replaceAll('_', ' ') : option().name}</Text>
        </Button>}
      </Each>
    </View>
  </View>;
}

export function AttentionScreen() {
  const inbox = () => route().name === 'inbox';
  const query = signal('');
  const title = signal('');
  const adding = signal('');
  const busy = signal(false);
  const page = resource(() => `${threadRefreshVersion()}:${query()}`, async () => listThreads({query:query().trim() || undefined, offset:0,limit:50}));
  const threads = computed(() => page()?.threads ?? []);
  const threadTitle = (id: string) => threads().find((t:ThreadSummary) => t.id === id)?.title || id;
  async function change(fields:Parameters<typeof editTask>[0]) {
    if (busy()) return;
    busy.set(true);
    try {
      await editTask(fields);
      if (!fields.id) title.set('');
      adding.set('');
      query.set('');
      await refreshDesk();
    } catch(e) { toast.error(e instanceof Error ? e.message : String(e)); }
    finally { busy.set(false); }
  }
  return <View class="flex-1 min-h-0 flex-col bg-background" testID="attention-screen">
    <RouteToolbar title={inbox() ? 'Inbox' : 'Tasks'} subtitle={inbox() ? 'Decisions and follow-ups' : 'Local to this device'} />
    <ScrollArea class="min-h-0 flex-1" contentClass="px-5 py-3 gap-2">
      <View class="flex-row items-center"><ReturnButton /><View class="flex-1" />
        <Button variant="ghost" size="sm" onPress={() => {void refreshDesk();}}><Text class="text-[12px]">Refresh</Text></Button>
      </View>
      <If when={!!deskError()}><Text class="text-danger text-[13px]">{deskError()}</Text></If>
      <If when={inbox()}>
        <If when={!deskError() && desk().requests.length === 0}>
          <View class="py-10 items-center gap-2" testID="inbox-empty"><Icon name="CheckCircle2" tone="muted" size={22}/><Text class="text-[14px] text-muted">Nothing needs your attention.</Text></View>
        </If>
        <Each of={desk().requests} key={(item) => item.id}>
          {(item) => <RequestRow item={item()} title={threadTitle(item().thread)} />}
        </Each>
      </If>
      <If when={!inbox()}>
        <View class="flex-row gap-2 items-center pb-2">
          <TextInput class="flex-1" placeholder="What needs doing?" testID="task-title" value={title()} onChange={title.set} />
          <Button testID="task-create" disabled={busy() || !title().trim()} onPress={() => {void change({title:title().trim()});}}><Text class="text-[13px]">Add task</Text></Button>
        </View>
        <Each of={desk().tasks} key={(task) => task.id}>
          {(task) => <View class="gap-2 py-3 border-t border-rule">
            <View class="flex-row gap-2 items-center">
              <Button variant="ghost" size="sm" accessibilityLabel={task().done?'Reopen task':'Finish task'} testID={`task-toggle-${task().id}`} onPress={() => {void change({id:task().id, done:!task().done});}}>
                <Icon name={task().done?'CheckCircle2':'CalendarClock'} size={16} tone={task().done?'verified':'muted'} />
              </Button>
              <Text class={task().done?'text-muted flex-1 text-[14px]':'text-ink font-medium flex-1 text-[14px]'}>{task().title}</Text>
              <Button size="sm" variant="ghost" testID={`task-add-${task().id}`} onPress={() => adding.set(adding() === task().id ? '' : task().id)}>
                <Text class="text-[12px]">{adding() === task().id ? 'Cancel' : 'Link thread'}</Text></Button>
            </View>
            <Each of={task().threads} key={(id) => id}>
              {(id) => <View class="flex-row items-center gap-2 pl-8">
                <View class="flex-1 min-w-0" role="button" onPress={() => navigate({name:'threads',threadId:id()})}><Text class="text-[13px] text-ink truncate">{threadTitle(id())}</Text></View>
                <Button size="sm" variant="ghost" onPress={() => {void change({id:task().id,thread:id(),unlink:true});}}><Text class="text-[12px]">Unlink</Text></Button>
              </View>}
            </Each>
            <If when={adding() === task().id}>
              <TextInput value={query()} onChange={query.set} placeholder="Find a thread" />
              <Each of={threads().filter(t => !task().threads.includes(t.id)).slice(0,8)} key={(t) => t.id}>
                {(t) => <Button size="sm" variant="ghost" onPress={() => {void change({id:task().id,thread:t().id});}}><Text class="text-[12px] truncate">{t().title}</Text></Button>}
              </Each>
            </If>
          </View>}
        </Each>
      </If>
    </ScrollArea>
  </View>;
}
