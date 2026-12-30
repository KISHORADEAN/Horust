use serde_json::{Value, json};
use std::io::{self, BufRead, Read, Write};

const VERSIONS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

fn tools(read_only: bool) -> Vec<Value> {
    let id = json!({"type":"integer","minimum":1});
    let boolean = json!({"type":"boolean"});
    let string = json!({"type":"string"});
    let mut tools = Vec::new();
    let mut add = |name: &str,
                   description: &str,
                   mut properties: Value,
                   required: &[&str],
                   read: bool| {
        if read_only && !read {
            return;
        }
        if read {
            properties["limit"] = json!({"type":"integer","minimum":1,"maximum":100,"default":25});
            properties["offset"] = json!({"type":"integer","minimum":0,"default":0});
        }
        tools.push(json!({"name":name,"description":description,
            "inputSchema":{"type":"object","properties":properties,"required":required,"additionalProperties":false},
            "annotations":{"readOnlyHint":read,"openWorldHint":false}
        }));
    };
    add(
        "list_library",
        "List series or search by title, author or category.",
        json!({"query":string}),
        &[],
        true,
    );
    add(
        "get_series",
        "Get series details, categories, chapters and reading progress. A chapter with available set to false has no local file.",
        json!({"series_id":id}),
        &["series_id"],
        true,
    );
    add(
        "history",
        "List chapters with a recorded last-read time, newest first.",
        json!({}),
        &[],
        true,
    );
    add(
        "update_progress",
        "Save a page number starting at 1 for a local chapter. Saving the last page marks the chapter as read.",
        json!({"chapter_id":id,"page":id}),
        &["chapter_id", "page"],
        false,
    );
    add(
        "set_read",
        "Mark a chapter as read. Set read to false to reset progress and clear its reading history.",
        json!({"chapter_id":id,"read":boolean}),
        &["chapter_id", "read"],
        false,
    );
    add(
        "set_bookmark",
        "Set or clear a chapter bookmark.",
        json!({"chapter_id":id,"bookmark":boolean}),
        &["chapter_id", "bookmark"],
        false,
    );
    add(
        "set_favorite",
        "Add a series to favorites or remove it.",
        json!({"series_id":id,"favorite":boolean}),
        &["series_id", "favorite"],
        false,
    );
    add(
        "set_category",
        "Replace all categories for a series with one category. An empty string clears all assignments.",
        json!({"series_id":id,"category":string}),
        &["series_id", "category"],
        false,
    );
    tools
}

use horust::{Chapter, Library, Series, Store};

// Validate the same subset of JSON Schema used in the catalog.
fn valid(args: &Value, schema: &Value) -> bool {
    let Some(fields) = args.as_object() else {
        return false;
    };
    let Some(schema) = schema.as_object() else {
        return false;
    };
    let Some(required) = schema.get("required").and_then(Value::as_array) else {
        return false;
    };
    for key in required {
        let Some(key) = key.as_str() else {
            return false;
        };
        if !fields.contains_key(key) {
            return false;
        }
    }
    let Some(properties) = schema.get("properties").and_then(Value::as_object) else {
        return false;
    };
    fields.iter().all(|(key, value)| {
        let Some(rule) = properties.get(key).and_then(Value::as_object) else {
            return false;
        };
        match rule.get("type").and_then(Value::as_str) {
            Some("string") => value.is_string(),
            Some("boolean") => value.is_boolean(),
            Some("integer") => {
                let Some(n) = value.as_u64() else {
                    return false;
                };
                let minimum = match rule.get("minimum") {
                    Some(rule) => match rule.as_u64() {
                        Some(n) => n,
                        None => return false,
                    },
                    None => 0,
                };
                let maximum = match rule.get("maximum") {
                    Some(rule) => match rule.as_u64() {
                        Some(n) => n,
                        None => return false,
                    },
                    None => u64::MAX,
                };
                n >= minimum && n <= maximum
            }
            _ => false,
        }
    })
}

// Only include public metadata. Serialized Store types also contain local paths.
fn summary(library: &Library, s: &Series) -> Value {
    let categories = library.category_names(s);
    let category = categories.first().copied().unwrap_or("");
    json!({"series_id":s.id,"title":s.title,"author":s.author,"category":category,
    "categories":categories,"favorite":s.favorite,"chapter_count":s.chapters.len()})
}

fn chapter(c: &Chapter) -> Value {
    json!({"chapter_id":c.id,"name":c.name,"page":c.page,"pages":c.pages,"available":c.path.is_some(),
    "last_read":c.last_read,"read":c.read,"bookmark":c.bookmark,"added":c.added})
}

fn u64_arg(a: &Value, key: &str) -> anyhow::Result<u64> {
    a.get(key)
        .and_then(Value::as_u64)
        .ok_or_else(|| anyhow::anyhow!("Missing or invalid {key}"))
}

fn bool_arg(a: &Value, key: &str) -> anyhow::Result<bool> {
    a.get(key)
        .and_then(Value::as_bool)
        .ok_or_else(|| anyhow::anyhow!("Missing or invalid {key}"))
}

fn str_arg<'a>(a: &'a Value, key: &str) -> anyhow::Result<&'a str> {
    a.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow::anyhow!("Missing or invalid {key}"))
}

