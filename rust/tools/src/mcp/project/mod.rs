mod snapshot;
use crate::{
    Value, json,
    protocol::{Fields, encode},
    runner::drive,
};
use snapshot::Snapshot;
use std::{
    io::{self, BufRead, Write},
    path::{Path, PathBuf},
};
const TOOLS: &str = include_str!("../../../resources/project.json");
const LIMIT: usize = 1 << 20;

fn quoted(s: &str) -> String {
    let mut out = String::new();
    for c in crate::docs::quote(s).replace("\\/", "/").chars() {
        if c.is_ascii() && c != '\x7f' {
            out.push(c)
        } else {
            for n in c.encode_utf16(&mut [0; 2]) {
                out.push_str(&format!("\\u{n:04x}"));
            }
        }
    }
    out
}
fn matches(value: &Value, spec: &Value) -> bool {
    match spec.string("type") {
        Some("string") => matches!(value, Value::String(_)),
        Some("number") => matches!(value, Value::Int(_) | Value::Double(_)),
        Some("integer") => matches!(value, Value::Int(_)),
        Some("boolean") => matches!(value, Value::Bool(_)),
        Some("array") => matches!(value, Value::List(_)),
        Some("object") => matches!(value, Value::Record(_)),
        _ => false,
    }
}

fn validate(tools: &Value, name: &str, args: &Value) -> Result<(), String> {
    let spec = tools
        .as_list()
        .unwrap()
        .iter()
        .find(|v| v.string("name") == Some(name))
        .map(|v| v.field("inputSchema"));
    let (Some(spec), Some(fields)) = (spec, args.as_record()) else {
        return Err("unknown tool or missing arguments".into());
    };
    if spec
        .field("required")
        .as_list()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .any(|key| !args.contains(key))
    {
        return Err("unknown tool or missing arguments".into());
    }
    for (key, value) in fields.iter() {
        let prop = spec.field("properties").field(key);
        if !matches(value, prop) {
            return Err(format!("unknown option or invalid type for {key}"));
        }
        if let Some(list) = value.as_list() {
            if list.iter().any(|item| !matches(item, prop.field("items"))) {
                return Err(format!("invalid list for {key}"));
            }
            if matches!(&**key, "screens" | "cases")
                && (list.is_empty()
                    || list
                        .iter()
                        .filter_map(Value::as_str)
                        .any(|s| s.trim().is_empty() || s.contains(',')))
            {
                return Err("expected a nonempty list without commas".into());
            }
        }
    }
    Ok(())
}

