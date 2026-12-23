//! F518610: on Windows `agora service` reads the folder Agora's login task starts, as Linux reads its unit and macOS its job file
//! (t-13285). The Task Scheduler here is a fake (`AGORA_SCHTASKS`, taken by debug builds): it answers with a made-up task of Agora's
//! that starts another folder, and refuses every change. The person's own scheduler and tasks are never reached.
#![cfg(windows)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::Command;

/// The marker Agora writes into its tasks (`winservice::TASK_MARKER`), as Task Scheduler gives it back.
const MARKER: &str =
    "Login service (ADR-0062 item 6): written and removed by its own service command; edits are not kept.";

struct Scratch {
    base: PathBuf,
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

impl Scratch {
    /// Two Agora folders, `one` (the folder the task starts) and `two`, and a fake scheduler whose only task starts `one`.
    fn new(name: &str) -> Scratch {
        let base = std::env::temp_dir().join(format!("{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        for d in ["one", "two", "fake"] {
            std::fs::create_dir_all(base.join(d)).unwrap();
        }
        for d in ["one", "two"] {
            std::fs::write(
                base.join(d).join("machine.toml"),
                "roles = [\"node\"]\nui = \"none\"\n",
            )
            .unwrap();
        }
        let s = Scratch { base };
        // As Task Scheduler gives a task back: indented anew, the values escaped.
        std::fs::write(
            s.base.join("fake").join("agora-node.xml"),
            format!(
                "<?xml version=\"1.0\" encoding=\"UTF-16\"?>\r\n<Task version=\"1.2\" \
                 xmlns=\"http://schemas.microsoft.com/windows/2004/02/mit/task\">\r\n  <RegistrationInfo>\r\n    \
                 <Source>{MARKER}</Source>\r\n  </RegistrationInfo>\r\n  <Settings>\r\n    <Enabled>true</Enabled>\r\n  \
                 </Settings>\r\n  <Actions Context=\"Author\">\r\n    <Exec>\r\n      <Command>C:\\Windows\\System32\\conhost.exe</Command>\r\n      \
                 <WorkingDirectory>{}</WorkingDirectory>\r\n    </Exec>\r\n  </Actions>\r\n</Task>\r\n",
                s.one().display()
            ),
        )
        .unwrap();
        // The task list names the one task; its task file is the made-up one; every other call (a change) fails. Each call is logged.
        std::fs::write(
            s.scheduler(),
            "@echo off\r\n\
             echo %*>>\"%~dp0schtasks.log\"\r\n\
             if /i \"%~1\"==\"/query\" if /i \"%~2\"==\"/fo\" (\r\n\
               echo \"\\agora-node\",\"N/A\",\"Ready\"\r\n\
               exit /b 0\r\n\
             )\r\n\
             if /i \"%~1\"==\"/query\" if /i \"%~2\"==\"/tn\" if /i \"%~3\"==\"agora-node\" if /i \"%~4\"==\"/xml\" (\r\n\
               type \"%~dp0agora-node.xml\"\r\n\
               exit /b 0\r\n\
             )\r\n\
             exit /b 1\r\n",
        )
        .unwrap();
        s
    }

    fn one(&self) -> PathBuf {
        self.base.join("one")
    }

    fn two(&self) -> PathBuf {
        self.base.join("two")
    }

    fn scheduler(&self) -> PathBuf {
        self.base.join("fake").join("schtasks.cmd")
    }

    fn run(&self, home: &Path, args: &[&str]) -> (i32, String) {
        let out = Command::new(env!("CARGO_BIN_EXE_agora"))
            .args(args)
            .env("AGORA_HOME", home)
            .env("AGORA_LANG", "en")
            .env("AGORA_SCHTASKS", self.scheduler())
            .output()
            .unwrap();
        (
            out.status.code().unwrap_or(-1),
            format!(
                "{}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            ),
        )
    }

    /// Every call the fake scheduler was asked, one a line.
    fn calls(&self) -> String {
        std::fs::read_to_string(self.base.join("fake").join("schtasks.log")).unwrap_or_default()
    }
}

/// F518610: run for another folder than the one Agora's login task starts, `status` names that folder and `install` changes nothing;
/// the scheduler is only asked, never told to change a task.
#[test]
fn a_login_task_of_another_folder_is_named_and_not_taken_over() {
    let s = Scratch::new("agsvc-win-other");
    let named = |out: &str| {
        out.contains(&format!("starts the Agora in {}", s.one().display()))
            && out.contains("not the one in")
            && out.contains(&s.two().display().to_string())
    };
    let (code, out) = s.run(&s.one(), &["service", "status"]);
    assert_eq!(code, 0, "{out}");
    assert!(!out.contains("not the one in"), "{out}");
    let (code, out) = s.run(&s.two(), &["service", "status"]);
    assert_eq!(code, 0, "{out}");
    assert!(named(&out), "{out}");
    let (code, out) = s.run(&s.two(), &["service", "install"]);
    assert_eq!(code, 1, "{out}");
    assert!(named(&out) && out.contains("Nothing was changed"), "{out}");
    for call in s.calls().lines() {
        assert!(
            call.trim_start().to_ascii_lowercase().starts_with("/query"),
            "the scheduler was asked to change a task: {call}\n{}",
            s.calls()
        );
    }
    assert!(!s.calls().is_empty(), "the fake scheduler was never asked");
}

/// F519301: `status` and `doctor` say whether this machine's Agora comes back at login: yes for the folder the task starts, not for
/// another one, and how to set it up where there is no task. They only ask the scheduler.
#[test]
fn status_and_doctor_say_whether_agora_starts_at_login() {
    let s = Scratch::new("agsvc-win-login");
    let status = |home: &Path| s.run(home, &["status"]).1;
    let doctor = |home: &Path| s.run(home, &["doctor"]).1;

    let out = status(&s.one());
    assert!(!out.contains("agora service install"), "{out}");
    let out = doctor(&s.one());
    assert!(out.contains("[ok] Agora starts by itself"), "{out}");

    let out = status(&s.two());
    assert!(
        out.contains("not the one in") && !out.contains("Nothing was changed"),
        "{out}"
    );
    let out = doctor(&s.two());
    assert!(out.contains("[note] Agora's own login services"), "{out}");

    // No task at all: the list is another program's only.
    std::fs::write(
        s.scheduler(),
        "@echo off\r\n\
         echo %*>>\"%~dp0schtasks.log\"\r\n\
         if /i \"%~1\"==\"/query\" if /i \"%~2\"==\"/fo\" (\r\n\
           echo \"\\another-task\",\"N/A\",\"Ready\"\r\n\
           exit /b 0\r\n\
         )\r\n\
         exit /b 1\r\n",
    )
    .unwrap();
    for out in [status(&s.one()), doctor(&s.one())] {
        assert!(
            out.contains("No login service of Agora's own")
                && out.contains("`agora service install`"),
            "{out}"
        );
    }
    for call in s.calls().lines() {
        assert!(
            call.trim_start().to_ascii_lowercase().starts_with("/query"),
            "the scheduler was asked to change a task: {call}"
        );
    }
}
