//! Minimal Agent Client Protocol (ACP) JSON-RPC client.
//!
//! The transport is generic so tests can drive it from a byte cursor and the
//! CLI can wrap a child process later. One request at a time is intentional:
//! ACP sessions are serialized per connection, and this keeps cancellation and
//! notification ordering obvious.

use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use std::io::{BufRead, Write};

use super::interaction::{self, permission_result};
use super::mcp::{acp_mcp_servers, McpServerStdio};

/// One JSON-RPC response plus notifications observed while waiting for it.
#[derive(Debug, Clone, PartialEq)]
pub struct AcpResponse {
    pub result: Value,
    pub notifications: Vec<Value>,
}

/// Synchronous ACP client over a line-delimited JSON transport.
pub struct AcpClient<R: BufRead, W: Write> {
    reader: R,
    writer: W,
    next_id: u64,
}

impl<R: BufRead, W: Write> AcpClient<R, W> {
    pub fn new(reader: R, writer: W) -> Self {
        Self {
            reader,
            writer,
            next_id: 1,
        }
    }

    pub fn writer(&self) -> &W {
        &self.writer
    }

    /// Send a request and wait for its response, collecting every notification.
    ///
    /// # Errors
    ///
    /// Returns an error on transport failure, a malformed line, or a JSON-RPC
    /// error response.
    pub fn request(&mut self, method: &str, params: Value) -> Result<AcpResponse> {
        let mut notifications = Vec::new();
        let result = self.request_streaming(method, params, &mut |value| {
            notifications.push(value.clone());
            Ok(())
        })?;
        Ok(AcpResponse {
            result,
            notifications,
        })
    }

    /// Send a request; invoke `on_notification` for each notification as it
    /// arrives, before the final response is read.
    ///
    /// # Errors
    ///
    /// Returns an error on transport failure, a malformed line, a JSON-RPC
    /// error response, or when the notification callback fails.
    pub fn request_streaming(
        &mut self,
        method: &str,
        params: Value,
        on_notification: &mut dyn FnMut(&Value) -> Result<()>,
    ) -> Result<Value> {
        ensure_not_cancelled()?;
        let id = self.next_id;
        self.next_id += 1;
        let request = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        serde_json::to_writer(&mut self.writer, &request)
            .context("failed to encode ACP request")?;
        self.writer
            .write_all(b"\n")
            .context("failed to write ACP request")?;
        self.writer.flush().context("failed to flush ACP request")?;
        ensure_not_cancelled()?;

        loop {
            ensure_not_cancelled()?;
            let mut line = String::new();
            let read = match self.reader.read_line(&mut line) {
                Ok(read) => read,
                Err(error) => {
                    if interaction::is_cancelled() {
                        bail!("ACP request cancelled");
                    }
                    return Err(error).context("failed to read ACP response");
                }
            };
            ensure_not_cancelled()?;
            if read == 0 {
                bail!("ACP closed before responding to {method}");
            }
            let value: Value =
                serde_json::from_str(line.trim()).context("ACP sent invalid JSON")?;
            if let Some(server_method) = value.get("method").and_then(Value::as_str) {
                if value.get("id").is_some_and(|id| !id.is_null()) {
                    self.answer_server_request(&value, server_method)?;
                } else {
                    on_notification(&value).context("ACP notification callback failed")?;
                }
                continue;
            }
            if let Some(response_id) = value.get("id") {
                if response_id.as_u64() != Some(id) {
                    bail!("ACP answered request {id} with id {response_id}");
                }
                if let Some(error) = value.get("error") {
                    bail!("ACP error for {method}: {error}");
                }
                return Ok(value.get("result").cloned().unwrap_or(Value::Null));
            }
            bail!("ACP sent a message without a method or id");
        }
    }

