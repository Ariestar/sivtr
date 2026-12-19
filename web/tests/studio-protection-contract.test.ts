import { beforeEach, describe, expect, test } from "bun:test";
import { handleStudioPost } from "../lib/studio-route";
import { STUDIO_MAX_JSON_BODY_BYTES } from "../lib/studio-protection";

let requests: unknown[] = [];
let responder: (request: unknown) => unknown = () => {
  throw new Error("unexpected daemon request");
};

async function fakeDaemon(request: Record<string, unknown>) {
  requests.push(request);
  return responder(request);
}

const studioRoute = {
  POST: (request: Request) => handleStudioPost(request, fakeDaemon),
};

const REV_A = "a".repeat(64);
const REV_B = "b".repeat(64);
const REV_C = "c".repeat(64);
const HASH_A = "1".repeat(64);
const HASH_B = "2".repeat(64);
const ABC_HASH = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
const KEY = "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f";

function studioPost(body: unknown, headers: Record<string, string> = {}): Request {
  return new Request("http://localhost/api/studio", {
    method: "POST",
    headers: {
      "content-type": "application/json",
      origin: "http://localhost",
      host: "localhost",
      ...headers,
    },
    body: JSON.stringify(body),
  });
}

const item = {
  source: "demo",
  revision: REV_A,
  index: 1,
  kind: "event",
  value: { kind: "message", role: "user", text: "hello" },
};

function attachmentListResult() {
  return {
    revision: REV_A,
    attachments: [
      {
        index: 3,
        source: "demo",
        origin_revision: REV_B,
        hash: ABC_HASH,
        media_type: "image/png",
        name: "shot.png",
        at: null,
        bytes: 3,
        extra: "drop-me",
      },
    ],
    total_bytes: 3,
    extra: "drop-me",
  };
}

beforeEach(() => {
  requests = [];
  responder = () => {
    throw new Error("unexpected daemon request");
  };
});

