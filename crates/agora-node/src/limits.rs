//! What each trusted device may sign on this node (ADR-0049). A device the node's `policy` file names with
//! `device.<id>.projects = a, b` can sign grants and approvals only for those projects; a device it does not name is limited by
//! nothing, as before. The hub cannot change the file, so a compromised hub can neither promote a member's device nor sign for it.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

type Resolver = Box<dyn Fn(&str) -> Option<String> + Send + Sync>;

/// Whether `project` is one of `projects`. ADR-0115: an id written in another case for a repository on a case-insensitive host (the
/// policy line written before this node folded it, or an agent recorded before) is the same repository and root commit, so the same
/// project; nothing else is matched loosely.
fn in_projects(projects: &BTreeSet<String>, project: &str) -> bool {
    projects.contains(project)
        || projects
            .iter()
            .any(|p| agora_core::same_project(p, project))
}

#[derive(Default)]
pub struct DeviceLimits {
    /// Device id to the projects it may act in. An entry with no projects is a device that may act in none.
    map: BTreeMap<String, BTreeSet<String>>,
    /// Agent id to project id.
    project_of: Mutex<Option<Resolver>>,
    /// ADR-0061: the trusted-devices file, what was last read from it, and the limits devices there inherited from a limited endorser
    /// (`projects=`). A device the policy names keeps the policy's limits.
    inherited: Mutex<Option<Inherited>>,
}

type Inherited = (
    std::path::PathBuf,
    Option<String>,
    Vec<crate::device_trust::Entry>,
);

impl DeviceLimits {
    pub fn new(map: BTreeMap<String, BTreeSet<String>>) -> Self {
        Self {
            map,
            project_of: Mutex::new(None),
            inherited: Mutex::new(None),
        }
    }

    /// Follows the trusted-devices file for limits inherited through endorsements (ADR-0061), read again whenever it changes.
    pub fn follow_trust_file(&self, path: &std::path::Path) {
        *self.inherited.lock().unwrap_or_else(|e| e.into_inner()) =
            Some((path.to_path_buf(), None, Vec::new()));
    }

    /// What `device` may act in: its policy line, what it inherited through an endorsement, and what its endorser may act in now, up
    /// the chain ([`crate::device_trust::effective_limit`]); `None`: not limited. The trusted-devices file is read again whenever its
    /// text changed; one that cannot be read leaves the last list read in place: an empty one would be the same as nobody being
    /// endorsed, and every device limited only through an endorsement would be unlimited for as long as the file cannot be read. With no
    /// list read yet, a file that is there and cannot be read limits every device to nothing.
    fn limit(&self, device: &str) -> Option<BTreeSet<String>> {
        let mut guard = self.inherited.lock().unwrap_or_else(|e| e.into_inner());
        match guard.as_mut() {
            None => self.map.get(device).cloned(),
            Some((path, seen, entries)) => {
                match std::fs::read_to_string(&*path) {
                    Ok(text) if seen.as_deref() == Some(text.as_str()) => {}
                    Ok(text) => {
                        *entries = crate::device_trust::parse_entries(&text).0;
                        *seen = Some(text);
                    }
                    // Never read yet: who is limited through an endorsement is not known, so nobody acts until it is.
                    Err(e) if seen.is_none() && e.kind() != std::io::ErrorKind::NotFound => {
                        return Some(BTreeSet::new());
                    }
                    Err(_) => {}
                }
                crate::device_trust::effective_limit(entries, &self.map, device)
            }
        }
    }

