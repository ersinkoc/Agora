#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used)]

use std::fs;
use std::os::unix::fs::DirBuilderExt;
use std::path::Path;
use std::process::Command;

use agora_node::release::{MANIFEST_FILE, MANIFEST_NAMESPACE};
use agora_node::root_step::install_state::{InstallState, StateError};
use agora_node::root_step::signed_release::verify_staged;
use agora_node::root_step::transaction::{
    apply_release, record_restart, Outcome, TransactionError,
};
use agora_platform::RootUpdateFiles;

const TARGET: &str = "x86_64-unknown-linux-gnu";
const ASSET: &str = "agora-x86_64-unknown-linux-gnu";

fn ssh_keygen(command: &mut Command) {
    let result = command.output().unwrap();
    assert!(
        result.status.success(),
        "fixture ssh-keygen failed: {}",
        String::from_utf8_lossy(&result.stderr)
    );
}

fn bundle(dir: &Path, signer: &Path, version: &str, program: &[u8]) {
    let digest = ring::digest::digest(&ring::digest::SHA256, program);
    let sha256: String = digest.as_ref().iter().map(|b| format!("{b:02x}")).collect();
    let manifest = format!(
        "{{\"format\":1,\"version\":\"{version}\",\"channel\":\"stable\",\"published_ms\":1,\"targets\":[{{\"target\":\"{TARGET}\",\"file\":\"{ASSET}\",\"size\":{},\"sha256\":\"{sha256}\"}}]}}\n",
        program.len(),
    );
    fs::write(dir.join(ASSET), program).unwrap();
    fs::write(
        dir.join(format!("{ASSET}.sha256")),
        format!("{sha256}  {ASSET}\n"),
    )
    .unwrap();
    fs::write(dir.join(MANIFEST_FILE), manifest).unwrap();
    for (name, namespace) in [(ASSET, "file"), (MANIFEST_FILE, MANIFEST_NAMESPACE)] {
        ssh_keygen(
            Command::new("/usr/bin/ssh-keygen")
                .args(["-Y", "sign", "-f"])
                .arg(signer)
                .args(["-n", namespace])
                .arg(dir.join(name)),
        );
    }
}

fn give_to_submitter(inbox: &Path) {
    let changed = Command::new("/usr/bin/chown")
        .args(["-R", "--", "65534:65534"])
        .arg(inbox)
        .status()
        .unwrap();
    assert!(changed.success());
}

#[test]
#[ignore = "requires root in an isolated container and a private AGORA_ROOT_UPDATE_TEST_DIR"]
fn signed_downgrade_is_refused_and_a_verified_install_can_resume_without_the_inbox() {
    let dir = std::path::PathBuf::from(std::env::var_os("AGORA_ROOT_UPDATE_TEST_DIR").unwrap());
    let staging = dir.join(".root-update");
    let inbox = dir.join("inbox");
    for folder in [&staging, &inbox] {
        fs::DirBuilder::new().mode(0o700).create(folder).unwrap();
    }
    let fixture_signer = dir.join("fixture-key");
    ssh_keygen(
        Command::new("/usr/bin/ssh-keygen")
            .args(["-q", "-t", "ed25519", "-N", "", "-f"])
            .arg(&fixture_signer),
    );
    let pin = dir.join("release-key.pub");
    let public = fs::read_to_string(dir.join("fixture-key.pub")).unwrap();
    fs::write(&pin, format!("agora-release {public}")).unwrap();

    let current = b"current signed fixture";
    bundle(&staging, &fixture_signer, "0.3.78", current);
    let installed = verify_staged(&staging, &pin, TARGET, "stable").unwrap();
    let record = staging.join("install-state.json");
    let before = serde_json::to_vec(&InstallState::from_installed(&installed)).unwrap();
    fs::write(&record, &before).unwrap();
    let destination = dir.join("agora");
    fs::write(&destination, current).unwrap();

    bundle(&inbox, &fixture_signer, "0.3.77", b"older signed fixture");
    assert_eq!(
        verify_staged(&inbox, &pin, TARGET, "stable")
            .unwrap()
            .version(),
        "0.3.77"
    );
    give_to_submitter(&inbox);
    let files = RootUpdateFiles::open(&destination, &inbox, 65534).unwrap();
    assert!(matches!(
        apply_release(&files, &pin, TARGET, "stable"),
        Err(TransactionError::State(StateError::Downgrade))
    ));
    assert_eq!(fs::read(&destination).unwrap(), current);
    assert_eq!(fs::read(&record).unwrap(), before);
    drop(files);

    let version = "0.3.79".to_owned();
    let next = b"newer signed fixture";
    for name in [ASSET, MANIFEST_FILE] {
        fs::remove_file(inbox.join(format!("{name}.sig"))).unwrap();
    }
    bundle(&inbox, &fixture_signer, &version, next);
    give_to_submitter(&inbox);
    let files = RootUpdateFiles::open(&destination, &inbox, 65534).unwrap();
    assert_eq!(
        apply_release(&files, &pin, TARGET, "stable").unwrap(),
        Outcome::NeedsRestart {
            version: version.clone()
        }
    );
    assert_eq!(fs::read(&destination).unwrap(), next);
    drop(files);

    fs::remove_file(inbox.join(ASSET)).unwrap();
    let files = RootUpdateFiles::open(&destination, &inbox, 65534).unwrap();
    assert_eq!(
        apply_release(&files, &pin, TARGET, "stable").unwrap(),
        Outcome::NeedsRestart { version }
    );
    record_restart(&files).unwrap();
    assert!(matches!(
        apply_release(&files, &pin, TARGET, "stable"),
        Err(TransactionError::Submission)
    ));
}
