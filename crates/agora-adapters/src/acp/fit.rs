//! Bounding what the bridge sends the node: config, tool output and arguments, and lines cut to fit `MAX_LINE` (ADR-0090, ADR-0111).

use super::*;

/// ADR-0090: the most config options passed on, and the most choices of one; the node bounds them again.
pub(super) const CONFIG_OPTIONS_MAX: usize = 64;
pub(super) const CONFIG_CHOICES_MAX: usize = 64;
/// ADR-0090: the most slash commands passed on.
pub(super) const COMMANDS_MAX: usize = 100;
/// ADR-0090: the most paths of one tool call passed on.
pub(super) const LOCATIONS_MAX: usize = 64;
/// ADR-0090: a tool's output is cut here (head and tail kept) before secrets are removed; the node cuts it to its own cap after.
pub(super) const OUTPUT_MAX: usize = 64 * 1024;
/// Audit F54: a tool call's arguments and a diff are cut here (head and tail kept), and a rich plan to this many entries of this much
/// text (each is sent twice, as a step and as an entry), so an ordinary item stays far below `MAX_LINE` on its way to the node,
/// whose host drops a longer line whole; [`fit_line`] enforces the bound on the line itself. The node keeps less of each (16 KiB, 64
/// entries of 512 bytes).
pub(super) const ARGUMENTS_MAX: usize = 64 * 1024;
pub(super) const DIFF_MAX: usize = 64 * 1024;
pub(super) const PLAN_ENTRIES_MAX: usize = 256;
pub(super) const PLAN_TEXT_MAX: usize = 4096;

/// Audit F54 (review of #920): a string at most this long is never cut by [`fit_line`].
pub(super) const FIT_FLOOR: usize = 256;
/// Audit F54 (Codex review of #920): the longest session id the bridge accepts, from the agent (`session/new`, `session/load`) or
/// from the node (`resumeSessionId`). Longer ones are refused, not cut: an item cut down to strings of `FIT_FLOOR` bytes and lists of
/// one element is then a few KiB, so [`fit_line`] always finds a line that fits.
pub(super) const SESSION_ID_MAX: usize = 1024;

/// ADR-0111: where the bridge cut the strings of one `chat/append` item, each as a JSON pointer into the item's params (the `field`
/// of a `cuts` entry) and the byte offset in that string, as sent, where text was removed (its `at`).
pub(super) type Cuts = Vec<(String, usize)>;

/// A JSON pointer token for an object key (RFC 6901: `~` written `~0`, `/` written `~1`).
pub(super) fn pointer_token(key: &str) -> std::borrow::Cow<'_, str> {
    if key.contains(['~', '/']) {
        key.replace('~', "~0").replace('/', "~1").into()
    } else {
        key.into()
    }
}

/// ADR-0111: the `cuts` entries of an item, at most [`crate::host::MAX_ITEM_CUTS`]. The node reads a plan with `entries` from its
/// entries only, so a place in one of its `steps` (the same text sent twice) is left out, as the node would ignore it. Should an item
/// hold more places than the node reads, the places in the item's own strings come first and then those of its list's elements in
/// order. Only a tool call the bridge did not halve can: its arguments and output cut and more than 62 of its 64 location paths
/// (a title is only cut by halving, which also halves the locations to at most 32), so the places of locations 62 and 63 are left
/// out. That is harmless: the node keeps only the head and tail of each path (`MAX_PATH_BYTES`, 1 KiB), never the bridge's place
/// in the middle of a path of over 4 KiB.
pub(super) fn cuts_value(params: &Value, cuts: &Cuts) -> Value {
    let entries = params.pointer("/plan/entries").is_some();
    let mut kept: Vec<(usize, &str, usize)> = cuts
        .iter()
        .filter(|(field, _)| !(entries && field.starts_with("/plan/steps/")))
        .map(|(field, at)| {
            // A place in the `n`th element of a list ranks after every place outside one, and after those of earlier elements.
            let element = field
                .split('/')
                .find_map(|t| t.parse::<usize>().ok())
                .map_or(0, |n| n.saturating_add(1));
            (element, field.as_str(), *at)
        })
        .collect();
    kept.sort_unstable();
    kept.dedup();
    Value::Array(
        kept.into_iter()
            .take(crate::host::MAX_ITEM_CUTS)
            .map(|(_, field, at)| json!({"field": field, "at": at}))
            .collect(),
    )
}

