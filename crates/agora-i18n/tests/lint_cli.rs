// i18n-lint: ignore-file
#![allow(clippy::expect_used)] // expect is allowed in tests
use std::fs;
use std::process::Command;

fn lint(root: &std::path::Path) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_i18n-lint"))
        .arg(root)
        .output()
        .expect("run lint")
}

fn fixture(name: &str, rust: &str) -> std::path::PathBuf {
    let root = std::env::temp_dir().join(format!("agora-i18n-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("locales/en")).expect("mkdir");
    fs::create_dir_all(root.join("crates/x/src")).expect("mkdir");
    fs::write(root.join("locales/en/main.ftl"), "hello = Hi\n").expect("write");
    fs::write(root.join("crates/x/src/lib.rs"), rust).expect("write");
    root
}

#[test]
fn passes_when_keys_exist() {
    let root = fixture("ok", r#"const A: &str = key!("hello");"#);
    assert!(lint(&root).status.success());
}

#[test]
fn fails_on_missing_key() {
    let root = fixture("bad", r#"const A: &str = key!("missing-key");"#);
    let out = lint(&root);
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("missing-key"));
}

#[test]
fn scans_apps_and_tools_but_skips_build_outputs_and_non_rust_files() {
    let root = fixture("walk", r#"key!("hello");"#);
    for (path, key) in [
        ("apps/demo/src/app.rs", "app-missing"),
        ("tools/check.rs", "tool-missing"),
        ("tools/example.md", "doc-example"),
        ("apps/demo/node_modules/x/lib.rs", "dependency"),
        ("tools/.git/old.rs", "history"),
        ("crates/x/target/debug/generated.rs", "generated"),
    ] {
        let file = root.join(path);
        fs::create_dir_all(file.parent().expect("fixture parent")).expect("mkdir");
        fs::write(file, format!("key!(\"{key}\");")).expect("write fixture");
    }
    let out = lint(&root);
    fs::remove_dir_all(&root).expect("remove fixture");
    assert_eq!(out.status.code(), Some(1));
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(err.lines().count(), 2, "{err}");
    for key in ["app-missing", "tool-missing"] {
        assert!(err.contains(key), "{err}");
    }
}

#[test]
fn a_translation_gap_warns_without_failing_the_command() {
    let root = fixture("warning", r#"key!("hello");"#);
    fs::create_dir_all(root.join("locales/tr")).expect("mkdir");
    let out = lint(&root);
    fs::remove_dir_all(&root).expect("remove fixture");
    assert!(out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("warning") && err.contains("hello"), "{err}");
}

#[test]
fn extra_arguments_are_usage_errors() {
    let out = Command::new(env!("CARGO_BIN_EXE_i18n-lint"))
        .args(["one", "two"])
        .output()
        .expect("run lint");
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("usage"));
}
