//! A stand-in for a release's program on Windows, which starts no shell script: it does what the `#!/bin/sh` script at its own end says.
//! It knows only the lines the scripts of these tests hold, and ends with 97 at any other.
use std::{env, fs, process::exit, thread::sleep, time::Duration};

fn main() {
    let me = env::current_exe().unwrap();
    let all = fs::read(&me).unwrap();
    let head = b"#!/bin/"
        .iter()
        .chain(b"sh\n")
        .copied()
        .collect::<Vec<u8>>();
    let at = all.windows(head.len()).rposition(|w| w == head).unwrap();
    let script = String::from_utf8(all[at + head.len()..].to_vec()).unwrap();
    let var = |n: &str| env::var(n).unwrap_or_default();
    let mut version = String::new();
    for line in script.split(" && ").flat_map(str::lines).map(str::trim) {
        if let Some(code) = line.strip_prefix("exit ") {
            exit(code.parse().unwrap());
        } else if let Some(s) = line.strip_prefix("exec sleep ") {
            sleep(Duration::from_secs(s.parse().unwrap()));
        } else if line == r#". "$(dirname "$0")/../lib/ver.sh""# {
            let lib = me
                .parent()
                .unwrap()
                .parent()
                .unwrap()
                .join("lib")
                .join("ver.sh");
            version = fs::read_to_string(lib)
                .unwrap()
                .trim()
                .trim_start_matches("V=")
                .into();
        } else if line == r#"mkdir -p "$HOME/.fake-agent/tmp""# {
            fs::create_dir_all(format!("{}/.fake-agent/tmp", var("HOME"))).unwrap();
        } else if line == r#"echo s > "$HOME/.fake-agent/tmp/lock""# {
            fs::write(format!("{}/.fake-agent/tmp/lock", var("HOME")), "s\n").unwrap();
        } else if line == r#"[ "$1" = --version ] || exec sleep 30"# {
            if env::args().nth(1).as_deref() != Some("--version") {
                sleep(Duration::from_secs(30));
            }
        } else if line == "echo c > ./cwd-note" {
            fs::write("cwd-note", "c\n").unwrap();
        } else if let Some(path) = line.strip_prefix("only-path ") {
            // What the `if [ "$PATH" = ... ]` script of the scrubbed-environment test asks, in this system's names.
            let leaked = ["CARGO_HOME", "USERNAME", "LOCALAPPDATA"]
                .iter()
                .any(|n| env::var_os(n).is_some());
            println!(
                "{} {}",
                if var("PATH") == path && !leaked {
                    "fake-agent 1"
                } else {
                    "leaked"
                },
                var("PATH")
            );
        } else if let Some(said) = line.strip_prefix("echo ") {
            println!(
                "{}",
                said.trim_matches('"')
                    .replace("$V", &version)
                    .replace("$PATH", &var("PATH"))
            );
        } else if !line.is_empty() {
            eprintln!("not known here: {line}");
            exit(97);
        }
    }
}
