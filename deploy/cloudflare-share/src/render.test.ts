import { describe, expect, test } from "bun:test";
import { renderShare, type SharedSession } from "./render";
import { conversationHtml } from "../../../web/lib/conversation-view";
import { sessionRecordFromDecoded } from "../../../web/lib/conversation";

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
  test("orders records by numeric index even when a bundle stored 10 before 2", () => {
    const outOfOrder: SharedSession = {
      ...session,
      record_count: 2,
      records: [
        {
          work_ref: "grok/demo/10",
          title: "Tenth turn",
          status: { outcome: "completed", exit_code: 0 },
          parts: [message(1, "user", "tenth marker")],
        },
        {
          work_ref: "grok/demo/2",
          title: "Second turn",
          status: { outcome: "completed", exit_code: 0 },
          parts: [message(1, "user", "second marker")],
        },
      ],
    };
    const html = renderShare([outOfOrder], null);
    expect(html).toContain("Second turn");
    expect(html).toContain("Tenth turn");
    expect(html).toContain("#2");
    expect(html).toContain("#10");
    expect(html.indexOf("Second turn")).toBeLessThan(html.indexOf("Tenth turn"));
    expect(html.indexOf("#2")).toBeLessThan(html.indexOf("#10"));
  });

  test("renders a session index, search, and export controls for multi-session shares", () => {
    const second: SharedSession = {
      ...session,
      session_id: "demo2",
      title: "Second session",
    };
    const html = renderShare([session, second], null);
    expect(html).toContain('aria-label="Shared sessions"');
    expect(html).toContain('href="#session-0"');
    expect(html).toContain('href="#session-1"');
    expect(html).toContain("2. Second session");
    expect(html).toContain('id="share-search"');
    expect(html).toContain("data-copy-link");
    expect(html).toContain("data-download");
    expect(html).toContain("session-1");
  });

  test("renders the shared conversation card structure and every part label", () => {
    const html = renderShare([session], "2026-12-11T10:00:00Z");
    for (const label of ["User", "Assistant", "Thinking", "Skill", "Tool", "Result", "Shell", "Error"]) {
      expect(html).toContain(`>${label}</span>`);
    }
    for (const category of ["user", "assistant", "thinking", "skill", "tool-call", "tool-output", "shell", "error"]) {
      expect(html).toContain(`data-category="${category}"`);
    }
    expect(html).toContain('class="conversation-record"');
    expect(html).toContain('class="conversation-part"');
    expect(html).toContain('data-filter="message"');
    expect(html).toContain("selected user marker");
    expect(html).toContain("selected shell marker");
    expect(html).toContain("selected result marker");
    expect(html).not.toContain("unselected marker");
  });

  test("the share page embeds the same conversation html the web view renders", () => {
    const sharing = renderShare([session]);
    const web = conversationHtml(
      session.records.map((record, index) =>
        sessionRecordFromDecoded(session.provider, session.session_id, index, record),
      ),
      "all",
    );
    expect(web).toContain('class="conversation-root"');
    expect(sharing).toContain(web);
  });

  test("uses the web design tokens and light/dark surfaces", () => {
    const html = renderShare([session]);
    for (const token of ["--card:", "--surface:", "--ink:", "--muted:", "--rule:", "--danger:"]) {
      expect(html).toContain(token);
    }
    for (const className of ["bg-card", "border-rule", "text-ink", "text-muted", "font-mono", "conversation-mono"]) {
      expect(html).toContain(className);
    }
    expect(html).toContain("prefers-color-scheme:dark");
    expect(html).not.toContain('class="kind"');
    expect(html).not.toContain("p.note");
  });
});
