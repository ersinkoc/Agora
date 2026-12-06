//! ADR-0117 decision 6 as its Amendment A (step 6, S1): the signed detection-rule list. A release publishes it beside its manifest
//! (`agora-detection-rules.json` and an SSHSIG by the release key under the namespace `agora-detection-rules`); a node that opted in
//! takes newer rule sections for a built-in kind from it, without a new program. Pure: nothing here reads the disk or the network, and
//! nothing decides whether a node takes a list (its policy) or where the list came from (a release or its hub).
//!
//! [`verify_rules_list`] opens the list: the signature under the release key and the list's own namespace, its size, its shape (unknown
//! or repeated fields, a repeated kind, a name or version that is not one), its expiry, a version at most a day ahead of the clock, and
//! the newest version this machine accepted. [`apply`] lays one entry over a built-in manifest's text: only `[detection]`,
//! `[[anchor]]` and `[[rules]]` are replaced, only when the entry is newer than the built-in manifest and this engine reads it, and the
//! result is checked as any manifest is. Everything else (what starts a program, writes a file or types into a terminal) stays the
//! built-in manifest's.
//!
//! The release side (S3): [`assemble_rules_list`] makes the payload from the shipped manifests, and [`apply_for_replay`] lays an entry
//! over its own release's manifest so the release can replay every shipped fixture against the list before it signs it.

use serde::{Deserialize, Serialize};

use agora_protocol::release::{newer_dotted, RULES_LIST_NAMESPACE};
use agora_protocol::sshsig::{self, PublicKey};

use crate::manifest::{Manifest, ManifestError, ENGINE_VERSION};
use crate::package::valid_name;

/// Largest payload this reads, and most kinds it holds.
pub const MAX_RULES_LIST_BYTES: usize = 256 * 1024;
pub const MAX_KINDS: usize = 64;
/// How far ahead of this machine's clock a list's version (its release's `published_ms`) may be, as for the first-party agent list:
/// a list signed far ahead cannot move the record past every later list.
pub const MAX_AHEAD_MS: u64 = crate::agent_packages::MAX_FIRST_PARTY_AHEAD_MS;
/// The manifest sections an entry may hold, and the only ones it replaces.
pub const RULE_SECTIONS: [&str; 3] = ["detection", "anchor", "rules"];
/// Longest `manifest_version`, and most of its dotted parts.
const MAX_VERSION_LEN: usize = 64;
const MAX_VERSION_PARTS: usize = 8;

/// Why a list is refused whole. `code` is stable; the person's words come from `locales/`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListError {
    /// Larger than [`MAX_RULES_LIST_BYTES`], or more than [`MAX_KINDS`] kinds.
    TooLarge,
    /// The signature is not the release key's over these bytes under [`RULES_LIST_NAMESPACE`].
    BadSignature,
    /// Not the payload this code reads: unknown or repeated fields, a kind named twice, a kind or version that is not one.
    Malformed,
    /// Past its `expires_ms`.
    Expired,
    /// Its version is more than [`MAX_AHEAD_MS`] ahead of this machine's clock.
    Future { version: u64 },
    /// Older than the newest list this machine accepted.
    Rollback { seen: u64, offered: u64 },
}

impl ListError {
    pub fn code(&self) -> &'static str {
        match self {
            ListError::TooLarge => "rules_list.too_large",
            ListError::BadSignature => "rules_list.bad_signature",
            ListError::Malformed => "rules_list.malformed",
            ListError::Expired => "rules_list.expired",
            ListError::Future { .. } => "rules_list.future",
            ListError::Rollback { .. } => "rules_list.rollback",
        }
    }
}

/// One kind's rule sections: `rules_toml` holds `[detection]`, `[[anchor]]` and `[[rules]]` as a manifest writes them.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RulesEntry {
    pub kind: String,
    /// The manifest version these rules are (dotted numbers, as a manifest's `version`); applied only over an older built-in one.
    pub manifest_version: String,
    pub min_engine: u32,
    pub rules_toml: String,
}

/// An opened list: its version (the release's `published_ms`), its expiry, and one entry per kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RulesList {
    pub version: u64,
    pub expires_ms: u64,
    pub entries: Vec<RulesEntry>,
}

impl RulesList {
    /// The entry for `kind`, if the list has one.
    pub fn entry(&self, kind: &str) -> Option<&RulesEntry> {
        self.entries.iter().find(|e| e.kind == kind)
    }
}

/// The payload. serde's derived reading refuses a field it does not know and a field given twice, so two readers of one signed list
/// never see two different lists.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Raw {
    version: u64,
    expires_ms: u64,
    kinds: Vec<RulesEntry>,
}

fn dotted(v: &str) -> bool {
    v.len() <= MAX_VERSION_LEN
        && v.split('.').count() <= MAX_VERSION_PARTS
        && v.split('.')
            .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
}

