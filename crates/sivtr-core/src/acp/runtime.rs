//! Minimal Agent Client Protocol (ACP) JSON-RPC client.
//!
//! The transport is generic so tests can drive it from a byte cursor and the
//! CLI can wrap a child process later. One request at a time is intentional:
//! ACP sessions are serialized per connection, and this keeps cancellation and
//! notification ordering obvious.

use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use std::io::{BufRead, Write};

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
        let id = self.next_id;
        self.next_id += 1;
        let request = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        serde_json::to_writer(&mut self.writer, &request)
            .context("failed to encode ACP request")?;
        self.writer
            .write_all(b"\n")
            .context("failed to write ACP request")?;
        self.writer.flush().context("failed to flush ACP request")?;

        loop {
            let mut line = String::new();
            let read = self
                .reader
                .read_line(&mut line)
                .context("failed to read ACP response")?;
            if read == 0 {
                bail!("ACP closed before responding to {method}");
            }
            let value: Value =
                serde_json::from_str(line.trim()).context("ACP sent invalid JSON")?;
            if let Some(response_id) = value.get("id").and_then(Value::as_u64) {
                if response_id != id {
                    bail!("ACP answered request {id} with id {response_id}");
                }
                if let Some(error) = value.get("error") {
                    bail!("ACP error for {method}: {error}");
                }
                return Ok(value.get("result").cloned().unwrap_or(Value::Null));
            }
            on_notification(&value).context("ACP notification callback failed")?;
        }
    }

    pub fn initialize(&mut self) -> Result<Value> {
        Ok(self
            .request("initialize", json!({ "protocolVersion": 1 }))?
            .result)
    }

    pub fn new_session(&mut self, cwd: &str) -> Result<String> {
        let response = self.request("session/new", json!({ "cwd": cwd, "mcpServers": [] }))?;
        response
            .result
            .get("sessionId")
            .and_then(Value::as_str)
            .map(str::to_string)
            .context("ACP session/new returned no sessionId")
    }

    pub fn load_session(&mut self, session_id: &str, cwd: &str) -> Result<()> {
        self.request(
            "session/load",
            json!({ "sessionId": session_id, "cwd": cwd, "mcpServers": [] }),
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufReader, Cursor};

    fn client(responses: Vec<Value>) -> AcpClient<BufReader<Cursor<Vec<u8>>>, Cursor<Vec<u8>>> {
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
}
