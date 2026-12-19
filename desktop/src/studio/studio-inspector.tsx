import { computed, linkedSignal, Scroll, Text, View } from "nsh";
import {
  studioItemJsonLength,
  studioItemStatus,
  studioJson,
  type StudioItem,
} from "../lib/studio";
import { classifyFieldValue, type StudioFieldClassification } from "../lib/studio-protection";
import {
  defaultEditableField,
  fieldActionSupportsSelection,
  fieldActionTargets,
  itemDisplayTitle,
  itemRecordRef,
  visualFields,
  type StudioFieldAction,
  type StudioFieldActionContext,
} from "../lib/studio-editor";
import { cn } from "../lib/utils";
import { Badge } from "../ui/badge";
import { Button } from "../ui/button";
import { TextInput } from "../ui/input";
import { Icon } from "../ui/icon";
import { PanelLabel } from "../ui/panel";
import { CheckBox, Disclosure, ErrorNote, Tip } from "./studio-parts";

export type StudioInspectorProps = {
  item: StudioItem | null;
  /** 1-based display position in the active revision. 0 when no item is focused. */
  position: number;
  itemCount: number;
  revision: string;
  busy: boolean;
  fieldActions?: StudioFieldAction[];
  onReplaceField: (position: number, path: string, text: string) => void;
  onMaskFields: (position: number, paths: string[]) => void;
  onRunFieldAction: (action: StudioFieldAction, context: StudioFieldActionContext) => void;
};

const MAX_EDIT_TEXT = 90_000;

function previewValue(text: string): string {
  if (classifyFieldValue(text) === "encrypted") return "encrypted envelope · key required to decrypt";
  const compact = text.replace(/\s+/g, " ").trim();
  if (!compact) return "(empty)";
  return compact.length > 72 ? `${compact.slice(0, 72)}…` : compact;
}

function MetaRow(props: { label: string; value: string; mono?: boolean }) {
  return (
    <View class="grid grid-cols-[116px_minmax(0,1fr)] items-start gap-3 border-b border-rule py-1.5 last:border-b-0">
      <Text class="text-[11px] leading-5 text-muted">{props.label}</Text>
      <Text class={cn("min-w-0 text-[11px] leading-5 text-ink", props.mono && "font-mono")}>
        {props.value}
      </Text>
    </View>
  );
}

