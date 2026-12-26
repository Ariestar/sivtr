import { describe, expect, test } from "bun:test";
import worker, { cleanupExpired, isExpired, openBundle } from "./index";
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
    list: async (options?: { prefix?: string; cursor?: string }) => {
      const prefix = options?.prefix ?? "";
      const keys = Array.from(objects.keys())
        .filter((key) => key.startsWith(prefix))
        .sort();
      return {
        objects: keys.map((key) => ({ key })),
        truncated: false,
      };
    },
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


const FIXTURE_SECRET = "QkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkI";

function fixtureObjects(token: string, expiresAt: string | null = null) {
  const bundle = JSON.parse(JSON.stringify(hostedFixture));
  bundle.capability.expires_at = expiresAt;
  return new Map<string, string>([
    [
      "shares/cap-web-fixture.json",
      JSON.stringify({
        token_hash: "",
        bundle,
      }),
    ],
  ]);
}

async function fixtureEnv(objects: Map<string, string>, token: string) {
  const raw = objects.get("shares/cap-web-fixture.json");
  if (raw) {
    const stored = JSON.parse(raw);
    stored.token_hash = await sha256Hex(token);
    objects.set("shares/cap-web-fixture.json", JSON.stringify(stored));
  }
  return {
    SHARES: fakeBucket(objects),
    SHARE_RECIPIENT_KEY: Buffer.from(new Uint8Array(32).fill(66)).toString("base64url"),
  } as never;
}

describe("share expiry boundaries", () => {
  test("expires at the exact expiry instant and fails closed on malformed values", () => {
    const now = Date.parse("2026-12-05T00:00:00.000Z");
    expect(isExpired(undefined, now)).toBe(false);
    expect(isExpired(null, now)).toBe(false);
    expect(isExpired("2026-12-05T00:00:00.000Z", now)).toBe(true);
    expect(isExpired("2026-12-05T00:00:00.001Z", now)).toBe(false);
    expect(isExpired("not-a-date", now)).toBe(true);
  });

  test("cleanup removes a share at the exact expiry instant and clears its audit", async () => {
    const now = Date.parse("2026-12-05T00:00:00.000Z");
    const objects = new Map<string, string>([
      [
        "shares/cap-web-boundary.json",
        JSON.stringify({
          bundle: { capability: { expires_at: "2026-12-05T00:00:00.000Z" } },
        }),
      ],
      ["audit/cap-web-boundary/0000000000000001-view.json", JSON.stringify({ at: "2026-12-04T00:00:00.000Z", event: "page_view" })],
    ]);
    const removed = await cleanupExpired(
      { SHARES: fakeBucket(objects), SHARE_RECIPIENT_KEY: "" } as never,
      now,
    );
    expect(removed).toBe(1);
    expect(objects.has("shares/cap-web-boundary.json")).toBe(false);
    expect(objects.has("audit/cap-web-boundary/0000000000000001-view.json")).toBe(false);
  });

  test("page delivery refuses expired links", async () => {
    const token = "revoke-token";
    const objects = fixtureObjects(token, "2000-01-01T00:00:00.000Z");
    const env = await fixtureEnv(objects, token);
    const response = await worker.fetch(
      new Request("https://share.test/s/cap-web-fixture"),
      env,
    );
    expect(response.status).toBe(404);
  });
});

describe("server-observed access audit", () => {
  test("records page views, requires the revoke token, and leaks no secret", async () => {
    const token = "revoke-token-secret-value";
    const objects = fixtureObjects(token, "2999-01-01T00:00:00.000Z");
    const env = await fixtureEnv(objects, token);
    const url = "https://share.test/s/cap-web-fixture";
    const first = await worker.fetch(new Request(url), env);
    expect(first.status).toBe(200);
    const html = await first.text();
    expect(html).toContain("Read-only");

    const head = await worker.fetch(new Request(url, { method: "HEAD" }), env);
    expect(head.status).toBe(200);

    const auditUrl = "https://share.test/api/shares/cap-web-fixture/audit";
    expect((await worker.fetch(new Request(auditUrl), env)).status).toBe(403);
    expect(
      (await worker.fetch(
        new Request(auditUrl, { headers: { authorization: "Bearer wrong-token" } }),
        env,
      )).status,
    ).toBe(403);
    const auditResponse = await worker.fetch(
      new Request(auditUrl, { headers: { authorization: `Bearer ${token}` } }),
      env,
    );
    expect(auditResponse.status).toBe(200);
    const audit = await auditResponse.json();
    expect(audit.id).toBe("cap-web-fixture");
    expect(audit.origin).toBe("server");
    expect(audit.events).toHaveLength(1);
    expect(audit.events[0].event).toBe("page_view");
    expect(typeof audit.events[0].at).toBe("string");
    const encodedAudit = JSON.stringify(audit);
    expect(encodedAudit).not.toContain(token);
    expect(encodedAudit).not.toContain(FIXTURE_SECRET);

    const second = await worker.fetch(new Request(url), env);
    expect(second.status).toBe(200);
    const afterSecond = await (
      await worker.fetch(
        new Request(auditUrl, { headers: { authorization: `Bearer ${token}` } }),
        env,
      )
    ).json();
    expect(afterSecond.events).toHaveLength(2);
  });

  test("revoke keeps the link on a wrong token and removes the share and audit on success", async () => {
    const token = "revoke-token";
    const objects = fixtureObjects(token);
    const env = await fixtureEnv(objects, token);
    expect((await worker.fetch(new Request("https://share.test/s/cap-web-fixture"), env)).status).toBe(200);
    const deleteUrl = "https://share.test/api/shares/cap-web-fixture";
    const wrong = await worker.fetch(
      new Request(deleteUrl, { method: "DELETE", headers: { authorization: "Bearer wrong" } }),
      env,
    );
    expect(wrong.status).toBe(403);
    expect(objects.has("shares/cap-web-fixture.json")).toBe(true);
    expect(
      (await worker.fetch(new Request("https://share.test/s/cap-web-fixture"), env)).status,
    ).toBe(200);

    const revoked = await worker.fetch(
      new Request(deleteUrl, { method: "DELETE", headers: { authorization: `Bearer ${token}` } }),
      env,
    );
    expect(revoked.status).toBe(200);
    expect(objects.has("shares/cap-web-fixture.json")).toBe(false);
    expect(Array.from(objects.keys()).some((key) => key.startsWith("audit/cap-web-fixture/"))).toBe(false);
    expect(
      (await worker.fetch(new Request("https://share.test/s/cap-web-fixture"), env)).status,
    ).toBe(404);
    const missingAudit = await worker.fetch(
      new Request("https://share.test/api/shares/cap-web-fixture/audit", {
        headers: { authorization: `Bearer ${token}` },
      }),
      env,
    );
    expect(missingAudit.status).toBe(404);
  });
});