    /// Is `device` limited to some projects (by the policy file or through an endorsement)?
    pub fn is_limited(&self, device: &str) -> bool {
        self.limit(device).is_some()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    /// How to find the project of an agent, for grants and approvals that name an agent.
    pub fn set_project_resolver(&self, f: Resolver) {
        *self.project_of.lock().unwrap_or_else(|e| e.into_inner()) = Some(f);
    }

    /// May `device` act in `project`? A device that is not limited may.
    pub fn allows_project(&self, device: &str, project: &str) -> bool {
        self.limit(device).is_none_or(|p| in_projects(&p, project))
    }

    /// May `device` act for `agent`? A limited device may only when the agent's project is known and its own.
    pub fn allows_agent(&self, device: &str, agent: &str) -> bool {
        let Some(projects) = self.limit(device) else {
            return true;
        };
        let guard = self.project_of.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .as_ref()
            .and_then(|f| f(agent))
            .is_some_and(|p| in_projects(&projects, &p))
    }

    /// May `device` sign a grant of this scope (`node`, `agent:ID`, `project:ID`)? A limited device never signs a whole-machine grant.
    pub fn allows_scope(&self, device: &str, scope: &str) -> bool {
        if self.limit(device).is_none() {
            return true;
        }
        match scope.split_once(':') {
            Some(("project", id)) => self.allows_project(device, id),
            Some(("agent", id)) => self.allows_agent(device, id),
            _ => false,
        }
    }
}

/// A device's limit from the policy file and the one it inherited: both apply (their intersection); either alone applies as is.
/// ADR-0115: a project is in both when the other names it in another case of a GitHub, GitLab, Bitbucket or Codeberg path (the same
/// repository and root commit); it is kept as the first set spells it, so two sets that spell it alike combine exactly as before.
pub fn combine(
    policy: Option<BTreeSet<String>>,
    inherited: Option<BTreeSet<String>>,
) -> Option<BTreeSet<String>> {
    match (policy, inherited) {
        (Some(p), Some(i)) => Some(p.into_iter().filter(|x| in_projects(&i, x)).collect()),
        (p, i) => p.or(i),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn limits() -> DeviceLimits {
        let l = DeviceLimits::new(BTreeMap::from([
            ("eda".to_string(), BTreeSet::from(["web".to_string()])),
            ("nobody".to_string(), BTreeSet::new()),
        ]));
        l.set_project_resolver(Box::new(|a| match a {
            "a-web" => Some("web".into()),
            "a-api" => Some("api".into()),
            _ => None,
        }));
        l
    }

    /// ADR-0115: a policy line and an inherited limit that spell one GitHub project in two cases still share it; another repository
    /// or host does not.
    #[test]
    fn a_policy_and_an_inherited_limit_in_two_cases_of_one_github_project_share_it() {
        let root = "0123456789abcdef0123456789abcdef01234567";
        let set = |ids: &[String]| Some(ids.iter().cloned().collect::<BTreeSet<String>>());
        let cased = format!("github.com/O/R#{root}");
        let folded = format!("github.com/o/r#{root}");
        let self_hosted = format!("git.example.org/O/R#{root}");
        let both = combine(
            set(&[cased.clone(), self_hosted.clone()]),
            set(&[folded.clone(), format!("git.example.org/o/r#{root}")]),
        )
        .unwrap();
        assert_eq!(both, BTreeSet::from([cased.clone()]));
        // Alike: exactly as before.
        assert_eq!(
            combine(
                set(std::slice::from_ref(&folded)),
                set(std::slice::from_ref(&folded))
            ),
            set(std::slice::from_ref(&folded))
        );
        assert_eq!(
            combine(
                set(std::slice::from_ref(&folded)),
                set(&[format!("github.com/o/r2#{root}")])
            ),
            Some(BTreeSet::new())
        );
        let l = DeviceLimits::new(BTreeMap::from([("eda".to_string(), both)]));
        assert!(l.allows_project("eda", &folded));
    }

    /// ADR-0115: a policy line written with a GitHub project's id in another case still names that project once the node folds it;
    /// nothing else matches loosely.
    #[test]
    fn a_limit_written_in_another_case_names_the_same_github_project() {
        let root = "0123456789abcdef0123456789abcdef01234567";
        let l = DeviceLimits::new(BTreeMap::from([(
            "eda".to_string(),
            BTreeSet::from([
                format!("github.com/O/R#{root}"),
                format!("git.example.org/O/R#{root}"),
            ]),
        )]));
        assert!(l.allows_project("eda", &format!("github.com/o/r#{root}")));
        assert!(l.allows_scope("eda", &format!("project:github.com/o/r#{root}")));
        assert!(!l.allows_project("eda", &format!("github.com/o/r2#{root}")));
        assert!(!l.allows_project("eda", &format!("git.example.org/o/r#{root}")));
    }

    #[test]
    fn a_limited_device_acts_only_in_its_projects_and_others_are_unchanged() {
        let l = limits();
        assert!(l.allows_scope("eda", "project:web") && !l.allows_scope("eda", "project:api"));
        assert!(l.allows_scope("eda", "agent:a-web") && !l.allows_scope("eda", "agent:a-api"));
        assert!(
            !l.allows_scope("eda", "agent:unknown"),
            "an agent it cannot place is refused"
        );
        assert!(
            !l.allows_scope("eda", "node"),
            "a whole-machine grant is the owner's"
        );
        assert!(!l.allows_scope("nobody", "project:web"));
        let _ = &l;
        assert!(l.allows_scope("owner-phone", "node") && l.allows_agent("owner-phone", "a-api"));
        assert!(!l.is_empty());
    }

    #[test]
    fn the_policy_file_names_the_limited_devices_and_a_typo_never_widens() {
        let dir = std::env::temp_dir().join(format!("agora-limits-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("policy");
        std::fs::write(
            &file,
            "device.eda.projects = web, docs\ndevice.empty.projects =\ndevice..projects = x\ndevice.eda.project = api\n",
        )
        .unwrap();
        let p = crate::daemon::read_policy(&file).device_projects;
        assert_eq!(p.len(), 2, "{p:?}");
        assert_eq!(
            p["eda"],
            BTreeSet::from(["web".to_string(), "docs".to_string()])
        );
        assert!(
            p["empty"].is_empty(),
            "a named device with no projects acts in none"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A trusted-devices file where `phone` is endorsed by `owner`; `projects` is what it inherited (`None`: none of its own).
    fn trust_text(projects: Option<&str>) -> String {
        let key = format!("04{}", "0".repeat(128));
        let inherited = projects
            .map(|p| format!(" projects={p}"))
            .unwrap_or_default();
        format!(
            "owner {key} since=1\nphone {key} since=2 expires=4102444800000 via=owner{inherited}\n"
        )
    }

    fn trust_file(dir: &std::path::Path, projects: Option<&str>) -> std::path::PathBuf {
        std::fs::create_dir_all(dir).unwrap();
        let file = dir.join("trusted-devices");
        std::fs::write(&file, trust_text(projects)).unwrap();
        file
    }

    /// `phone` is limited to `web` exactly: what it may do has not grown.
    fn still_limited_to_web(l: &DeviceLimits) -> bool {
        l.is_limited("phone")
            && l.allows_project("phone", "web")
            && !l.allows_project("phone", "api")
            && !l.allows_scope("phone", "project:api")
            && !l.allows_agent("phone", "an-agent")
    }

    /// F517905: the first look at the trusted devices fails: a device limited only through its endorsement is not unlimited meanwhile.
    #[test]
    fn a_trust_file_that_cannot_be_read_at_the_first_look_limits_everyone() {
        let dir = std::env::temp_dir().join(format!("agora-limits-first-{}", std::process::id()));
        let file = trust_file(&dir, Some("web"));
        std::fs::write(&file, [0xff, 0xfe, 0x00, b'\n']).unwrap();
        let l = DeviceLimits::new(BTreeMap::new());
        l.follow_trust_file(&file);
        assert!(l.is_limited("phone") && !l.allows_project("phone", "api"));
        std::fs::write(&file, trust_text(Some("web"))).unwrap();
        assert!(still_limited_to_web(&l), "read again");
        // No file is no trusted device, and no limit of this kind.
        std::fs::remove_file(&file).unwrap();
        let l = DeviceLimits::new(BTreeMap::new());
        l.follow_trust_file(&file);
        assert!(!l.is_limited("phone"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ADR-0061: a device limited only through its endorsement (the `projects=` it inherited) keeps that limit while the
    /// trusted-devices file cannot be read. A file that is not text, cannot be opened or is gone never acts as if nobody were
    /// endorsed: that would make the device unlimited for as long as the file cannot be read. Readable again, the new list applies.
    #[test]
    fn an_endorsed_device_keeps_its_inherited_limit_while_the_trust_file_cannot_be_read() {
        let dir = std::env::temp_dir().join(format!("agora-limits-trust-{}", std::process::id()));
        let file = trust_file(&dir, Some("web"));
        let l = DeviceLimits::new(BTreeMap::new());
        l.follow_trust_file(&file);
        assert!(
            still_limited_to_web(&l),
            "the control: readable, the device is limited to web"
        );
        // Not text (damaged, or saved in another encoding).
        std::fs::write(&file, [0xff, 0xfe, 0x00, b'\n']).unwrap();
        assert!(still_limited_to_web(&l), "not text");
        // Gone.
        std::fs::remove_file(&file).unwrap();
        assert!(still_limited_to_web(&l), "gone");
        // Readable again, and widened on the machine: the new list applies.
        std::fs::write(&file, trust_text(Some("web,api"))).unwrap();
        assert!(l.allows_project("phone", "api"), "widened by the file");
        assert!(l.is_limited("phone"));
        // A folder where the file was: every platform refuses to read it, and the last list read stands (still `web,api`).
        std::fs::remove_file(&file).unwrap();
        std::fs::create_dir(&file).unwrap();
        assert!(
            std::fs::read_to_string(&file).is_err(),
            "the trigger is in place"
        );
        assert!(l.is_limited("phone"), "cannot be opened: not unlimited");
        assert!(
            l.allows_project("phone", "api") && !l.allows_project("phone", "docs"),
            "exactly the last list read"
        );
        assert!(!l.allows_scope("phone", "node"));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// ADR-0061: what narrows a device may be its endorser's policy line, read through the chain; that limit too stays while the
    /// trusted-devices file cannot be read.
    #[test]
    fn a_device_narrowed_by_its_endorsers_policy_keeps_that_limit_while_the_file_cannot_be_read() {
        let dir = std::env::temp_dir().join(format!("agora-limits-chain-{}", std::process::id()));
        let file = trust_file(&dir, None);
        let l = DeviceLimits::new(BTreeMap::from([(
            "owner".to_string(),
            BTreeSet::from(["web".to_string()]),
        )]));
        l.follow_trust_file(&file);
        assert!(
            still_limited_to_web(&l),
            "the control: narrowed through its endorser"
        );
        std::fs::write(&file, [0xff, 0xfe]).unwrap();
        assert!(still_limited_to_web(&l), "not text");
        // The owner's own limit is the policy file's: unchanged.
        assert!(l.allows_project("owner", "web") && !l.allows_project("owner", "api"));
        let _ = std::fs::remove_dir_all(dir);
    }
}
