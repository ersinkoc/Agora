//! Usage and cost (docs/design/usage-and-cost.md, ADR-0021): token usage times catalog prices. Pure functions and
//! plain data. Money is kept in micro-USD (1 USD = 1_000_000) as integers so sums never drift; prices are micro-USD
//! per million tokens, which makes `tokens * price / 1_000_000` exact in micro-USD before rounding.
//!
//! Rules from the design doc: an agent-reported cost always wins over the estimate; a model without a price gives
//! no estimate (never a guess); an override beats the catalog.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

/// Price of one million tokens, in micro-USD.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Price {
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Usage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_write_tokens: u64,
}

impl Usage {
    pub fn add(&mut self, other: &Usage) {
        self.input_tokens = self.input_tokens.saturating_add(other.input_tokens);
        self.output_tokens = self.output_tokens.saturating_add(other.output_tokens);
        self.cache_read_tokens = self
            .cache_read_tokens
            .saturating_add(other.cache_read_tokens);
        self.cache_write_tokens = self
            .cache_write_tokens
            .saturating_add(other.cache_write_tokens);
    }
}

/// Where a cost figure came from; the UI shows the difference.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cost {
    /// The agent or adapter said what it cost.
    Reported(u64),
    /// Computed from the catalog (or an override).
    Estimated(u64),
}

impl Cost {
    pub fn micro_usd(self) -> u64 {
        match self {
            Self::Reported(v) | Self::Estimated(v) => v,
        }
    }
}

/// Providers whose own price is taken for a bare model id several providers list.
const FIRST_PARTY: [&str; 6] = [
    "anthropic",
    "openai",
    "google",
    "mistral",
    "deepseek",
    "xai",
];

#[derive(Debug, Default, Clone)]
pub struct Catalog {
    prices: BTreeMap<String, Price>,
    /// The keys of `prices` whose model its catalog names no longer (`"gone": true`, written by `scripts/update-prices.sh`, t-14189).
    gone: BTreeSet<String>,
    overrides: BTreeMap<String, Price>,
}

/// USD per million tokens as a JSON number → micro-USD per million tokens. Negative or non-finite values are not prices.
fn micro(v: &Value) -> Option<u64> {
    let text = v.as_number()?.to_string();
    let (mantissa, exponent) = match text.split_once(['e', 'E']) {
        Some((mantissa, exponent)) => (mantissa, exponent.parse::<i32>().ok()?),
        None => (text.as_str(), 0),
    };
    if mantissa.starts_with('-') {
        return None;
    }
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    if whole.is_empty()
        || !whole.bytes().all(|b| b.is_ascii_digit())
        || !fraction.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let digits = format!("{whole}{fraction}");
    if digits.bytes().all(|digit| digit == b'0') {
        return Some(0);
    }
    let shift = exponent
        .checked_add(6)?
        .checked_sub(i32::try_from(fraction.len()).ok()?)?;
    if shift >= 0 {
        let zeros = usize::try_from(shift).ok()?;
        let significant = digits.trim_start_matches('0');
        if significant.len().saturating_add(zeros) > 20 {
            return None;
        }
        return format!("{significant}{}", "0".repeat(zeros)).parse().ok();
    }
    let cut = i64::try_from(digits.len())
        .ok()?
        .checked_add(i64::from(shift))?;
    if cut < 0 {
        return Some(0);
    }
    let cut = usize::try_from(cut).ok()?;
    let mut rounded = if cut == 0 {
        0
    } else {
        digits.get(..cut)?.parse::<u64>().ok()?
    };
    if digits
        .as_bytes()
        .get(cut)
        .is_some_and(|digit| *digit >= b'5')
    {
        rounded = rounded.checked_add(1)?;
    }
    Some(rounded)
}

impl Catalog {
    /// Reads the models.dev `api.json` shape: `{ provider: { models: { model: { cost: { input, output,
    /// cache_read, cache_write } } } } }`, keyed here as `provider/model`. Models without a usable `cost` are
    /// skipped; a missing cache price counts as 0 (no separate charge known). `"gone": true` beside `cost` is the bundled list's own
    /// mark (t-14189), which a reader without it ignores.
    pub fn from_models_dev(json: &str) -> Result<Self, serde_json::Error> {
        let root: Value = serde_json::from_str(json)?;
        let mut prices = BTreeMap::new();
        let mut gone = BTreeSet::new();
        if let Some(providers) = root.as_object() {
            for (pid, p) in providers {
                let Some(models) = p.get("models").and_then(Value::as_object) else {
                    continue;
                };
                for (mid, m) in models {
                    let Some(cost) = m.get("cost") else { continue };
                    let (Some(input), Some(output)) = (
                        cost.get("input").and_then(micro),
                        cost.get("output").and_then(micro),
                    ) else {
                        continue;
                    };
                    let cache_read = match cost.get("cache_read") {
                        Some(value) => {
                            let Some(value) = micro(value) else { continue };
                            value
                        }
                        None => 0,
                    };
                    let cache_write = match cost.get("cache_write") {
                        Some(value) => {
                            let Some(value) = micro(value) else { continue };
                            value
                        }
                        None => 0,
                    };
                    let key = format!("{pid}/{mid}");
                    if m.get("gone").and_then(Value::as_bool) == Some(true) {
                        gone.insert(key.clone());
                    }
                    prices.insert(
                        key,
                        Price {
                            input,
                            output,
                            cache_read,
                            cache_write,
                        },
                    );
                }
            }
        }
        Ok(Self {
            prices,
            gone,
            overrides: BTreeMap::new(),
        })
    }

    /// A negotiated price or a private model; beats the catalog.
    pub fn set_override(&mut self, model: &str, price: Price) {
        self.overrides.insert(model.to_string(), price);
    }

    /// The price of `model`: an override, then the catalog by the id as given (`provider/model`), then a bare model id
    /// (what agents usually report) by its first-party provider, or by the only provider that lists it. A bare id that
    /// several providers list at their own prices has no price rather than a guess. An override of `provider/model` wins for
    /// the bare id too: it replaces that provider's catalog price before the choice is made. A model its catalog names no longer keeps
    /// its price under `provider/model`; for the bare id a reseller's such price counts only when no provider still lists the model, so
    /// an old price never silences the present ones (t-14189). The cases are `tests/fixtures/bare-model-prices.json`, which
    /// `scripts/test-update-prices.sh` puts to the script's own copy of this rule.
    pub fn price(&self, model: &str) -> Option<Price> {
        self.price_for(model, None)
    }