describe("web studio protection route security", () => {
  test("requires a same-origin JSON request for field and attachment operations", async () => {
    const bodies = [
      { op: "field_hide", revision: REV_A, fields: [{ index: 1, path: "/text" }] },
      { op: "field_encrypt", revision: REV_A, fields: [{ index: 1, path: "/text" }], key: KEY },
      { op: "attachment_list", revision: REV_A },
      { op: "attachment_read", hashes: [ABC_HASH] },
      { op: "attachment_attach", revision: REV_A, media_type: "image/png", data: "YWJj" },
      { op: "attachment_detach", revision: REV_A, index: 1 },
    ];
    for (const body of bodies) {
      const missingOrigin = await studioRoute.POST(studioPost(body, { origin: "" }));
      expect(missingOrigin.status).toBe(403);
      const crossOrigin = await studioRoute.POST(
        studioPost(body, { origin: "https://evil.example" }),
      );
      expect(crossOrigin.status).toBe(403);
      const wrongType = await studioRoute.POST(
        new Request("http://localhost/api/studio", {
          method: "POST",
          headers: { "content-type": "text/plain", origin: "http://localhost", host: "localhost" },
          body: JSON.stringify(body),
        }),
      );
      expect(wrongType.status).toBe(415);
    }
    expect(requests).toHaveLength(0);
  });

  test("rejects non-allowlisted operations and unexpected request fields", async () => {
    for (const body of [
      { op: "field_invent", revision: REV_A, fields: [{ index: 1, path: "/text" }] },
      { op: "portable_import", package: "AAAA" },
      { op: "portable_export", revision: REV_A },
      { op: "drive_policy_set", session: "demo" },
      { op: "continue", revision: REV_A, command: ["ls"] },
      { op: "workspace_restore", repo: "/tmp/repo" },
      { op: "attachment_gc", apply: true },
      { op: "library_purge", sessions: ["demo"] },
      { op: "field_hide", revision: REV_A, fields: [{ index: 1, path: "/text" }], key: KEY },
      { op: "field_encrypt", revision: REV_A, fields: [{ index: 1, path: "/text" }], key: KEY, path: "/etc/passwd" },
      { op: "field_encrypt", revision: REV_A, fields: [{ index: 1, path: "/text", extra: true }], key: KEY },
      { op: "attachment_list", revision: REV_A, command: "ls" },
      { op: "attachment_list", revision: REV_A, path: "/tmp" },
      { op: "attachment_attach", revision: REV_A, media_type: "image/png", data: "YWJj", path: "/tmp/out" },
      { op: "attachment_detach", revision: REV_A, index: 1, path: "/tmp/out" },
      { op: "attachment_refs", hash: ABC_HASH, command: "ls" },
      { op: "attachment_read", hashes: [ABC_HASH], revision: REV_A },
    ]) {
      const response = await studioRoute.POST(studioPost(body));
      expect(response.status).toBe(400);
    }
    expect(requests).toHaveLength(0);
  });

  test("field actions forward strict targets, drop echoed keys and redact keyed errors", async () => {
    responder = () => ({ revision: REV_B, items: [item], key: KEY });
    const hidden = await studioRoute.POST(studioPost({
      op: "field_hide",
      revision: REV_A,
      fields: [{ index: 1, path: "/text" }],
    }));
    expect(hidden.status).toBe(200);
    expect(requests).toEqual([{
      op: "field_hide",
      revision: REV_A,
      fields: [{ index: 1, path: "/text" }],
    }]);
    const hiddenBody = await hidden.json();
    expect(hiddenBody).toEqual({ revision: REV_B, items: [item] });
    expect(JSON.stringify(hiddenBody)).not.toContain(KEY);

    requests = [];
    const encrypted = await studioRoute.POST(studioPost({
      op: "field_encrypt",
      revision: REV_A,
      fields: [{ index: 1, path: "/text" }],
      key: KEY,
    }));
    expect(encrypted.status).toBe(200);
    expect(requests).toEqual([{
      op: "field_encrypt",
      revision: REV_A,
      fields: [{ index: 1, path: "/text" }],
      key: KEY,
    }]);
    const encryptedText = await encrypted.text();
    expect(encryptedText).not.toContain(KEY);

    requests = [];
    const decrypted = await studioRoute.POST(studioPost({
      op: "field_decrypt",
      revision: REV_A,
      fields: [{ index: 1, path: "/text" }],
      key: KEY,
    }));
    expect(decrypted.status).toBe(200);
    expect(requests).toEqual([{
      op: "field_decrypt",
      revision: REV_A,
      fields: [{ index: 1, path: "/text" }],
      key: KEY,
    }]);
    expect(await decrypted.text()).not.toContain(KEY);

    requests = [];
    responder = () => {
      throw new Error(`field operation failed for key ${KEY}`);
    };
    const failed = await studioRoute.POST(studioPost({
      op: "field_decrypt",
      revision: REV_A,
      fields: [{ index: 1, path: "/text" }],
      key: KEY,
    }));
    expect(failed.status).toBe(500);
    const failedText = await failed.text();
    expect(failedText).toContain("[redacted]");
    expect(failedText).not.toContain(KEY);
    expect(requests).toHaveLength(1);

    requests = [];
    const badKey = "not-a-valid-key-secret";
    const rejected = await studioRoute.POST(studioPost({
      op: "field_encrypt",
      revision: REV_A,
      fields: [{ index: 1, path: "/text" }],
      key: badKey,
    }));
    expect(rejected.status).toBe(400);
    const rejectedText = await rejected.text();
    expect(rejectedText).not.toContain(badKey);
    expect(rejectedText).not.toContain(KEY);
    expect(requests).toHaveLength(0);

    responder = () => ({ revision: REV_B });
    const malformed = await studioRoute.POST(studioPost({
      op: "field_hide",
      revision: REV_A,
      fields: [{ index: 1, path: "/text" }],
    }));
    expect(malformed.status).toBe(502);
  });

  test("attachment list, verify, refs and read project daemon responses", async () => {
    responder = () => attachmentListResult();
    const listed = await studioRoute.POST(studioPost({ op: "attachment_list", revision: REV_A }));
    expect(listed.status).toBe(200);
    expect(requests).toEqual([{ op: "attachment_list", revision: REV_A }]);
    expect(await listed.json()).toEqual({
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
          hash: ABC_HASH,
        },
      ],
      total_bytes: 3,
    });

    requests = [];
    responder = () => ({
      attachments: [{ hash: ABC_HASH, bytes: 3, verified: true, extra: "drop" }],
      total_bytes: 3,
      extra: "drop",
    });
    const verified = await studioRoute.POST(studioPost({
      op: "attachment_verify",
      hashes: [ABC_HASH],
    }));
    expect(verified.status).toBe(200);
    expect(requests).toEqual([{ op: "attachment_verify", hashes: [ABC_HASH] }]);
    expect(await verified.json()).toEqual({
      attachments: [{ hash: ABC_HASH, bytes: 3, verified: true }],
      total_bytes: 3,
    });

    requests = [];
    responder = () => ({
      hash: ABC_HASH,
      refs: [
        {
          revision: REV_B,
          source: "demo",
          origin_revision: REV_C,
          index: 3,
          media_type: "image/png",
          name: null,
          at: null,
          bytes: 3,
          extra: "drop",
        },
      ],
      count: 1,
      truncated: false,
      extra: "drop",
    });
    const referenced = await studioRoute.POST(studioPost({
      op: "attachment_refs",
      hash: ABC_HASH,
    }));
    expect(referenced.status).toBe(200);
    expect(requests).toEqual([{ op: "attachment_refs", hash: ABC_HASH }]);
    expect(await referenced.json()).toEqual({
      hash: ABC_HASH,
      refs: [
        {
          revision: REV_B,
          source: "demo",
          origin_revision: REV_C,
          index: 3,
          media_type: "image/png",
          name: null,
          at: null,
          bytes: 3,
        },
      ],
      count: 1,
      truncated: false,
    });

    requests = [];
    responder = () => ({
      hash: HASH_B,
      refs: [],
      count: 0,
      truncated: false,
    });
    const mismatchedRefs = await studioRoute.POST(studioPost({
      op: "attachment_refs",
      hash: ABC_HASH,
    }));
    expect(mismatchedRefs.status).toBe(502);

    requests = [];
    responder = () => ({
      attachments: [{ hash: ABC_HASH, bytes: 3, data: "YWJj", extra: "drop" }],
      total_bytes: 3,
      extra: "drop",
    });
    const read = await studioRoute.POST(studioPost({
      op: "attachment_read",
      hashes: [ABC_HASH],
    }));
    expect(read.status).toBe(200);
    expect(requests).toEqual([{ op: "attachment_read", hashes: [ABC_HASH] }]);
    expect(await read.json()).toEqual({
      attachments: [{ hash: ABC_HASH, bytes: 3, data: "YWJj" }],
      total_bytes: 3,
    });

    requests = [];
    for (const hashes of [
      [],
      [HASH_A, HASH_A],
      [ABC_HASH.toUpperCase()],
      Array.from({ length: 17 }, (_, index) => `${index}`.padStart(64, "0")),
    ]) {
      const response = await studioRoute.POST(studioPost({ op: "attachment_read", hashes }));
      expect(response.status).toBe(400);
    }
    expect(requests).toHaveLength(0);
  });

  test("attachment attach and detach validate input and return only projected metadata", async () => {
    responder = () => ({
      revision: REV_B,
      items: [item],
      attachment: {
        index: 2,
        hash: ABC_HASH,
        media_type: "image/png",
        name: "shot.png",
        at: null,
        bytes: 3,
        extra: "drop",
      },
      extra: "drop",
    });
    const attached = await studioRoute.POST(studioPost({
      op: "attachment_attach",
      revision: REV_A,
      media_type: "image/png",
      name: "shot.png",
      data: "YWJj",
      expected_hash: ABC_HASH,
      source: "demo",
    }));
    expect(attached.status).toBe(200);
    expect(requests).toEqual([{
      op: "attachment_attach",
      revision: REV_A,
      media_type: "image/png",
      data: "YWJj",
      name: "shot.png",
      expected_hash: ABC_HASH,
      source: "demo",
    }]);
    expect(await attached.json()).toEqual({
      revision: REV_B,
      items: [item],
      attachment: {
        index: 2,
        hash: ABC_HASH,
        media_type: "image/png",
        name: "shot.png",
        at: null,
        bytes: 3,
      },
    });

    requests = [];
    responder = () => ({
      revision: REV_C,
      items: [item],
      removed: {
        index: 2,
        hash: ABC_HASH,
        media_type: "image/png",
        name: "shot.png",
        at: null,
        bytes: 3,
        extra: "drop",
      },
      remaining_refs: 1,
      extra: "drop",
    });
    const detached = await studioRoute.POST(studioPost({
      op: "attachment_detach",
      revision: REV_B,
      index: 2,
      source: "demo",
    }));
    expect(detached.status).toBe(200);
    expect(requests).toEqual([{
      op: "attachment_detach",
      revision: REV_B,
      index: 2,
      source: "demo",
    }]);
    expect(await detached.json()).toEqual({
      revision: REV_C,
      items: [item],
      removed: {
        index: 2,
        hash: ABC_HASH,
        media_type: "image/png",
        name: "shot.png",
        at: null,
        bytes: 3,
      },
      remaining_refs: 1,
    });

    requests = [];
    for (const body of [
      {
        op: "attachment_attach",
        revision: REV_A,
        media_type: "image/png",
        name: "../escape.png",
        data: "YWJj",
      },
      {
        op: "attachment_attach",
        revision: REV_A,
        media_type: "image/png",
        name: "C:\\escape.png",
        data: "YWJj",
      },
      {
        op: "attachment_attach",
        revision: REV_A,
        media_type: "image/png script",
        data: "YWJj",
      },
      {
        op: "attachment_attach",
        revision: REV_A,
        media_type: "image/png",
        data: "***",
      },
      {
        op: "attachment_attach",
        revision: REV_A,
        media_type: "image/png",
        data: "YWJj",
        expected_hash: "f".repeat(64),
        command: "ls",
      },
      { op: "attachment_attach", revision: REV_A, media_type: "image/png", data: "YWJj", extra: true },
      { op: "attachment_detach", revision: REV_B, index: 0 },
      { op: "attachment_detach", revision: REV_B, index: 2, path: "/tmp/out" },
      { op: "attachment_detach", revision: REV_B, index: 2, source: "bad\u0001source" },
    ]) {
      const response = await studioRoute.POST(studioPost(body));
      expect(response.status).toBe(400);
    }
    expect(requests).toHaveLength(0);

    responder = () => ({ revision: REV_B, items: [item] });
    const malformed = await studioRoute.POST(studioPost({
      op: "attachment_attach",
      revision: REV_A,
      media_type: "image/png",
      data: "YWJj",
    }));
    expect(malformed.status).toBe(502);
  });

  test("rejects an oversized JSON body before calling the daemon", async () => {
    const response = await studioRoute.POST(
      studioPost(
        { op: "attachment_list", revision: REV_A },
        { "content-length": String(STUDIO_MAX_JSON_BODY_BYTES + 1) },
      ),
    );
    expect(response.status).toBe(413);
    expect(requests).toHaveLength(0);
  });
});
