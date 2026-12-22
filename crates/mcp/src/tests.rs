use super::{CATALOG, Frame, INFO, INVENTORY, LibraryTools, Manager, Server, Tools, image};
use serde_json::{Value, json};
use tempfile::TempDir;

fn library(dir: &TempDir, allow_write: bool, allow_capture: bool) -> LibraryTools {
    LibraryTools {
        allow_input: false,
        machine: None,
        library: Some(dir.path().join("inventory.json")),
        allow_write,
        allow_capture,
    }
}

fn request(method: &str, params: Value) -> Value {
    json!({"jsonrpc":"2.0","id":1,"method":method,"params":params})
}

fn call(server: &mut Server<LibraryTools>, name: &str, arguments: Value) -> Value {
    server.handle(request("tools/call", json!({"name":name, "arguments":arguments}))).unwrap()
}

fn data(reply: &Value) -> Value {
    assert!(reply.get("error").is_none() && reply["result"]["isError"] != true, "{reply}");
    serde_json::from_str(reply["result"]["content"][0]["text"].as_str().unwrap()).unwrap()
}

#[test]
fn bounded_stdio_rejects_batches_and_recovers_to_serve_the_next_request() {
    let dir = tempfile::tempdir().unwrap();
    let write = request("tools/call", json!({"name":"create_machine","arguments":{"name":"No"}}));
    let mut bad_id = write.clone();
    bad_id["id"] = Value::Null;
    let input = [
        request("initialize", json!({"protocolVersion":"2025-06-18"})).to_string(),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}).to_string(),
        "x".repeat(INFO.max_line + 1),
        format!(" [{write}]"),
        bad_id.to_string(),
        request("tools/call", json!({"name":"list_machines"})).to_string(),
    ]
    .join("\n");
    let mut out = Vec::new();
    library(&dir, true, false).run(input.as_bytes(), &mut out).unwrap();
    let replies: Vec<Value> =
        std::str::from_utf8(&out).unwrap().lines().map(|line| serde_json::from_str(line).unwrap()).collect();
    assert_eq!(replies.len(), 5);
    assert_eq!(replies[0]["result"]["serverInfo"]["name"], "boxcraft");
    assert!(replies[0]["result"]["capabilities"]["resources"].is_object());
    assert!(replies[1..4].iter().all(|v| v["error"]["code"] == -32600));
    assert_eq!(data(&replies[4]), json!({"machines":[]}));
    assert_eq!(dir.path().read_dir().unwrap().count(), 0);
}

#[test]
fn grants_are_independent_and_checked_again_at_execution() {
    let dir = tempfile::tempdir().unwrap();
    for write in [true, false] {
        for capture in [true, false] {
            let mut server = Server::new(INFO, library(&dir, write, capture));
            let list = server.handle(request("tools/list", json!({}))).unwrap();
            let tools = list["result"]["tools"].as_array().unwrap();
            assert_eq!(tools.iter().any(|t| t["name"] == "screenshot"), capture);
            assert_eq!(tools.iter().any(|t| t["name"] == "create_machine"), write);
            assert!(tools.iter().all(|t| t["inputSchema"]["additionalProperties"] == false));
            if !capture {
                assert_eq!(call(&mut server, "screenshot", json!({"id":"x"}))["error"]["code"], -32602);
                assert!(server.tools().execute("screenshot", &json!({})).unwrap_err().to_string().contains("disabled"));
            }
            if !write {
                assert!(tools.iter().all(|t| t["annotations"]["readOnlyHint"] == true));
                let args = json!({"name":"Unexpected"});
                assert_eq!(call(&mut server, "create_machine", args.clone())["error"]["code"], -32602);
                assert!(server.tools().execute("create_machine", &args).unwrap_err().to_string().contains("read-only"));
            }
        }
    }
    assert_eq!(dir.path().read_dir().unwrap().count(), 0);
}

