//! MCP protocol layer: registry, validation, permissions, resources and prompts.
//! Business operations stay in `crate::library` and `crate::library::automation`.
pub mod prompts;
pub mod resources;
pub mod tools;

use crate::library::Store;
use crate::library::automation::{self, APPROVAL_TTL_MS, PermissionLevel, WorkflowEngine};
use anyhow::Result;
use serde_json::{Value, json};

const VERSIONS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

pub struct Server {
    store: Store,
    mode: PermissionLevel,
    catalog: Vec<tools::ToolSpec>,
    initialized: bool,
    _engine: Option<WorkflowEngine>,
}

impl Server {
    pub fn new(store: Store, mode: PermissionLevel) -> Result<Self> {
        let engine = if mode == PermissionLevel::ReadOnly {
            None
        } else {
            Some(WorkflowEngine::start(store.clone(), mode)?)
        };
        let catalog = tools::catalog(mode);
        Ok(Self {
            store,
            mode,
            catalog,
            initialized: false,
            _engine: engine,
        })
    }

    pub fn handle_line(&mut self, line: &[u8]) -> Option<Value> {
        let Ok(req) = serde_json::from_slice::<Value>(line) else {
            return Some(error(&Value::Null, -32700, "Parse error"));
        };
        let id = &req["id"];
        if req["jsonrpc"] != "2.0"
            || !req["method"].is_string()
            || (req.get("id").is_some() && !id.is_string() && !id.is_i64() && !id.is_u64())
        {
            return Some(error(&Value::Null, -32600, "Invalid request"));
        }
        req.get("id")?;
        let invalid = || Some(error(id, -32602, "Invalid params"));
        if req.get("params").is_some_and(|p| !p.is_object()) {
            return invalid();
        }
        let params = &req["params"];
        let method = req["method"].as_str()?;
        let result = match method {
            "initialize" => {
                let Some(version) = params["protocolVersion"].as_str() else {
                    return invalid();
                };
                self.initialized = true;
                let version = if VERSIONS.contains(&version) {
                    version
                } else {
                    VERSIONS[0]
                };
                json!({
                    "protocolVersion": version,
                    "capabilities": {"tools": {}, "resources": {}, "prompts": {}},
                    "serverInfo": {"name": "horust-mcp", "version": env!("CARGO_PKG_VERSION")},
                })
            }
            "ping" => json!({}),
            _ if !self.initialized => return Some(error(id, -32002, "Initialize first")),
            "tools/list" => {
                json!({"tools": self.catalog.iter().map(tools::tool_json).collect::<Vec<_>>()})
            }
            "tools/call" => {
                let Some(name) = params["name"].as_str() else {
                    return invalid();
                };
                let Some(tool) = self.catalog.iter().find(|tool| tool.name == name).cloned() else {
                    return Some(error(id, -32602, "Unknown tool"));
                };
                let empty = json!({});
                let args = params.get("arguments").unwrap_or(&empty);
                if !tools::valid(args, &tool.schema) {
                    tool_error("Invalid arguments. Check the tool input schema.")
                } else {
                    self.call_tool(&tool, args)
                }
            }
            "resources/list" => match resources::list(&self.store) {
                Ok(list) => json!({"resources": list}),
                Err(_) => return Some(error(id, -32603, "Internal error")),
            },
            "resources/templates/list" => json!({"resourceTemplates": resources::templates()}),
            "resources/read" => {
                let Some(uri) = params["uri"].as_str() else {
                    return invalid();
                };
                match resources::read(&self.store, uri) {
                    Ok(value) => json!({
                        "contents": [{
                            "uri": uri,
                            "mimeType": resources::MIME,
                            "text": value.to_string(),
                        }],
                    }),
                    Err(_) => return Some(error(id, -32602, "Resource not found")),
                }
            }
            "prompts/list" => json!({"prompts": prompts::list()}),
            "prompts/get" => {
                let Some(name) = params["name"].as_str() else {
                    return invalid();
                };
                let empty = json!({});
                let args = params.get("arguments").unwrap_or(&empty);
                match prompts::get(&self.store, name, args) {
                    Ok(mut result) => {
                        if let Some(object) = result.as_object_mut() {
                            object.insert("description".into(), json!(name));
                        }
                        result
                    }
                    Err(_) => return Some(error(id, -32602, "Invalid params")),
                }
            }
            _ => return Some(error(id, -32601, "Method not found")),
        };
        Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
    }

    fn call_tool(&self, tool: &tools::ToolSpec, args: &Value) -> Value {
        let needs_approval = tool.level == PermissionLevel::ApprovalRequired
            || (self.mode == PermissionLevel::ApprovalRequired && !tool.read_only)
            || (tool.name == "set_read" && args.get("read") == Some(&Value::Bool(false)));
        let bound = if needs_approval {
            let approval_id = args.get("approval_id").and_then(Value::as_u64);
            let mut bound = args.clone();
            if let Some(object) = bound.as_object_mut() {
                object.remove("approval_id");
            }
            if let Some(approval_id) = approval_id {
                if let Err(error) = automation::storage::consume_approval_by_id(
                    &self.store,
                    approval_id,
                    tool.name,
                    &bound,
                ) {
                    return tool_error(&format!("Approval check failed: {error}"));
                }
            } else {
                match automation::storage::request_approval(
                    &self.store,
                    tool.name,
                    &bound,
                    APPROVAL_TTL_MS,
                ) {
                    Ok(approval) => {
                        let message = format!(
                            "Approval required. Ask the operator to approve approval ID {} with `horust-mcp --approve {}`, then repeat this call with approval_id {}.",
                            approval.id, approval.id, approval.id
                        );
                        return json!({
                            "content": [{"type": "text", "text": message}],
                            "isError": true,
                            "structuredContent": {
                                "approval_required": true,
                                "approval_id": approval.id,
                                "status": "pending",
                            },
                        });
                    }
                    Err(_) => return tool_error("Approval request failed."),
                }
            }
            bound
        } else {
            args.clone()
        };
        match tools::call_tool(&self.store, tool.name, &bound) {
            Ok(data) => json!({
                "content": [{"type": "text", "text": data.to_string()}],
                "isError": false,
                "structuredContent": data,
            }),
            Err(error) => {
                if tool.legacy {
                    tool_error(
                        "Library operation failed. Check the ID, page number and library availability.",
                    )
                } else {
                    let message: String = error.to_string().chars().take(500).collect();
                    tool_error(&format!("Operation failed: {message}"))
                }
            }
        }
    }
}

fn tool_error(message: &str) -> Value {
    json!({"isError":true,"content":[{"type":"text","text":message}]})
}

fn error(id: &Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}