fn execute(store: &Store, name: &str, a: &Value) -> anyhow::Result<Value> {
    let limit = a.get("limit").and_then(Value::as_u64).unwrap_or(25) as usize;
    let offset = usize::try_from(a.get("offset").and_then(Value::as_u64).unwrap_or(0))?;
    match name {
        "list_library" => {
            let query = a["query"].as_str().unwrap_or_default().to_lowercase();
            let library = store.snapshot()?;
            let matches: Vec<_> = library
                .series
                .iter()
                .filter(|s| {
                    query.is_empty()
                        || [&s.title, &s.author]
                            .iter()
                            .any(|field| field.to_lowercase().contains(&query))
                        || library
                            .category_names(s)
                            .iter()
                            .any(|category| category.to_lowercase().contains(&query))
                })
                .collect();
            let total = matches.len();
            let series: Vec<_> = matches
                .into_iter()
                .skip(offset)
                .take(limit)
                .map(|s| summary(&library, s))
                .collect();
            return Ok(json!({"total":total,"series":series}));
        }
        "get_series" => {
            let series_id = u64_arg(a, "series_id")?;
            let library = store.snapshot()?;
            let s = library
                .series
                .iter()
                .find(|s| s.id == series_id)
                .ok_or_else(|| anyhow::anyhow!("Series not found"))?;
            let mut result = summary(&library, s);
            result["description"] = json!(s.description);
            result["chapters"] = Value::Array(
                s.chapters
                    .iter()
                    .skip(offset)
                    .take(limit)
                    .map(chapter)
                    .collect(),
            );
            return Ok(result);
        }
        "history" => {
            let library = store.snapshot()?;
            let mut history: Vec<_> = library
                .series
                .iter()
                .flat_map(|s| {
                    s.chapters
                        .iter()
                        .filter(|c| c.last_read > 0)
                        .map(move |c| (s, c))
                })
                .collect();
            history.sort_by_key(|(_, c)| std::cmp::Reverse(c.last_read));
            let total = history.len();
            let chapters: Vec<_> = history
                .into_iter()
                .skip(offset)
                .take(limit)
                .map(|(s, c)| {
                    let mut item = chapter(c);
                    item["series_id"] = json!(s.id);
                    item["title"] = json!(s.title);
                    item
                })
                .collect();
            return Ok(json!({"total":total,"chapters":chapters}));
        }
        "update_progress" => {
            let chapter_id = u64_arg(a, "chapter_id")?;
            let page = usize::try_from(u64_arg(a, "page")?)?;
            store.update_progress(chapter_id, page)?
        }
        "set_read" => store.set_read(u64_arg(a, "chapter_id")?, bool_arg(a, "read")?)?,
        "set_bookmark" => {
            store.set_bookmark(u64_arg(a, "chapter_id")?, bool_arg(a, "bookmark")?)?
        }
        "set_favorite" => store.set_favorite(u64_arg(a, "series_id")?, bool_arg(a, "favorite")?)?,
        "set_category" => store.set_category(u64_arg(a, "series_id")?, str_arg(a, "category")?)?,
        _ => anyhow::bail!("Unknown tool"),
    }
    Ok(json!({"updated":true}))
}

fn tool_error(message: &str) -> Value {
    json!({"isError":true,"content":[{"type":"text","text":message}]})
}

fn error(id: &Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}

fn handle(store: &Store, line: &[u8], catalog: &[Value], initialized: &mut bool) -> Option<Value> {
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
    let result = match req["method"].as_str()? {
        "initialize" => {
            let Some(version) = params["protocolVersion"].as_str() else {
                return invalid();
            };
            *initialized = true;
            let version = if VERSIONS.contains(&version) {
                version
            } else {
                VERSIONS[0]
            };
            json!({"protocolVersion":version,"capabilities":{"tools":{}},
            "serverInfo":{"name":"horust-mcp","version":env!("CARGO_PKG_VERSION")}})
        }
        "ping" => json!({}),
        _ if !*initialized => return Some(error(id, -32002, "Initialize first")),

        "tools/call" => {
            let Some(name) = params["name"].as_str() else {
                return invalid();
            };
            let Some(tool) = catalog.iter().find(|tool| tool["name"] == name) else {
                return Some(error(id, -32602, "Unknown tool"));
            };
            let empty = json!({});
            let args = params.get("arguments").unwrap_or(&empty);
            if !valid(args, &tool["inputSchema"]) {
                tool_error("Invalid arguments. Check the tool input schema.")
            } else {
                match execute(store, name, args) {
                    Ok(data) => {
                        json!({"content":[{"type":"text","text":data.to_string()}],"isError":false,"structuredContent":data})
                    }
                    Err(_) => tool_error(
                        "Library operation failed. Check the ID, page number and library availability.",
                    ),
                }
            }
        }
        "tools/list" => json!({"tools":catalog}),
        _ => return Some(error(id, -32601, "Method not found")),
    };
    Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
}

fn main() -> anyhow::Result<()> {
    let read_only = match std::env::args_os().skip(1).collect::<Vec<_>>().as_slice() {
        [] => false,
        [arg] if arg == "--read-only" => true,
        _ => anyhow::bail!("Usage: horust-mcp [--read-only]"),
    };
    let store = Store::open(horust::home()?).map_err(|_| anyhow::anyhow!("Cannot open library"))?;
    let catalog = tools(read_only);
    let mut initialized = false;
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    let mut line = Vec::new();
    const MAX_LINE: u64 = 1024 * 1024;
    loop {
        line.clear();
        let count = input
            .by_ref()
            .take(MAX_LINE + 1)
            .read_until(b'\n', &mut line)?;
        if count == 0 {
            break;
        }
        let response = if count as u64 > MAX_LINE {
            if !line.ends_with(b"\n") {
                input.skip_until(b'\n')?;
            }
            Some(error(&Value::Null, -32600, "Request too large"))
        } else {
            handle(&store, &line, &catalog, &mut initialized)
        };
        if let Some(response) = response {
            writeln!(output, "{response}")?;
            output.flush()?;
        }
    }
    Ok(())
}
