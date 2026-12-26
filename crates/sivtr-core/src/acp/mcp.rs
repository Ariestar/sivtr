//! Local stdio MCP server configuration passed to ACP sessions.

use std::collections::BTreeSet;

use anyhow::{bail, Result};
use serde_json::{json, Map, Value};

/// Maximum number of MCP servers accepted in one ACP session profile.
pub const MAX_MCP_SERVERS: usize = 16;
/// Maximum byte length of an MCP server name.
pub const MAX_MCP_NAME_BYTES: usize = 64;
/// Maximum byte length of an MCP server command.
pub const MAX_MCP_COMMAND_BYTES: usize = 1024;
/// Maximum number of arguments for one MCP server.
pub const MAX_MCP_ARGS: usize = 128;
/// Maximum byte length of one MCP server argument.
pub const MAX_MCP_ARG_BYTES: usize = 4096;
/// Maximum combined byte length of all arguments for one MCP server.
pub const MAX_MCP_TOTAL_ARG_BYTES: usize = 16 * 1024;

/// One local stdio MCP server. Remote transports and client-supplied
/// environment variables are intentionally unsupported.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpServerStdio {
    pub name: String,
    pub command: String,
    pub args: Vec<String>,
}

impl McpServerStdio {
    /// Encode this server using the ACP `McpServer::Stdio` JSON shape.
    pub fn to_acp_json(&self) -> Value {
        json!({
            "name": self.name,
            "command": self.command,
            "args": self.args,
            "env": [],
        })
    }
}

/// Encode a validated server list for ACP `session/new` and `session/load`.
pub fn acp_mcp_servers(servers: &[McpServerStdio]) -> Value {
    Value::Array(servers.iter().map(McpServerStdio::to_acp_json).collect())
}

/// Parse and validate the optional `mcp_servers` request field.
///
/// Each entry must contain exactly `name`, `command` and `args` as strings or
/// a string array. Unknown fields (including `url` and `env`), duplicate
/// names, control characters and oversized values are rejected.
pub fn parse_mcp_servers(fields: &Map<String, Value>) -> Result<Vec<McpServerStdio>> {
    let Some(value) = fields.get("mcp_servers") else {
        return Ok(Vec::new());
    };
    if value.is_null() {
        return Ok(Vec::new());
    }
    let items = value
        .as_array()
        .ok_or_else(|| anyhow::anyhow!("`mcp_servers` must be an array"))?;
    if items.len() > MAX_MCP_SERVERS {
        bail!("`mcp_servers` supports at most {MAX_MCP_SERVERS} servers");
    }
    let mut servers = Vec::with_capacity(items.len());
    let mut names = BTreeSet::new();
    for (index, item) in items.iter().enumerate() {
        let object = item
            .as_object()
            .ok_or_else(|| anyhow::anyhow!("`mcp_servers[{index}]` must be an object"))?;
        for key in object.keys() {
            if !matches!(key.as_str(), "name" | "command" | "args") {
                bail!(
                    "`mcp_servers[{index}]` has unsupported field `{key}`; only local stdio name/command/args are supported"
                );
            }
        }
        let name = bounded_string(object, index, "name", MAX_MCP_NAME_BYTES)?;
        let command = bounded_string(object, index, "command", MAX_MCP_COMMAND_BYTES)?;
        let raw_args = object
            .get("args")
            .ok_or_else(|| anyhow::anyhow!("`mcp_servers[{index}].args` is required"))?
            .as_array()
            .ok_or_else(|| anyhow::anyhow!("`mcp_servers[{index}].args` must be an array"))?;
        if raw_args.len() > MAX_MCP_ARGS {
            bail!("`mcp_servers[{index}].args` supports at most {MAX_MCP_ARGS} entries");
        }
        let mut args = Vec::with_capacity(raw_args.len());
        let mut total_bytes = 0usize;
        for (arg_index, arg) in raw_args.iter().enumerate() {
            let arg = arg.as_str().ok_or_else(|| {
                anyhow::anyhow!("`mcp_servers[{index}].args[{arg_index}]` must be a string")
            })?;
            if arg.len() > MAX_MCP_ARG_BYTES {
                bail!("`mcp_servers[{index}].args[{arg_index}]` is too long");
            }
            if arg.chars().any(char::is_control) {
                bail!(
                    "`mcp_servers[{index}].args[{arg_index}]` must not contain control characters"
                );
            }
            total_bytes += arg.len();
            if total_bytes > MAX_MCP_TOTAL_ARG_BYTES {
                bail!("`mcp_servers[{index}].args` is too large");
            }
            args.push(arg.to_string());
        }
        if !names.insert(name.clone()) {
            bail!("duplicate MCP server name `{name}`");
        }
        servers.push(McpServerStdio {
            name,
            command,
            args,
        });
    }
    Ok(servers)
}