/// Opens the detection-rule list: `payload` as the release publishes it and `sig` its armoured SSHSIG, made by the release key `key`
/// under [`RULES_LIST_NAMESPACE`]. Then: its shape, unexpired at `now_ms`, its version at most [`MAX_AHEAD_MS`] ahead of `now_ms`,
/// and not below `last_seen_version` (this list's own record; 0 for none). Whether an entry applies is [`apply`]'s to say.
pub fn verify_rules_list(
    payload: &str,
    sig: &str,
    key: &PublicKey,
    now_ms: u64,
    last_seen_version: u64,
) -> Result<RulesList, ListError> {
    if payload.len() > MAX_RULES_LIST_BYTES {
        return Err(ListError::TooLarge);
    }
    sshsig::verify(key, RULES_LIST_NAMESPACE, payload.as_bytes(), sig)
        .map_err(|_| ListError::BadSignature)?;
    let raw: Raw = serde_json::from_str(payload).map_err(|_| ListError::Malformed)?;
    if raw.kinds.len() > MAX_KINDS {
        return Err(ListError::TooLarge);
    }
    for (i, e) in raw.kinds.iter().enumerate() {
        if !valid_name(&e.kind)
            || !dotted(&e.manifest_version)
            || raw.kinds[..i].iter().any(|o| o.kind == e.kind)
        {
            return Err(ListError::Malformed);
        }
    }
    if now_ms >= raw.expires_ms {
        return Err(ListError::Expired);
    }
    if raw.version > now_ms.saturating_add(MAX_AHEAD_MS) {
        return Err(ListError::Future {
            version: raw.version,
        });
    }
    if raw.version < last_seen_version {
        return Err(ListError::Rollback {
            seen: last_seen_version,
            offered: raw.version,
        });
    }
    Ok(RulesList {
        version: raw.version,
        expires_ms: raw.expires_ms,
        entries: raw.kinds,
    })
}

/// Why one entry is not laid over its built-in manifest. [`EntryError::NotNewer`] is the usual case (a list of the release this
/// program is, or an older one) and says nothing is wrong; the others are worth naming (`agora doctor`). The list's other entries
/// still apply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EntryError {
    /// The entry names another kind than the manifest it was laid over.
    OtherKind,
    /// Its `manifest_version` is not newer than the built-in manifest's `version`.
    NotNewer,
    /// It needs a newer engine than this program's.
    EngineTooOld { required: u32 },
    /// `rules_toml` is not TOML.
    Toml,
    /// `rules_toml` holds a section that is not a rule section (its name, at most 64 characters).
    NotRuleSection(String),
    /// The manifest with these rules is not a valid manifest.
    Invalid(ManifestError),
}

impl EntryError {
    pub fn code(&self) -> &'static str {
        match self {
            EntryError::OtherKind => "rules_list.entry_other_kind",
            EntryError::NotNewer => "rules_list.entry_not_newer",
            EntryError::EngineTooOld { .. } => "rules_list.entry_engine",
            EntryError::Toml => "rules_list.entry_toml",
            EntryError::NotRuleSection(_) => "rules_list.entry_not_rules",
            EntryError::Invalid(_) => "rules_list.entry_invalid",
        }
    }
}

/// The built-in manifest `base_text` with `entry`'s rule sections in place of its own: its `[detection]`, `[[anchor]]` and `[[rules]]`
/// are dropped and the entry's put in, `version` becomes the entry's `manifest_version` and `min_engine` the larger of the two. Every
/// other section is the built-in manifest's, untouched. The result is checked as any manifest is ([`Manifest::parse`]). An entry
/// carries the kind's whole rule set: a section it omits is gone from the result, so a list is assembled with all three as the
/// manifest has them.
pub fn apply(base_text: &str, entry: &RulesEntry) -> Result<Manifest, EntryError> {
    let mut table: toml::Table = base_text
        .parse()
        .map_err(|e: toml::de::Error| EntryError::Invalid(ManifestError::Parse(e.to_string())))?;
    if table.get("kind").and_then(toml::Value::as_str) != Some(entry.kind.as_str()) {
        return Err(EntryError::OtherKind);
    }
    let base_version = table
        .get("version")
        .and_then(toml::Value::as_str)
        .unwrap_or_default();
    if !newer_dotted(&entry.manifest_version, base_version) {
        return Err(EntryError::NotNewer);
    }
    if entry.min_engine > ENGINE_VERSION {
        return Err(EntryError::EngineTooOld {
            required: entry.min_engine,
        });
    }
    let sections: toml::Table = entry.rules_toml.parse().map_err(|_| EntryError::Toml)?;
    if let Some(other) = sections
        .keys()
        .find(|k| !RULE_SECTIONS.contains(&k.as_str()))
    {
        return Err(EntryError::NotRuleSection(other.chars().take(64).collect()));
    }
    for section in RULE_SECTIONS {
        table.remove(section);
    }
    table.extend(sections);
    let base_engine = table
        .get("min_engine")
        .and_then(toml::Value::as_integer)
        .unwrap_or(0);
    table.insert(
        "version".into(),
        toml::Value::String(entry.manifest_version.clone()),
    );
    table.insert(
        "min_engine".into(),
        toml::Value::Integer(base_engine.max(i64::from(entry.min_engine))),
    );
    let text = toml::to_string(&table)
        .map_err(|e| EntryError::Invalid(ManifestError::Parse(e.to_string())))?;
    Manifest::parse(&text).map_err(EntryError::Invalid)
}

