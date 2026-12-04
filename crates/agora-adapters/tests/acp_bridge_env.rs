//! M8.4: the node gives an adapter agent its shared skills folder as a variable in the bridge's environment (`OPENCODE_CONFIG_DIR`);
//! `agora acp-bridge` starts the agent with its own environment, so the agent below it sees the variable as the node set it. The
//! bridge starts no other process. One test in its own binary: it sets a variable of its own process.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::Read;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// The node's input to the bridge: nothing until the agent has written its file, then the end (which ends the bridge).
struct UntilWritten(PathBuf, Instant);

impl Read for UntilWritten {
    fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
        while std::fs::metadata(&self.0).map_or(true, |m| m.len() == 0) && Instant::now() < self.1 {
            std::thread::sleep(Duration::from_millis(20));
        }
        Ok(0)
    }
}

#[test]
fn the_agent_below_the_bridge_sees_the_skills_variable_the_node_set() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("acp-bridge-env-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let out = dir.join("seen");
    // As the node's adapter environment would hold it (`adapter_config` adds it to the bridge's variables).
    std::env::set_var("OPENCODE_CONFIG_DIR", "/data/skills/agent-1");
    let agent = vec![
        "/bin/sh".to_string(),
        "-c".to_string(),
        format!(
            "printf '%s' \"${{OPENCODE_CONFIG_DIR-unset}}\" > {:?}; sleep 5",
            out.to_str().unwrap()
        ),
    ];
    let mut sink = Vec::new();
    let _ = agora_adapters::acp::run(
        &agent,
        std::io::BufReader::new(UntilWritten(
            out.clone(),
            Instant::now() + Duration::from_secs(15),
        )),
        &mut sink,
    );
    assert_eq!(
        std::fs::read_to_string(&out).unwrap(),
        "/data/skills/agent-1"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
