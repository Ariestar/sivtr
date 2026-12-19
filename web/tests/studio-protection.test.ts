import { describe, expect, test } from "bun:test";
import {
  attachmentNameError,
  base64DataError,
  buildProtectionRequest,
  classifyFieldValue,
  FIELD_ENVELOPE_PREFIX,
  FIELD_HIDDEN,
  FIELD_MASKED,
  MAX_ATTACHMENT_BASE64_CHARS,
  mediaTypeError,
  projectProtectionResult,
  PROTECTION_OPS,
  redactProtectionSecret,
  MAX_WEB_ATTACHMENT_BATCH_BYTES,
} from "../lib/studio-protection";
import {
  createStudioFieldActions,
  buildFieldActionPayload,
  type FieldActionId,
} from "../lib/studio-field-actions";
import {
  executeAttachmentDownloads,
  planAttachmentDownloads,
  prepareAttachmentUpload,
  safeDownloadName,
  uniqueDownloadNames,
  verifyDownloadedPayload,
  type DownloadAttachmentItem,
} from "../lib/studio-attachments";
import { studioItemBody, type StudioItem, type StudioItems, type StudioRequestPayload } from "../lib/studio";
import {
  explainDiffChanges,
  fieldActionSupportsSelection,
  fieldActionTargets,
  visualFields,
  type StudioFieldActionContext,
  type StudioVisualField,
} from "../lib/studio-editor";

const REV_A = "a".repeat(64);
const REV_B = "b".repeat(64);
const REV_C = "c".repeat(64);
const HASH_A = "1".repeat(64);
const HASH_B = "2".repeat(64);
const ABC_HASH = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
const KEY = "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f";
const ENVELOPE = `${FIELD_ENVELOPE_PREFIX}${"ab".repeat(37)}`;

function eventItem(overrides: Partial<StudioItem> & { value: unknown }): StudioItem {
  return {
    source: "demo",
    revision: REV_A,
    index: 1,
    kind: "event",
    ...overrides,
  };
}

function targets() {
  return [{ index: 1, path: "/text" }];
}

describe("field classification and projections", () => {
  test("plain, masked, hidden and encrypted field values are distinct", () => {
    expect(classifyFieldValue("hello")).toBe("plain");
    expect(classifyFieldValue(FIELD_MASKED)).toBe("masked");
    expect(classifyFieldValue(FIELD_HIDDEN)).toBe("hidden");
    expect(classifyFieldValue(ENVELOPE)).toBe("encrypted");
    expect(classifyFieldValue(`${FIELD_ENVELOPE_PREFIX}${"a".repeat(73)}`)).toBe("plain");
    expect(classifyFieldValue(`${FIELD_ENVELOPE_PREFIX}${"zz".repeat(37)}`)).toBe("plain");
    expect(classifyFieldValue(`${FIELD_ENVELOPE_PREFIX}${"a".repeat(75)}`)).toBe("plain");
    expect(classifyFieldValue("sivtr-field-v1: literal text")).toBe("plain");
  });

  test("preview projection labels encrypted envelopes without hiding masked or hidden text", () => {
    expect(studioItemBody(eventItem({ value: { kind: "message", role: "user", text: ENVELOPE } }))).toBe(
      "[encrypted field]",
    );
    expect(studioItemBody(eventItem({ value: { kind: "message", role: "user", text: FIELD_HIDDEN } }))).toBe(
      FIELD_HIDDEN,
    );
    expect(studioItemBody(eventItem({ value: { kind: "message", role: "user", text: FIELD_MASKED } }))).toBe(
      FIELD_MASKED,
    );
    const raw = (item: StudioItem) => ({
      source: item.source,
      revision: item.revision,
      index: item.index,
      kind: item.kind,
      value: item.value,
    });
    const explained = explainDiffChanges([
      {
        index: 1,
        before: raw(eventItem({ value: { kind: "message", role: "user", text: "secret" } })),
        after: raw(eventItem({ value: { kind: "message", role: "user", text: ENVELOPE } })),
      },
      {
        index: 2,
        before: raw(eventItem({ index: 2, value: { kind: "message", role: "user", text: "secret" } })),
        after: raw(eventItem({ index: 2, value: { kind: "message", role: "user", text: FIELD_HIDDEN } })),
      },
    ]);
    expect(explained[0].fields[0]?.after).toBe("encrypted");
    expect(explained[0].summary).toContain("was encrypted.");
    expect(explained[1].fields[0]?.after).toBe("hidden");
    expect(explained[1].summary).toContain("was hidden.");
  });
});