    fn answer_server_request(&mut self, request: &Value, method: &str) -> Result<()> {
        let id = request.get("id").cloned().unwrap_or(Value::Null);
        let reply = if matches!(
            method,
            "session/request_permission" | "_sivtr/request_decision"
        ) {
            let mut params = request.get("params").cloned().unwrap_or(Value::Null);
            let fields = params
                .as_object_mut()
                .context("invalid ACP request parameters")?;
            // Only the RPC method chooses the prompt type. Untrusted permission metadata
            // must never disguise a grant as an ordinary product decision.
            fields.insert(
                "sivtrDecision".into(),
                json!(method == "_sivtr/request_decision"),
            );
            json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": permission_result(&params).context("ACP interaction handler failed")?,
            })
        } else {
            json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": {
                    "code": -32601,
                    "message": format!("client does not support `{method}`"),
                },
            })
        };
        serde_json::to_writer(&mut self.writer, &reply)
            .context("failed to encode ACP client response")?;
        self.writer
            .write_all(b"\n")
            .context("failed to write ACP client response")?;
        self.writer
            .flush()
            .context("failed to flush ACP client response")?;
        Ok(())
    }

    pub fn initialize(&mut self) -> Result<Value> {
        Ok(self
            .request("initialize", json!({ "protocolVersion": 1 }))?
            .result)
    }

    pub fn new_session(&mut self, cwd: &str) -> Result<String> {
        self.new_session_with_mcp(cwd, &[])
    }

    pub fn new_session_with_mcp(
        &mut self,
        cwd: &str,
        mcp_servers: &[McpServerStdio],
    ) -> Result<String> {
        let response = self.request(
            "session/new",
            json!({ "cwd": cwd, "mcpServers": acp_mcp_servers(mcp_servers) }),
        )?;
        response
            .result
            .get("sessionId")
            .and_then(Value::as_str)
            .map(str::to_string)
            .context("ACP session/new returned no sessionId")
    }

    pub fn load_session(&mut self, session_id: &str, cwd: &str) -> Result<()> {
        self.load_session_with_mcp(session_id, cwd, &[])
    }

    pub fn load_session_with_mcp(
        &mut self,
        session_id: &str,
        cwd: &str,
        mcp_servers: &[McpServerStdio],
    ) -> Result<()> {
        self.request(
            "session/load",
            json!({
                "sessionId": session_id,
                "cwd": cwd,
                "mcpServers": acp_mcp_servers(mcp_servers),
            }),
        )?;
        Ok(())
    }

    pub fn prompt(&mut self, session_id: &str, text: &str) -> Result<Vec<Value>> {
        self.prompt_streaming(session_id, text, &mut |_| Ok(()))
    }

    pub fn prompt_streaming(
        &mut self,
        session_id: &str,
        text: &str,
        on_update: &mut dyn FnMut(&Value) -> Result<()>,
    ) -> Result<Vec<Value>> {
        let mut notifications = Vec::new();
        self.request_streaming(
            "session/prompt",
            json!({
                "sessionId": session_id,
                "prompt": [{ "type": "text", "text": text }],
            }),
            &mut |value| {
                notifications.push(value.clone());
                on_update(value)
            },
        )?;
        Ok(notifications)
    }
}

