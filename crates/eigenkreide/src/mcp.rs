// SPDX-License-Identifier: MPL-2.0
//! `eigenkreide mcp`: a server for the Model Context Protocol on standard input and output.
//! It sends each tool call to a running program through a socket that only the same user can open.

use crate::{bench::Bench, places::Places};
use serde_json::{Value, json};
use std::{
    fs,
    io::{self, BufRead, BufReader, Write},
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

const VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
const INSTRUCTIONS: &str = "Controls a running EigenKreide window, which the user also sees and uses. EigenKleid runs \
    MATLAB-compatible code. Commands and their output appear in the pane \"Commands\" of the user. After a plot command, \
    use screenshot with the number of the figure to see it.";

/// The names of the sockets end with this when they take tool calls, or only signals.
pub const TOOLS: &str = "sock";
pub const SIGNALS: &str = "window";
/// The arguments of a signal, which no tool call has.
pub const SIGNAL: &str = "signal";

/// Sends "show" or "quit" to the window of a process.
pub fn signal(folder: &Path, pid: u32, name: &str) -> io::Result<()> {
    let connect = |kind| UnixStream::connect(folder.join(format!("{pid}.{kind}")));
    let mut stream = connect(TOOLS).or_else(|_| connect(SIGNALS))?;
    stream.set_read_timeout(Some(Duration::from_secs(2)))?;
    writeln!(stream, "{}", json!({"tool": name, "arguments": SIGNAL}))?;
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line)?;
    if line.is_empty() { Err(io::ErrorKind::ConnectionAborted.into()) } else { Ok(()) }
}
/// Another process with a window.
#[derive(Clone, Debug, PartialEq)]
pub struct Peer {
    pub pid: u32,
    name: String,
    folder: String,
    temporary: bool,
}

impl Peer {
    pub fn text(&self) -> String {
        if self.temporary { format!("{} ({})", self.name, self.folder) } else { self.name.clone() }
    }
}

/// The file beside the socket with the name of the workbench.
pub fn name_file(folder: &Path, pid: u32) -> PathBuf {
    folder.join(format!("{pid}.name"))
}
/// The other processes that listen, by name.
pub fn peers(folder: &Path) -> Vec<Peer> {
    let alive =
        |pid: u32| [TOOLS, SIGNALS].iter().any(|k| UnixStream::connect(folder.join(format!("{pid}.{k}"))).is_ok());
    let look = |pid: u32| {
        let v: Value = serde_json::from_slice(&fs::read(name_file(folder, pid)).ok()?).ok()?;
        let text = |k: &str| v[k].as_str().map(str::to_owned);
        Some(Peer { pid, name: text("name")?, folder: text("folder")?, temporary: v["temporary"] == true })
    };
    let mut all: Vec<Peer> = others(folder).into_iter().filter(|p| alive(*p)).filter_map(look).collect();
    all.sort_by(|a, b| (&a.name, a.pid).cmp(&(&b.name, b.pid)));
    all
}
/// The other processes with a window.
pub fn others(folder: &Path) -> Vec<u32> {
    let files = fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path());
    let sockets = files.filter(|p| p.extension().is_some_and(|x| x == TOOLS || x == SIGNALS));
    let numbers = sockets.filter_map(|p| p.file_stem()?.to_str()?.parse().ok());
    numbers.filter(|p| *p != std::process::id()).collect()
}

fn tools() -> Value {
    let tool = |name: &str, text: &str, properties: Value, required: &[&str], read: bool| {
        json!({
            "name": name,
            "description": text,
            "inputSchema": {"type": "object", "properties": properties, "required": required},
            "annotations": {"readOnlyHint": read, "openWorldHint": false},
        })
    };
    let timeout = json!({"type": "number", "description": "Seconds to wait for the end, 30 if absent, at most 600."});
    json!([
        tool(
            "evaluate",
            "Runs code in the interpreter and gives its output. When the time is over, the code continues \
            to run; use wait or interrupt then.",
            json!({"code": {"type": "string"}, "timeout": timeout}),
            &["code"],
            false
        ),
        tool(
            "wait",
            "Waits for the end of the running command and gives its output from now on.",
            json!({"timeout": timeout}),
            &[],
            true
        ),
        tool(
            "answer",
            "Gives a line to a program that waits for input, for example in input, menu or keyboard. Then waits like \
            evaluate.",
            json!({"line": {"type": "string"},
                "end": {"type": "boolean", "description": "True ends the input, without a line."},
                "timeout": timeout}),
            &[],
            false
        ),
        tool(
            "interrupt",
            "Stops the running command at the next possible point. A second call also stops its cleanup task.",
            json!({}),
            &[],
            false
        ),
        tool("status", "Tells whether a command runs, and lists the variables and the figures.", json!({}), &[], true),
        tool(
            "read_variable",
            "Gives elements of a variable in column order.",
            json!({"name": {"type": "string"},
                "first": {"type": "integer", "minimum": 1, "description": "The first element, 1 if absent."},
                "count": {"type": "integer", "minimum": 1, "description": "100 if absent, at most 10000."}}),
            &["name"],
            true
        ),
        tool(
            "read_output",
            "Gives the last lines of the pane \"Commands\" (the prompt), also those of the user.",
            json!({"lines": {"type": "integer", "minimum": 1, "description": "50 if absent."}}),
            &[],
            true
        ),
        tool(
            "screenshot",
            "Gives a picture of a figure, or of the whole window.",
            json!({"figure": {"type": "integer", "description": "The number of the figure; the window if absent."}}),
            &[],
            true
        ),
    ])
}

