use super::*;
use std::io::Cursor;

fn state() -> Value {
    json!({"windows":[
        {"active":false,"active_tab":0,"tabs":[{"kind":"home","path":null,"selection":[]}]},
        {"active":true,"active_tab":1,"tabs":[
            {"kind":"folder","path":"/a","selection":[]},
            {"kind":"folder","path":"/b","selection":["/b/report.txt"],
             "other_kind":"folder","other_path":"/two","other_selection":["/two/資料\n2"]}
        ]}
    ]})
}

fn call(name: &str, args: Value, ask: impl FnOnce(&str) -> Result<Value, &'static str>) -> Value {
    let mut session = Session { initialized: true };
    session.reply(json!({"jsonrpc":"2.0","id":"a","method":"tools/call","params":{"name":name,"arguments":args}}), ask).unwrap()
}

#[test]
fn active_pane_and_explicit_targets() {
    let result = call("get_current_folder", json!({}), |s| { assert_eq!(s, "state"); Ok(state()) });
    assert_eq!(result["result"]["structuredContent"]["path"], "/b");
    assert!(!result.to_string().contains("report.txt"));
    let other = call("get_selection", json!({"pane":"other"}), |_| Ok(state()));
    assert_eq!(other["result"]["structuredContent"]["selection"], json!(["/two/資料\n2"]));
    assert_eq!(other["result"]["structuredContent"]["kind"], "folder");
    let explicit = call("get_current_folder", json!({"window":1,"tab":0}), |_| Ok(state()));
    assert_eq!(explicit["result"]["structuredContent"]["path"], "/a");
    let home = call("get_current_folder", json!({"window":0}), |_| Ok(state()));
    assert_eq!(home["result"]["structuredContent"]["kind"], "home");
    assert_eq!(home["result"]["structuredContent"]["path"], Value::Null);
    let tabs = call("list_tabs", json!({}), |_| Ok(state()));
    assert!(!tabs.to_string().contains("selection"));
    assert_eq!(tabs["result"]["structuredContent"]["windows"][1]["tabs"][1]["other_path"], "/two");
}

#[test]
fn no_stale_selection_or_guessing_between_windows() {
    let mut snapshot = state();
    snapshot["windows"][1]["active"] = json!(false);
    for args in [json!({}), json!({"window":8}), json!({"tab":5,"window":1}), json!({"window":0,"pane":"other"})] {
        assert_eq!(call("get_selection", args, |_| Ok(snapshot.clone()))["result"]["isError"], true);
    }
    snapshot["windows"].as_array_mut().unwrap().remove(0);
    assert_eq!(call("get_selection", json!({}), |_| Ok(snapshot))["result"]["structuredContent"]["selection"], json!(["/b/report.txt"]));
    let unavailable = call("get_selection", json!({}), |_| Err("Off"));
    assert_eq!(unavailable["result"]["isError"], true);
    assert!(!unavailable.to_string().contains("report.txt"));
}

#[test]
fn only_known_read_only_calls_reach_the_app() {
    for (name, args) in [
        ("delete", json!({})), ("get_selection", json!({"path":"/"})), ("list_tabs", json!({"window":0})),
        ("get_current_folder", json!({"pane":"left"})), ("get_selection", json!({"tab":-1})),
        ("search_index", json!({"query":"  "})), ("search_index", json!({"query":"x\nstate"})),
        ("search_index", json!({"query":"*"})), ("search_index", json!({"query":"x".repeat(257)})),
        ("search_index", json!({"query":"a","limit":0})), ("search_index", json!({"query":"a","limit":101})),
    ] {
        let reply = call(name, args, |_| panic!("unexpected app request"));
        if name == "delete" {
            assert_eq!(reply["error"]["code"], -32602);
        } else {
            assert_eq!(reply["result"]["isError"], true);
        }
    }
}

#[test]
fn search_limits_and_index_errors() {
    let result = call("search_index", json!({"query":"東京","limit":1}), |q| {
        assert_eq!(q, "find 東京");
        Ok(json!({"paths":["/東京 1","/東京 2"]}))
    });
    let content = &result["result"]["structuredContent"];
    assert_eq!(*content, json!({"paths":["/東京 1"],"truncated":true}));
    let text: Value = serde_json::from_str(result["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(&text, content);
    assert_eq!(call("search_index", json!({"query":"abc"}), |_| Err("index off"))["result"]["isError"], true);
}

#[test]
fn legacy_stdio_and_recovery_after_invalid_input() {
    let mut input = vec![b'x'; MAX_LINE as usize + 8];
    input.extend_from_slice(br#"
{
{"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test","version":"1"}}}
{"jsonrpc":"2.0","method":"notifications/initialized"}
{"jsonrpc":"2.0","id":"list","method":"tools/list"}
{"jsonrpc":"2.0","id":3,"method":"ping"}
{"jsonrpc":"2.0","id":4,"method":"unknown"}
"#);
    let mut out = Vec::new();
    serve(Cursor::new(input), &mut out).unwrap();
    let replies: Vec<Value> = String::from_utf8(out).unwrap().lines().map(|s| serde_json::from_str(s).unwrap()).collect();
    assert_eq!(replies.len(), 6);
    assert_eq!(replies[0]["error"]["code"], -32600);
    assert_eq!(replies[1]["error"]["code"], -32700);
    assert_eq!(replies[2]["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(replies[3]["id"], "list");
    let tools = replies[3]["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 4);
    assert!(tools.iter().all(|t| t["annotations"]["readOnlyHint"] == true));
    assert_eq!(replies[4]["result"], json!({}));
    assert_eq!(replies[5]["error"]["code"], -32601);
}

#[test]
fn discovery_and_calls_with_per_request_metadata() {
    let mut req = json!({"jsonrpc":"2.0","id":1,"method":"server/discover","params":{"_meta":{
        "io.modelcontextprotocol/protocolVersion":CURRENT,"io.modelcontextprotocol/clientCapabilities":{}
    }}});
    let reply = |r| Session::default().reply(r, |_| Ok(state())).unwrap();
    assert_eq!(reply(req.clone())["result"]["supportedVersions"], json!([CURRENT]));
    req["method"] = json!("tools/list");
    let list = reply(req.clone());
    assert_eq!(list["result"]["ttlMs"], 0);
    assert_eq!(list["result"]["cacheScope"], "private");
    req["method"] = json!("tools/call");
    req["params"]["name"] = json!("get_current_folder");
    assert_eq!(reply(req.clone())["result"]["resultType"], "complete");
    req["params"]["_meta"][VERSION_KEY] = json!("unknown");
    assert_eq!(reply(req)["error"]["code"], -32022);
}