describe("protection request schema", () => {
  test("accepts only the allowlisted operations", () => {
    expect(PROTECTION_OPS).toContain("field_hide");
    expect(PROTECTION_OPS).toContain("attachment_detach");
    expect((PROTECTION_OPS as readonly string[]).includes("field_unknown")).toBe(false);
    expect((PROTECTION_OPS as readonly string[]).includes("portable_import")).toBe(false);
  });

  test("field hide builds an index/path request and rejects unexpected fields", () => {
    const built = buildProtectionRequest("field_hide", {
      op: "field_hide",
      revision: REV_A,
      fields: targets(),
    });
    expect(built).toEqual({
      ok: true,
      value: { op: "field_hide", revision: REV_A, fields: [{ index: 1, path: "/text" }] },
    });
    expect(buildProtectionRequest("field_hide", {
      op: "field_hide",
      revision: REV_A,
      fields: targets(),
      key: KEY,
    }).ok).toBe(false);
    expect(buildProtectionRequest("field_hide", {
      op: "field_hide",
      revision: REV_A,
      fields: [{ index: 1, path: "/text", command: "ls" }],
    }).ok).toBe(false);
  });

  test("field encrypt and decrypt require a 64-hex key and never echo it", () => {
    for (const op of ["field_encrypt", "field_decrypt"] as const) {
      const built = buildProtectionRequest(op, {
        op,
        revision: REV_A,
        fields: targets(),
        key: KEY,
      });
      expect(built).toEqual({
        ok: true,
        value: { op, revision: REV_A, fields: [{ index: 1, path: "/text" }], key: KEY },
      });
      const missing = buildProtectionRequest(op, { op, revision: REV_A, fields: targets() });
      expect(missing.ok).toBe(false);
      const badKey = "not-a-hex-key-secret";
      const rejected = buildProtectionRequest(op, {
        op,
        revision: REV_A,
        fields: targets(),
        key: badKey,
      });
      expect(rejected.ok).toBe(false);
      if (!rejected.ok) expect(rejected.error).not.toContain(badKey);
      const extra = buildProtectionRequest(op, {
        op,
        revision: REV_A,
        fields: targets(),
        key: KEY,
        path: "/etc/passwd",
      });
      expect(extra.ok).toBe(false);
    }
  });

  test("field targets are validated, bounded and deduplicated", () => {
    const invalidBodies: Record<string, unknown>[] = [
      { op: "field_hide", revision: REV_A, fields: [] },
      { op: "field_hide", revision: REV_A, fields: [{ index: 1, path: "/text" }, { index: 1, path: "/text" }] },
      { op: "field_hide", revision: REV_A, fields: [{ index: 0, path: "/text" }] },
      { op: "field_hide", revision: REV_A, fields: [{ index: 1, path: "text" }] },
      { op: "field_hide", revision: REV_A, fields: [{ index: 1, path: "/a\u0001b" }] },
      { op: "field_hide", revision: REV_A, fields: [{ index: 1, path: "/a", extra: true }] },
      { op: "field_hide", revision: "A".repeat(64), fields: targets() },
      { op: "field_hide", revision: REV_A, fields: Array.from({ length: 201 }, (_, i) => ({ index: i + 1, path: "/text" })) },
    ];
    for (const body of invalidBodies) {
      expect(buildProtectionRequest("field_hide", body).ok).toBe(false);
    }
  });

  test("attachment list, verify, read, refs, attach and detach build strict requests", () => {
    expect(buildProtectionRequest("attachment_list", { op: "attachment_list", revision: REV_A })).toEqual({
      ok: true,
      value: { op: "attachment_list", revision: REV_A },
    });
    expect(buildProtectionRequest("attachment_verify", {
      op: "attachment_verify",
      hashes: [HASH_A, HASH_B],
    })).toEqual({
      ok: true,
      value: { op: "attachment_verify", hashes: [HASH_A, HASH_B] },
    });
    expect(buildProtectionRequest("attachment_read", {
      op: "attachment_read",
      hashes: [HASH_A],
    })).toEqual({
      ok: true,
      value: { op: "attachment_read", hashes: [HASH_A] },
    });
    expect(buildProtectionRequest("attachment_refs", { op: "attachment_refs", hash: HASH_A })).toEqual({
      ok: true,
      value: { op: "attachment_refs", hash: HASH_A },
    });
    const attach = buildProtectionRequest("attachment_attach", {
      op: "attachment_attach",
      revision: REV_A,
      media_type: "image/png",
      name: "shot.png",
      data: "YWJj",
      expected_hash: ABC_HASH,
      source: "demo",
    });
    expect(attach).toEqual({
      ok: true,
      value: {
        op: "attachment_attach",
        revision: REV_A,
        media_type: "image/png",
        data: "YWJj",
        name: "shot.png",
        expected_hash: ABC_HASH,
        source: "demo",
      },
    });
    expect(buildProtectionRequest("attachment_detach", {
      op: "attachment_detach",
      revision: REV_A,
      index: 3,
      source: "demo",
    })).toEqual({
      ok: true,
      value: { op: "attachment_detach", revision: REV_A, index: 3, source: "demo" },
    });
  });

  test("attachment input rejects paths, control characters, bad hashes and oversized payloads", () => {
    const baseAttach = {
      op: "attachment_attach",
      revision: REV_A,
      media_type: "image/png",
      data: "YWJj",
    };
    for (const name of ["../script.sh", "a/b.png", "a\\b.png", "C:drive.png", ".", "..", "", "bad\u0000name"]) {
      expect(buildProtectionRequest("attachment_attach", { ...baseAttach, name }).ok).toBe(false);
    }
    for (const mediaType of ["image png", "", "text/html; charset=utf-8", "image/png\nx"]) {
      expect(buildProtectionRequest("attachment_attach", { ...baseAttach, media_type: mediaType }).ok).toBe(false);
    }
    for (const data of ["***", "YWJ", "YWJ=", "YWJj\n", "AA=A"]) {
      expect(buildProtectionRequest("attachment_attach", { ...baseAttach, data }).ok).toBe(false);
    }
    for (const data of ["", "YQ==", "YWI=", "YWJj"]) {
      expect(buildProtectionRequest("attachment_attach", { ...baseAttach, data }).ok).toBe(true);
    }
    const tooLong = "A".repeat(MAX_ATTACHMENT_BASE64_CHARS + 4);
    expect(base64DataError(tooLong)).toContain("too large");
    expect(buildProtectionRequest("attachment_attach", { ...baseAttach, data: tooLong }).ok).toBe(false);
    expect(buildProtectionRequest("attachment_attach", { ...baseAttach, path: "/tmp/out" }).ok).toBe(false);
    expect(buildProtectionRequest("attachment_attach", {
      ...baseAttach,
      expected_hash: ABC_HASH.toUpperCase(),
    }).ok).toBe(false);
    expect(buildProtectionRequest("attachment_attach", { ...baseAttach, source: "bad\u0001source" }).ok).toBe(false);
    expect(buildProtectionRequest("attachment_detach", {
      op: "attachment_detach",
      revision: REV_A,
      index: 0,
    }).ok).toBe(false);
    expect(buildProtectionRequest("attachment_detach", {
      op: "attachment_detach",
      revision: REV_A,
      index: 1,
      path: "/tmp",
    }).ok).toBe(false);
    expect(buildProtectionRequest("attachment_read", { op: "attachment_read", hashes: [] }).ok).toBe(false);
    expect(buildProtectionRequest("attachment_read", {
      op: "attachment_read",
      hashes: Array.from({ length: 17 }, (_, index) => `${index}`.padStart(64, "0")),
    }).ok).toBe(false);
    expect(buildProtectionRequest("attachment_read", {
      op: "attachment_read",
      hashes: [HASH_A, HASH_A],
    }).ok).toBe(false);
    expect(buildProtectionRequest("attachment_list", {
      op: "attachment_list",
      revision: REV_A,
      command: "ls",
    }).ok).toBe(false);
    expect(buildProtectionRequest("attachment_refs", {
      op: "attachment_refs",
      hash: HASH_A,
      path: "/tmp",
    }).ok).toBe(false);
  });

  test("name and media type helpers reject unsafe values", () => {
    expect(attachmentNameError("shot.png")).toBeNull();
    expect(attachmentNameError("a/b")).toContain("not a path");
    expect(mediaTypeError("image/png")).toBeNull();
    expect(mediaTypeError("not a mime")).toContain("type/subtype");
  });
});