/// Reads requests until the end of the input. Each tool call has its own thread, so that interrupt always works.
pub fn serve(target: Option<&str>) -> io::Result<()> {
    let places = Places::of_user().ok_or_else(|| io::Error::other("no home folder"))?;
    let out = Arc::new(Mutex::new(io::stdout()));
    let mut calls = Vec::new();
    for line in io::stdin().lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let Ok(request) = serde_json::from_str::<Value>(&line) else {
            send(&out, &json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": "Parse error"}}));
            continue;
        };
        let Some(id) = request.get("id").filter(|id| !id.is_null()).cloned() else { continue };
        let Some(method) = request["method"].as_str() else { continue };
        if method == "tools/call" {
            let (out, places, params) = (out.clone(), places.clone(), request["params"].clone());
            let target = target.map(str::to_owned);
            calls.push(std::thread::spawn(move || {
                let result = call(&places, target.as_deref(), &params).unwrap_or_else(|e| failure(&e.to_string()));
                send(&out, &json!({"jsonrpc": "2.0", "id": id, "result": result}));
            }));
            calls.retain(|c| !c.is_finished());
            continue;
        }
        send(&out, &answer(&id, method, &request["params"]));
    }
    calls.into_iter().for_each(|c| drop(c.join()));
    Ok(())
}

fn send(out: &Mutex<io::Stdout>, message: &Value) {
    let mut out = out.lock().unwrap();
    let _ = writeln!(out, "{message}").and_then(|()| out.flush());
}

fn answer(id: &Value, method: &str, params: &Value) -> Value {
    let result = match method {
        "initialize" => {
            let asked = params["protocolVersion"].as_str().unwrap_or("");
            json!({
                "protocolVersion": VERSIONS.iter().find(|v| **v == asked).unwrap_or(&VERSIONS[0]),
                "capabilities": {"tools": {}},
                "serverInfo": {"name": "eigenkreide", "version": env!("CARGO_PKG_VERSION")},
                "instructions": INSTRUCTIONS,
            })
        }
        "ping" => json!({}),
        "tools/list" => json!({"tools": tools()}),
        _ => {
            let error = json!({"code": -32601, "message": format!("Method not found: {method}")});
            return json!({"jsonrpc": "2.0", "id": id, "error": error});
        }
    };
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

pub fn text(s: &str) -> Value {
    json!({"content": [{"type": "text", "text": s}]})
}
pub fn failure(s: &str) -> Value {
    json!({"content": [{"type": "text", "text": s}], "isError": true})
}

/// The process with this workbench, or with this number.
fn process(places: &Places, target: &str) -> io::Result<u32> {
    let bench = Bench::parse(places, target).map_err(io::Error::other)?;
    let number = target.parse().ok().filter(|_| !bench.exists());
    let message = || io::Error::other(format!("The workbench {target} is not open; ask the user to open it"));
    number.or_else(|| bench.owner()).ok_or_else(message)
}

fn call(places: &Places, target: Option<&str>, params: &Value) -> io::Result<Value> {
    let mut stream = connect(&places.program(), target.map(|t| process(places, t)).transpose()?)?;
    let request = json!({"tool": params["name"], "arguments": params["arguments"]});
    writeln!(stream, "{request}")?;
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line)?;
    if line.is_empty() {
        return Err(io::Error::other("EigenKreide was closed"));
    }
    Ok(serde_json::from_str(&line)?)
}

/// The program that started last, or the one with the given process number.
fn connect(folder: &Path, pid: Option<u32>) -> io::Result<UnixStream> {
    let mut found = Vec::new();
    for e in fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = e.path();
        let named = pid.is_none_or(|p| path.file_stem().is_some_and(|s| s == p.to_string().as_str()));
        if path.extension().is_some_and(|x| x == TOOLS) && named {
            found.push((e.metadata().and_then(|m| m.modified()).ok(), path));
        }
    }
    found.sort();
    for (_, path) in found.into_iter().rev() {
        match UnixStream::connect(&path) {
            Ok(s) => return Ok(s),
            // Nobody listens, so the program ended without a cleanup.
            Err(e) if e.kind() == io::ErrorKind::ConnectionRefused => drop(fs::remove_file(path)),
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::other("EigenKreide does not run, or MCP is off; ask the user to start it"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_of_the_server() {
        let a = answer(&json!(1), "initialize", &json!({"protocolVersion": "2025-06-18"}));
        assert_eq!((&a["id"], &a["result"]["protocolVersion"]), (&json!(1), &json!("2025-06-18")));
        let a = answer(&json!("x"), "initialize", &json!({"protocolVersion": "1999-01-01"}));
        assert_eq!(a["result"]["protocolVersion"], VERSIONS[0]);
        assert_eq!(answer(&json!(2), "tools/list", &json!(null))["result"]["tools"].as_array().unwrap().len(), 8);
        assert_eq!(answer(&json!(3), "nothing", &json!(null))["error"]["code"], -32601);
    }
}
