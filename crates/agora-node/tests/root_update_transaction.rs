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
    apply_release, apply_submitted, record_restart, repair_baseline, seed_baseline, verify_only,
    Outcome, Preview, TransactionError,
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

#[test]
#[ignore = "requires root in an isolated container and a private AGORA_ROOT_UPDATE_TEST_DIR"]
fn setup_seeds_only_the_installed_release_and_preview_preserves_the_pending_stage() {
    let root = std::path::PathBuf::from(std::env::var_os("AGORA_ROOT_UPDATE_TEST_DIR").unwrap());
    let dir = root.join("setup-preview");
    fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
    let signer = dir.join("fixture-key");
    ssh_keygen(
        Command::new("/usr/bin/ssh-keygen")
            .args(["-q", "-t", "ed25519", "-N", "", "-f"])
            .arg(&signer),
    );
    let pin = dir.join("release-key.pub");
    let public = fs::read_to_string(dir.join("fixture-key.pub")).unwrap();
    fs::write(&pin, format!("agora-release {public}")).unwrap();
    let baseline = dir.join("baseline");
    fs::DirBuilder::new().mode(0o700).create(&baseline).unwrap();
    let current = b"current setup fixture";
    bundle(&baseline, &signer, "0.3.78", current);
    give_to_submitter(&baseline);

    let destination = dir.join("agora");
    let inbox = dir.join("requests/inbox");
    fs::write(&destination, b"unrelated installed bytes").unwrap();
    agora_platform::prepare_root_update(&destination, &inbox, 65534).unwrap();
    let files = RootUpdateFiles::open(&destination, &inbox, 65534).unwrap();
    assert!(matches!(
        seed_baseline(&files, &baseline, &pin, TARGET, "stable"),
        Err(TransactionError::State(StateError::UnexpectedProgram))
    ));
    let state_path = files.staging().join("install-state.json");
    assert!(!state_path.exists());
    fs::write(&destination, current).unwrap();
    seed_baseline(&files, &baseline, &pin, TARGET, "stable").unwrap();
    let original_state = fs::read(&state_path).unwrap();
    let shared_stage_binary = files.staging().join(ASSET);
    assert_eq!(fs::read(&shared_stage_binary).unwrap(), current);

    bundle(&inbox, &signer, "0.3.79", b"newer setup fixture");
    give_to_submitter(&inbox);
    assert!(matches!(
        apply_submitted(&files, &pin, TARGET, "stable"),
        Err(TransactionError::NoSubmission)
    ));
    let scratch = files.staging().join("preview");
    fs::DirBuilder::new().mode(0o700).create(&scratch).unwrap();
    assert_eq!(
        verify_only(&files, &scratch, &pin, TARGET, "stable").unwrap(),
        Preview::WouldInstall {
            version: "0.3.79".into()
        }
    );
    assert_eq!(fs::read(&state_path).unwrap(), original_state);
    assert_eq!(fs::read(&shared_stage_binary).unwrap(), current);
    assert_eq!(fs::read(&destination).unwrap(), current);

    fs::create_dir(inbox.join("ready")).unwrap();
    give_to_submitter(&inbox);
    assert!(matches!(
        apply_submitted(&files, &pin, TARGET, "stable"),
        Err(TransactionError::MarkerBlocked)
    ));
    assert_eq!(fs::read(&state_path).unwrap(), original_state);
    fs::remove_dir(inbox.join("ready")).unwrap();
    fs::write(inbox.join("ready"), []).unwrap();
    give_to_submitter(&inbox);
    assert_eq!(
        apply_submitted(&files, &pin, TARGET, "stable").unwrap(),
        Outcome::NeedsRestart {
            version: "0.3.79".into()
        }
    );
    assert!(!inbox.join("ready").exists());
    assert!(!inbox.join("processing").exists());
    let pending = fs::read(&state_path).unwrap();
    assert_eq!(
        verify_only(&files, &scratch, &pin, TARGET, "stable").unwrap(),
        Preview::WouldRestart {
            version: "0.3.79".into()
        }
    );
    assert_eq!(fs::read(&state_path).unwrap(), pending);
    assert_eq!(fs::read(&destination).unwrap(), b"newer setup fixture");
    assert_eq!(
        apply_submitted(&files, &pin, TARGET, "stable").unwrap(),
        Outcome::NeedsRestart {
            version: "0.3.79".into()
        }
    );

    assert!(matches!(
        repair_baseline(&files, &inbox, &scratch, &pin, TARGET, "stable"),
        Err(TransactionError::State(StateError::InProgress))
    ));
    assert_eq!(fs::read(&state_path).unwrap(), pending);
    record_restart(&files).unwrap();
    let completed = fs::read(&state_path).unwrap();

    fs::write(&destination, current).unwrap();
    assert!(matches!(
        repair_baseline(&files, &baseline, &scratch, &pin, TARGET, "stable"),
        Err(TransactionError::State(StateError::Downgrade))
    ));
    let manual = dir.join("manual");
    fs::DirBuilder::new().mode(0o700).create(&manual).unwrap();
    let manual_program = b"manually installed signed fixture";
    bundle(&manual, &signer, "0.3.80", manual_program);
    assert!(matches!(
        repair_baseline(&files, &manual, &scratch, &pin, TARGET, "stable"),
        Err(TransactionError::State(StateError::UnexpectedProgram))
    ));
    fs::write(&destination, manual_program).unwrap();
    let signature = manual.join(format!("{MANIFEST_FILE}.sig"));
    let held = manual.join("held-signature");
    fs::rename(&signature, &held).unwrap();
    assert!(matches!(
        repair_baseline(&files, &manual, &scratch, &pin, TARGET, "stable"),
        Err(TransactionError::Submission)
    ));
    assert_eq!(fs::read(&state_path).unwrap(), completed);
    fs::rename(held, signature).unwrap();
    assert_eq!(
        repair_baseline(&files, &manual, &scratch, &pin, TARGET, "stable").unwrap(),
        "0.3.80"
    );
    let repaired: serde_json::Value =
        serde_json::from_slice(&fs::read(&state_path).unwrap()).unwrap();
    assert_eq!(repaired["installed"]["version"], "0.3.80");
    assert_eq!(fs::read(&destination).unwrap(), manual_program);

    let next = dir.join("next");
    fs::DirBuilder::new().mode(0o700).create(&next).unwrap();
    let next_program = b"next verified fixture";
    bundle(&next, &signer, "0.3.81", next_program);
    for entry in fs::read_dir(&next).unwrap() {
        let entry = entry.unwrap();
        fs::write(
            inbox.join(entry.file_name()),
            fs::read(entry.path()).unwrap(),
        )
        .unwrap();
    }
    fs::write(inbox.join("ready"), []).unwrap();
    give_to_submitter(&inbox);
    assert_eq!(
        apply_submitted(&files, &pin, TARGET, "stable").unwrap(),
        Outcome::NeedsRestart {
            version: "0.3.81".into()
        }
    );
    let pending = fs::read(&state_path).unwrap();
    let staged_manifest = files.staging().join(MANIFEST_FILE);
    let pending_manifest = fs::read(&staged_manifest).unwrap();
    fs::write(&destination, current).unwrap();
    assert!(matches!(
        repair_baseline(&files, &baseline, &scratch, &pin, TARGET, "stable"),
        Err(TransactionError::State(StateError::Downgrade))
    ));
    assert_eq!(fs::read(&state_path).unwrap(), pending);
    assert_eq!(fs::read(&staged_manifest).unwrap(), pending_manifest);
    assert!(!shared_stage_binary.exists());

    let recovery = dir.join("recovery");
    fs::DirBuilder::new().mode(0o700).create(&recovery).unwrap();
    let recovery_program = b"newer manually installed fixture";
    bundle(&recovery, &signer, "0.3.82", recovery_program);
    fs::write(&destination, recovery_program).unwrap();
    assert_eq!(
        repair_baseline(&files, &recovery, &scratch, &pin, TARGET, "stable").unwrap(),
        "0.3.82"
    );
    let repaired: serde_json::Value =
        serde_json::from_slice(&fs::read(&state_path).unwrap()).unwrap();
    assert_eq!(repaired["installed"]["version"], "0.3.82");
    assert!(repaired["pending"].is_null());
    assert_eq!(fs::read(&destination).unwrap(), recovery_program);
}
