import { describe, expect, test } from "bun:test";
import { renderShare, type SharedSession } from "./render";

function message(seq: number, role: string, text: string) {
  return { seq, kind: "message", role, content: { Text: { content: text } } };
}

function action(seq: number, target: unknown, input: unknown, output: unknown, status = "completed") {
  return { seq, kind: "action", target, input, output, status, exit_code: 0 };
}

const session: SharedSession = {
  provider: "grok",
  session_id: "demo",
  title: "Conversation demo",
  project: "sivtr",
  cwd: "D:/Coding/sivtr",
  started_at: "2026-12-04T10:00:00Z",
  ended_at: "2026-12-04T10:05:00Z",
  record_count: 1,
  records: [
    {
      work_ref: "grok/demo/1",
      title: "One turn",
      time: { started_at: "2026-12-04T10:00:00Z" },
      status: { outcome: "completed", exit_code: 0 },
      parts: [
        message(1, "user", "selected user marker"),
        message(2, "assistant", "selected assistant marker"),
        message(3, "reasoning", "selected thinking marker"),
        message(4, "system", "selected skill marker"),
        action(5, "Shell", { Text: { content: "echo hi" } }, [{ content: { Text: { content: "selected shell marker" } } }]),
        action(6, { Tool: { name: "Read" } }, { Json: { path: "a.txt" } }, null),
        action(7, { Tool: { name: "Grep" } }, null, [{ content: { Text: { content: "selected result marker" } } }]),
        action(8, { Tool: { name: "Write" } }, { Text: { content: "bad" } }, null, "failed"),
      ],
    },
  ],
};

describe("public share renderer", () => {
  test("renders the web conversation card structure and every part label", () => {
    const html = renderShare([session], "2026-12-11T10:00:00Z");
    for (const label of ["User", "Assistant", "Thinking", "Skill", "Tool", "Result", "Shell", "Error"]) {
      expect(html).toContain(`>${label}<`);
    }
    for (const category of ["user", "assistant", "thinking", "skill", "tool-call", "tool-output", "shell", "error"]) {
      expect(html).toContain(`data-category="${category}"`);
    }
    expect(html).toContain('class="record border-b border-rule"');
    expect(html).toContain('class="part border-b border-rule"');
    expect(html).toContain('data-filter="message"');
    expect(html).toContain("selected user marker");
    expect(html).toContain("selected shell marker");
    expect(html).toContain("selected result marker");
    expect(html).not.toContain("unselected marker");
  });

  test("uses the web design tokens and light/dark surfaces", () => {
    const html = renderShare([session]);
    for (const token of ["--card:", "--surface:", "--ink:", "--muted:", "--rule:", "--danger:"]) {
      expect(html).toContain(token);
    }
    for (const className of ["bg-card", "bg-surface", "border-rule", "text-ink", "text-muted", "font-mono", "text-danger"]) {
      expect(html).toContain(className);
    }
    expect(html).toContain("prefers-color-scheme:dark");
    expect(html).not.toContain('class="kind"');
    expect(html).not.toContain("p.note");
  });
});
