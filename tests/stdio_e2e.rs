use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

fn send_json(stdin: &mut impl Write, msg: &Value) {
    let line = serde_json::to_string(msg).unwrap();
    writeln!(stdin, "{}", line).unwrap();
    stdin.flush().unwrap();
}

fn read_json(reader: &mut BufReader<impl std::io::Read>) -> Value {
    let mut line = String::new();
    let n = reader.read_line(&mut line).unwrap();
    assert!(n > 0, "unexpected EOF from poe2-mcp stdout");
    serde_json::from_str(line.trim()).expect("valid JSON-RPC response")
}

#[test]
fn stdio_mcp_roundtrip_initialize_list_and_call() {
    let bin = env!("CARGO_BIN_EXE_poe2-mcp");
    let mut child = Command::new(bin)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn poe2-mcp");

    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());

    // 1. Initialize
    send_json(
        &mut stdin,
        &json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": "e2e-test", "version": "1.0.0" }
            }
        }),
    );
    let init_resp = read_json(&mut stdout);
    assert_eq!(init_resp["id"], 1);
    assert_eq!(init_resp["result"]["serverInfo"]["name"], "poe2-mcp");

    // 2. Initialized notification
    send_json(
        &mut stdin,
        &json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized"
        }),
    );

    // 3. tools/list
    send_json(
        &mut stdin,
        &json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/list",
            "params": {}
        }),
    );
    let tools_resp = read_json(&mut stdout);
    assert_eq!(tools_resp["id"], 2);
    let tools = tools_resp["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 24);

    // 4. resources/list
    send_json(
        &mut stdin,
        &json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "resources/list",
            "params": {}
        }),
    );
    let res_resp = read_json(&mut stdout);
    assert_eq!(res_resp["id"], 3);
    assert_eq!(res_resp["result"]["resources"].as_array().unwrap().len(), 5);

    // 4b. resources/read MCP App UI resource
    send_json(
        &mut stdin,
        &json!({
            "jsonrpc": "2.0",
            "id": 30,
            "method": "resources/read",
            "params": { "uri": "ui://poe2/passive-tree.html" }
        }),
    );
    let ui_resp = read_json(&mut stdout);
    assert_eq!(ui_resp["id"], 30);
    let ui_content = &ui_resp["result"]["contents"][0];
    assert_eq!(ui_content["mimeType"], "text/html;profile=mcp-app");
    assert_eq!(
        ui_content["_meta"]["ui"]["csp"]["resourceDomains"][0],
        "https://cdn.poe2db.tw"
    );
    assert!(
        ui_content["text"]
            .as_str()
            .unwrap()
            .contains("<canvas id=\"tree-canvas\">")
    );

    // 5. prompts/list
    send_json(
        &mut stdin,
        &json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "prompts/list",
            "params": {}
        }),
    );
    let prompts_resp = read_json(&mut stdout);
    assert_eq!(prompts_resp["id"], 4);
    assert_eq!(
        prompts_resp["result"]["prompts"].as_array().unwrap().len(),
        4
    );

    // 6. tools/call parse_item
    send_json(
        &mut stdin,
        &json!({
            "jsonrpc": "2.0",
            "id": 5,
            "method": "tools/call",
            "params": {
                "name": "parse_item",
                "arguments": {
                    "text": "Item Class: Boots\nRarity: Rare\nWind Stride\n--------\nEvasion Rating: 240\n--------\n+75 to maximum Life\n25% increased Movement Speed\n"
                }
            }
        }),
    );
    let call_resp = read_json(&mut stdout);
    assert_eq!(call_resp["id"], 5);
    let text = call_resp["result"]["content"][0]["text"].as_str().unwrap();
    let parsed: Value = serde_json::from_str(text).unwrap();
    assert_eq!(parsed["defenses"]["evasion"], 240);
    assert_eq!(parsed["mod_summary"]["life"], 75);
    assert_eq!(parsed["mod_summary"]["movement_speed"], 25);

    drop(stdin);
    let status = child.wait().unwrap();
    assert!(status.success());
}