#[test]
fn one_library_is_shared_with_the_engine_and_read_resources_refresh() {
    let dir = tempfile::tempdir().unwrap();
    let mut reader = Server::new(INFO, library(&dir, false, false));
    let mut writer = Server::new(INFO, library(&dir, true, false));
    assert_eq!(data(&call(&mut reader, "list_machines", json!({}))), json!({"machines":[]}));
    let config = json!({"name":"Debian", "cpus":2, "firmware":"bios", "architecture":"x86_64"});
    let vm = data(&call(&mut writer, "create_machine", config.clone()));
    let id = vm["id"].clone();
    assert_eq!(vm["config"]["cpus"], 2);
    assert_eq!(vm["config"]["network"], "disconnected");
    assert!(vm["disk"].is_null());
    assert_eq!(Manager::open(reader.tools().library.clone()).unwrap().machines().len(), 1);
    assert_eq!(call(&mut writer, "create_machine", config)["result"]["isError"], true);
    assert_eq!(data(&call(&mut reader, "get_machine", json!({"id":id}))), vm);
    assert_eq!(data(&call(&mut reader, "list_snapshots", json!({"id":id})))["snapshots"], json!([]));
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    assert_eq!(data(&call(&mut reader, "machine_status", json!({"id":id})))["state"], "off");
    for (uri, name) in [(INVENTORY, "list_machines"), (CATALOG, "installer_catalog")] {
        let resource = reader.handle(request("resources/read", json!({"uri":uri}))).unwrap();
        let text = resource["result"]["contents"][0]["text"].as_str().unwrap();
        assert_eq!(serde_json::from_str::<Value>(text).unwrap(), data(&call(&mut reader, name, json!({}))));
    }
    assert!(reader.tools().read_resource("file:///tmp/example").is_none());
    assert_eq!(call(&mut reader, "get_machine", json!({"id":"../../x"}))["result"]["isError"], true);
}

#[test]
fn write_mode_refuses_paths_credentials_devices_and_unconfirmed_destructive_actions() {
    let dir = tempfile::tempdir().unwrap();
    let mut server = Server::new(INFO, library(&dir, true, true));
    let id = "3e0302aa-3f33-43ef-be53-e981347bc942";
    for (name, args) in [
        ("create_machine", json!({"name":"unsafe","password":"unused"})),
        ("create_machine", json!({"name":"unsafe","network":"nat"})),
        ("allocate_disk", json!({"id":id,"path":"/tmp/test"})),
        ("start_machine", json!({"id":id,"installer":"some.iso"})),
        ("start_machine", json!({"id":id,"usb":["1:2"]})),
        ("screenshot", json!({"id":id,"file":"output.png"})),
        ("power", json!({"id":id,"action":"reset","confirm":"true"})),
    ] {
        assert_eq!(call(&mut server, name, args)["error"]["code"], -32602);
    }
    for (name, action) in [("power", "off"), ("power", "reset"), ("snapshot", "delete"), ("snapshot", "restore")] {
        let mut args = json!({"id":id,"action":action});
        if name == "snapshot" {
            args["name"] = json!("original");
        }
        let result = call(&mut server, name, args);
        assert_eq!(result["result"]["isError"], true);
        assert!(result["result"]["content"][0]["text"].as_str().unwrap().contains("confirm"));
    }
    assert_eq!(dir.path().read_dir().unwrap().count(), 0);
}

#[test]
fn screenshot_is_a_png_content_block_and_has_no_output_path() {
    assert!(image(Frame::default()).is_err());
    let frame = Frame { width: 2, height: 1, pixels: vec![255, 0, 0, 255, 0, 0, 255, 255] };
    let reply = image(frame).unwrap();
    let block = &reply["content"][0];
    assert_eq!(block["type"], "image");
    assert_eq!(block["mimeType"], "image/png");
    assert!(block["data"].as_str().unwrap().starts_with("iVBORw0KGgo"));
}