    /// [`Self::price`] for an agent whose kind names the provider that serves its models (ADR-0123 `AgentKind.provider`): after the id
    /// as given, a bare id is looked up as `<provider>/<id>` (ADR-0033 "Model ids"), an override of that id first, before the bare id
    /// is matched across providers. An empty provider is none.
    pub fn price_for(&self, model: &str, provider: Option<&str>) -> Option<Price> {
        if model.is_empty() {
            return None;
        }
        if let Some(p) = self.overrides.get(model).or_else(|| self.prices.get(model)) {
            return Some(*p);
        }
        if model.contains('/') {
            return None;
        }
        if let Some(provider) = provider.filter(|p| !p.is_empty() && !p.contains('/')) {
            let id = format!("{provider}/{model}");
            if let Some(p) = self.overrides.get(&id).or_else(|| self.prices.get(&id)) {
                return Some(*p);
            }
        }
        let mut by_provider = BTreeMap::new();
        for (key, price) in self.prices.iter().chain(&self.overrides) {
            let Some((provider, candidate)) = key.split_once('/') else {
                continue;
            };
            if candidate == model {
                let old = self.gone.contains(key)
                    && !self.overrides.contains_key(key)
                    && !FIRST_PARTY.contains(&provider);
                by_provider.insert(provider, (*self.overrides.get(key).unwrap_or(price), old));
            }
        }
        if by_provider.values().any(|(_, old)| !old) {
            by_provider.retain(|_, (_, old)| !*old);
        }
        let found: Vec<(&str, Price)> = by_provider
            .into_iter()
            .map(|(provider, (price, _))| (provider, price))
            .collect();
        if let [(_, p)] = found.as_slice() {
            return Some(*p);
        }
        if let Some((_, first)) = found.first() {
            if found.iter().all(|(_, price)| price == first) {
                return Some(*first);
            }
        }
        FIRST_PARTY
            .iter()
            .find_map(|f| found.iter().find(|(prov, _)| prov == f).map(|(_, p)| *p))
    }

    /// Reads the hub owner's override file: `{ "<model>": { "input": USD, "output": USD, "cache_read": USD,
    /// "cache_write": USD } }`, USD per million tokens. Entries without an input and output price are skipped; the
    /// count of skipped entries is returned.
    pub fn load_overrides(&mut self, json: &str) -> Result<usize, serde_json::Error> {
        let root: Value = serde_json::from_str(json)?;
        let mut skipped = 0;
        for (model, p) in root.as_object().into_iter().flatten() {
            let optional_price = |key| match p.get(key) {
                Some(value) => micro(value),
                None => Some(0),
            };
            match (
                p.get("input").and_then(micro),
                p.get("output").and_then(micro),
                optional_price("cache_read"),
                optional_price("cache_write"),
            ) {
                (Some(input), Some(output), Some(cache_read), Some(cache_write)) => self
                    .set_override(
                        model,
                        Price {
                            input,
                            output,
                            cache_read,
                            cache_write,
                        },
                    ),
                _ => skipped += 1,
            }
        }
        Ok(skipped)
    }

    /// How many models have a catalog price (overrides not counted).
    pub fn len(&self) -> usize {
        self.prices.len()
    }

    pub fn is_empty(&self) -> bool {
        self.prices.is_empty()
    }

    /// Keep a bundled price when a fetched catalog no longer names that model. A fetched price always wins.
    pub fn keep_missing_from(&mut self, bundled: &Catalog) {
        for (id, price) in &bundled.prices {
            if let std::collections::btree_map::Entry::Vacant(slot) = self.prices.entry(id.clone())
            {
                slot.insert(*price);
                self.gone.insert(id.clone());
            }
        }
    }

    /// The table that ships with the release (`scripts/update-prices.sh`), parsed once.
    pub fn bundled() -> std::sync::Arc<Catalog> {
        static BUNDLED: std::sync::OnceLock<std::sync::Arc<Catalog>> = std::sync::OnceLock::new();
        std::sync::Arc::clone(BUNDLED.get_or_init(|| {
            std::sync::Arc::new(
                Catalog::from_models_dev(include_str!("../data/prices.json")).unwrap_or_default(),
            )
        }))
    }

    /// Cost of `usage` on `model`: the reported value if there is one, else an estimate, else `None`.
    pub fn cost(
        &self,
        model: &str,
        usage: &Usage,
        reported_micro_usd: Option<u64>,
    ) -> Option<Cost> {
        self.cost_for(model, None, usage, reported_micro_usd)
    }

    /// [`Self::cost`], with the price looked up for the agent's provider ([`Self::price_for`]).
    pub fn cost_for(
        &self,
        model: &str,
        provider: Option<&str>,
        usage: &Usage,
        reported_micro_usd: Option<u64>,
    ) -> Option<Cost> {
        if let Some(r) = reported_micro_usd {
            return Some(Cost::Reported(r));
        }
        let p = self.price_for(model, provider)?;
        let parts = [
            (usage.input_tokens, p.input),
            (usage.output_tokens, p.output),
            (usage.cache_read_tokens, p.cache_read),
            (usage.cache_write_tokens, p.cache_write),
        ];
        // u128 keeps real usage exact and the division rounds once; synthetic boundary inputs saturate.
        let total: u128 = parts
            .iter()
            .map(|(t, price)| u128::from(*t) * u128::from(*price))
            .fold(0, u128::saturating_add);
        let micro = total.saturating_add(500_000) / 1_000_000;
        Some(Cost::Estimated(u64::try_from(micro).unwrap_or(u64::MAX)))
    }
}

/// Totals for one grouping key (a project, an agent, a day, an account).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Totals {
    pub usage: Usage,
    pub reported_micro_usd: u64,
    pub estimated_micro_usd: u64,
    /// Records for which no cost could be determined (unknown model); shown as "some usage has no price".
    pub unpriced_records: u64,
}

impl Totals {
    pub fn add(&mut self, usage: &Usage, cost: Option<Cost>) {
        self.usage.add(usage);
        match cost {
            Some(Cost::Reported(v)) => {
                self.reported_micro_usd = self.reported_micro_usd.saturating_add(v);
            }
            Some(Cost::Estimated(v)) => {
                self.estimated_micro_usd = self.estimated_micro_usd.saturating_add(v);
            }
            None => self.unpriced_records = self.unpriced_records.saturating_add(1),
        }
    }

    pub fn total_micro_usd(&self) -> u64 {
        self.reported_micro_usd
            .saturating_add(self.estimated_micro_usd)
    }
}

