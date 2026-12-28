//! Lines from a test binary used as a child: with one test thread, libtest leaves `test NAME ... ` before the child's first print.

/// A helper's own marker, either on its own line or after libtest's unfinished test-name prefix. Unrelated output is not a marker.
pub(crate) fn after_prefix<'a>(line: &'a str, prefix: &str) -> Option<&'a str> {
    line.strip_prefix(prefix).or_else(|| {
        let (name, output) = line.strip_prefix("test ")?.split_once(" ... ")?;
        if name.is_empty() || name.chars().any(char::is_whitespace) {
            return None;
        }
        output.strip_prefix(prefix)
    })
}

#[test]
fn markers_survive_serial_and_parallel_libtest_output_without_accepting_other_noise() {
    for line in ["dir /tmp/child\n", "test flow::child ... dir /tmp/child\n"] {
        assert_eq!(after_prefix(line, "dir "), Some("/tmp/child\n"));
    }
    assert_eq!(after_prefix("child 42\r\n", "child "), Some("42\r\n"));
    assert_eq!(
        after_prefix("dir test payload ... unchanged", "dir "),
        Some("test payload ... unchanged")
    );
    for noise in [
        "running 1 test",
        "test flow::child ... ok",
        "noise dir /tmp/child",
        "test  ... dir /tmp/child",
    ] {
        assert_eq!(after_prefix(noise, "dir "), None, "{noise:?}");
    }
}