#[test]
fn single_machine_scope_filters_inventory_resources_and_every_access_path() {
    let dir = tempfile::tempdir().unwrap();
    let mut tools = library(&dir, true, true);
    let create = |name| {
        let result = tools.execute("create_machine", &json!({"name":name})).unwrap();
        let vm: Value = serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
        vm["id"].as_str().unwrap().to_string()
    };
    let selected = create("Visible");
    let other = create("Private");
    tools.machine = Some(selected.parse().unwrap());
    let mut server = Server::new(INFO, tools);
    let list = data(&call(&mut server, "list_machines", json!({})));
    assert_eq!(list["machines"].as_array().unwrap().len(), 1);
    assert_eq!(list["machines"][0]["id"], selected);
    let resource = server.handle(request("resources/read", json!({"uri":INVENTORY}))).unwrap();
    assert!(!resource.to_string().contains("Private"));
    assert!(resource.to_string().contains("Visible"));
    let advertised = server.handle(request("tools/list", json!({}))).unwrap();
    assert!(!advertised.to_string().contains("create_machine"));
    assert_eq!(data(&call(&mut server, "get_machine", json!({"id":selected})))["config"]["name"], "Visible");
    assert!(server.tools().execute("create_machine", &json!({"name":"Another"})).is_err());
    for name in [
        "get_machine",
        "machine_status",
        "machine_activity",
        "list_snapshots",
        "screenshot",
        "allocate_disk",
        "start_machine",
        "power",
        "snapshot",
    ] {
        let error = server.tools().execute(name, &json!({"id":other,"action":"pause"})).unwrap_err();
        assert!(error.to_string().contains("scope"), "{name} returned {error}");
    }
}

#[test]
fn input_requires_a_single_machine_and_a_separate_grant() {
    let dir = tempfile::tempdir().unwrap();
    let id = boxcraft_engine::MachineId::new_v4();
    let denied = json!({"id":id,"key":"enter"});
    for write in [true, false] {
        for capture in [true, false] {
            for input in [true, false] {
                let mut adapter = library(&dir, write, capture);
                adapter.allow_input = input;
                assert!(adapter.execute("send_key", &denied).unwrap_err().to_string().contains("disabled"));
                adapter.machine = Some(id);
                let mut server = Server::new(INFO, adapter);
                let list = server.handle(request("tools/list", json!({}))).unwrap();
                let tools = list["result"]["tools"].as_array().unwrap();
                let send = tools.iter().find(|t| t["name"] == "send_key");
                assert_eq!(send.is_some(), input);
                if let Some(definition) = send {
                    assert_eq!(definition["annotations"]["destructiveHint"], true);
                    let arbitrary = call(&mut server, "send_key", json!({"id":id,"key":"type secret"}));
                    assert_eq!(arbitrary["error"]["code"], -32602);
                    let other = boxcraft_engine::MachineId::new_v4();
                    let wrong = call(&mut server, "send_key", json!({"id":other,"key":"enter"}));
                    assert!(wrong.to_string().contains("scope"));
                    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
                    assert!(
                        call(&mut server, "send_key", json!({"id":id,"key":"ctrl-alt-del"}))
                            .to_string()
                            .contains("confirm")
                    );
                } else {
                    assert!(server.tools().execute("send_key", &denied).unwrap_err().to_string().contains("disabled"));
                }
                // Typing and clicking are offered and refused together with the named keys.
                for (name, args) in
                    [("type_text", json!({"id":id,"text":"ls"})), ("click", json!({"id":id,"x":1,"y":1}))]
                {
                    assert_eq!(tools.iter().any(|t| t["name"] == name), input, "{name}");
                    let refused = server.tools().execute(name, &args).unwrap_err().to_string();
                    assert_eq!(refused.contains("disabled"), !input, "{name}: {refused}");
                }
            }
        }
    }
}