describe("protection result projection", () => {
  test("field results are whitelisted and drop unrelated daemon fields such as a key echo", () => {
    const item = eventItem({ value: { kind: "message", role: "user", text: ENVELOPE } });
    const projected = projectProtectionResult(
      "field_encrypt",
      { revision: REV_B, items: [item], key: KEY, extra: true },
      { op: "field_encrypt", revision: REV_A, fields: targets(), key: KEY },
    );
    expect(projected).toEqual({ ok: true, value: { revision: REV_B, items: [item] } });
    expect(projectProtectionResult("field_hide", { revision: REV_B }, {})).toEqual({
      ok: false,
      error: "The daemon returned an unexpected field operation payload",
    });
  });

  test("attachment list and refs are projected from whitelisted fields only", () => {
    const listed = projectProtectionResult(
      "attachment_list",
      {
        revision: REV_A,
        attachments: [
          {
            index: 3,
            source: "demo",
            origin_revision: REV_B,
            hash: HASH_A,
            media_type: "image/png",
            name: "shot.png",
            at: null,
            bytes: 3,
            extra: "drop-me",
          },
        ],
        total_bytes: 3,
        extra: "drop-me",
      },
      { op: "attachment_list", revision: REV_A },
    );
    expect(listed).toEqual({
      ok: true,
      value: {
        revision: REV_A,
        attachments: [
          {
            source: "demo",
            origin_revision: REV_B,
            index: 3,
            media_type: "image/png",
            name: "shot.png",
            at: null,
            bytes: 3,
            hash: HASH_A,
          },
        ],
        total_bytes: 3,
      },
    });
    expect(projectProtectionResult(
      "attachment_list",
      { revision: REV_B, attachments: [], total_bytes: 0 },
      { op: "attachment_list", revision: REV_A },
    ).ok).toBe(false);
    expect(projectProtectionResult(
      "attachment_list",
      { revision: REV_A, attachments: [], total_bytes: 5 },
      { op: "attachment_list", revision: REV_A },
    ).ok).toBe(false);

    const refs = projectProtectionResult(
      "attachment_refs",
      {
        hash: HASH_A,
        refs: [
          {
            revision: REV_B,
            source: "demo",
            origin_revision: REV_C,
            index: 2,
            media_type: "image/png",
            name: null,
            at: null,
            bytes: 3,
            secret: "drop-me",
          },
        ],
        count: 1,
        truncated: false,
        extra: "drop-me",
      },
      { op: "attachment_refs", hash: HASH_A },
    );
    expect(refs).toEqual({
      ok: true,
      value: {
        hash: HASH_A,
        refs: [
          {
            revision: REV_B,
            source: "demo",
            origin_revision: REV_C,
            index: 2,
            media_type: "image/png",
            name: null,
            at: null,
            bytes: 3,
          },
        ],
        count: 1,
        truncated: false,
      },
    });
    expect(projectProtectionResult(
      "attachment_refs",
      { hash: HASH_B, refs: [], count: 0, truncated: false },
      { op: "attachment_refs", hash: HASH_A },
    ).ok).toBe(false);
    expect(projectProtectionResult(
      "attachment_refs",
      { hash: HASH_A, refs: [], count: 1, truncated: false },
      { op: "attachment_refs", hash: HASH_A },
    ).ok).toBe(false);
  });

  test("verify and read results must match the requested hashes and recomputed sizes", () => {
    const verify = projectProtectionResult(
      "attachment_verify",
      { attachments: [{ hash: HASH_A, bytes: 3, verified: true, extra: 1 }], total_bytes: 3, extra: 1 },
      { op: "attachment_verify", hashes: [HASH_A] },
    );
    expect(verify).toEqual({
      ok: true,
      value: { attachments: [{ hash: HASH_A, bytes: 3, verified: true }], total_bytes: 3 },
    });
    expect(projectProtectionResult(
      "attachment_verify",
      { attachments: [{ hash: HASH_B, bytes: 3, verified: true }], total_bytes: 3 },
      { op: "attachment_verify", hashes: [HASH_A] },
    ).ok).toBe(false);
    expect(projectProtectionResult(
      "attachment_verify",
      { attachments: [{ hash: HASH_A, bytes: 3, verified: false }], total_bytes: 3 },
      { op: "attachment_verify", hashes: [HASH_A] },
    ).ok).toBe(false);

    const read = projectProtectionResult(
      "attachment_read",
      { attachments: [{ hash: HASH_A, bytes: 3, data: "YWJj", extra: "drop" }], total_bytes: 3, extra: true },
      { op: "attachment_read", hashes: [HASH_A] },
    );
    expect(read).toEqual({
      ok: true,
      value: { attachments: [{ hash: HASH_A, bytes: 3, data: "YWJj" }], total_bytes: 3 },
    });
    expect(projectProtectionResult(
      "attachment_read",
      { attachments: [{ hash: HASH_A, bytes: 3, data: "YWJj" }], total_bytes: 3 },
      { op: "attachment_read", hashes: [HASH_B] },
    ).ok).toBe(false);
    expect(projectProtectionResult(
      "attachment_read",
      { attachments: [{ hash: HASH_A, bytes: 3, data: "YWJk" }], total_bytes: 3 },
      { op: "attachment_read", hashes: [HASH_A] },
    ).ok).toBe(true);
    expect(projectProtectionResult(
      "attachment_read",
      { attachments: [{ hash: HASH_A, bytes: 4, data: "YWJj" }], total_bytes: 4 },
      { op: "attachment_read", hashes: [HASH_A] },
    ).ok).toBe(false);
    expect(projectProtectionResult(
      "attachment_read",
      { attachments: [{ hash: HASH_A, bytes: 3, data: "***" }], total_bytes: 3 },
      { op: "attachment_read", hashes: [HASH_A] },
    ).ok).toBe(false);
  });

  test("attach and detach results validate and project the attachment metadata", () => {
    const items = [eventItem({ value: { kind: "message", role: "user", text: "hi" } })];
    const attached = projectProtectionResult(
      "attachment_attach",
      {
        revision: REV_B,
        items,
        attachment: {
          index: 2,
          hash: HASH_A,
          media_type: "image/png",
          name: "shot.png",
          at: null,
          bytes: 3,
          extra: "drop",
        },
        extra: true,
      },
      {},
    );
    expect(attached).toEqual({
      ok: true,
      value: {
        revision: REV_B,
        items,
        attachment: {
          index: 2,
          hash: HASH_A,
          media_type: "image/png",
          name: "shot.png",
          at: null,
          bytes: 3,
        },
      },
    });
    const detached = projectProtectionResult(
      "attachment_detach",
      {
        revision: REV_C,
        items,
        removed: {
          index: 2,
          hash: HASH_A,
          media_type: "image/png",
          name: null,
          at: null,
          bytes: 3,
        },
        remaining_refs: 0,
        extra: "drop",
      },
      {},
    );
    expect(detached).toEqual({
      ok: true,
      value: {
        revision: REV_C,
        items,
        removed: {
          index: 2,
          hash: HASH_A,
          media_type: "image/png",
          name: null,
          at: null,
          bytes: 3,
        },
        remaining_refs: 0,
      },
    });
    expect(projectProtectionResult("attachment_attach", { revision: REV_B, items }, {}).ok).toBe(false);
    expect(projectProtectionResult("attachment_detach", {
      revision: REV_C,
      items,
      removed: { index: 2, hash: HASH_A, media_type: "image/png", name: null, at: null, bytes: 3 },
      remaining_refs: -1,
    }, {}).ok).toBe(false);
  });

  test("redaction removes echoed secrets without touching unrelated messages", () => {
    const request = { op: "field_encrypt", revision: REV_A, fields: targets(), key: KEY };
    expect(redactProtectionSecret(`failed for ${KEY}`, request)).toBe("failed for [redacted]");
    expect(redactProtectionSecret(`failed for ${KEY.toUpperCase()}`, request)).toBe("failed for [redacted]");
    expect(redactProtectionSecret("field decryption failed", request)).toBe("field decryption failed");
    expect(redactProtectionSecret(`plain ${KEY}`, { op: "attachment_list" })).toBe(`plain ${KEY}`);
  });
});