/// t-6184 (ADR-0033 "Model ids", ADR-0123): the provider each machine's kinds name (`AgentKind.provider`), as the hub saw them in
/// that machine's last `AgentKinds` answer: the one the hub asks for as the machine's link starts (t-6702), or one it relayed for a
/// window. Memory only, so after a hub start each machine's kinds are asked again as it reconnects, and a bare model id several
/// providers list has no price only until then. Bounded: at most [`KIND_PROVIDERS_PER_NODE`] kinds a machine, each id and provider as the manifest rules bound them.
#[derive(Debug, Default)]
pub struct KindProviders {
    by_node: std::sync::Mutex<std::collections::HashMap<String, BTreeMap<String, String>>>,
}

/// The most kinds kept for one machine.
pub const KIND_PROVIDERS_PER_NODE: usize = 128;

impl KindProviders {
    /// `node`'s answer to `AgentKinds`: its kinds' providers replace what was kept for it. A kind with no provider, or one that is
    /// not a manifest's (`[a-z0-9-]`, at most 32; a kind id at most 64), is left out.
    pub fn note(&self, node: &str, kinds: &[agora_protocol::v1::AgentKind]) {
        let word = |s: &str, most: usize| {
            !s.is_empty()
                && s.len() <= most
                && s.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        };
        let kept: BTreeMap<String, String> = kinds
            .iter()
            .filter(|k| word(&k.provider, 32) && !k.kind.is_empty() && k.kind.len() <= 64)
            .take(KIND_PROVIDERS_PER_NODE)
            .map(|k| (k.kind.clone(), k.provider.clone()))
            .collect();
        let mut by_node = self.by_node.lock().unwrap_or_else(|p| p.into_inner());
        if kept.is_empty() {
            by_node.remove(node);
        } else {
            by_node.insert(node.to_string(), kept);
        }
    }

    /// The provider `node` said its kind `kind` names, if it said one.
    pub fn provider(&self, node: &str, kind: &str) -> Option<String> {
        self.by_node
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(node)
            .and_then(|k| k.get(kind))
            .cloned()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    const CATALOG: &str = r#"{
      "anthropic": { "models": {
        "claude-x": { "cost": { "input": 3, "output": 15, "cache_read": 0.3, "cache_write": 3.75 } },
        "no-price": { "name": "x" }
      } },
      "local": { "models": { "free": { "cost": { "input": 0, "output": 0 } } } },
      "junk": "not an object"
    }"#;

    fn usage(i: u64, o: u64, cr: u64, cw: u64) -> Usage {
        Usage {
            input_tokens: i,
            output_tokens: o,
            cache_read_tokens: cr,
            cache_write_tokens: cw,
        }
    }

    #[test]
    fn reads_prices_and_skips_models_without_one() {
        let c = Catalog::from_models_dev(CATALOG).unwrap();
        assert_eq!(
            c.price("anthropic/claude-x"),
            Some(Price {
                input: 3_000_000,
                output: 15_000_000,
                cache_read: 300_000,
                cache_write: 3_750_000
            })
        );
        assert_eq!(c.price("anthropic/no-price"), None);
        assert_eq!(c.price("local/free").map(|p| p.input), Some(0));
        assert!(Catalog::from_models_dev("not json").is_err());
    }

    #[test]
    fn estimate_is_exact_in_micro_usd() {
        let c = Catalog::from_models_dev(CATALOG).unwrap();
        // 1M input at $3 + 1M output at $15 + 1M cache read at $0.30 + 1M cache write at $3.75 = $22.05
        let cost = c.cost(
            "anthropic/claude-x",
            &usage(1_000_000, 1_000_000, 1_000_000, 1_000_000),
            None,
        );
        assert_eq!(cost, Some(Cost::Estimated(22_050_000)));
        // 1000 input tokens = $0.003 = 3000 micro-USD
        assert_eq!(
            c.cost("anthropic/claude-x", &usage(1000, 0, 0, 0), None)
                .map(Cost::micro_usd),
            Some(3000)
        );
        assert_eq!(
            c.cost("local/free", &usage(5, 5, 0, 0), None),
            Some(Cost::Estimated(0))
        );
    }

    #[test]
    fn reported_cost_wins_and_unknown_models_have_no_estimate() {
        let c = Catalog::from_models_dev(CATALOG).unwrap();
        let u = usage(1_000_000, 0, 0, 0);
        assert_eq!(
            c.cost("anthropic/claude-x", &u, Some(42)),
            Some(Cost::Reported(42))
        );
        assert_eq!(c.cost("mystery/model", &u, None), None);
        // A reported cost needs no price at all.
        assert_eq!(
            c.cost("mystery/model", &u, Some(7)),
            Some(Cost::Reported(7))
        );
    }

    #[test]
    fn overrides_beat_the_catalog() {
        let mut c = Catalog::from_models_dev(CATALOG).unwrap();
        c.set_override(
            "anthropic/claude-x",
            Price {
                input: 1_000_000,
                ..Price::default()
            },
        );
        assert_eq!(
            c.cost(
                "anthropic/claude-x",
                &usage(1_000_000, 1_000_000, 0, 0),
                None
            ),
            Some(Cost::Estimated(1_000_000))
        );
        c.set_override(
            "private/model",
            Price {
                input: 2_000_000,
                output: 0,
                cache_read: 0,
                cache_write: 0,
            },
        );
        assert!(c.price("private/model").is_some());
    }

    #[test]
    fn totals_keep_reported_estimated_and_unpriced_apart() {
        let c = Catalog::from_models_dev(CATALOG).unwrap();
        let mut t = Totals::default();
        let u = usage(1_000_000, 0, 0, 0);
        t.add(&u, c.cost("anthropic/claude-x", &u, None));
        t.add(&u, c.cost("anthropic/claude-x", &u, Some(100)));
        t.add(&u, c.cost("mystery/model", &u, None));
        assert_eq!(t.estimated_micro_usd, 3_000_000);
        assert_eq!(t.reported_micro_usd, 100);
        assert_eq!(t.unpriced_records, 1);
        assert_eq!(t.total_micro_usd(), 3_000_100);
        assert_eq!(t.usage.input_tokens, 3_000_000);
    }

    #[test]
    fn sums_saturate_instead_of_overflowing() {
        let mut t = Totals::default();
        let big = usage(u64::MAX, 0, 0, 0);
        t.add(&big, Some(Cost::Estimated(u64::MAX)));
        t.add(&big, Some(Cost::Estimated(5)));
        assert_eq!(t.usage.input_tokens, u64::MAX);
        assert_eq!(t.estimated_micro_usd, u64::MAX);
    }

