/**
 * Field hiding and field encryption actions for StudioWorkbench.
 *
 * Each action calls the allowlisted `/api/studio` route with one of the
 * existing Rust `studio::field` operations. The key is read from the
 * transient confirmation dialog, validated locally, sent in the POST body
 * only for encrypt/decrypt, and never stored, logged, or put in a URL.
 */
import {
  studioApi,
  type StudioItems,
  type StudioRequestPayload,
} from "./studio";
import type { StudioFieldAction, StudioFieldActionContext } from "./studio-editor";
import { classifyFieldValue } from "./studio-protection";

const FIELD_KEY = /^[0-9a-fA-F]{64}$/;
const MAX_FIELD_PATH = 1_024;

export type FieldActionId = "field-hide" | "field-encrypt" | "field-decrypt";

/** Build the exact wire request for one field action without echoing the key. */
export function buildFieldActionPayload(
  actionId: FieldActionId,
  context: StudioFieldActionContext,
): StudioRequestPayload {
  if (typeof context.revision !== "string" || !context.revision) {
    throw new Error("The draft revision is missing.");
  }
  if (!Number.isSafeInteger(context.position) || context.position < 1) {
    throw new Error("The item position is invalid.");
  }
  if (context.fields.length === 0) {
    throw new Error("Select at least one visible field for this action.");
  }
  const seen = new Set<string>();
  const fields = context.fields.map((target) => {
    if (target.position !== context.position) {
      throw new Error("Field targets must belong to the focused item.");
    }
    if (
      typeof target.path !== "string"
      || !target.path.startsWith("/")
      || target.path.length > MAX_FIELD_PATH
    ) {
      throw new Error("Field paths must be JSON Pointers such as /text.");
    }
    const dedupe = `${target.position}\u0000${target.path}`;
    if (seen.has(dedupe)) throw new Error("The same field target was selected twice.");
    seen.add(dedupe);
    return { index: target.position, path: target.path };
  });
  if (actionId === "field-hide") {
    return { op: "field_hide", revision: context.revision, fields };
  }
  const key = context.key;
  if (typeof key !== "string" || !FIELD_KEY.test(key)) {
    throw new Error("Enter a 64-character hexadecimal key (32 raw bytes).");
  }
  return {
    op: actionId === "field-encrypt" ? "field_encrypt" : "field_decrypt",
    revision: context.revision,
    fields,
    key,
  };
}

type FieldRequest = (payload: StudioRequestPayload) => Promise<StudioItems>;

/**
 * Create the hide/encrypt/decrypt actions. `request` defaults to the shared
 * Studio API client and is injectable for deterministic tests.
 */
export function createStudioFieldActions(request: FieldRequest = studioApi): StudioFieldAction[] {
  const run =
    (actionId: FieldActionId) =>
    (context: StudioFieldActionContext): Promise<StudioItems> =>
      request(buildFieldActionPayload(actionId, context));

  return [
    {
      id: "field-hide",
      label: "Hide fields",
      description: "Write [hidden] into the selected fields in a new derived revision (distinct from [masked] and encryption).",
      supports: (field) => {
        const protection = classifyFieldValue(field.text);
        return protection !== "hidden" && protection !== "encrypted";
      },
      confirmation: {
        title: "Hide selected fields?",
        description:
          "Writes [hidden] into the selected fields as a new derived revision. Masking writes [masked] and encryption writes an encrypted envelope. The current revision, earlier revisions, and captured source keep their original bytes.",
        confirmLabel: "Hide fields",
      },
      run: run("field-hide"),
    },
    {
      id: "field-encrypt",
      label: "Encrypt fields",
      description: "Encrypt selected plain fields with a 32-byte hex key into sivtr-field-v1 envelopes in a new derived revision.",
      supports: (field) => classifyFieldValue(field.text) === "plain",
      confirmation: {
        title: "Encrypt selected fields?",
        description:
          "Encrypts the selected fields into sivtr-field-v1 envelopes using your key. The key is kept only for this request: it is not stored, logged, or placed in a URL, and sivtr cannot recover it. Earlier revisions and source logs still hold the plaintext, so this protects selected derived fields rather than the whole database.",
        confirmLabel: "Encrypt fields",
        requiresKey: true,
      },
      run: run("field-encrypt"),
    },
    {
      id: "field-decrypt",
      label: "Decrypt fields",
      description: "Decrypt selected encrypted fields with the matching key into a new derived revision.",
      supports: (field) => classifyFieldValue(field.text) === "encrypted",
      confirmation: {
        title: "Decrypt selected fields?",
        description:
          "Decrypts the selected encrypted fields into a new derived revision using your key. The key is kept only for this request, and earlier revisions stay unchanged and addressable.",
        confirmLabel: "Decrypt fields",
        requiresKey: true,
      },
      run: run("field-decrypt"),
    },
  ];
}

export const DEFAULT_STUDIO_FIELD_ACTIONS = createStudioFieldActions();
