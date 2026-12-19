/**
 * Non-mock Studio integration tests: compiled repository CLI, real local
 * daemon transport, real Next route handlers, and stdio MCP.
 *
 * There is no HTTP or daemon mock here. Each test runs against its own
 * temporary SIVTR_HOME with isolated HOME/USERPROFILE/agent homes.
 */
import { expect, test } from "bun:test";
import { join } from "node:path";
import { POST as studioPost } from "../app/api/studio/route";
import { POST as cloudPost } from "../app/api/studio/cloud/route";
import { GET as sessionsGet } from "../app/api/sessions/route";
import {
  AGENT_HOME_DIR_VARS,
  AGENT_HOME_VARS,
  isInsideRoot,
  isolatedProviderPaths,
  McpStdioClient,
  StudioFixture,
  withStudioFixture,
} from "./studio-fixture";

function studioRequest(body: unknown, headers: Record<string, string> = {}): Request {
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

function callStudio(body: unknown, headers: Record<string, string> = {}) {
  return studioPost(studioRequest(body, headers));
}

test("isolated fixture redirects every provider override under its temp root", () => {
  const fixture = new StudioFixture();
  try {
    for (const entry of isolatedProviderPaths(fixture.root)) {
      expect(process.env[entry.name]).toBe(entry.path);
      expect(isInsideRoot(fixture.root, process.env[entry.name])).toBe(true);
    }
    for (const name of AGENT_HOME_VARS) {
      expect(isInsideRoot(fixture.root, process.env[name])).toBe(true);
    }
    for (const name of ["QODER_HOME", "QODER_CN_HOME"] as const) {
      expect(AGENT_HOME_DIR_VARS).toContain(name);
      expect(process.env[name]).toBe(join(fixture.root, name.toLowerCase()));
      expect(isInsideRoot(fixture.root, process.env[name])).toBe(true);
    }
    expect(isInsideRoot(fixture.root, process.env.SIVTR_HOME)).toBe(true);
  } finally {
    fixture.cleanup();
  }
});

test("real daemon library archive/trash -> list -> restore -> restart", async () => {
  await withStudioFixture(async (fixture: StudioFixture) => {
    fixture.seedHistory("bash", "bash_history", "echo alpha\necho beta\n");
    fixture.seedHistory("zsh", "zsh_history", "echo gamma\necho delta\n");
    const bashRef = "terminal/history-bash";
    const zshRef = "terminal/history-zsh";

    const archived = fixture.studio({ op: "library_archive", sessions: [bashRef] });
    expect(archived.changed[0].after).toBe("archived");
    const trashed = fixture.studio({ op: "library_trash", sessions: [zshRef] });
    expect(trashed.changed[0].after).toBe("trashed");

    fixture.startDaemon();

    // The Library page read path reads sessions through the real daemon.
    const archivedPage = await sessionsGet(
      new Request("http://localhost/api/sessions?state=archived"),
    );
    expect(archivedPage.status).toBe(200);
    const archivedPageBody = await archivedPage.json();
    expect(archivedPageBody.sessions.map((session: any) => session.id)).toEqual([bashRef]);
    expect(archivedPageBody.sessions[0].libraryState).toBe("archived");
    const trashedPage = await sessionsGet(
      new Request("http://localhost/api/sessions?state=trashed"),
    );
    expect((await trashedPage.json()).sessions.map((session: any) => session.id)).toEqual([
      zshRef,
    ]);
    const activePage = await sessionsGet(
      new Request("http://localhost/api/sessions?state=active"),
    );
    expect((await activePage.json()).sessions).toEqual([]);

    const listResponse = await callStudio({ op: "library_list", state: "archived" });
    expect(listResponse.status).toBe(200);
    const listed = await listResponse.json();
    expect(listed.items.map((item: any) => item.session)).toEqual([bashRef]);
    expect(listed.items[0].cwd).toBeUndefined();
    expect(listed.items[0].workspace_key).toBeUndefined();
    expect(listed.items[0].project).toBeUndefined();

    // Origin/field/operation guards reject before reaching the daemon.
    const missingOrigin = await callStudio(
      { op: "library_restore", sessions: [bashRef] },
      { origin: "" },
    );
    expect(missingOrigin.status).toBe(403);
    const crossOrigin = await callStudio(
      { op: "library_restore", sessions: [bashRef] },
      { origin: "https://evil.example" },
    );
    expect(crossOrigin.status).toBe(403);
    for (const body of [
      { op: "library_restore", sessions: [] },
      { op: "library_restore", sessions: [""] },
      { op: "library_restore", sessions: [bashRef], command: "rm -rf /" },
      { op: "library_archive", sessions: [bashRef] },
      { op: "library_trash", sessions: [zshRef] },
      { op: "library_undo", id: 1 },
      { op: "library_history" },
      { op: "library_purge", sessions: [bashRef] },
      { op: "continue" },
      { op: "workspace_restore" },
      { op: "drive_push" },
      { op: "replica_push" },
      { op: "share_snapshot" },
      { op: "attachment_gc" },
      { op: "field_hide", revision: "0".repeat(64), fields: [] },
    ]) {
      const response = await callStudio(body);
      expect(response.status).toBe(400);
    }

    const restoreResponse = await callStudio({
      op: "library_restore",
      sessions: [bashRef],
    });
    expect(restoreResponse.status).toBe(200);
    const restored = await restoreResponse.json();
    expect(restored.op).toBe("library_restore");
    expect(restored.state).toBe("active");
    expect(typeof restored.audit).toBe("number");
    expect(restored.audit).toBeGreaterThan(0);
    expect(restored.changed).toEqual([
      {
        session: bashRef,
        global_id: archived.changed[0].global_id,
        before: "archived",
        after: "active",
      },
    ]);
    expect(restored.unchanged).toEqual([]);

    const activeAfter = await callStudio({ op: "library_list", state: "active" });
    expect((await activeAfter.json()).items.map((item: any) => item.session)).toEqual([
      bashRef,
    ]);
    const archivedAfter = await callStudio({ op: "library_list", state: "archived" });
    expect((await archivedAfter.json()).total).toBe(0);
    const activePageAfter = await sessionsGet(
      new Request("http://localhost/api/sessions?state=active"),
    );
    expect((await activePageAfter.json()).sessions.map((session: any) => session.id)).toEqual([
      bashRef,
    ]);

    // Restart the real daemon and verify the restored state and audit survive.
    fixture.restartDaemon();
    const activeRestart = await callStudio({ op: "library_list", state: "active" });
    expect((await activeRestart.json()).items.map((item: any) => item.session)).toEqual([
      bashRef,
    ]);
    const trashedRestart = await callStudio({ op: "library_list", state: "trashed" });
    expect((await trashedRestart.json()).items.map((item: any) => item.session)).toEqual([
      zshRef,
    ]);
    const activePageRestart = await sessionsGet(
      new Request("http://localhost/api/sessions?state=active"),
    );
    expect((await activePageRestart.json()).sessions.map((session: any) => session.id)).toEqual([
      bashRef,
    ]);

    const history = fixture.studio({ op: "library_history", limit: 10 });
    const entry = history.entries.find((candidate: any) => candidate.id === restored.audit);
    expect(entry).toBeDefined();
    expect(entry.op).toBe("restore");
    expect(entry.undone_at).toBeNull();
    expect(entry.items[0].global_id).toBe(archived.changed[0].global_id);
  });
});

test("CLI capture -> Web edit/save -> stdio MCP verify/undo -> restart keeps parent", async () => {
  await withStudioFixture(async (fixture: StudioFixture) => {
    fixture.seedHistory("bash", "bash_history", "echo alpha\necho beta\n");
    const sessionRef = "terminal/history-bash";
    const base = fixture.cliJson(["studio", "capture", sessionRef, "--name", "draft"]);
    const parentBefore = fixture.cliJson(["studio", "capture", sessionRef]);
    expect(base.revision).toBe(parentBefore.revision);
    expect(base.items.length).toBe(2);
    const originalTitle = base.items[0].value.title;

    fixture.startDaemon();

    const editResponse = await callStudio({
      op: "edit",
      revision: base.revision,
      edits: [{ action: "mask", index: 1, path: "/title" }],
      name: "draft",
      expected: base.revision,
    });
    expect(editResponse.status).toBe(200);
    const edited = await editResponse.json();
    expect(edited.revision).not.toBe(base.revision);
    expect(edited.items[0].value.title).toBe("[masked]");
    expect(edited.items.length).toBe(2);
    const views = await callStudio({ op: "views" });
    expect((await views.json()).find((view: any) => view.name === "draft").revision).toBe(
      edited.revision,
    );

    const conflict = await callStudio({
      op: "edit",
      revision: base.revision,
      edits: [{ action: "mask", index: 1, path: "/title" }],
      name: "draft",
      expected: base.revision,
    });
    expect(conflict.status).toBe(409);
    expect((await conflict.json()).error).toContain("view conflict");
    const viewsAfterConflict = await callStudio({ op: "views" });
    expect(
      (await viewsAfterConflict.json()).find((view: any) => view.name === "draft").revision,
    ).toBe(edited.revision);

    for (const body of [
      { op: "continue", apply: true, consent: true, cwd: fixture.root, command: ["cmd"], prompt: "x" },
      { op: "retry", run: "run" },
      { op: "workspace_restore", repo: fixture.root },
      { op: "drive_push" },
      { op: "replica_push", revisions: [edited.revision] },
      { op: "share_snapshot", revision: edited.revision },
      { op: "attachment_gc" },
      { op: "portable_import", package: "x" },
      { op: "library_archive", sessions: [sessionRef] },
      { op: "library_trash", sessions: [sessionRef] },
      { op: "library_undo", id: 1 },
      { op: "library_history" },
    ]) {
      const response = await callStudio(body);
      expect(response.status).toBe(400);
    }

    const mcp = await McpStdioClient.start(fixture);
    try {
      const shown = await mcp.callTool("sivtr_studio", {
        request: { op: "show", revision: edited.revision },
      });
      expect(shown.items[0].value.title).toBe("[masked]");
      const undone = await mcp.callTool("sivtr_studio", {
        request: { op: "undo", name: "draft", expected: edited.revision },
      });
      expect(undone.revision).toBe(base.revision);
      expect(undone.items).toEqual(base.items);
      for (const request of [
        { op: "library_restore", sessions: [sessionRef] },
        { op: "library_archive", sessions: [sessionRef] },
        { op: "library_trash", sessions: [sessionRef] },
        { op: "continue" },
        { op: "workspace_restore" },
        { op: "replica_push" },
        { op: "share_snapshot" },
      ]) {
        const error = await mcp.callToolError("sivtr_studio", { request });
        expect(error).toContain("not available");
      }
    } finally {
      await mcp.close();
    }

    fixture.restartDaemon();
    const viewsAfterRestart = await callStudio({ op: "views" });
    expect(
      (await viewsAfterRestart.json()).find((view: any) => view.name === "draft").revision,
    ).toBe(base.revision);
    const showAfterRestart = await callStudio({ op: "show", revision: edited.revision });
    expect((await showAfterRestart.json()).items[0].value.title).toBe("[masked]");
    const parentAfter = fixture.cliJson(["studio", "capture", sessionRef]);
    expect(parentAfter).toEqual(parentBefore);
    expect(parentAfter.items[0].value.title).toBe(originalTitle);

    const mcpAfter = await McpStdioClient.start(fixture);
    try {
      const history = await mcpAfter.callTool("sivtr_studio", {
        request: { op: "history", name: "draft" },
      });
      expect(history.some((entry: any) => entry.revision === base.revision)).toBe(true);
      const restoredParent = await mcpAfter.callTool("sivtr_studio", {
        request: { op: "show", revision: base.revision },
      });
      expect(restoredParent.items).toEqual(base.items);
    } finally {
      await mcpAfter.close();
    }
  });
});

test("every Web Studio route operation round-trips against the real daemon", async () => {
  await withStudioFixture(async (fixture: StudioFixture) => {
    fixture.seedHistory("bash", "bash_history", "echo alpha\necho beta\n");
    const source = "terminal/history-bash";
    fixture.startDaemon();
    const ok = async (body: unknown): Promise<any> => {
      const response = await callStudio(body);
      const payload = await response.json();
      if (response.status !== 200) {
        throw new Error(
          `studio ${JSON.stringify(body)} failed with ${response.status}: ${JSON.stringify(payload)}`,
        );
      }
      return payload;
    };

    const base = await ok({ op: "capture", source });
    expect(base.items.length).toBe(2);
    const baseRevision = base.revision;
    expect(await ok({ op: "views" })).toEqual([]);

    const saved = await ok({ op: "show", revision: baseRevision, name: "ops" });
    expect(saved.revision).toBe(baseRevision);
    expect((await ok({ op: "views" }))[0]).toMatchObject({ name: "ops", revision: baseRevision });

    const edited = await ok({
      op: "edit",
      revision: baseRevision,
      edits: [{ action: "mask", index: 1, path: "/title" }],
      name: "ops",
      expected: baseRevision,
    });
    const editedRevision = edited.revision;
    expect(edited.items[0].value.title).toBe("[masked]");
    expect((await ok({ op: "history", name: "ops" })).length).toBeGreaterThan(0);

    const undone = await ok({ op: "undo", name: "ops", expected: editedRevision });
    expect(undone.revision).toBe(baseRevision);
    const redone = await ok({ op: "redo", name: "ops", expected: baseRevision });
    expect(redone.revision).toBe(editedRevision);

    const composed = await ok({ op: "compose", revisions: [editedRevision, baseRevision] });
    expect(composed.items.length).toBe(4);
    const marks = await ok({ op: "mark", revision: composed.revision, index: 1, kind: "pin", label: "keep" });
    expect(Array.isArray(marks)).toBe(true);
    expect(marks.some((mark: any) => mark.kind === "pin" && mark.label === "keep")).toBe(true);
    const listedMarks = await ok({ op: "marks", revision: composed.revision });
    expect(listedMarks.length).toBe(marks.length);
    const pinned = await ok({ op: "pinned", revision: composed.revision });
    expect(pinned.items.length).toBe(1);

    const checkpoint = await ok({ op: "checkpoint", name: "cp1", revision: editedRevision });
    expect(checkpoint).toMatchObject({ checkpoint: "cp1", revision: editedRevision });
    const checkpoints = await ok({ op: "checkpoints" });
    expect(checkpoints.some((entry: any) => entry.name === "cp1" && entry.revision === editedRevision)).toBe(true);
    const restored = await ok({ op: "restore", checkpoint: "cp1" });
    expect(restored.revision).toBe(editedRevision);

    const diff = await ok({ op: "diff", left: baseRevision, right: editedRevision });
    expect(diff.changes.length).toBeGreaterThan(0);
    expect(typeof diff.changes[0].index).toBe("number");

    const inspected = await ok({ op: "inspect", revision: editedRevision });
    expect(inspected.revision).toBe(editedRevision);
    expect(Array.isArray(inspected.references)).toBe(true);
    expect(Array.isArray(inspected.origins)).toBe(true);

    const contextPreview = await ok({ op: "context", revision: editedRevision, budget_tokens: 1000 });
    expect(contextPreview.revision).toBe(editedRevision);
    expect(contextPreview.runtime.mode).toBe("rebuild");
    expect(Array.isArray(contextPreview.items)).toBe(true);

    const disclosure = await ok({ op: "disclose", revision: editedRevision, export: true, include_attachments: false });
    expect(typeof disclosure.digest).toBe("string");
    expect(Array.isArray(disclosure.records)).toBe(true);
    expect(Array.isArray(disclosure.attachments)).toBe(true);
    expect(Array.isArray(disclosure.warnings)).toBe(true);

    const forked = await ok({ op: "fork", revision: editedRevision });
    expect(typeof forked.session_id).toBe("string");
    expect(forked.session_id.length).toBeGreaterThan(0);
    expect(forked.revision).toBe(editedRevision);

    expect(await ok({ op: "collection_list" })).toMatchObject({ collections: [] });
    const listed = await ok({ op: "library_list", state: "all" });
    expect(listed.items.some((item: any) => item.session === source)).toBe(true);
  });
});

test("Web route auto-starts its isolated daemon and closes the startup pipes", async () => {
  await withStudioFixture(async (fixture: StudioFixture) => {
    fixture.seedHistory("bash", "bash_history", "echo alpha\n");
    expect(() => fixture.daemonInfo()).toThrow();
    const started = Date.now();
    const response = await callStudio({ op: "views" });
    expect(response.status).toBe(200);
    expect(await response.json()).toEqual([]);
    expect(Date.now() - started).toBeLessThan(15_000);
    expect(fixture.daemonInfo().protocol_version).toBe(8);
    const sessions = await sessionsGet(
      new Request("http://localhost/api/sessions?state=active"),
    );
    expect((await sessions.json()).sessions.map((session: any) => session.id)).toEqual([
      "terminal/history-bash",
    ]);
  });
});


function cloudRequest(body: unknown, headers: Record<string, string> = {}): Request {
  return new Request("http://localhost/api/studio/cloud", {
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

test("real daemon Web branch/field/attachment/cloud boundaries and MCP denials", async () => {
  await withStudioFixture(async (fixture: StudioFixture) => {
    fixture.seedHistory("bash", "bash_history", "echo alpha\necho beta\n");
    const source = "terminal/history-bash";
    fixture.startDaemon();

    const status = async (body: unknown) => {
      const response = await callStudio(body);
      const payload = await response.json();
      return { response, payload };
    };

    const captured = await status({ op: "capture", source });
    expect(captured.response.status).toBe(200);
    const baseRevision: string = captured.payload.revision;
    const originalTitle = captured.payload.items[0].value.title;
    expect(typeof originalTitle).toBe("string");

    const donor = await status({
      op: "edit",
      revision: baseRevision,
      edits: [{ action: "mask", index: 1, path: "/title" }],
    });
    expect(donor.response.status).toBe(200);
    const donorRevision: string = donor.payload.revision;
    expect(donorRevision).not.toBe(baseRevision);
    const mergeSources = [{ revision: donorRevision, indices: [1], at: 2 }];

    const graph = await status({ op: "branch_graph" });
    expect(graph.response.status).toBe(200);
    expect(Array.isArray(graph.payload.nodes)).toBe(true);

    const preview = await status({
      op: "branch_merge",
      base: baseRevision,
      sources: mergeSources,
      preview: true,
    });
    expect(preview.response.status).toBe(200);
    expect(preview.payload.preview).toBe(true);
    expect(preview.payload.applied).toBe(false);
    expect(preview.payload.items).toHaveLength(3);
    const mergedRevision: string = preview.payload.revision;
    expect(mergedRevision).toMatch(/^[0-9a-f]{64}$/);

    const noPreviewRevision = await status({
      op: "branch_merge",
      base: baseRevision,
      sources: mergeSources,
      preview: false,
    });
    expect(noPreviewRevision.response.status).toBe(400);
    expect(noPreviewRevision.payload.error).toContain("preview_revision");

    const stale = await status({
      op: "branch_merge",
      base: baseRevision,
      sources: mergeSources,
      preview: false,
      preview_revision: "0".repeat(64),
    });
    expect(stale.response.status).toBe(409);
    expect(stale.payload.error.toLowerCase()).toContain("stale");

    const applied = await status({
      op: "branch_merge",
      base: baseRevision,
      sources: mergeSources,
      preview: false,
      preview_revision: mergedRevision,
    });
    expect(applied.response.status).toBe(200);
    expect(applied.payload.applied).toBe(true);
    expect(applied.payload.revision).toBe(mergedRevision);

    const compare = await status({
      op: "branch_compare",
      left: `revision:${baseRevision}`,
      right: `revision:${mergedRevision}`,
    });
    expect(compare.response.status).toBe(200);
    expect(typeof compare.payload.relationship).toBe("string");

    // Web merges never move named heads; naming stays a separate show CAS.
    const savedHead = await status({ op: "show", revision: baseRevision, name: "merge-head" });
    expect(savedHead.response.status).toBe(200);
    for (const body of [
      {
        op: "branch_merge",
        base: baseRevision,
        sources: mergeSources,
        name: "merge-head",
        expected: baseRevision,
        preview: true,
      },
      {
        op: "branch_merge",
        base: baseRevision,
        sources: mergeSources,
        name: "merge-head",
        expected: baseRevision,
        preview: false,
        preview_revision: mergedRevision,
      },
    ]) {
      const rejected = await status(body);
      expect(rejected.response.status).toBe(400);
    }
    const moved = await status({
      op: "show",
      revision: mergedRevision,
      name: "merge-head",
      expected: baseRevision,
    });
    expect(moved.response.status).toBe(200);
    expect(moved.payload.revision).toBe(mergedRevision);
    const conflict = await status({
      op: "show",
      revision: mergedRevision,
      name: "merge-head",
      expected: baseRevision,
    });
    expect(conflict.response.status).toBe(409);
    expect(conflict.payload.error).toContain("view conflict");

    const restore = await status({
      op: "branch_workspace",
      action: "restore",
      checkpoint: "ws",
      target: fixture.root,
    });
    expect(restore.response.status).toBe(400);

    // Field protection round-trip and key redaction.
    const hidden = await status({
      op: "field_hide",
      revision: baseRevision,
      fields: [{ index: 1, path: "/title" }],
    });
    expect(hidden.response.status).toBe(200);
    expect(hidden.payload.items[0].value.title).toBe("[hidden]");
    expect(hidden.payload.revision).not.toBe(baseRevision);

    const key = "ab".repeat(32);
    const encrypted = await status({
      op: "field_encrypt",
      revision: baseRevision,
      fields: [{ index: 1, path: "/title" }],
      key,
    });
    expect(encrypted.response.status).toBe(200);
    const envelope = encrypted.payload.items[0].value.title;
    expect(envelope.startsWith("sivtr-field-v1:")).toBe(true);
    expect(JSON.stringify(encrypted.payload)).not.toContain(key);
    const encryptedRevision: string = encrypted.payload.revision;

    const decrypted = await status({
      op: "field_decrypt",
      revision: encryptedRevision,
      fields: [{ index: 1, path: "/title" }],
      key,
    });
    expect(decrypted.response.status).toBe(200);
    expect(decrypted.payload.items[0].value.title).toBe(originalTitle);
    expect(decrypted.payload.revision).toBe(baseRevision);

    const wrongKey = "ff".repeat(32);
    const failedDecrypt = await callStudio({
      op: "field_decrypt",
      revision: encryptedRevision,
      fields: [{ index: 1, path: "/title" }],
      key: wrongKey,
    });
    expect(failedDecrypt.ok).toBe(false);
    const failedText = await failedDecrypt.text();
    expect(failedText).not.toContain(wrongKey);
    expect(failedText).not.toContain(key);

    const badKey = "not-a-valid-hex-key";
    const rejected = await callStudio({
      op: "field_encrypt",
      revision: baseRevision,
      fields: [{ index: 1, path: "/title" }],
      key: badKey,
    });
    expect(rejected.status).toBe(400);
    const rejectedText = await rejected.text();
    expect(rejectedText).not.toContain(badKey);
    expect(rejectedText).not.toContain(key);

    // Attachment lifecycle through the real route and daemon.
    const ABC_HASH = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    const attached = await status({
      op: "attachment_attach",
      revision: baseRevision,
      media_type: "text/plain",
      name: "note.txt",
      data: "YWJj",
      expected_hash: ABC_HASH,
    });
    expect(attached.response.status).toBe(200);
    expect(attached.payload.attachment.hash).toBe(ABC_HASH);
    expect(attached.payload.attachment.bytes).toBe(3);
    const attachedRevision: string = attached.payload.revision;
    expect(attachedRevision).not.toBe(baseRevision);

    const listed = await status({ op: "attachment_list", revision: attachedRevision });
    expect(listed.response.status).toBe(200);
    expect(listed.payload.attachments).toHaveLength(1);
    expect(listed.payload.attachments[0].hash).toBe(ABC_HASH);
    expect(listed.payload.total_bytes).toBe(3);
    const attachmentSource: string = listed.payload.attachments[0].source;

    const verified = await status({ op: "attachment_verify", hashes: [ABC_HASH] });
    expect(verified.response.status).toBe(200);
    expect(verified.payload.attachments[0].verified).toBe(true);
    expect(verified.payload.total_bytes).toBe(3);

    const read = await status({ op: "attachment_read", hashes: [ABC_HASH] });
    expect(read.response.status).toBe(200);
    expect(read.payload.attachments[0].data).toBe("YWJj");

    const refs = await status({ op: "attachment_refs", hash: ABC_HASH });
    expect(refs.response.status).toBe(200);
    expect(refs.payload.count).toBeGreaterThanOrEqual(1);
    expect(refs.payload.refs[0].revision).toBe(attachedRevision);

    const detached = await status({
      op: "attachment_detach",
      revision: attachedRevision,
      index: attached.payload.attachment.index,
      source: attachmentSource,
    });
    expect(detached.response.status).toBe(200);
    expect(detached.payload.removed.hash).toBe(ABC_HASH);
    expect(detached.payload.remaining_refs).toBe(0);
    const afterDetach = await status({
      op: "attachment_list",
      revision: detached.payload.revision,
    });
    expect(afterDetach.response.status).toBe(200);
    expect(afterDetach.payload.attachments).toEqual([]);

    // Cloud bridge without cloud.toml: local status works, cloud ops fail closed.
    const cloudStatus = await cloudPost(cloudRequest({ op: "drive_status" }));
    expect(cloudStatus.status).toBe(200);
    const cloudStatusBody = await cloudStatus.json();
    expect(cloudStatusBody.cloud.configured).toBe(false);
    for (const body of [
      { op: "drive_versions", session: source },
      { op: "replica_org_preview" },
      { op: "replica_list" },
    ]) {
      const response = await cloudPost(cloudRequest(body));
      expect(response.ok).toBe(false);
      expect((await response.json()).error).toContain("not configured");
    }
    const gc = await cloudPost(cloudRequest({ op: "drive_gc", apply: true }));
    expect(gc.status).toBe(400);

    // MCP never gains library writes, sensitive field ops, attachments,
    // workspace restore, cloud/network, launch, or publish operations.
    const mcp = await McpStdioClient.start(fixture);
    try {
      for (const request of [
        { op: "field_hide", revision: baseRevision, fields: [{ index: 1, path: "/title" }] },
        { op: "field_encrypt", revision: baseRevision, fields: [{ index: 1, path: "/title" }], key },
        { op: "field_decrypt", revision: encryptedRevision, fields: [{ index: 1, path: "/title" }], key },
        { op: "attachment_list", revision: attachedRevision },
        { op: "attachment_read", hashes: [ABC_HASH] },
        { op: "attachment_attach", revision: baseRevision, media_type: "text/plain", data: "YWJj" },
        { op: "attachment_detach", revision: attachedRevision, index: 1 },
        { op: "library_restore", sessions: [source] },
        { op: "library_archive", sessions: [source] },
        { op: "library_trash", sessions: [source] },
        { op: "workspace_restore", checkpoint: "ws", target: fixture.root },
        { op: "branch_workspace", action: "restore", checkpoint: "ws", target: fixture.root },
        { op: "continue", source },
        { op: "drive_status" },
        { op: "replica_push" },
        { op: "share_snapshot" },
      ]) {
        const error = await mcp.callToolError("sivtr_studio", { request });
        expect(error).toContain("not available");
        expect(error).not.toContain(key);
      }
    } finally {
      await mcp.close();
    }
  });
});