describe("field actions", () => {
  const fields: StudioVisualField[] = [
    { path: "/text", label: "Message text", text: "hello", group: "message", maskable: true },
    { path: "/cwd", label: "Working directory", text: FIELD_MASKED, group: "other", maskable: true },
    { path: "/title", label: "Title", text: FIELD_HIDDEN, group: "title", maskable: true },
    { path: "/model", label: "Model", text: ENVELOPE, group: "other", maskable: true },
  ];
  const item = eventItem({ value: { kind: "message", role: "user", text: "hello" } });

  test("actions expose explicit confirmations and only support matching field states", () => {
    const actions = createStudioFieldActions(async () => ({ revision: REV_B, items: [] }));
    expect(actions.map((action) => action.id)).toEqual(["field-hide", "field-encrypt", "field-decrypt"]);
    const hide = actions[0];
    const encrypt = actions[1];
    const decrypt = actions[2];
    expect(hide.confirmation?.requiresKey).toBeUndefined();
    expect(encrypt.confirmation?.requiresKey).toBe(true);
    expect(decrypt.confirmation?.requiresKey).toBe(true);
    expect(hide.confirmation?.description).toContain("original");
    expect(encrypt.confirmation?.description).toContain("not stored");
    expect(fieldActionSupportsSelection(hide, item, [fields[0]])).toBe(true);
    expect(fieldActionSupportsSelection(hide, item, [fields[1]])).toBe(true);
    expect(fieldActionSupportsSelection(hide, item, [fields[2]])).toBe(false);
    expect(fieldActionSupportsSelection(hide, item, [fields[3]])).toBe(false);
    expect(fieldActionSupportsSelection(encrypt, item, [fields[0]])).toBe(true);
    expect(fieldActionSupportsSelection(encrypt, item, [fields[1]])).toBe(false);
    expect(fieldActionSupportsSelection(encrypt, item, [fields[3]])).toBe(false);
    expect(fieldActionSupportsSelection(decrypt, item, [fields[3]])).toBe(true);
    expect(fieldActionSupportsSelection(decrypt, item, [fields[0]])).toBe(false);
    expect(fieldActionTargets([fields[0]], 4)).toEqual([{ position: 4, path: "/text" }]);
  });

  test("hide, encrypt and decrypt call only the allowlisted field ops with 1-based index", async () => {
    const requests: StudioRequestPayload[] = [];
    const fake = async (payload: StudioRequestPayload): Promise<StudioItems> => {
      requests.push(payload);
      return { revision: REV_B, items: [item] };
    };
    const actions = createStudioFieldActions(fake);
    const byId = (id: FieldActionId) => actions.find((action) => action.id === id)!;
    const base: StudioFieldActionContext = {
      revision: REV_A,
      position: 4,
      item,
      fields: [{ position: 4, path: "/text" }],
      fieldsByName: [fields[0]],
    };
    await expect(byId("field-hide").run({ ...base, key: KEY })).resolves.toEqual({ revision: REV_B, items: [item] });
    expect(requests[0]).toEqual({
      op: "field_hide",
      revision: REV_A,
      fields: [{ index: 4, path: "/text" }],
    });
    expect(requests[0]).not.toHaveProperty("key");
    await byId("field-encrypt").run({ ...base, key: KEY });
    expect(requests[1]).toEqual({
      op: "field_encrypt",
      revision: REV_A,
      fields: [{ index: 4, path: "/text" }],
      key: KEY,
    });
    await byId("field-decrypt").run({ ...base, key: KEY });
    expect(requests[2]).toEqual({
      op: "field_decrypt",
      revision: REV_A,
      fields: [{ index: 4, path: "/text" }],
      key: KEY,
    });
  });

  test("keyed actions reject malformed keys without calling the API or echoing the key", async () => {
    let calls = 0;
    const actions = createStudioFieldActions(async () => {
      calls += 1;
      return { revision: REV_B, items: [] };
    });
    const encrypt = actions[1];
    const itemWithFields: StudioItem = item;
    const context: StudioFieldActionContext = {
      revision: REV_A,
      position: 1,
      item: itemWithFields,
      fields: [{ position: 1, path: "/text" }],
      fieldsByName: visualFields(itemWithFields),
    };
    const badKey = "secret-invalid-key";
    let message = "";
    try {
      await encrypt.run({ ...context, key: badKey });
    } catch (cause) {
      message = cause instanceof Error ? cause.message : String(cause);
    }
    expect(calls).toBe(0);
    expect(message).toContain("64-character hexadecimal key");
    expect(message).not.toContain(badKey);
    expect(() => buildFieldActionPayload("field-hide", {
      ...context,
      fields: [{ position: 2, path: "/text" }],
    })).toThrow("focused item");
    expect(() => buildFieldActionPayload("field-hide", {
      ...context,
      fields: [{ position: 1, path: "text" }],
    })).toThrow("JSON Pointers");
    expect(() => buildFieldActionPayload("field-hide", {
      ...context,
      fields: [{ position: 1, path: "/text" }, { position: 1, path: "/text" }],
    })).toThrow("selected twice");
  });
});