    #[test]
    fn a_bare_model_id_uses_its_first_party_price_or_its_only_provider_and_never_a_guess() {
        let c = Catalog::from_models_dev(
            r#"{"anthropic":{"models":{"claude-x":{"cost":{"input":3,"output":15}}}},
                "reseller":{"models":{"claude-x":{"cost":{"input":4,"output":20}},"solo":{"cost":{"input":1,"output":2}},"dup":{"cost":{"input":1,"output":2}}}},
                "other":{"models":{"dup":{"cost":{"input":9,"output":9}}}}}"#,
        )
        .unwrap();
        assert_eq!(
            c.price("claude-x").unwrap().input,
            3_000_000,
            "first party wins"
        );
        assert_eq!(
            c.price("reseller/claude-x").unwrap().input,
            4_000_000,
            "as given"
        );
        assert_eq!(
            c.price("solo").unwrap().output,
            2_000_000,
            "the only provider"
        );
        assert_eq!(c.price("dup"), None, "two resellers, two prices: no guess");
        assert_eq!(c.price(""), None);
    }

    /// t-6184 (ADR-0033 "Model ids"): a bare id several providers list at their own prices is priced as `<provider>/<id>` for the
    /// agent's provider; without one it stays without a price (its tokens are still counted), and an override still wins.
    #[test]
    fn an_ambiguous_bare_id_is_priced_by_the_agents_own_provider() {
        let mut c = Catalog::from_models_dev(
            r#"{"reseller":{"models":{"dup":{"cost":{"input":1,"output":2}}}},
                "other":{"models":{"dup":{"cost":{"input":9,"output":9}}}}}"#,
        )
        .unwrap();
        // Priced only with the prefix.
        assert_eq!(c.price("dup"), None);
        assert_eq!(c.price_for("dup", Some("other")).unwrap().input, 9_000_000);
        assert_eq!(
            c.price_for("dup", Some("reseller")).unwrap().input,
            1_000_000
        );
        assert_eq!(
            c.cost_for("dup", Some("other"), &usage(1_000, 0, 0, 0), None),
            Some(Cost::Estimated(9_000))
        );
        // No provider, an empty one, or one that does not list it: tokens without a cost.
        for provider in [None, Some(""), Some("nobody")] {
            assert_eq!(c.price_for("dup", provider), None, "{provider:?}");
            assert_eq!(
                c.cost_for("dup", provider, &usage(1_000, 0, 0, 0), None),
                None
            );
        }
        // An id as given is not prefixed again.
        assert_eq!(
            c.price_for("other/dup", Some("reseller")).unwrap().input,
            9_000_000
        );
        // An override wins: of the provider's id, and of the bare id over everything.
        c.set_override(
            "other/dup",
            Price {
                input: 5,
                ..Price::default()
            },
        );
        assert_eq!(c.price_for("dup", Some("other")).unwrap().input, 5);
        c.set_override(
            "dup",
            Price {
                input: 3,
                ..Price::default()
            },
        );
        assert_eq!(c.price_for("dup", Some("other")).unwrap().input, 3);
        assert_eq!(c.price("dup").unwrap().input, 3);
    }

    /// t-6184: a machine's kinds' providers, kept from its last answer; a kind without a provider, or with one no manifest could
    /// name, is left out; another machine's are its own.
    #[test]
    fn a_machines_kind_providers_are_kept_from_its_last_answer() {
        let kind = |k: &str, p: &str| agora_protocol::v1::AgentKind {
            kind: k.into(),
            provider: p.into(),
            ..Default::default()
        };
        let kp = KindProviders::default();
        assert_eq!(kp.provider("n1", "codex"), None);
        kp.note(
            "n1",
            &[
                kind("codex", "openai"),
                kind("opencode", ""),
                kind("odd", "Not A Word"),
                kind("long", &"x".repeat(33)),
            ],
        );
        assert_eq!(kp.provider("n1", "codex").as_deref(), Some("openai"));
        for k in ["opencode", "odd", "long"] {
            assert_eq!(kp.provider("n1", k), None, "{k}");
        }
        assert_eq!(kp.provider("n2", "codex"), None, "another machine's");
        // The next answer replaces it; an answer with none forgets the machine.
        kp.note("n1", &[kind("claude-code", "anthropic")]);
        assert_eq!(kp.provider("n1", "codex"), None);
        assert_eq!(
            kp.provider("n1", "claude-code").as_deref(),
            Some("anthropic")
        );
        kp.note("n1", &[]);
        assert_eq!(kp.provider("n1", "claude-code"), None);
        // Bounded.
        let many: Vec<_> = (0..KIND_PROVIDERS_PER_NODE + 10)
            .map(|i| kind(&format!("k{i:03}"), "p"))
            .collect();
        kp.note("n3", &many);
        assert_eq!(kp.provider("n3", "k000").as_deref(), Some("p"));
        assert_eq!(
            kp.provider("n3", &format!("k{:03}", KIND_PROVIDERS_PER_NODE)),
            None
        );
    }

    /// The agent's provider comes before the first-party guess for a bare id (ADR-0033's order).
    #[test]
    fn the_agents_provider_comes_before_the_first_party_price() {
        let c = Catalog::from_models_dev(
            r#"{"anthropic":{"models":{"claude-x":{"cost":{"input":3,"output":15}}}},
                "reseller":{"models":{"claude-x":{"cost":{"input":4,"output":20}}}}}"#,
        )
        .unwrap();
        assert_eq!(c.price_for("claude-x", None).unwrap().input, 3_000_000);
        assert_eq!(
            c.price_for("claude-x", Some("reseller")).unwrap().input,
            4_000_000
        );
    }

    /// An override of `provider/model` is the price of the bare id the agent reports, too (it was only found by the full id).
    #[test]
    fn an_override_wins_for_the_bare_id_an_agent_reports() {
        let mut c = Catalog::from_models_dev(
            r#"{"anthropic":{"models":{"claude-x":{"cost":{"input":3,"output":15}}}},
                "reseller":{"models":{"claude-x":{"cost":{"input":4,"output":20}}}}}"#,
        )
        .unwrap();
        assert_eq!(c.price("claude-x").unwrap().input, 3_000_000, "first party");
        c.set_override(
            "anthropic/claude-x",
            Price {
                input: 1_000_000,
                output: 2_000_000,
                ..Price::default()
            },
        );
        assert_eq!(c.price("claude-x").unwrap().input, 1_000_000);
        assert_eq!(c.price("reseller/claude-x").unwrap().input, 4_000_000);
        // A private model only the owner priced is found by its bare id as well.
        c.set_override(
            "private/solo",
            Price {
                input: 7,
                ..Price::default()
            },
        );
        assert_eq!(c.price("solo").unwrap().input, 7);
    }

    #[test]
    fn the_owners_override_file_beats_the_catalog_and_bad_entries_are_counted() {
        let mut c =
            Catalog::from_models_dev(r#"{"p":{"models":{"m":{"cost":{"input":1,"output":1}}}}}"#)
                .unwrap();
        let skipped = c
            .load_overrides(
                r#"{"p/m":{"input":2.5,"output":10,"cache_read":0.25},"bad":{"input":1}}"#,
            )
            .unwrap();
        assert_eq!(skipped, 1);
        let p = c.price("p/m").unwrap();
        assert_eq!(
            (p.input, p.output, p.cache_read),
            (2_500_000, 10_000_000, 250_000)
        );
        assert!(c.load_overrides("not json").is_err());
    }

    /// t-14189: the same table is put to `scripts/update-prices.sh` by `scripts/test-update-prices.sh`.
    #[test]
    fn a_bare_model_id_takes_the_price_the_shared_table_says() {
        let cases: Value =
            serde_json::from_str(include_str!("../tests/fixtures/bare-model-prices.json")).unwrap();
        for case in cases.as_array().unwrap() {
            let c = Catalog::from_models_dev(&case["list"].to_string()).unwrap();
            assert_eq!(
                c.price("m").map(|p| p.input),
                case["input"].as_u64().map(|usd| usd * 1_000_000),
                "{}",
                case["says"]
            );
            // Under its provider's name every model keeps its price, gone or not.
            for (provider, p) in case["list"].as_object().unwrap() {
                assert_eq!(
                    c.price(&format!("{provider}/m")).map(|p| p.input),
                    p["models"]["m"]["cost"]["input"]
                        .as_u64()
                        .map(|usd| usd * 1_000_000),
                    "{}: {provider}",
                    case["says"]
                );
            }
        }
    }

    #[test]
    fn a_fetched_table_keeps_only_missing_bundled_prices_as_gone() {
        let bundled = Catalog::from_models_dev(
            r#"{"old":{"models":{"missing":{"cost":{"input":7,"output":7}},"shared":{"cost":{"input":8,"output":8}}}},"reseller":{"models":{"active":{"cost":{"input":9,"output":9}}}}}"#,
        )
        .unwrap();
        let mut fetched = Catalog::from_models_dev(
            r#"{"old":{"models":{"shared":{"cost":{"input":2,"output":2}}}},"maker":{"models":{"active":{"cost":{"input":3,"output":3}}}}}"#,
        )
        .unwrap();
        fetched.keep_missing_from(&bundled);
        assert_eq!(fetched.price("old/missing").unwrap().input, 7_000_000);
        assert!(fetched.gone.contains("old/missing"));
        assert_eq!(fetched.price("old/shared").unwrap().input, 2_000_000);
        assert!(!fetched.gone.contains("old/shared"));
        assert_eq!(fetched.price("active").unwrap().input, 3_000_000);
        assert_eq!(fetched.price("reseller/active").unwrap().input, 9_000_000);
    }

    /// A price the owner set themselves counts for the bare id also where the catalog dropped the model.
    #[test]
    fn an_owners_price_for_a_gone_model_is_no_old_price() {
        let mut c = Catalog::from_models_dev(
            r#"{"old":{"models":{"m":{"cost":{"input":7,"output":7},"gone":true}}},"shop":{"models":{"m":{"cost":{"input":3,"output":3}}}}}"#,
        )
        .unwrap();
        assert_eq!(c.price("m").unwrap().input, 3_000_000);
        c.set_override(
            "old/m",
            Price {
                input: 3_000_000,
                output: 9_000_000,
                ..Price::default()
            },
        );
        assert!(c.price("m").is_none(), "two present prices that disagree");
        assert_eq!(c.price("old/m").unwrap().output, 9_000_000);
    }

    #[test]
    fn the_bundled_table_prices_real_models() {
        assert!(Catalog::bundled()
            .price("anthropic/claude-haiku-4-5")
            .is_some());
    }

    #[test]
    fn f355_a_provider_override_also_wins_when_the_agent_reports_the_bare_model_id() {
        let mut c = Catalog::from_models_dev(
            r#"{"anthropic":{"models":{"shared":{"cost":{"input":3,"output":15}}}}}"#,
        )
        .unwrap();
        c.set_override(
            "anthropic/shared",
            Price {
                input: 1_000_000,
                output: 2_000_000,
                ..Price::default()
            },
        );
        assert_eq!(c.price("shared").unwrap().input, 1_000_000);
    }

    #[test]
    fn an_exact_provider_model_lookup_keeps_using_its_override() {
        let mut c = Catalog::from_models_dev(
            r#"{"anthropic":{"models":{"shared":{"cost":{"input":3,"output":15}}}}}"#,
        )
        .unwrap();
        c.set_override(
            "anthropic/shared",
            Price {
                input: 1_000_000,
                ..Price::default()
            },
        );
        assert_eq!(c.price("anthropic/shared").unwrap().input, 1_000_000);
    }

    #[test]
    fn f356_identical_reseller_prices_are_not_an_ambiguous_cost_guess() {
        let c = Catalog::from_models_dev(
            r#"{"reseller-a":{"models":{"shared":{"cost":{"input":1.5,"output":4}}}},
                "reseller-b":{"models":{"shared":{"cost":{"input":1.5,"output":4}}}}}"#,
        )
        .unwrap();
        assert_eq!(
            c.price("shared"),
            Some(Price {
                input: 1_500_000,
                output: 4_000_000,
                ..Price::default()
            })
        );
    }

    #[test]
    fn different_reseller_prices_remain_ambiguous() {
        let c = Catalog::from_models_dev(
            r#"{"reseller-a":{"models":{"shared":{"cost":{"input":1,"output":4}}}},
                "reseller-b":{"models":{"shared":{"cost":{"input":2,"output":4}}}}}"#,
        )
        .unwrap();
        assert_eq!(c.price("shared"), None);
    }

    #[test]
    fn f357_an_empty_override_key_cannot_price_an_agent_with_no_model() {
        let mut c = Catalog::default();
        c.load_overrides(r#"{"":{"input":1,"output":2}}"#).unwrap();
        assert_eq!(c.price(""), None);
    }

    #[test]
    fn a_named_private_model_override_remains_usable() {
        let mut c = Catalog::default();
        c.load_overrides(r#"{"private/model":{"input":1,"output":2}}"#)
            .unwrap();
        assert_eq!(c.price("private/model").unwrap().output, 2_000_000);
    }

    #[test]
    fn f358_a_price_that_cannot_fit_in_micro_usd_is_not_silently_clamped() {
        let c = Catalog::from_models_dev(
            r#"{"p":{"models":{"too-large":{"cost":{"input":1e300,"output":1}}}}}"#,
        )
        .unwrap();
        assert_eq!(c.price("p/too-large"), None);
    }

    #[test]
    fn a_large_representable_price_remains_usable() {
        let c = Catalog::from_models_dev(
            r#"{"p":{"models":{"large":{"cost":{"input":1000000000000,"output":1}}}}}"#,
        )
        .unwrap();
        assert_eq!(c.price("p/large").unwrap().input, 1_000_000_000_000_000_000);
    }

    #[test]
    fn f359_cost_estimation_saturates_when_all_four_products_overflow_the_u128_sum() {
        let mut c = Catalog::default();
        c.set_override(
            "max/model",
            Price {
                input: u64::MAX,
                output: u64::MAX,
                cache_read: u64::MAX,
                cache_write: u64::MAX,
            },
        );
        assert_eq!(
            c.cost(
                "max/model",
                &usage(u64::MAX, u64::MAX, u64::MAX, u64::MAX),
                None
            ),
            Some(Cost::Estimated(u64::MAX))
        );
    }

    #[test]
    fn one_extreme_cost_product_keeps_saturating_to_the_public_u64_result() {
        let mut c = Catalog::default();
        c.set_override(
            "max/model",
            Price {
                input: u64::MAX,
                ..Price::default()
            },
        );
        assert_eq!(
            c.cost("max/model", &usage(u64::MAX, 0, 0, 0), None),
            Some(Cost::Estimated(u64::MAX))
        );
    }

    #[test]
    fn verifies_f355_bare_lookup_overrides_for_first_party_sole_and_competing_providers() {
        let mut c = Catalog::from_models_dev(
            r#"{"anthropic":{"models":{"first":{"cost":{"input":3,"output":3}},"shared":{"cost":{"input":4,"output":4}}}},
                "reseller":{"models":{"solo":{"cost":{"input":5,"output":5}},"shared":{"cost":{"input":6,"output":6}}}}}"#,
        )
        .unwrap();
        for (model, input) in [
            ("anthropic/first", 1_000_000),
            ("reseller/solo", 2_000_000),
            ("anthropic/shared", 3_000_000),
        ] {
            c.set_override(
                model,
                Price {
                    input,
                    ..Price::default()
                },
            );
        }
        assert_eq!(c.price("first").unwrap().input, 1_000_000);
        assert_eq!(c.price("solo").unwrap().input, 2_000_000);
        assert_eq!(c.price("shared").unwrap().input, 3_000_000);
    }

    #[test]
    fn verifies_f356_identical_prices_across_two_three_and_zero_cost_providers() {
        for raw in [
            r#"{"a":{"models":{"m":{"cost":{"input":1,"output":2}}}},"b":{"models":{"m":{"cost":{"input":1,"output":2}}}}}"#,
            r#"{"a":{"models":{"m":{"cost":{"input":0.25,"output":0.5}}}},"b":{"models":{"m":{"cost":{"input":0.25,"output":0.5}}}},"c":{"models":{"m":{"cost":{"input":0.25,"output":0.5}}}}}"#,
            r#"{"a":{"models":{"m":{"cost":{"input":0,"output":0}}}},"b":{"models":{"m":{"cost":{"input":0,"output":0}}}}}"#,
        ] {
            let c = Catalog::from_models_dev(raw).unwrap();
            assert!(c.price("m").is_some(), "{raw}");
        }
    }

    #[test]
    fn verifies_f357_empty_models_stay_unpriced_across_direct_file_and_cost_lookups() {
        let mut direct = Catalog::default();
        direct.set_override(
            "",
            Price {
                input: 1,
                output: 2,
                ..Price::default()
            },
        );
        assert_eq!(direct.price(""), None);

        let mut file = Catalog::default();
        file.load_overrides(r#"{"":{"input":3,"output":4}}"#)
            .unwrap();
        assert_eq!(file.price(""), None);
        assert_eq!(
            file.cost("", &usage(1_000_000, 1_000_000, 0, 0), None),
            None
        );
    }

    #[test]
    fn verifies_f358_out_of_range_prices_across_integer_decimal_and_exponent_forms() {
        for raw in ["1e300", "18446744073709.552", "100000000000000000000"] {
            let value: Value = serde_json::from_str(raw).unwrap();
            assert_eq!(micro(&value), None, "{raw}");
        }
        let value: Value = serde_json::from_str("1000000000000").unwrap();
        assert_eq!(micro(&value), Some(1_000_000_000_000_000_000));
    }

    #[test]
    fn verifies_f359_saturation_across_two_four_and_near_max_product_sums() {
        let mut c = Catalog::default();
        c.set_override(
            "max/model",
            Price {
                input: u64::MAX,
                output: u64::MAX,
                cache_read: u64::MAX,
                cache_write: u64::MAX,
            },
        );
        for usage in [
            usage(u64::MAX, u64::MAX, 0, 0),
            usage(u64::MAX, u64::MAX, u64::MAX, u64::MAX),
            usage(u64::MAX - 1, u64::MAX - 1, u64::MAX - 1, 0),
        ] {
            assert_eq!(
                c.cost("max/model", &usage, None),
                Some(Cost::Estimated(u64::MAX))
            );
        }
    }

    #[test]
    fn f360_the_unpriced_record_counter_saturates_instead_of_overflowing() {
        let mut totals = Totals {
            unpriced_records: u64::MAX,
            ..Totals::default()
        };
        totals.add(&Usage::default(), None);
        assert_eq!(totals.unpriced_records, u64::MAX);
    }

    #[test]
    fn the_unpriced_record_counter_still_reaches_its_maximum() {
        let mut totals = Totals {
            unpriced_records: u64::MAX - 1,
            ..Totals::default()
        };
        totals.add(&Usage::default(), None);
        assert_eq!(totals.unpriced_records, u64::MAX);
    }

    #[test]
    fn f361_decimal_prices_round_exactly_at_a_half_micro_usd() {
        let c = Catalog::from_models_dev(
            r#"{"p":{"models":{"half":{"cost":{"input":0.0001245,"output":0.0001245}}}}}"#,
        )
        .unwrap();
        assert_eq!(c.price("p/half").unwrap().input, 125);
    }

    #[test]
    fn a_decimal_price_below_the_half_micro_usd_still_rounds_down() {
        let c = Catalog::from_models_dev(
            r#"{"p":{"models":{"low":{"cost":{"input":0.0001244,"output":0.0001244}}}}}"#,
        )
        .unwrap();
        assert_eq!(c.price("p/low").unwrap().input, 124);
    }

    #[test]
    fn f362_a_nested_model_id_is_not_mistaken_for_its_last_path_segment() {
        let c = Catalog::from_models_dev(
            r#"{"reseller":{"models":{"org/shared":{"cost":{"input":1,"output":2}}}}}"#,
        )
        .unwrap();
        assert_eq!(c.price("shared"), None);
    }

    #[test]
    fn a_nested_model_id_remains_available_by_its_complete_catalog_key() {
        let c = Catalog::from_models_dev(
            r#"{"reseller":{"models":{"org/shared":{"cost":{"input":1,"output":2}}}}}"#,
        )
        .unwrap();
        assert_eq!(c.price("reseller/org/shared").unwrap().input, 1_000_000);
    }

    #[test]
    fn f363_a_present_but_invalid_cache_price_does_not_become_a_free_cache_price() {
        let c = Catalog::from_models_dev(
            r#"{"p":{"models":{"bad-cache":{"cost":{"input":1,"output":2,"cache_read":-1}}}}}"#,
        )
        .unwrap();
        assert_eq!(c.price("p/bad-cache"), None);
    }

    #[test]
    fn a_missing_cache_price_still_means_no_separate_cache_charge() {
        let c = Catalog::from_models_dev(
            r#"{"p":{"models":{"no-cache":{"cost":{"input":1,"output":2}}}}}"#,
        )
        .unwrap();
        assert_eq!(c.price("p/no-cache").unwrap().cache_read, 0);
    }

    #[test]
    fn f364_a_unique_provider_override_can_price_the_usual_bare_model_id() {
        let mut c = Catalog::default();
        c.set_override(
            "private/solo",
            Price {
                input: 7,
                output: 9,
                ..Price::default()
            },
        );
        assert_eq!(c.price("solo").unwrap().input, 7);
    }

    #[test]
    fn a_provider_override_remains_available_by_its_complete_key() {
        let mut c = Catalog::default();
        c.set_override(
            "private/solo",
            Price {
                input: 7,
                ..Price::default()
            },
        );
        assert_eq!(c.price("private/solo").unwrap().input, 7);
    }

    #[test]
    fn verifies_f360_unpriced_counts_across_normal_near_max_and_saturated_totals() {
        for (starting, additions, expected) in [
            (0, 3, 3),
            (u64::MAX - 1, 1, u64::MAX),
            (u64::MAX, 2, u64::MAX),
        ] {
            let mut totals = Totals {
                unpriced_records: starting,
                ..Totals::default()
            };
            for _ in 0..additions {
                totals.add(&Usage::default(), None);
            }
            assert_eq!(totals.unpriced_records, expected);
        }
    }

    #[test]
    fn verifies_f361_exact_rounding_across_tiny_decimal_scientific_and_below_half_prices() {
        for (raw, expected) in [
            ("0.0000005", 1),
            ("0.0001245", 125),
            ("1.245e-4", 125),
            ("0.0001244999", 124),
        ] {
            let value: Value = serde_json::from_str(raw).unwrap();
            assert_eq!(micro(&value), Some(expected), "{raw}");
        }
    }

    #[test]
    fn verifies_f362_nested_ids_across_one_many_and_zero_inner_slashes() {
        let c = Catalog::from_models_dev(
            r#"{"reseller":{"models":{
                "org/shared":{"cost":{"input":1,"output":2}},
                "a/b/deep":{"cost":{"input":3,"output":4}},
                "plain":{"cost":{"input":5,"output":6}}
            }}}"#,
        )
        .unwrap();
        assert_eq!(c.price("shared"), None);
        assert_eq!(c.price("deep"), None);
        assert_eq!(c.price("reseller/org/shared").unwrap().input, 1_000_000);
        assert_eq!(c.price("reseller/a/b/deep").unwrap().input, 3_000_000);
        assert_eq!(c.price("plain").unwrap().input, 5_000_000);
    }

    #[test]
    fn verifies_f363_invalid_cache_prices_across_negative_non_numeric_and_overflow_values() {
        let c = Catalog::from_models_dev(
            r#"{"p":{"models":{
                "negative":{"cost":{"input":1,"output":2,"cache_read":-1}},
                "text":{"cost":{"input":1,"output":2,"cache_write":"free"}},
                "overflow":{"cost":{"input":1,"output":2,"cache_read":1e300}},
                "missing":{"cost":{"input":1,"output":2}}
            }}}"#,
        )
        .unwrap();
        for model in ["negative", "text", "overflow"] {
            assert_eq!(c.price(&format!("p/{model}")), None, "{model}");
        }
        assert_eq!(c.price("p/missing").unwrap().cache_read, 0);
    }

    #[test]
    fn verifies_f364_override_only_bare_lookups_for_unique_equal_ambiguous_and_first_party_prices()
    {
        let mut c = Catalog::default();
        for (model, input) in [
            ("private/unique", 1),
            ("reseller-a/equal", 2),
            ("reseller-b/equal", 2),
            ("reseller-a/ambiguous", 3),
            ("reseller-b/ambiguous", 4),
            ("openai/first-party", 5),
            ("reseller/first-party", 6),
        ] {
            c.set_override(
                model,
                Price {
                    input,
                    ..Price::default()
                },
            );
        }
        assert_eq!(c.price("unique").unwrap().input, 1);
        assert_eq!(c.price("equal").unwrap().input, 2);
        assert_eq!(c.price("ambiguous"), None);
        assert_eq!(c.price("first-party").unwrap().input, 5);
    }

    #[test]
    fn f365_a_present_invalid_override_cache_price_cannot_silently_become_free() {
        let mut c = Catalog::default();
        let skipped = c
            .load_overrides(r#"{"private/model":{"input":1,"output":2,"cache_read":-1}}"#)
            .unwrap();
        assert_eq!(skipped, 1);
        assert_eq!(c.price("private/model"), None);
    }

    #[test]
    fn a_missing_override_cache_price_still_means_no_separate_cache_charge() {
        let mut c = Catalog::default();
        assert_eq!(
            c.load_overrides(r#"{"private/model":{"input":1,"output":2}}"#)
                .unwrap(),
            0
        );
        assert_eq!(c.price("private/model").unwrap().cache_read, 0);
    }

    #[test]
    fn f366_a_representable_decimal_with_many_insignificant_zeroes_is_not_rejected() {
        let value: Value = serde_json::from_str("0.000000000000000000001e21").unwrap();
        assert_eq!(micro(&value), Some(1_000_000));
    }

    #[test]
    fn an_ordinary_representable_exponent_price_remains_usable() {
        let value: Value = serde_json::from_str("1e-6").unwrap();
        assert_eq!(micro(&value), Some(1));
    }

    #[test]
    fn verifies_f365_override_cache_prices_across_negative_text_overflow_and_missing_values() {
        let mut c = Catalog::default();
        let skipped = c
            .load_overrides(
                r#"{
                    "private/negative":{"input":1,"output":2,"cache_read":-1},
                    "private/text":{"input":1,"output":2,"cache_write":"free"},
                    "private/overflow":{"input":1,"output":2,"cache_read":1e300},
                    "private/missing":{"input":1,"output":2}
                }"#,
            )
            .unwrap();
        assert_eq!(skipped, 3);
        for model in ["negative", "text", "overflow"] {
            assert_eq!(c.price(&format!("private/{model}")), None, "{model}");
        }
        assert_eq!(c.price("private/missing").unwrap().cache_read, 0);
    }

    #[test]
    fn verifies_f366_insignificant_zeroes_across_positive_zero_fractional_and_integer_forms() {
        for (raw, expected) in [
            ("0.000000000000000000001e21", 1_000_000),
            ("0e2147483647", 0),
            ("0.000000000000000000005e20", 500_000),
            ("100000000000000000000e-20", 1_000_000),
        ] {
            let value: Value = serde_json::from_str(raw).unwrap();
            assert_eq!(micro(&value), Some(expected), "{raw}");
        }
    }

    #[test]
    fn cost_saturates_without_overflow_on_extreme_usage_and_prices() {
        let mut c = Catalog::from_models_dev("{}").unwrap();
        c.set_override(
            "big",
            Price {
                input: u64::MAX,
                output: u64::MAX,
                ..Price::default()
            },
        );
        let cost = c.cost(
            "big",
            &Usage {
                input_tokens: u64::MAX,
                output_tokens: u64::MAX,
                cache_read_tokens: 0,
                cache_write_tokens: 0,
            },
            None,
        );
        assert_eq!(cost, Some(Cost::Estimated(u64::MAX)));
    }

    #[test]
    fn costs_round_once_after_combining_all_four_token_classes() {
        let mut catalog = Catalog::default();
        catalog.set_override(
            "tiny",
            Price {
                input: 1,
                output: 2,
                cache_read: 3,
                cache_write: 4,
            },
        );
        // The last three components contribute 0.45 micro-USD together.
        for (input, expected) in [
            (49_999, 0),
            (50_000, 1),
            (50_001, 1),
            (1_049_999, 1),
            (1_050_000, 2),
        ] {
            let tokens = usage(input, 50_000, 50_000, 50_000);
            assert_eq!(
                catalog.cost("tiny", &tokens, None),
                Some(Cost::Estimated(expected)),
                "{input}"
            );
        }
    }

    #[test]
    fn reported_zero_is_priced_and_all_usage_counts_even_without_a_price() {
        let catalog = Catalog::from_models_dev(CATALOG).unwrap();
        let mut totals = Totals::default();
        let tokens = usage(1, 2, 3, 4);
        let zero = catalog.cost("anthropic/claude-x", &tokens, Some(0));
        assert_eq!(zero, Some(Cost::Reported(0)));
        totals.add(&tokens, zero);
        totals.add(&usage(10, 20, 30, 40), None);
        totals.add(&usage(100, 200, 300, 400), Some(Cost::Estimated(7)));
        assert_eq!(
            totals,
            Totals {
                usage: usage(111, 222, 333, 444),
                reported_micro_usd: 0,
                estimated_micro_usd: 7,
                unpriced_records: 1
            }
        );
    }

    #[test]
    fn each_counter_saturates_independently_of_the_combined_cost() {
        let max = u64::MAX;
        let mut totals = Totals::default();
        totals.add(
            &usage(max - 1, max - 2, max - 3, max - 4),
            Some(Cost::Reported(max - 2)),
        );
        totals.add(&usage(2, 2, 2, 2), Some(Cost::Estimated(3)));
        assert_eq!(totals.total_micro_usd(), max);
        assert_eq!(totals.usage, usage(max, max, max - 1, max - 2));
        totals.add(&usage(0, 1, 2, 3), Some(Cost::Reported(4)));
        totals.add(&Usage::default(), Some(Cost::Estimated(5)));
        assert_eq!(totals.usage, usage(max, max, max, max));
        assert_eq!(totals.reported_micro_usd, max);
        assert_eq!(totals.estimated_micro_usd, 8);
        assert_eq!(totals.total_micro_usd(), max);
    }

    #[test]
    fn only_valid_kind_provider_pairs_consume_the_machines_slots() {
        let pair = |kind: &str, provider: &str| agora_protocol::v1::AgentKind {
            kind: kind.into(),
            provider: provider.into(),
            ..Default::default()
        };
        let longest_kind = "k".repeat(64);
        let longest_provider = format!("{}-2", "p".repeat(30));
        let mut kinds = vec![
            pair(&"k".repeat(65), "ok"),
            pair("too-long", &"p".repeat(33)),
            pair(&longest_kind, &longest_provider),
        ];
        kinds.extend((1..=128).map(|i| pair(&format!("k{i}"), "other")));
        let providers = KindProviders::default();
        providers.note("n", &kinds);
        assert_eq!(providers.provider("n", &"k".repeat(65)), None);
        assert_eq!(providers.provider("n", "too-long"), None);
        assert_eq!(
            providers.provider("n", &longest_kind),
            Some(longest_provider)
        );
        assert_eq!(providers.provider("n", "k127").as_deref(), Some("other"));
        assert_eq!(providers.provider("n", "k128"), None);
    }
}