/// A `chat/append` line with `params`, serialized as the node will read it. The per-field caps above count decoded bytes, while
/// JSON escaping can make each one up to six bytes and a rich plan carries its text twice, so the bound is enforced here on the
/// complete line, envelope and escaping included: while it is longer than `MAX_LINE`, every string of the item longer than
/// `FIT_FLOOR` (head and tail kept) and every list of more than one element is cut to half, the session id excepted. A line that
/// fits, which is every ordinary one, is sent as it is. Cutting ends once nothing is left to cut; with the session id at most
/// `SESSION_ID_MAX` the line then fits. Should it not, `Err` with the length reached: the caller drops the item and logs why, so an
/// overlong line is never sent.
///
/// ADR-0111: `cuts` are the places the bridge already cut the item's strings; each halving adds its own place and moves the earlier
/// ones of that string, and the line carries them all as `cuts` (counted in its length), so the node knows every place text was
/// removed. An item without places is sent without `cuts`, byte for byte as before, and so is every item when `cuts` is `None` (a
/// node without `chat.rich`, which predates ADR-0111).
pub(super) fn fit_line(params: Value, cuts: Option<Cuts>) -> Result<String, usize> {
    let report = cuts.is_some();
    let mut cuts = cuts.unwrap_or_default();
    let mut line = json!({"jsonrpc": "2.0", "method": "chat/append", "params": params});
    loop {
        if report {
            // Written again each round: a halving that drops every element that held a place leaves none, and then no `cuts`.
            let list = cuts_value(&line["params"], &cuts);
            if let Some(params) = line.get_mut("params").and_then(Value::as_object_mut) {
                if list.as_array().is_some_and(|l| !l.is_empty()) {
                    params.insert("cuts".to_string(), list);
                } else {
                    params.remove("cuts");
                }
            }
        }
        let text = line.to_string();
        if text.len() <= MAX_LINE {
            return Ok(text);
        }
        let Some(params) = line.get_mut("params").and_then(Value::as_object_mut) else {
            return Err(text.len());
        };
        let mut halved = false;
        let mut at = String::new();
        for (k, v) in params.iter_mut() {
            if k != "sessionId" && k != "cuts" {
                at.clear();
                at.push('/');
                at.push_str(&pointer_token(k));
                halved |= halve(v, &mut at, &mut cuts);
            }
        }
        if !halved {
            return Err(text.len());
        }
    }
}

/// Cuts every string in `v` (at the JSON pointer `at`) longer than `FIT_FLOOR` and every list of more than one element to half;
/// whether anything was cut. ADR-0111: the place of each string's cut is added to `cuts` and its earlier places moved
/// ([`moved_cuts`]); the places in the elements a list loses go with them.
pub(super) fn halve(v: &mut Value, at: &mut String, cuts: &mut Cuts) -> bool {
    match v {
        Value::String(s) if s.len() > FIT_FLOOR => {
            let max = s.len() / 2;
            let (kept, place) = crate::text::cap_middle(std::mem::take(s), max);
            *s = kept;
            if let Some((head, tail)) = place {
                moved_cuts(cuts, at, head, tail);
            }
            true
        }
        Value::Array(a) => {
            let keep = a.len().div_ceil(2);
            let mut halved = a.len() > keep;
            a.truncate(keep);
            dropped_elements(cuts, at, keep);
            let base = at.len();
            for (i, e) in a.iter_mut().enumerate() {
                at.push('/');
                at.push_str(&i.to_string());
                halved |= halve(e, at, cuts);
                at.truncate(base);
            }
            halved
        }
        Value::Object(o) => {
            let base = at.len();
            let mut halved = false;
            for (k, e) in o.iter_mut() {
                at.push('/');
                at.push_str(&pointer_token(k));
                halved |= halve(e, at, cuts);
                at.truncate(base);
            }
            halved
        }
        _ => false,
    }
}