fn bounded_string(
    object: &Map<String, Value>,
    index: usize,
    key: &str,
    max_bytes: usize,
) -> Result<String> {
    let value = object
        .get(key)
        .ok_or_else(|| anyhow::anyhow!("`mcp_servers[{index}].{key}` is required"))?;
    let text = value
        .as_str()
        .ok_or_else(|| anyhow::anyhow!("`mcp_servers[{index}].{key}` must be a string"))?;
    if text.trim().is_empty() {
        bail!("`mcp_servers[{index}].{key}` must not be empty");
    }
    if text.len() > max_bytes {
        bail!("`mcp_servers[{index}].{key}` is too long");
    }
    if text.chars().any(char::is_control) {
        bail!("`mcp_servers[{index}].{key}` must not contain control characters");
    }
    Ok(text.to_string())
}

/// Canonical fingerprint material for the normalized MCP server list.
/// Servers are ordered by name; every field is NUL-delimited, which is safe
/// because control characters are rejected during parsing.
pub fn fingerprint_material(servers: &[McpServerStdio]) -> String {
    if servers.is_empty() {
        return String::new();
    }
    let mut sorted: Vec<&McpServerStdio> = servers.iter().collect();
    sorted.sort_by(|left, right| left.name.cmp(&right.name));
    let mut material = String::new();
    for server in sorted {
        material.push('\0');
        material.push_str(&server.name);
        material.push('\0');
        material.push_str(&server.command);
        material.push('\0');
        material.push_str(&server.args.len().to_string());
        for arg in &server.args {
            material.push('\0');
            material.push_str(arg);
        }
    }
    material
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields(value: Value) -> Map<String, Value> {
        value.as_object().cloned().expect("object")
    }

    #[test]
    fn valid_stdio_servers_parse_and_encode_for_acp() {
        let parsed = parse_mcp_servers(&fields(json!({
            "mcp_servers": [
                { "name": "sivtr", "command": "sivtr", "args": ["mcp", "serve"] }
            ]
        })))
        .expect("valid mcp servers");
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].name, "sivtr");
        assert_eq!(
            acp_mcp_servers(&parsed),
            json!([{
                "name": "sivtr",
                "command": "sivtr",
                "args": ["mcp", "serve"],
                "env": []
            }])
        );
    }

    #[test]
    fn invalid_stdio_servers_are_rejected() {
        for value in [
            json!([{ "name": "s", "command": "c", "args": [], "url": "https://example.test" }]),
            json!([{ "name": "s", "command": "c", "args": [], "env": [] }]),
            json!([{ "name": "s", "command": "c" }]),
            json!([{ "name": "s", "command": "c", "args": [1] }]),
            json!([
                { "name": "s", "command": "c", "args": [] },
                { "name": "s", "command": "d", "args": [] }
            ]),
            json!([{ "name": "bad\nname", "command": "c", "args": [] }]),
            json!([{ "name": "s", "command": "c", "args": ["a\u{0}b"] }]),
            json!([{ "name": "x".repeat(MAX_MCP_NAME_BYTES + 1), "command": "c", "args": [] }]),
            json!([{ "name": "s", "command": "c", "args": ["x".repeat(MAX_MCP_ARG_BYTES + 1)] }]),
            json!("not-an-array"),
        ] {
            let error = parse_mcp_servers(&fields(json!({ "mcp_servers": value })))
                .expect_err("invalid mcp_servers must fail");
            assert!(!error.to_string().is_empty());
        }
    }

    #[test]
    fn fingerprint_material_is_order_independent_and_content_sensitive() {
        let first = parse_mcp_servers(&fields(json!({
            "mcp_servers": [
                { "name": "b", "command": "cmd-b", "args": ["1"] },
                { "name": "a", "command": "cmd-a", "args": [] }
            ]
        })))
        .expect("servers");
        let reordered = parse_mcp_servers(&fields(json!({
            "mcp_servers": [
                { "name": "a", "command": "cmd-a", "args": [] },
                { "name": "b", "command": "cmd-b", "args": ["1"] }
            ]
        })))
        .expect("servers");
        let changed = parse_mcp_servers(&fields(json!({
            "mcp_servers": [
                { "name": "a", "command": "cmd-a", "args": [] },
                { "name": "b", "command": "cmd-b", "args": ["2"] }
            ]
        })))
        .expect("servers");
        assert_eq!(
            fingerprint_material(&first),
            fingerprint_material(&reordered)
        );
        assert_ne!(fingerprint_material(&first), fingerprint_material(&changed));
        assert!(fingerprint_material(&[]).is_empty());
    }
}
