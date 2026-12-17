use serde_json::{Value, json};

pub enum Error {
    Request(&'static str),
    Tool(&'static str),
}
use Error::{Request, Tool};

pub fn list() -> Vec<Value> {
    let pane = json!({
        "window":{"type":"integer", "minimum":0, "description":"Window index from list_tabs, defaults to the active or only window."},
        "tab":{"type":"integer", "minimum":0, "description":"Tab index from list_tabs, defaults to the active tab."},
        "pane":{"type":"string", "enum":["active","other"], "default":"active"}
    });
    let tool = |name: &str, description: &str, properties: &Value, required: &[&str]| json!({
        "name":name, "description":description,
        "annotations":{"readOnlyHint":true, "destructiveHint":false, "openWorldHint":false},
        "inputSchema":{"type":"object","properties":properties,"required":required,"additionalProperties":false}
    });
    vec![
        tool("list_tabs", "List open windows and tabs with zero-based indices, folders and both panes. Selections are omitted.", &json!({}), &[]),
        tool("get_current_folder", "Get the folder path and view kind of a pane. Virtual views may have no path.", &pane, &[]),
        tool("get_selection", "Get selected paths in one pane. Use list_tabs to choose another window or tab.", &pane, &[]),
        tool("search_index", "Find indexed names on this computer, without opening files. Results may be incomplete while indexing.", &json!({
            "query":{"type":"string","minLength":1,"maxLength":256, "description":"Part of a file or folder name, without wildcards or control characters."},
            "limit":{"type":"integer","minimum":1,"maximum":100,"default":25}
        }), &["query"]),
    ]
}

fn index(value: &Value) -> Result<usize, Error> {
    value.as_u64().and_then(|i| usize::try_from(i).ok()).ok_or(Tool("Expected a non-negative integer"))
}

pub fn call(params: &Value, ask: impl FnOnce(&str) -> Result<Value, &'static str>) -> Result<Value, Error> {
    let name = params["name"].as_str().ok_or(Request("Missing tool name"))?;
    let empty = json!({});
    let args = params.get("arguments").unwrap_or(&empty).as_object().ok_or(Request("Expected an object for arguments"))?;
    let allowed: &[&str] = match name {
        "list_tabs" => &[],
        "get_current_folder" | "get_selection" => &["window", "tab", "pane"],
        "search_index" => &["query", "limit"],
        _ => return Err(Request("Unknown tool")),
    };
    if args.keys().any(|key| !allowed.contains(&key.as_str())) {
        return Err(Tool("Unknown tool argument"));
    }
    if name == "search_index" {
        let q = args.get("query").and_then(Value::as_str).ok_or(Tool("Missing search query"))?;
        if q.trim().is_empty() || q.chars().count() > 256 || q.contains(['*', '?']) || q.contains(char::is_control) {
            return Err(Tool("Use 1 to 256 characters without wildcards or control characters"));
        }
        let limit = args.get("limit").map(index).transpose()?.unwrap_or(25);
        if !(1..=100).contains(&limit) {
            return Err(Tool("limit must be between 1 and 100"));
        }
        let data = ask(&format!("find {q}")).map_err(Tool)?;
        let paths = data["paths"].as_array().ok_or(Tool("The name index is unavailable. Check indexing in Settings."))?;
        return Ok(json!({"paths":&paths[..limit.min(paths.len())], "truncated":paths.len() > limit}));
    }
    let window = args.get("window").map(index).transpose()?;
    let tab = args.get("tab").map(index).transpose()?;
    let other = match args.get("pane").map(Value::as_str) {
        None | Some(Some("active")) => false,
        Some(Some("other")) => true,
        _ => return Err(Tool("pane must be active or other")),
    };
    let state = ask("state").map_err(Tool)?;
    let windows = state["windows"].as_array().ok_or(Tool("Invalid window state"))?;
    if name == "list_tabs" {
        let rows: Vec<_> = windows.iter().enumerate().map(|(i, w)| {
            let tabs: Vec<_> = w["tabs"].as_array().into_iter().flatten().enumerate().map(|(j, t)| {
                let mut row = json!({"tab":j, "path":t["path"], "kind":t["kind"]});
                if let Some(path) = t.get("other_path") {
                    row["other_path"] = path.clone();
                }
                row
            }).collect();
            json!({"window":i, "active":w["active"], "active_tab":w["active_tab"], "tabs":tabs})
        }).collect();
        return Ok(json!({"windows":rows}));
    }
    let i = window.or_else(|| windows.iter().position(|w| w["active"] == true))
        .or_else(|| (windows.len() == 1).then_some(0))
        .ok_or(Tool("No active window. See list_tabs and specify a window."))?;
    let w = windows.get(i).ok_or(Tool("Window not found. Refresh list_tabs."))?;
    let j = match tab {
        Some(j) => j,
        None => index(&w["active_tab"]).map_err(|_| Tool("No active tab"))?,
    };
    let t = w["tabs"].get(j).ok_or(Tool("Tab not found. Refresh list_tabs."))?;
    if other && t.get("other_path").is_none() {
        return Err(Tool("This tab has only one pane"));
    }
    let (path, kind, selection) = if other { ("other_path", "other_kind", "other_selection") } else { ("path", "kind", "selection") };
    let mut result = json!({"window":i,"tab":j,"pane":if other {"other"} else {"active"},"path":t[path],"kind":t[kind]});
    if name == "get_selection" {
        let paths = t[selection].as_array().ok_or(Tool("Selection unavailable"))?;
        result["selection"] = json!(paths);
        // Both apps cap the state snapshot at 10,000 paths per pane.
        result["possibly_truncated"] = json!(paths.len() >= 10_000);
    }
    Ok(result)
}