/// ADR-0111: the places in the string at `field` once the bytes `head..tail` of it are removed: one before `head` stays, one at or
/// after `tail` moves back by what was removed, one inside the removed bytes is now `head` (text was removed there before and still
/// is), and `head` itself is the new place.
pub(super) fn moved_cuts(cuts: &mut Cuts, field: &str, head: usize, tail: usize) {
    for (f, place) in cuts.iter_mut() {
        if f == field {
            *place = if *place <= head {
                *place
            } else if *place >= tail {
                *place - (tail - head)
            } else {
                head
            };
        }
    }
    cuts.push((field.to_string(), head));
    cuts.sort_unstable();
    cuts.dedup();
}

/// ADR-0111: the places in the elements of the list at `list` from index `keep` on, which it no longer has, are dropped.
pub(super) fn dropped_elements(cuts: &mut Cuts, list: &str, keep: usize) {
    cuts.retain(|(field, _)| {
        let index = field
            .strip_prefix(list)
            .and_then(|rest| rest.strip_prefix('/'))
            .map(|rest| rest.split('/').next().unwrap_or(rest));
        index
            .and_then(|i| i.parse::<usize>().ok())
            .is_none_or(|i| i < keep)
    });
}

/// ADR-0090: ACP `configOptions` as adapter-protocol options (`session/config`): `{id, name, description, category, type, current,
/// choices[], skipsPermissions}`, bounded. Choices of a grouped select are flattened. `skipsPermissions` follows `perm` (the
/// agent's category and words, with an unknown value in a permission option counted as skipping); for a boolean it is set on the
/// option, for a select on each choice.
pub(super) fn acp_config(list: Option<&Value>) -> Vec<Value> {
    let text =
        |o: &Value, k: &str, max: usize| clip(o.get(k).and_then(Value::as_str).unwrap_or(""), max);
    let choice = |category: Category, option: (&str, &str), o: &Value| -> Option<Value> {
        let id = o.get("value")?.as_str()?;
        if id.is_empty() || id.len() > OPTION_ID_MAX {
            return None;
        }
        let name = text(o, "name", OPTION_NAME_MAX);
        let description = text(o, "description", OPTION_DESCRIPTION_MAX);
        let mut v = json!({"id": id, "name": name, "description": description});
        if perm::value_skips(category, option, (id, &name, &description)) {
            v["skipsPermissions"] = json!(true);
        }
        Some(v)
    };
    list.and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|o| {
                    let id = o.get("id")?.as_str()?;
                    if id.is_empty() || id.len() > OPTION_ID_MAX {
                        return None;
                    }
                    let name = text(o, "name", OPTION_NAME_MAX);
                    let description = text(o, "description", OPTION_DESCRIPTION_MAX);
                    let word = o
                        .get("category")
                        .and_then(Value::as_str)
                        .map(|c| clip(c, 40));
                    let category = Category::from_acp(word.as_deref());
                    let mut v = json!({"id": id, "name": name, "description": description,
                                       "category": word.clone().unwrap_or_default()});
                    if o.get("type").and_then(Value::as_str) == Some("boolean") {
                        v["type"] = json!("boolean");
                        v["current"] = json!(o
                            .get("currentValue")
                            .and_then(Value::as_bool)
                            .unwrap_or(false)
                            .to_string());
                        v["choices"] = json!([]);
                        if perm::boolean_skips(category, (id, &name), &description) {
                            v["skipsPermissions"] = json!(true);
                        }
                    } else {
                        v["type"] = json!("select");
                        v["current"] = json!(clip(
                            o.get("currentValue").and_then(Value::as_str).unwrap_or(""),
                            OPTION_ID_MAX
                        ));
                        let flat: Vec<&Value> = o
                            .get("options")
                            .and_then(Value::as_array)
                            .map(|l| {
                                l.iter()
                                    .flat_map(|x| {
                                        match x.get("options").and_then(Value::as_array) {
                                            Some(group) => group.iter().collect::<Vec<_>>(),
                                            None => vec![x],
                                        }
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        v["choices"] = json!(flat
                            .into_iter()
                            .filter_map(|c| choice(category, (id, &name), c))
                            .take(CONFIG_CHOICES_MAX)
                            .collect::<Vec<_>>());
                    }
                    Some(v)
                })
                .take(CONFIG_OPTIONS_MAX)
                .collect()
        })
        .unwrap_or_default()
}

/// ADR-0090: the text a tool call produced, from an ACP `content` array (`content` blocks of type text) or, failing that, its
/// `rawOutput`: bounded, with anything that looks like a secret replaced (the same removal as for a stderr tail), and the place it
/// was cut, if it was. `None` when the update carries neither.
pub(super) fn tool_output(u: &Value) -> Option<(String, Option<usize>)> {
    let from_content = u.get("content").and_then(Value::as_array).map(|a| {
        a.iter()
            .filter(|c| c.get("type").and_then(Value::as_str) == Some("content"))
            .filter_map(|c| c.pointer("/content/text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join("\n")
    });
    let raw = u
        .get("rawOutput")
        .filter(|v| !v.is_null())
        .map(|v| match v {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        });
    // Text blocks win; a diff-only `content` carries no output (the diff has its own item), so `rawOutput` is used, or nothing.
    let text = match (from_content, raw) {
        (Some(c), _) if !c.is_empty() => c,
        (_, Some(r)) => r,
        _ => return None,
    };
    Some(bounded_output_at(&text))
}

/// What the bridge sends of a tool's output: cleaned as the node cleans it (`crate::text`, as prose), what looks like a secret
/// replaced, then cut to `OUTPUT_MAX` (head and tail kept). Cleaned and redacted before the cut, so nothing after it changes the
/// output's length: the node, which keeps less of it (16 KiB, head and tail) and cleans it to the same text, never keeps the place
/// this cut joins, where a value of the node's secrets would leave a piece on each side (review of #1103, rounds 2 and 3).
pub fn bounded_output(text: &str) -> String {
    bounded_output_at(text).0
}

/// [`bounded_output`] and the place it cut the output, if it did (ADR-0111: reported to the node).
pub(super) fn bounded_output_at(text: &str) -> (String, Option<usize>) {
    let clean = crate::text::strip_controls(text, crate::text::Style::Prose);
    cut_kept(redact(&clean), OUTPUT_MAX)
}

/// A tool call's arguments as the bridge sends them: cleaned as the node cleans arguments (as code), then cut to `ARGUMENTS_MAX`,
/// for the same reason as [`bounded_output`]; and the place of the cut, if any.
pub(super) fn bounded_arguments(raw: &str) -> (String, Option<usize>) {
    cut_kept(
        crate::text::strip_controls(raw, crate::text::Style::Code),
        ARGUMENTS_MAX,
    )
}

/// A plan step as the bridge sends it: cleaned as the node cleans a step, then cut to `max` (the node keeps 512 bytes of it, head
/// and tail, so it never keeps this cut's place; `usize::MAX`: not cut); and the place of the cut, if any.
pub(super) fn bounded_step(text: &str, max: usize) -> (String, Option<usize>) {
    cut_kept(
        crate::text::strip_controls(text, crate::text::Style::Step),
        max,
    )
}

/// [`crate::text::cap_middle`], with the place in what it returns where it removed text, if it did. The callers clean (and redact)
/// first, so the node, which keeps less of each field, does not keep this place either; it is reported all the same (ADR-0111: a
/// bridge that declares `chat.cuts` reports every cut it makes).
pub(super) fn cut_kept(text: String, max: usize) -> (String, Option<usize>) {
    let (kept, place) = crate::text::cap_middle(text, max);
    (kept, place.map(|(head, _)| head))
}
