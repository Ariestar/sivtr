import { describe, expect, test } from "bun:test";
import { cleanupExpired } from "./index";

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
    delete: async (key: string) => {
      objects.delete(key);
    },
  };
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