/// ADR-0117 Amendment A (step 6, S3): the release step's fixture replay. [`apply`] over `base_text` with its `version` taken as `0`,
/// so an entry of the same release (the same version as the built-in manifest, which [`apply`] calls not newer) is laid over it and
/// checked. Only for the release's replay and its tests: a node applies a list with [`apply`] alone.
pub fn apply_for_replay(base_text: &str, entry: &RulesEntry) -> Result<Manifest, EntryError> {
    let mut table: toml::Table = base_text
        .parse()
        .map_err(|e: toml::de::Error| EntryError::Invalid(ManifestError::Parse(e.to_string())))?;
    table.insert("version".into(), toml::Value::String("0".into()));
    let text = toml::to_string(&table)
        .map_err(|e| EntryError::Invalid(ManifestError::Parse(e.to_string())))?;
    apply(&text, entry)
}

/// Why the release step makes no list. Nothing is written then.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AssembleError {
    /// Manifest number `at` (counted from 0) is not a valid manifest.
    Manifest { at: usize, error: ManifestError },
    /// Two manifests are of this kind.
    DuplicateKind(String),
    /// This kind's rule sections, laid over its own manifest, do not give back its rules.
    RoundTrip {
        kind: String,
        error: Option<EntryError>,
    },
    /// More than [`MAX_KINDS`] kinds, or a payload larger than [`MAX_RULES_LIST_BYTES`].
    TooLarge,
    /// The payload would not open as a list: a kind's name or version is not one.
    Malformed,
}

#[derive(Serialize)]
struct Payload<'a> {
    version: u64,
    expires_ms: u64,
    kinds: &'a [RulesEntry],
}

/// ADR-0117 Amendment A (step 6, S3): the detection-rule list's payload from the release's shipped manifests, ready for the release
/// step to sign under [`RULES_LIST_NAMESPACE`]. One entry per manifest that has rule sections (`[detection]`, `[[anchor]]`,
/// `[[rules]]`, all it has of them), with the manifest's `version` and `min_engine`, kinds sorted. `version` is the release's
/// `published_ms`. The same manifests give the same bytes on every run.
///
/// Every entry, laid over its own manifest ([`apply_for_replay`]), must give back exactly that manifest's rules, detection and anchors,
/// and the payload must open as a list ([`verify_rules_list`]'s shape and size), or nothing is made. Whether the shipped fixtures still
/// read as they expect with the list's rules is the release's replay (`crates/agora-adapters/tests/shipped_manifests.rs`).
pub fn assemble_rules_list(
    version: u64,
    expires_ms: u64,
    manifests: &[&str],
) -> Result<String, AssembleError> {
    let mut kinds: Vec<RulesEntry> = Vec::new();
    for (at, text) in manifests.iter().enumerate() {
        let manifest =
            Manifest::parse(text).map_err(|error| AssembleError::Manifest { at, error })?;
        let table: toml::Table =
            text.parse()
                .map_err(|e: toml::de::Error| AssembleError::Manifest {
                    at,
                    error: ManifestError::Parse(e.to_string()),
                })?;
        let mut sections = toml::Table::new();
        for section in RULE_SECTIONS {
            if let Some(v) = table.get(section) {
                sections.insert(section.into(), v.clone());
            }
        }
        if sections.is_empty() {
            continue;
        }
        if kinds.iter().any(|k| k.kind == manifest.kind) {
            return Err(AssembleError::DuplicateKind(manifest.kind));
        }
        let round_trip = |error| AssembleError::RoundTrip {
            kind: manifest.kind.clone(),
            error,
        };
        let entry = RulesEntry {
            kind: manifest.kind.clone(),
            manifest_version: manifest.version.clone(),
            min_engine: manifest.min_engine,
            rules_toml: toml::to_string(&sections).map_err(|_| round_trip(None))?,
        };
        let laid = apply_for_replay(text, &entry).map_err(|e| round_trip(Some(e)))?;
        if laid.rules != manifest.rules
            || laid.detection != manifest.detection
            || laid.anchor != manifest.anchor
            || laid.version != manifest.version
        {
            return Err(round_trip(None));
        }
        kinds.push(entry);
    }
    kinds.sort_by(|a, b| a.kind.cmp(&b.kind));
    if kinds.len() > MAX_KINDS {
        return Err(AssembleError::TooLarge);
    }
    if kinds
        .iter()
        .any(|e| !valid_name(&e.kind) || !dotted(&e.manifest_version))
    {
        return Err(AssembleError::Malformed);
    }
    let mut out = serde_json::to_string_pretty(&Payload {
        version,
        expires_ms,
        kinds: &kinds,
    })
    .map_err(|_| AssembleError::Malformed)?;
    out.push('\n');
    if out.len() > MAX_RULES_LIST_BYTES {
        return Err(AssembleError::TooLarge);
    }
    Ok(out)
}
