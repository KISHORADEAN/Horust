use anyhow::{Context, bail, ensure};
use horust::Store;
use horust::automation::{PermissionLevel, storage};
use horust::mcp::Server;
use serde_json::{Value, json};
use std::io::{self, BufRead, IsTerminal, Read, Write};

fn request_error(message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":Value::Null,"error":{"code":-32600,"message":message}})
}

fn run_stdio(permission: PermissionLevel) -> anyhow::Result<()> {
    let store = Store::open(horust::home()?).map_err(|_| anyhow::anyhow!("Cannot open library"))?;
    let mut server =
        Server::new(store, permission).map_err(|_| anyhow::anyhow!("Cannot open library"))?;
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
            Some(request_error("Request too large"))
        } else {
            server.handle_line(&line)
        };
        if let Some(response) = response {
            writeln!(output, "{response}")?;
            output.flush()?;
        }
    }
    Ok(())
}

fn admin(approve: bool, id: &str) -> anyhow::Result<()> {
    ensure!(
        io::stdin().is_terminal(),
        "--approve and --deny require an interactive terminal"
    );
    let id: u64 = id.parse().context("Invalid approval ID")?;
    ensure!(id > 0, "Invalid approval ID");
    let store = Store::open(horust::home()?).map_err(|_| anyhow::anyhow!("Cannot open library"))?;
    let approval = storage::decide_approval(&store, id, approve)?;
    let workflow = if approval.tool == "execute_workflow" {
        approval
            .arguments
            .get("workflow_id")
            .and_then(Value::as_u64)
            .and_then(|workflow_id| storage::get_workflow(&store, workflow_id).ok())
    } else {
        None
    };
    println!(
        "Approval {} is now {}.\n{}",
        approval.id,
        approval.status.as_str(),
        approval.operation_text(workflow.as_ref())
    );
    Ok(())
}

const USAGE: &str =
    "Usage: horust-mcp [--read-only | --approval-required | --approve <id> | --deny <id>]";

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [arg] if arg == "--version" || arg == "-V" => {
            println!("horust-mcp {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        [arg] if arg == "--help" || arg == "-h" => {
            println!(
                "{USAGE}\nRun the local MCP server over stdio. Use --approve or --deny in an interactive terminal."
            );
            Ok(())
        }
        [] => run_stdio(PermissionLevel::ControlledWrite),
        [arg] if arg == "--read-only" => run_stdio(PermissionLevel::ReadOnly),
        [arg] if arg == "--approval-required" => run_stdio(PermissionLevel::ApprovalRequired),
        [flag, id] if flag == "--approve" => admin(true, id),
        [flag, id] if flag == "--deny" => admin(false, id),
        _ => bail!("{USAGE}"),
    }
}
