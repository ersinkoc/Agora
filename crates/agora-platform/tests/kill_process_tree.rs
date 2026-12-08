//! A child's tree ends with it (t-4569). The node bounds every git it runs
//! (`git::bounded`): at the deadline, git's own children (`git-remote-https`, a credential helper, `sh`, `ssh`) must end too, or they keep
//! running, and keep the pipes the node reads open, after the node gave up. Unix ends the child's process group (`own_process_group`);
//! Windows ends the job assigned by `spawn_bounded_child` before the child can run.

#![allow(clippy::unwrap_used, clippy::expect_used)]

#[cfg(windows)]
#[test]
fn killing_a_child_ends_the_process_it_started() {
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};
    // `cmd` starts `ping` as its own child and waits for it: a stand-in for git waiting on its remote helper.
    let mut cmd = Command::new("cmd");
    cmd.args(["/d", "/c", "ping -n 60 127.0.0.1 >NUL"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let (mut child, tree) = agora_platform::spawn_bounded_child(&mut cmd).unwrap();
    let began = Instant::now();
    let started = loop {
        // Not the console host a console-less `cmd` gets, which ends with it anyway: the `ping` it runs.
        let ping = agora_platform::process_children(child.id())
            .unwrap()
            .into_iter()
            .find(|pid| {
                agora_platform::process_identity(*pid)
                    .is_ok_and(|p| p.name.to_ascii_lowercase().starts_with("ping"))
            });
        if let Some(pid) = ping {
            break pid;
        }
        assert!(
            began.elapsed() < Duration::from_secs(20),
            "cmd never started ping"
        );
        std::thread::sleep(Duration::from_millis(20));
    };
    let born = agora_platform::process_start_time(started).expect("ping runs");
    // The deadline has expired. Use the same cleanup as the node's bounded Git call.
    agora_platform::kill_process_tree(&mut child);
    tree.end();
    // Ended means gone, or its id now held by a younger process.
    let ended = || agora_platform::process_start_time(started) != Some(born);
    let gone_by = Instant::now() + Duration::from_secs(5);
    while !ended() && Instant::now() < gone_by {
        std::thread::sleep(Duration::from_millis(20));
    }
    let left = !ended();
    if left {
        let _ = agora_platform::terminate_process(started);
    }
    assert!(!left, "the process the child started outlived its tree");
    assert!(child.try_wait().unwrap().is_some(), "the child is reaped");
}