pub struct Project {
    root: PathBuf,
    prelude: Option<String>,
    tools: Value,
}
impl Project {
    pub fn open(root: &Path, prelude: Option<String>) -> Result<Self, String> {
        let root = root
            .canonicalize()
            .map_err(|_| "choose a project directory")?;
        if !root.is_dir()
            || root.parent().is_none()
            || std::env::home_dir()
                .and_then(|p| p.canonicalize().ok())
                .as_ref()
                == Some(&root)
        {
            return Err("choose a project directory".into());
        }
        Ok(Self {
            root,
            prelude,
            tools: json::parse(TOOLS).unwrap(),
        })
    }
    fn invoke(&self, name: &str, args: &Value) -> Result<(String, bool), String> {
        validate(&self.tools, name, args)?;
        let temp = Snapshot::load(&self.root)?;
        let folder = temp.folder();
        let mut words = vec![];
        if let Some(prelude) = &self.prelude {
            words.extend([
                "--prelude".into(),
                temp.page(prelude)?.to_string_lossy().into_owned(),
            ])
        }
        let output = if name == "loom_drive" {
            let page = temp.page(args.string("screen").unwrap())?;
            words.push(page.to_string_lossy().into_owned());
            if args.field("motion").is_truthy()
                || args.field("strip").is_truthy()
                || args.contains("interrupt")
            {
                return Err("motion sampling requires a rendering host".into());
            }
            for key in [
                "case", "size", "focus", "platform", "scale", "tokens", "state", "data", "strings",
                "steps",
            ] {
                if !args.contains(key) {
                    continue;
                }
                let value = args.field(key);
                let word = value
                    .as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| encode(value));
                if word.starts_with("--") {
                    return Err(format!("invalid value for {key}"));
                }
                words.extend([format!("--{key}"), word])
            }
            for key in ["night", "day", "rtl", "frames", "reducedMotion"] {
                if args.field(key).is_truthy() {
                    words.push(if key == "reducedMotion" {
                        "--reduced-motion".into()
                    } else {
                        format!("--{key}")
                    })
                }
            }
            drive::command(&words)
        } else {
            words.push(folder.to_string_lossy().into_owned());
            if let Some(screens) = args.field("screens").as_list() {
                let names = screens
                    .iter()
                    .filter_map(Value::as_str)
                    .map(|name| {
                        let file = temp.page(name)?;
                        Ok::<_, String>(
                            file.strip_prefix(&folder)
                                .unwrap()
                                .to_string_lossy()
                                .replace(std::path::MAIN_SEPARATOR, "/"),
                        )
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                words.push(format!("--list={}", names.join(",")))
            } else {
                words.push("--all".into())
            }
            if let Some(cases) = args.field("cases").as_list() {
                words.push(format!(
                    "--cases={}",
                    cases
                        .iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join(",")
                ))
            }
            if args.field("openOnly").is_truthy() {
                words.push("--open-only".into())
            }
            for key in ["jobs", "duration"] {
                if let Some(n) = args.integer(key) {
                    words.extend([format!("--{key}"), n.to_string()])
                }
            }
            drive::survey(&words)
        };
        let (mut text, error) = match output {
            Ok(s) => (s, false),
            Err(e) => (e, true),
        };
        text.push('\n');
        let mut cleaned = String::from_utf8_lossy(&text.as_bytes()[..text.len().min(65536)])
            .replace(
                &format!("{}{}", folder.display(), std::path::MAIN_SEPARATOR),
                "",
            );
        if text.len() > 65536 {
            cleaned.push_str("\nTruncated to 64 KiB. Narrow the request.")
        }
        Ok((cleaned, error))
    }
    fn reply(&self, request: &Value) -> Option<String> {
        let Some(method) = request
            .string("method")
            .filter(|_| request.string("jsonrpc") == Some("2.0"))
        else {
            return Some(error("null", -32600, "Invalid Request"));
        };
        if !request.contains("id") {
            return None;
        }
        let id = match request.field("id") {
            Value::Int(n) => n.to_string(),
            Value::String(s) => quoted(s),
            _ => return Some(error("null", -32600, "Invalid request id")),
        };
        let params = request.field("params");
        if request.contains("params") && params.as_record().is_none() {
            return Some(error(&id, -32602, "Invalid params"));
        }
        let result = match method {
            "initialize" => {
                let version = match params.string("protocolVersion") {
                    Some(v @ ("2024-11-05" | "2025-03-26" | "2025-06-18" | "2025-11-25")) => v,
                    _ => "2025-11-25",
                };
                format!(
                    r#"{{"protocolVersion": "{version}", "capabilities": {{"tools": {{}}}}, "serverInfo": {{"name": "loom-drive", "version": "1.0"}}}}"#
                )
            }
            "ping" => "{}".into(),
            "tools/list" => format!(r#"{{"tools": {}}}"#, TOOLS.trim()),
            "tools/call" => {
                let empty = Value::Record(crate::Record::empty());
                let args = if params.contains("arguments") {
                    params.field("arguments")
                } else {
                    &empty
                };
                let (text, failed) = self
                    .invoke(params.string("name").unwrap_or(""), args)
                    .unwrap_or_else(|e| (e, true));
                format!(
                    r#"{{"content": [{{"type": "text", "text": {}}}], "isError": {failed}}}"#,
                    quoted(&text)
                )
            }
            _ => return Some(error(&id, -32601, "Method not found")),
        };
        Some(format!(
            r#"{{"jsonrpc": "2.0", "id": {id}, "result": {result}}}"#
        ))
    }
    pub fn serve(&self, input: impl BufRead, output: impl Write) -> io::Result<()> {
        super::frames(input, output, LIMIT - 1, true, |line| {
            match json::read(line, 65536, 64, true) {
                Some(v) => self.reply(&v),
                None => Some(error("null", -32700, "Parse error")),
            }
        })
    }
}
fn error(id: &str, code: i32, message: &str) -> String {
    format!(
        r#"{{"jsonrpc": "2.0", "id": {id}, "error": {{"code": {code}, "message": "{message}"}}}}"#
    )
}
