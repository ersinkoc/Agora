//! ADR-0122 decision 5: a kind that takes MCP servers as flags (`[mcp] server_flag`, `server_url_flag`, Codex's `-c` overrides) gets
//! each shared server as TOML values that read back exactly, and the node's record of them reads back to the same servers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use agora_adapters::inject::{server_args, servers_from_json, shared_json, SharedServer};
use agora_adapters::{Manifest, ManifestError};

fn codex() -> Manifest {
    Manifest::parse(include_str!("../../../manifests/agents/codex.toml")).unwrap()
}

fn program(name: &str, args: &[&str], env: &[(&str, &str)]) -> SharedServer {
    SharedServer {
        name: name.into(),
        command: "/usr/bin/npx".into(),
        args: args.iter().map(|a| a.to_string()).collect(),
        env: env
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
        url: String::new(),
        headers: Vec::new(),
    }
}

fn url(name: &str, headers: &[(&str, &str)]) -> SharedServer {
    SharedServer {
        name: name.into(),
        command: String::new(),
        args: Vec::new(),
        env: Vec::new(),
        url: "https://mcp.example.com/mcp?a=1&b=\"2\"".into(),
        headers: headers
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
    }
}

/// The `-c key=value` pairs of a flag list, each value read as TOML (as Codex reads it).
fn overrides(args: &[String]) -> Vec<(String, toml::Value)> {
    args.chunks(2)
        .map(|pair| {
            assert_eq!(pair[0], "-c");
            let (key, value) = pair[1].split_once('=').unwrap();
            let doc: toml::Table = toml::from_str(&format!("v = {value}")).unwrap();
            (key.to_string(), doc["v"].clone())
        })
        .collect()
}

#[test]
fn the_shipped_codex_manifest_gives_each_server_as_overrides_that_read_back_exactly() {
    let m = codex();
    let spec = m.mcp.as_ref().unwrap();
    let tricky = "a \"quoted\" \\ back\\slash\nnew line\ttab é ✓ \u{7f}";
    let servers = [
        program("db", &["-y", tricky, ""], &[("MODE", tricky), ("X-Y", "1")]),
        program("bare", &[], &[]),
        url("web", &[("X-Team", tricky)]),
        url("nohead", &[]),
    ];
    let got = overrides(&server_args(spec, &servers).unwrap());
    let get = |k: &str| {
        got.iter()
            .find(|(key, _)| key == k)
            .map(|(_, v)| v.clone())
            .unwrap()
    };
    assert_eq!(get("mcp_servers.db.command").as_str(), Some("/usr/bin/npx"));
    let args_value = get("mcp_servers.db.args");
    let args: Vec<&str> = args_value
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert_eq!(args, ["-y", tricky, ""]);
    let env = get("mcp_servers.db.env");
    assert_eq!(env["MODE"].as_str(), Some(tricky));
    assert_eq!(env["X-Y"].as_str(), Some("1"));
    assert!(get("mcp_servers.bare.args").as_array().unwrap().is_empty());
    assert!(get("mcp_servers.bare.env").as_table().unwrap().is_empty());
    assert_eq!(
        get("mcp_servers.web.url").as_str(),
        Some("https://mcp.example.com/mcp?a=1&b=\"2\"")
    );
    assert_eq!(
        get("mcp_servers.web.http_headers")["X-Team"].as_str(),
        Some(tricky)
    );
    assert!(get("mcp_servers.nohead.http_headers")
        .as_table()
        .unwrap()
        .is_empty());
    // A URL server gets no program keys, a program no URL keys.
    assert!(got
        .iter()
        .all(|(k, _)| !k.starts_with("mcp_servers.web.command")));
    assert!(got
        .iter()
        .all(|(k, _)| !k.starts_with("mcp_servers.db.url")));
}

/// Never the node's own mesh server, never a name that is not a plain word (it becomes part of a config key); a kind without
/// `server_url_flag` is given no URL server.
#[test]
fn only_plainly_named_servers_and_only_the_kinds_it_takes() {
    let m = codex();
    let spec = m.mcp.as_ref().unwrap();
    let servers = [
        program("agora-mesh", &[], &[]),
        program("a.b", &[], &[]),
        program("A", &[], &[]),
        program("x\"y", &[], &[]),
        program("", &[], &[]),
        program("ok-1", &[], &[]),
    ];
    let keys: Vec<String> = overrides(&server_args(spec, &servers).unwrap())
        .into_iter()
        .map(|(k, _)| k)
        .collect();
    assert!(
        keys.iter().all(|k| k.starts_with("mcp_servers.ok-1.")),
        "{keys:?}"
    );
    let mut programs_only = spec.clone();
    programs_only.server_url_flag.clear();
    assert!(server_args(&programs_only, &[url("web", &[])])
        .unwrap()
        .is_empty());
}

#[test]
fn the_nodes_record_reads_back_to_the_same_servers() {
    let servers = vec![
        program("db", &["-y", "a b"], &[("MODE", "ro")]),
        url("web", &[("X-Team", "a")]),
    ];
    let back = servers_from_json(&shared_json(&servers));
    assert_eq!(back, servers);
    for not in [
        "",
        "{}",
        r#"{"mcpServers": {"x": {"command": "c", "args": ["a", 3]}}}"#,
        r#"{"mcpServers": {"x": {"args": []}}}"#,
        r#"{"mcpServers": {"x": {"command": "c", "args": [], "env": {"K": 1}}}}"#,
    ] {
        assert!(servers_from_json(not).is_empty(), "{not}");
    }
}

#[test]
fn per_server_flags_are_validated() {
    let head = |engine: u32, mcp: &str| {
        format!(
            "kind = \"k\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = {engine}\n[process]\nlaunch = [\"k\"]\n[mcp]\nmethod = \"cli_flag\"\nflag = [\"-c\", \"m={{socket_toml}}\"]\n{mcp}"
        )
    };
    let ok = "server_flag = [\"-c\", \"s.{server_name}.command={server_command_toml}\"]\nserver_url_flag = [\"-c\", \"s.{server_name}.url={server_url_toml}\"]\n";
    assert!(Manifest::parse(&head(11, ok)).is_ok());
    for (text, why) in [
        (head(10, ok), "engine below 11"),
        (
            head(
                11,
                &format!("{ok}shared_flag = [\"--f\", \"{{shared_config_file}}\"]\n"),
            ),
            "both ways",
        ),
        (
            head(11, &ok.replace("s.{server_name}.command", "s.x.command")),
            "server_flag names no server",
        ),
        (
            head(11, &ok.replace("s.{server_name}.url", "s.x.url")),
            "server_url_flag names no server",
        ),
        (
            head(
                11,
                "server_url_flag = [\"-c\", \"s.{server_name}.url={server_url_toml}\"]\n",
            ),
            "URL servers only",
        ),
    ] {
        assert!(
            matches!(Manifest::parse(&text), Err(ManifestError::Invalid { ref field }) if field == "mcp.server_flag"),
            "{why}"
        );
    }
}
