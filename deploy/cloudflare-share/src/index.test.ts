import { describe, expect, test } from "bun:test";
import worker, { cleanupExpired, openBundle } from "./index";
import hostedFixture from "./fixtures/hosted-bundle.json";

describe("hosted bundle decoding", () => {
  test("opens the Rust-generated fixture with its attachment", async () => {
    const sessions = await openBundle(hostedFixture, new Uint8Array(32).fill(66));
    expect(sessions).toHaveLength(1);
    expect(sessions[0].session_id).toBe("fixture-image");
    expect(sessions[0].records.length).toBeGreaterThan(0);
    expect(sessions[0].attachments).toHaveLength(1);
    expect(sessions[0].attachments[0].name).toBe("fixture.png");
    expect(
      Buffer.from(sessions[0].attachments[0].data, "base64").toString("utf8"),
    ).toBe("fixture image bytes");
  });
});

function fakeBucket(objects: Map<string, string>) {
  return {
    list: async () => ({
      objects: Array.from(objects.keys()).map((key) => ({ key })),
      truncated: false,
    }),
    get: async (key: string) => {
      const value = objects.get(key);
      return value === undefined ? null : { text: async () => value };
    },
    put: async (key: string, value: string) => {
      objects.set(key, value);
      return {};
    },
    head: async (key: string) => (objects.has(key) ? {} : null),
    delete: async (key: string) => {
      objects.delete(key);
    },
  };
}

async function sha256Hex(value: string): Promise<string> {
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(value));
  return Array.from(new Uint8Array(digest))
    .map((byte) => byte.toString(16).padStart(2, "0"))
    .join("");
}

describe("expired share cleanup", () => {
  test("deletes expired bundles and keeps active ones", async () => {
    const now = Date.parse("2026-12-05T00:00:00Z");
    const objects = new Map<string, string>([
      [
        "shares/cap-web-old.json",
        JSON.stringify({
          bundle: { capability: { expires_at: "2026-12-04T00:00:00Z" } },
        }),
      ],
      [
        "shares/cap-web-live.json",
        JSON.stringify({
          bundle: { capability: { expires_at: "2026-12-06T00:00:00Z" } },
        }),
      ],
      ["shares/cap-web-never.json", JSON.stringify({ bundle: { capability: {} } })],
    ]);
    const removed = await cleanupExpired(
      { SHARES: fakeBucket(objects), SHARE_RECIPIENT_KEY: "" } as never,
      now,
    );
    expect(removed).toBe(1);
    expect(objects.has("shares/cap-web-old.json")).toBe(false);
    expect(objects.has("shares/cap-web-live.json")).toBe(true);
    expect(objects.has("shares/cap-web-never.json")).toBe(true);
  });
});

describe("live bundle refresh", () => {
  test("replaces a bundle only with the revoke token", async () => {
    const token = "revoke-token";
    const key = "shares/cap-web-abc.json";
    const objects = new Map<string, string>([
      [
        key,
        JSON.stringify({
          token_hash: await sha256Hex(token),
          bundle: { capability: { id: "cap-web-abc", revision: 1 } },
        }),
      ],
    ]);
    const env = { SHARES: fakeBucket(objects), SHARE_RECIPIENT_KEY: "" } as never;
    const request = new Request("https://share.test/api/shares/cap-web-abc", {
      method: "PUT",
      headers: {
        authorization: `Bearer ${token}`,
        "content-type": "application/json",
      },
      body: JSON.stringify({
        bundle: { capability: { id: "cap-web-abc", revision: 2 } },
      }),
    });
    const response = await worker.fetch(request, env);
    expect(response.status).toBe(200);
    const stored = JSON.parse(objects.get(key) ?? "{}");
    expect(stored.bundle.capability.revision).toBe(2);
    expect(stored.token_hash).toBe(await sha256Hex(token));
  });

  test("rejects a refresh without the revoke token", async () => {
    const objects = new Map<string, string>([
      [
        "shares/cap-web-abc.json",
        JSON.stringify({
          token_hash: await sha256Hex("revoke-token"),
          bundle: { capability: { id: "cap-web-abc", revision: 1 } },
        }),
      ],
    ]);
    const env = { SHARES: fakeBucket(objects), SHARE_RECIPIENT_KEY: "" } as never;
    const request = new Request("https://share.test/api/shares/cap-web-abc", {
      method: "PUT",
      headers: { authorization: "Bearer wrong", "content-type": "application/json" },
      body: JSON.stringify({
        bundle: { capability: { id: "cap-web-abc", revision: 2 } },
      }),
    });
    const response = await worker.fetch(request, env);
    expect(response.status).toBe(403);
  });

  test("rejects an older revision instead of overwriting a newer bundle", async () => {
    const token = "revoke-token";
    const key = "shares/cap-web-abc.json";
    const objects = new Map<string, string>([
      [
        key,
        JSON.stringify({
          token_hash: await sha256Hex(token),
          bundle: { capability: { id: "cap-web-abc", revision: 2 } },
        }),
      ],
    ]);
    const env = { SHARES: fakeBucket(objects), SHARE_RECIPIENT_KEY: "" } as never;
    const request = new Request("https://share.test/api/shares/cap-web-abc", {
      method: "PUT",
      headers: { authorization: `Bearer ${token}`, "content-type": "application/json" },
      body: JSON.stringify({
        bundle: { capability: { id: "cap-web-abc", revision: 1 } },
      }),
    });
    const response = await worker.fetch(request, env);
    expect(response.status).toBe(409);
    const stored = JSON.parse(objects.get(key) ?? "{}");
    expect(stored.bundle.capability.revision).toBe(2);
  });

  test("rejects a null body", async () => {
    const token = "revoke-token";
    const objects = new Map<string, string>([
      [
        "shares/cap-web-abc.json",
        JSON.stringify({
          token_hash: await sha256Hex(token),
          bundle: { capability: { id: "cap-web-abc", revision: 1 } },
        }),
      ],
    ]);
    const env = { SHARES: fakeBucket(objects), SHARE_RECIPIENT_KEY: "" } as never;
    const request = new Request("https://share.test/api/shares/cap-web-abc", {
      method: "PUT",
      headers: { authorization: `Bearer ${token}`, "content-type": "application/json" },
      body: "null",
    });
    const response = await worker.fetch(request, env);
    expect(response.status).toBe(400);
  });
});