describe("attachment upload, batching and download helpers", () => {
  test("prepareAttachmentUpload encodes base64 and commits to a SHA-256 check", async () => {
    const bytes = new TextEncoder().encode("abc");
    const prepared = await prepareAttachmentUpload({ name: "shot.png", mediaType: "image/png", bytes });
    expect(prepared).toEqual({
      name: "shot.png",
      media_type: "image/png",
      data: "YWJj",
      expected_hash: ABC_HASH,
      bytes: 3,
    });
    const fallback = await prepareAttachmentUpload({ name: "blob", mediaType: "", bytes });
    expect(fallback.media_type).toBe("application/octet-stream");
    const oneByte = await prepareAttachmentUpload({
      name: "a.bin",
      mediaType: "application/octet-stream",
      bytes: new Uint8Array([97]),
    });
    expect(oneByte.data).toBe("YQ==");
    const twoBytes = await prepareAttachmentUpload({
      name: "ab.bin",
      mediaType: "application/octet-stream",
      bytes: new Uint8Array([97, 98]),
    });
    expect(twoBytes.data).toBe("YWI=");
    expect(base64DataError("YQ==")).toBeNull();
    expect(base64DataError("YWI=")).toBeNull();
    expect(base64DataError("YWJ=")).toContain("valid base64");
    await expect(prepareAttachmentUpload({ name: "../x", mediaType: "image/png", bytes }))
      .rejects.toThrow("not a path");
    await expect(prepareAttachmentUpload({ name: "x", mediaType: "image png", bytes }))
      .rejects.toThrow("media type");
    await expect(prepareAttachmentUpload({
      name: "huge.bin",
      mediaType: "application/octet-stream",
      bytes: new Uint8Array(16 * 1024 * 1024 + 1),
    })).rejects.toThrow("limited to 16.0 MiB");
  });

  const itemOf = (hash: string, bytes: number, name: string | null = null, mediaType = "image/png"): DownloadAttachmentItem => ({
    hash,
    bytes,
    name,
    media_type: mediaType,
  });
  const hashOf = (index: number) => index.toString(16).padStart(64, "0");

  test("download batches stay within file-count and 16 MiB byte limits", () => {
    expect(planAttachmentDownloads([]).ok).toBe(false);
    const duplicate = planAttachmentDownloads([
      itemOf(HASH_A, 3, "a.png"),
      itemOf(HASH_A, 3, "a.png"),
    ]);
    expect(duplicate.ok).toBe(true);
    if (duplicate.ok) {
      expect(duplicate.unique).toHaveLength(1);
      expect(duplicate.batches).toHaveLength(1);
    }
    expect(planAttachmentDownloads([itemOf(HASH_A, 3), itemOf(HASH_A, 4)]).ok).toBe(false);
    const tenMiB = 10 * 1024 * 1024;
    const split = planAttachmentDownloads([itemOf(hashOf(1), tenMiB), itemOf(hashOf(2), tenMiB)]);
    expect(split.ok).toBe(true);
    if (split.ok) {
      expect(split.batches).toHaveLength(2);
      expect(split.totalBytes).toBe(20 * 1024 * 1024);
      for (const batch of split.batches) {
        expect(batch.reduce((sum, entry) => sum + entry.bytes, 0)).toBeLessThanOrEqual(MAX_WEB_ATTACHMENT_BATCH_BYTES);
      }
    }
    const byCount = planAttachmentDownloads(Array.from({ length: 17 }, (_, index) => itemOf(hashOf(index + 1), 1)));
    expect(byCount.ok).toBe(true);
    if (byCount.ok) expect(byCount.batches.map((batch) => batch.length)).toEqual([16, 1]);

    expect(planAttachmentDownloads(Array.from({ length: 65 }, (_, index) => itemOf(hashOf(index + 1), 1))).ok).toBe(false);
    const tooLarge = planAttachmentDownloads(Array.from({ length: 4 }, (_, index) => itemOf(hashOf(index + 1), 16 * 1024 * 1024)));
    expect(tooLarge.ok).toBe(false);
    if (!tooLarge.ok) expect(tooLarge.error).toContain("download limit");
    expect(planAttachmentDownloads([itemOf("bad", 1)]).ok).toBe(false);
    expect(planAttachmentDownloads([itemOf(HASH_A, -1)]).ok).toBe(false);
  });

  test("download names are single safe components and unique case-insensitively", () => {
    expect(safeDownloadName("../evil.html", ABC_HASH, "text/html")).toBe("_evil.html");
    const windows = safeDownloadName("C:\\temp\\evil.svg", ABC_HASH, "image/svg+xml");
    expect(windows).not.toContain("\\");
    expect(windows).not.toContain(":");
    expect(safeDownloadName("..", ABC_HASH, "image/png")).toBe(`attachment-${ABC_HASH.slice(0, 12)}.png`);
    expect(safeDownloadName(null, ABC_HASH, "application/x-unknown")).toBe(
      `attachment-${ABC_HASH.slice(0, 12)}.bin`,
    );
    expect(safeDownloadName("bad\u0000name", ABC_HASH, "image/png")).toBe("badname");
    const names = uniqueDownloadNames([
      itemOf(HASH_A, 3, "shot.png"),
      itemOf(HASH_B, 3, "SHOT.PNG"),
      itemOf(REV_C, 3, "shot.png"),
    ]);
    expect(names.get(HASH_A)).toBe("shot.png");
    expect(names.get(HASH_B)).toBe("SHOT-2.PNG");
    expect(new Set([...names.values()].map((name) => name.toLowerCase())).size).toBe(3);
  });

  test("downloaded payloads are verified by size and SHA-256 before saving", async () => {
    const good = await verifyDownloadedPayload(
      { hash: ABC_HASH, bytes: 3 },
      { hash: ABC_HASH, bytes: 3, data: "YWJj" },
    );
    expect(good.ok).toBe(true);
    if (good.ok) expect(new TextDecoder().decode(good.bytes)).toBe("abc");
    expect((await verifyDownloadedPayload(
      { hash: ABC_HASH, bytes: 3 },
      { hash: HASH_A, bytes: 3, data: "YWJj" },
    )).ok).toBe(false);
    expect((await verifyDownloadedPayload(
      { hash: ABC_HASH, bytes: 4 },
      { hash: ABC_HASH, bytes: 4, data: "YWJj" },
    )).ok).toBe(false);
    const mismatch = await verifyDownloadedPayload(
      { hash: ABC_HASH, bytes: 3 },
      { hash: ABC_HASH, bytes: 3, data: "YWJk" },
    );
    expect(mismatch.ok).toBe(false);
    if (!mismatch.ok) expect(mismatch.error).toContain("SHA-256 mismatch");
    expect((await verifyDownloadedPayload(
      { hash: ABC_HASH, bytes: 3 },
      { hash: ABC_HASH, bytes: 3, data: "***" },
    )).ok).toBe(false);
  });

  test("downloads run sequentially, verify payloads, sanitize names and report failures", async () => {
    const requests: StudioRequestPayload[] = [];
    const saved: { name: string; text: string }[] = [];
    const outcome = await executeAttachmentDownloads(
      async (payload) => {
        requests.push(payload);
        if (payload.op !== "attachment_read") throw new Error("unexpected op");
        return {
          attachments: [
            { hash: ABC_HASH, bytes: 3, data: "YWJj" },
          ],
          total_bytes: 3,
        };
      },
      [itemOf(ABC_HASH, 3, "../shot.txt", "text/plain")],
      (name, bytes) => {
        saved.push({ name, text: new TextDecoder().decode(bytes) });
      },
    );
    expect(requests).toEqual([{ op: "attachment_read", hashes: [ABC_HASH] }]);
    expect(outcome).toEqual({ downloaded: ["_shot.txt"], failures: [] });
    expect(saved).toEqual([{ name: "_shot.txt", text: "abc" }]);

    const failed = await executeAttachmentDownloads(
      async () => {
        throw new Error("daemon unavailable");
      },
      [itemOf(HASH_A, 3, "a.png")],
      () => {
        throw new Error("save must not run");
      },
    );
    expect(failed.downloaded).toEqual([]);
    expect(failed.failures).toHaveLength(1);
    expect(failed.failures[0].error).toContain("daemon unavailable");

    let saveCalls = 0;
    const corrupt = await executeAttachmentDownloads(
      async () => ({
        attachments: [{ hash: ABC_HASH, bytes: 3, data: "YWJk" }],
        total_bytes: 3,
      }),
      [itemOf(ABC_HASH, 3, "a.txt", "text/plain")],
      () => {
        saveCalls += 1;
      },
    );
    expect(saveCalls).toBe(0);
    expect(corrupt.failures[0].error).toContain("SHA-256 mismatch");
  });
});