export function StudioInspector(props: StudioInspectorProps) {
  const fields = computed(() => (props.item ? visualFields(props.item) : []));
  const activePath = linkedSignal<string | null>(() => {
    fields();
    props.position;
    return defaultEditableField(fields())?.path ?? null;
  });
  const draftText = linkedSignal(() => {
    fields();
    props.position;
    return defaultEditableField(fields())?.text ?? "";
  });
  const checkedPaths = linkedSignal<string[]>(() => {
    fields();
    props.position;
    return [];
  });
  const localError = linkedSignal<string | null>(() => {
    fields();
    props.position;
    return null;
  });

  const activeField = computed(
    () => fields().find((field) => field.path === activePath()) ?? null,
  );
  const checkedFields = computed(() =>
    fields().filter((field) => checkedPaths().includes(field.path)),
  );
  const checkedProtected = computed(() =>
    checkedFields().some((field) => classifyFieldValue(field.text) !== "plain"),
  );
  const activeProtection = computed<StudioFieldClassification>(() =>
    activeField() ? classifyFieldValue(activeField()?.text ?? "") : "plain",
  );
  const activeEncrypted = computed(() => activeProtection() === "encrypted");

  function chooseActive(path: string) {
    const field = fields().find((entry) => entry.path === path);
    if (!field) return;
    activePath.set(field.path);
    draftText.set(field.text);
    localError.set(null);
  }

  function toggleChecked(path: string) {
    checkedPaths.update((current) =>
      current.includes(path)
        ? current.filter((entry) => entry !== path)
        : [...current, path],
    );
  }

  function saveActiveText() {
    if (!props.item || !activeField() || props.busy) return;
    if (draftText().length > MAX_EDIT_TEXT) {
      localError.set(`Field text is too long; keep it under ${MAX_EDIT_TEXT} characters.`);
      return;
    }
    if (draftText() === activeField()?.text) return;
    localError.set(null);
    props.onReplaceField(props.position, activeField()?.path ?? "", draftText());
  }

  function maskSelected() {
    if (!props.item || props.busy) return;
    const paths = checkedFields().map((field) => field.path);
    if (paths.length === 0) {
      localError.set("Select at least one field checkbox to mask.");
      return;
    }
    if (checkedProtected()) {
      localError.set(
        "Only plain fields can be masked; masked, hidden, and encrypted fields keep their marker.",
      );
      return;
    }
    localError.set(null);
    props.onMaskFields(props.position, paths);
  }

  function maskActive() {
    if (!props.item || !activeField() || props.busy) return;
    if (activeProtection() !== "plain") {
      localError.set("Only plain fields can be masked; this field already has a protection marker.");
      return;
    }
    localError.set(null);
    props.onMaskFields(props.position, [activeField()?.path ?? ""]);
  }

  function runAction(action: StudioFieldAction) {
    if (!props.item || props.busy) return;
    const checked = checkedFields();
    if (!fieldActionSupportsSelection(action, props.item, checked)) {
      localError.set("Select fields that this action supports.");
      return;
    }
    localError.set(null);
    props.onRunFieldAction(action, {
      revision: props.revision,
      position: props.position,
      item: props.item,
      fields: fieldActionTargets(checked, props.position),
      fieldsByName: checked,
    });
  }

  return (
    <View class="gap-4" testID="studio-inspector">
      <If
        when={props.item}
        else={
          <Text class="text-xs leading-5 text-muted">
            Focus an item to inspect its provenance, edit message text, select visual fields, or mask them.
          </Text>
        }
      >
        {(item) => (
          <View class="gap-4">
            <View class="flex-row items-center justify-between gap-2">
              <PanelLabel>Metadata</PanelLabel>
              <Text class="font-mono text-[11px] tabular-nums text-muted">
                {`item ${props.position} / ${props.itemCount}`}
              </Text>
            </View>

            <View class="border-y border-rule">
              <MetaRow label="display position" value={`#${props.position} (1-based)`} mono />
              <MetaRow label="title" value={itemDisplayTitle(item())} />
              <MetaRow label="item index" value={String(item().index)} mono />
              <MetaRow label="kind" value={item().kind} mono />
              <MetaRow label="source" value={item().source || "—"} mono />
              <MetaRow label="origin revision" value={item().revision || "—"} mono />
              <If when={itemRecordRef(item())}>
                <MetaRow label="record reference" value={itemRecordRef(item()) ?? ""} mono />
              </If>
              <MetaRow label="status" value={studioItemStatus(item())} mono />
              <MetaRow label="value size" value={`${studioItemJsonLength(item())} bytes`} mono />
            </View>

            <If when={localError()}>
              <ErrorNote message={localError() ?? ""} />
            </If>

            <View class="gap-2 border-t border-rule pt-3">
              <View class="flex-row items-center justify-between gap-2">
                <Text class="text-[13px] font-semibold text-ink">Visible fields</Text>
                <Text class="font-mono text-[11px] tabular-nums text-muted">
                  {`${fields().length} editable`}
                </Text>
              </View>
              <Text class="text-[11px] leading-5 text-muted">
                {"Pick a field to edit its text directly, or tick checkboxes to mask several fields at once. Identity and metadata fields are not editable. Masking writes "}
                <Text class="font-mono">[masked]</Text>
                {", hiding writes "}
                <Text class="font-mono">[hidden]</Text>
                {", and encryption writes a "}
                <Text class="font-mono">sivtr-field-v1:</Text>
                {" envelope; each creates a derived revision while earlier revisions and the captured source keep their original bytes."}
              </Text>
              <If
                when={fields().length > 0}
                else={
                  <View class="border-y border-rule py-3">
                    <Text class="text-[11px] leading-5 text-muted">
                      No editable string fields were found in this item. Its structure and metadata stay protected.
                    </Text>
                  </View>
                }
              >
                <Scroll class="max-h-64 shrink-0 border-y border-rule" contentClass="grow">
                  <Each of={fields()} key={(field) => field.path}>
                    {(field) => {
                      const protection = () => classifyFieldValue(field().text);
                      const activeRow = () => field().path === activePath();
                      return (
                        <View
                          class={cn(
                            "flex-row items-start gap-2 border-b border-rule py-2 last:border-b-0",
                            activeRow() && "bg-surface",
                          )}
                        >
                          <CheckBox
                            checked={checkedPaths().includes(field().path)}
                            label={`Select field ${field().label} for masking or field actions`}
                            onChange={() => toggleChecked(field().path)}
                            class="mt-0.5"
                          />
                          <View
                            class="min-w-0 flex-1 shrink gap-0.5 active:opacity-80"
                            role="button"
                            accessibilityLabel={`Edit field ${field().label}`}
                            onPress={() => chooseActive(field().path)}
                          >
                            <View class="flex-row flex-wrap items-center gap-1.5">
                              <Text class="min-w-0 flex-1 shrink truncate text-xs font-medium text-ink">
                                {field().label}
                              </Text>
                              <If when={protection() === "masked"}>
                                <Tip text="Masked with [masked] by an edit">
                                  <Badge class="gap-0.5">
                                    <Icon name="EyeOff" size={10} tone="muted" />
                                    <Text class="font-mono text-[10px] leading-4 text-muted">masked</Text>
                                  </Badge>
                                </Tip>
                              </If>
                              <If when={protection() === "hidden"}>
                                <Tip text="Hidden with [hidden] by field_hide">
                                  <Badge variant="warning" class="gap-0.5">
                                    <Icon name="Ban" size={10} tone="warn" />
                                    <Text class="font-mono text-[10px] leading-4 text-warn">hidden</Text>
                                  </Badge>
                                </Tip>
                              </If>
                              <If when={protection() === "encrypted"}>
                                <Tip text="Encrypted envelope (sivtr-field-v1); the key is not stored">
                                  <Badge class="gap-0.5 border-accent/40 bg-accent/10">
                                    <Icon name="Lock" size={10} tone="ink" />
                                    <Text class="font-mono text-[10px] leading-4 text-accent">encrypted</Text>
                                  </Badge>
                                </Tip>
                              </If>
                            </View>
                            <Text class="truncate font-mono text-[11px] text-muted">
                              {previewValue(field().text)}
                            </Text>
                            <Text class="truncate font-mono text-[11px] text-muted/80">{field().path}</Text>
                          </View>
                        </View>
                      );
                    }}
                  </Each>
                </Scroll>
              </If>
              <If when={fields().length > 0}>
                <View class="flex-row flex-wrap items-center gap-1.5">
                  <Tip
                    text={
                      checkedProtected()
                        ? "Only plain fields can be masked; protected fields keep their marker"
                        : "Write [masked] into the selected fields in this draft"
                    }
                  >
                    <Button
                      variant="outline"
                      disabled={props.busy || checkedFields().length === 0 || checkedProtected()}
                      onPress={maskSelected}
                    >
                      <Icon name="Shield" size={14} tone="ink" />
                      <Text class="text-xs font-medium">{`Mask selected (${checkedFields().length})`}</Text>
                    </Button>
                  </Tip>
                  <Button
                    variant="ghost"
                    disabled={checkedFields().length === 0}
                    onPress={() => checkedPaths.set([])}
                  >
                    <Text class="text-xs font-medium">Clear checks</Text>
                  </Button>
                </View>
              </If>
            </View>

            <If when={activeField()}>
              {(active) => (
                <View class="gap-2 border-t border-rule pt-3">
                  <View class="flex-row items-center gap-1.5">
                    <Icon name="Eye" size={14} tone="muted" />
                    <Text class="text-[13px] font-semibold text-ink">Edit field text</Text>
                    <Tip text={active().path} class="ml-auto min-w-0 shrink flex-row">
                      <Text class="min-w-0 shrink truncate font-mono text-[11px] text-muted">
                        {active().path}
                      </Text>
                    </Tip>
                  </View>
                  <Text class="text-[11px] leading-5 text-muted">
                    {`${active().label}. ${activeEncrypted()
                      ? "This field holds an encrypted envelope. Use Decrypt fields with the matching key; plain text editing is disabled so the envelope is not overwritten. Earlier revisions still hold the original value."
                      : "Plain text only; saving writes a derived value into the draft and leaves the captured source and earlier revisions unchanged."}`}
                  </Text>
                  <TextInput
                    value={activeEncrypted() ? "[encrypted field]" : draftText()}
                    onChange={(value) => draftText.set(value)}
                    multiline={true}
                    disabled={activeEncrypted()}
                    accessibilityLabel={`Edit text for ${active().label}`}
                    maxLength={MAX_EDIT_TEXT}
                    class="min-h-24 py-2 leading-relaxed"
                  />
                  <View class="flex-row flex-wrap items-center justify-between gap-2">
                    <Text class="font-mono text-[11px] tabular-nums text-muted">
                      {`${draftText().length} / ${MAX_EDIT_TEXT} · ${active().group}`}
                    </Text>
                    <View class="flex-row flex-wrap items-center gap-1.5">
                      <Tip
                        text={
                          activeProtection() === "plain"
                            ? "Replace this plain field with [masked] in the draft"
                            : "Only plain fields can be masked"
                        }
                      >
                        <Button
                          size="sm"
                          variant="outline"
                          class="h-7"
                          disabled={props.busy || activeProtection() !== "plain"}
                          onPress={maskActive}
                        >
                          <Icon name="Shield" size={14} tone="ink" />
                          <Text class="text-xs font-medium">Mask field</Text>
                        </Button>
                      </Tip>
                      <Button
                        size="sm"
                        variant="outline"
                        class="h-7"
                        disabled={props.busy || activeEncrypted() || draftText() === active().text}
                        onPress={saveActiveText}
                      >
                        <Text class="text-xs font-medium">Save text</Text>
                      </Button>
                    </View>
                  </View>
                </View>
              )}
            </If>

            <If when={(props.fieldActions?.length ?? 0) > 0}>
              <View class="gap-2 border-t border-rule pt-3">
                <Text class="text-[13px] font-semibold text-ink">Field actions</Text>
                <Text class="text-[11px] leading-5 text-muted">
                  Extra actions run on the checked fields. Only actions plugged into this workbench appear here.
                </Text>
                <View class="flex-row flex-wrap gap-1.5">
                  <Each of={props.fieldActions ?? []} key={(action) => action.id}>
                    {(action) => {
                      const supported = () =>
                        fieldActionSupportsSelection(action(), item(), checkedFields());
                      return (
                        <Tip text={action().description ?? action().label}>
                          <Button
                            size="sm"
                            variant="outline"
                            class="h-7"
                            disabled={props.busy || !supported()}
                            onPress={() => runAction(action())}
                          >
                            <Text class="text-xs font-medium">
                              {`${action().label}${checkedFields().length > 0 ? ` (${checkedFields().length})` : ""}`}
                            </Text>
                          </Button>
                        </Tip>
                      );
                    }}
                  </Each>
                </View>
              </View>
            </If>

            <Disclosure
              label="Raw item value"
              header={<Text class="text-xs font-medium text-muted">Raw item value</Text>}
              class="border-t border-rule pt-3"
              contentClass="mt-2"
            >
              <Scroll class="max-h-56 shrink-0 rounded-sm bg-surface" contentClass="p-2">
                <Text class="font-mono text-[11px] leading-5 text-ink/85">
                  {studioJson(item().value)}
                </Text>
              </Scroll>
            </Disclosure>
          </View>
        )}
      </If>
    </View>
  );
}