fn ensure_not_cancelled() -> Result<()> {
    if interaction::is_cancelled() {
        bail!("ACP request cancelled");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acp::with_interaction;
    use std::io::{BufReader, Cursor};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};

    type TestClient = AcpClient<BufReader<Cursor<Vec<u8>>>, Cursor<Vec<u8>>>;

    fn client(responses: Vec<Value>) -> TestClient {
        let input = responses
            .into_iter()
            .map(|value| value.to_string())
            .collect::<Vec<_>>()
            .join("\n");
        AcpClient::new(
            BufReader::new(Cursor::new(input.into_bytes())),
            Cursor::new(Vec::new()),
        )
    }

    fn permission_request(id: &str) -> Value {
        json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "session/request_permission",
            "params": {
                "sessionId": "s1",
                "options": [
                    { "optionId": "allow", "kind": "allow_once" },
                    { "optionId": "deny", "kind": "reject_once" }
                ]
            }
        })
    }

    fn permission_reply(client: &TestClient, id: &str) -> Value {
        let written = String::from_utf8(client.writer().get_ref().clone()).expect("utf8");
        written
            .lines()
            .filter_map(|line| serde_json::from_str::<Value>(line).ok())
            .find(|value| value.get("id") == Some(&json!(id)))
            .expect("permission reply")
    }

    #[test]
    fn initialize_then_new_session() {
        let mut client = client(vec![
            json!({ "jsonrpc": "2.0", "id": 1, "result": { "protocolVersion": 1 } }),
            json!({ "jsonrpc": "2.0", "id": 2, "result": { "sessionId": "s1" } }),
        ]);
        client.initialize().unwrap();
        assert_eq!(client.new_session("/repo").unwrap(), "s1");
        let requests = String::from_utf8(client.writer().get_ref().clone()).unwrap();
        assert!(requests.contains("\"method\":\"initialize\""));
        assert!(requests.contains("\"method\":\"session/new\""));
    }

    #[test]
    fn mcp_servers_are_passed_to_session_new_and_load() {
        let servers = vec![McpServerStdio {
            name: "sivtr".to_string(),
            command: "sivtr".to_string(),
            args: vec!["mcp".to_string(), "serve".to_string()],
        }];
        let expected = json!([{
            "name": "sivtr",
            "command": "sivtr",
            "args": ["mcp", "serve"],
            "env": []
        }]);
        let mut new_client = client(vec![
            json!({ "jsonrpc": "2.0", "id": 1, "result": { "sessionId": "s1" } }),
        ]);
        assert_eq!(
            new_client
                .new_session_with_mcp("/repo", &servers)
                .expect("new session"),
            "s1"
        );
        let mut load_client = client(vec![json!({ "jsonrpc": "2.0", "id": 1, "result": {} })]);
        load_client
            .load_session_with_mcp("s1", "/repo", &servers)
            .expect("load session");
        for (written, method) in [
            (new_client.writer().get_ref(), "session/new"),
            (load_client.writer().get_ref(), "session/load"),
        ] {
            let request = String::from_utf8(written.clone())
                .expect("utf8")
                .lines()
                .filter_map(|line| serde_json::from_str::<Value>(line).ok())
                .find(|value| value["method"] == json!(method))
                .expect("session request");
            assert_eq!(request["params"]["mcpServers"], expected, "{method}");
        }
    }

    #[test]
    fn prompt_collects_notifications_until_response() {
        let mut client = client(vec![
            json!({ "jsonrpc": "2.0", "method": "session/update",
                    "params": { "sessionId": "s1", "update": { "sessionUpdate": "agent_message_chunk" } } }),
            json!({ "jsonrpc": "2.0", "id": 1, "result": { "stopReason": "end_turn" } }),
        ]);
        let updates = client.prompt("s1", "hi").unwrap();
        assert_eq!(updates.len(), 1);
    }

    #[test]
    fn prompt_streaming_invokes_callback_before_response() {
        let mut client = client(vec![
            json!({ "jsonrpc": "2.0", "method": "session/update",
                    "params": { "sessionId": "s1", "update": { "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": "one" } } } }),
            json!({ "jsonrpc": "2.0", "method": "session/update",
                    "params": { "sessionId": "s1", "update": { "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": "two" } } } }),
            json!({ "jsonrpc": "2.0", "id": 1, "result": { "stopReason": "end_turn" } }),
        ]);
        let mut streamed = Vec::new();
        let updates = client
            .prompt_streaming("s1", "hi", &mut |value| {
                streamed.push(value.clone());
                Ok(())
            })
            .unwrap();
        assert_eq!(streamed.len(), 2);
        assert_eq!(updates, streamed);
        assert_eq!(
            streamed[0]["params"]["update"]["content"]["text"],
            json!("one")
        );
        assert_eq!(
            streamed[1]["params"]["update"]["content"]["text"],
            json!("two")
        );
    }

    #[test]
    fn error_response_is_reported() {
        let mut client = client(vec![
            json!({ "jsonrpc": "2.0", "id": 1, "error": { "code": -1, "message": "nope" } }),
        ]);
        let error = client.initialize().unwrap_err();
        assert!(error.to_string().contains("nope"));
    }

    #[test]
    fn server_permission_request_is_denied_and_prompt_completes() {
        let mut client = client(vec![
            json!({
                "jsonrpc": "2.0",
                "id": "perm-1",
                "method": "session/request_permission",
                "params": {
                    "options": [
                        { "optionId": "allow", "kind": "allow_once" },
                        { "optionId": "deny", "kind": "reject_once" }
                    ]
                }
            }),
            json!({ "jsonrpc": "2.0", "id": 1, "result": { "stopReason": "end_turn" } }),
        ]);
        client
            .prompt("s1", "hi")
            .expect("prompt completes after denial");
        let written = String::from_utf8(client.writer().get_ref().clone()).expect("utf8");
        let reply = written
            .lines()
            .filter_map(|line| serde_json::from_str::<Value>(line).ok())
            .find(|value| value.get("id") == Some(&json!("perm-1")))
            .expect("permission reply");
        assert_eq!(reply["result"]["outcome"]["outcome"], json!("selected"));
        assert_eq!(reply["result"]["outcome"]["optionId"], json!("deny"));
    }

    #[test]
    fn permission_hook_selects_valid_option_and_receives_params() {
        let seen = Arc::new(Mutex::new(None));
        let seen_by_hook = Arc::clone(&seen);
        let cancel = Arc::new(AtomicBool::new(false));
        let mut client = client(vec![
            permission_request("perm-1"),
            json!({ "jsonrpc": "2.0", "id": 1, "result": { "stopReason": "end_turn" } }),
        ]);
        with_interaction(
            cancel,
            move |params| {
                *seen_by_hook.lock().expect("seen lock") = Some(params.clone());
                Ok(Some("allow".to_string()))
            },
            || {
                client.prompt("s1", "hi").expect("prompt completes");
            },
        );
        let params = seen
            .lock()
            .expect("seen lock")
            .clone()
            .expect("hook params");
        assert_eq!(params["sessionId"], json!("s1"));
        assert_eq!(params["options"].as_array().expect("options").len(), 2);
        let reply = permission_reply(&client, "perm-1");
        assert_eq!(reply["result"]["outcome"]["outcome"], json!("selected"));
        assert_eq!(reply["result"]["outcome"]["optionId"], json!("allow"));
    }

    #[test]
    fn decisions_return_to_the_requester_without_reclassifying_permissions() {
        let mut spoofed = permission_request("permission");
        spoofed["params"]["sivtrDecision"] = json!(true);
        let mut client = client(vec![
            spoofed,
            json!({"jsonrpc":"2.0","id":"choice","method":"_sivtr/request_decision",
                "params":{"question":"Include archives?","options":[{"optionId":"skip","kind":"choice","name":"Exclude"}]}}),
            json!({"jsonrpc":"2.0","id":1,"result":{"stopReason":"end_turn"}}),
        ]);
        with_interaction(
            Arc::new(AtomicBool::new(false)),
            |params| {
                Ok(Some(
                    if params["sivtrDecision"] == true {
                        "skip"
                    } else {
                        "deny"
                    }
                    .to_owned(),
                ))
            },
            || client.prompt("s1", "test"),
        )
        .expect("answer both requests");
        assert_eq!(
            permission_reply(&client, "permission")["result"]["outcome"]["optionId"],
            "deny"
        );
        assert_eq!(
            permission_reply(&client, "choice")["result"]["outcome"]["optionId"],
            "skip"
        );
    }

    #[test]
    fn permission_hook_invalid_option_falls_back_to_denial() {
        let cancel = Arc::new(AtomicBool::new(false));
        let mut client = client(vec![
            permission_request("perm-1"),
            json!({ "jsonrpc": "2.0", "id": 1, "result": { "stopReason": "end_turn" } }),
        ]);
        with_interaction(
            cancel,
            |_| Ok(Some("not-an-option".to_string())),
            || {
                client.prompt("s1", "hi").expect("prompt completes");
            },
        );
        let reply = permission_reply(&client, "perm-1");
        assert_eq!(reply["result"]["outcome"]["outcome"], json!("selected"));
        assert_eq!(reply["result"]["outcome"]["optionId"], json!("deny"));
    }

    #[test]
    fn permission_hook_none_answers_cancelled() {
        let cancel = Arc::new(AtomicBool::new(false));
        let mut client = client(vec![
            permission_request("perm-1"),
            json!({ "jsonrpc": "2.0", "id": 1, "result": { "stopReason": "end_turn" } }),
        ]);
        with_interaction(
            cancel,
            |_| Ok(None),
            || {
                client.prompt("s1", "hi").expect("prompt completes");
            },
        );
        let reply = permission_reply(&client, "perm-1");
        assert_eq!(reply["result"]["outcome"]["outcome"], json!("cancelled"));
        assert!(reply["result"]["outcome"].get("optionId").is_none());
    }

    #[test]
    fn cancelled_flag_aborts_request_before_hook() {
        let cancel = Arc::new(AtomicBool::new(true));
        let called = Arc::new(AtomicBool::new(false));
        let called_by_hook = Arc::clone(&called);
        let mut client = client(vec![
            permission_request("perm-1"),
            json!({ "jsonrpc": "2.0", "id": 1, "result": { "stopReason": "end_turn" } }),
        ]);
        let error = with_interaction(
            cancel,
            move |_| {
                called_by_hook.store(true, Ordering::SeqCst);
                Ok(Some("allow".to_string()))
            },
            || client.prompt("s1", "hi"),
        )
        .expect_err("cancelled request must fail");
        assert!(error.to_string().contains("cancelled"), "{error:#}");
        assert!(!called.load(Ordering::SeqCst));
    }

    #[test]
    fn permission_hook_error_aborts_prompt() {
        let cancel = Arc::new(AtomicBool::new(false));
        let mut client = client(vec![
            permission_request("perm-1"),
            json!({ "jsonrpc": "2.0", "id": 1, "result": { "stopReason": "end_turn" } }),
        ]);
        let error = with_interaction(
            cancel,
            |_| anyhow::bail!("permission ui closed"),
            || client.prompt("s1", "hi"),
        )
        .expect_err("hook error must fail prompt");
        assert!(
            format!("{error:#}").contains("permission ui closed"),
            "{error:#}"
        );
    }

    #[test]
    fn with_interaction_restores_previous_scope() {
        let mut outer = client(vec![
            permission_request("outer-1"),
            json!({ "jsonrpc": "2.0", "id": 1, "result": { "stopReason": "end_turn" } }),
        ]);
        let mut inner = client(vec![
            permission_request("inner-1"),
            json!({ "jsonrpc": "2.0", "id": 1, "result": { "stopReason": "end_turn" } }),
        ]);
        let mut after_outer = client(vec![
            permission_request("after-1"),
            json!({ "jsonrpc": "2.0", "id": 1, "result": { "stopReason": "end_turn" } }),
        ]);
        let mut outer_again = client(vec![
            permission_request("outer-2"),
            json!({ "jsonrpc": "2.0", "id": 1, "result": { "stopReason": "end_turn" } }),
        ]);
        with_interaction(
            Arc::new(AtomicBool::new(false)),
            |_| Ok(Some("allow".to_string())),
            || {
                with_interaction(
                    Arc::new(AtomicBool::new(false)),
                    |_| Ok(Some("deny".to_string())),
                    || {
                        inner.prompt("s1", "hi").expect("inner prompt completes");
                    },
                );
                outer
                    .prompt("s1", "hi")
                    .expect("outer prompt after inner completes");
                outer_again
                    .prompt("s1", "hi")
                    .expect("outer prompt completes");
            },
        );
        after_outer
            .prompt("s1", "hi")
            .expect("prompt after outer scope completes");

        assert_eq!(
            permission_reply(&inner, "inner-1")["result"]["outcome"]["optionId"],
            json!("deny")
        );
        assert_eq!(
            permission_reply(&outer, "outer-1")["result"]["outcome"]["optionId"],
            json!("allow")
        );
        assert_eq!(
            permission_reply(&outer_again, "outer-2")["result"]["outcome"]["optionId"],
            json!("allow")
        );
        let after_reply = permission_reply(&after_outer, "after-1");
        assert_eq!(
            after_reply["result"]["outcome"]["outcome"],
            json!("selected")
        );
        assert_eq!(after_reply["result"]["outcome"]["optionId"], json!("deny"));
    }
}
