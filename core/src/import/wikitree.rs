//! WikiTree lookups: who can be looked up, the request URLs, and the answers turned into a tree
//! for [`crate::compare`]. No networking: the app fetches the URLs. See `docs/wikitree.md`.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value};

use crate::compare::describe_person;
use crate::date::{DatePoint, FuzzyDate};
use crate::edit::IdSource;
use crate::model::{
    Event, Gender, Id, Meta, ParentSet, Partnership, PartnershipKind, Person, Timestamp, Tree,
    sorted,
};

pub const API: &str = "https://api.wikitree.com/api.php";
pub const APP_ID: &str = "Famille";
const FIELDS: &str = "Id,Name,FirstName,MiddleName,LastNameAtBirth,LastNameCurrent,Nicknames,\
Prefix,Suffix,BirthDate,DeathDate,BirthLocation,DeathLocation,Gender,IsLiving,Father,Mother,\
DataStatus,Spouses";
/// The relatives' maps inside a profile; their profiles are collected on their own.
const RELATIVES: [&str; 4] = ["Parents", "Children", "Siblings", "Spouses"];

/// Whether a person may be looked up: named, not a pet, and dead or born over 100 years ago.
pub fn can_look_up(p: &Person, this_year: i32) -> bool {
    let born_long_ago = p
        .birth
        .date
        .as_ref()
        .and_then(|d| d.sort_point().year)
        .is_some_and(|y| this_year - y > 100);
    p.pet.is_none()
        && !first_name(p).is_empty()
        && !search_surname(p).is_empty()
        && (p.is_deceased() || born_long_ago)
}

fn first_name(p: &Person) -> &str {
    let given = if p.name.given.trim().is_empty() {
        &p.name.birth_given
    } else {
        &p.name.given
    };
    given.split_whitespace().next().unwrap_or("")
}

fn search_surname(p: &Person) -> &str {
    if p.name.birth_surname.trim().is_empty() {
        p.name.surname.trim()
    } else {
        p.name.birth_surname.trim()
    }
}

/// Percent-encodes everything but RFC 3986 unreserved characters.
fn encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn url(params: &[(&str, String)]) -> String {
    let mut s = format!("{API}?appId={APP_ID}");
    for (k, v) in params {
        s.push('&');
        s.push_str(k);
        s.push('=');
        s.push_str(&encode(v));
    }
    s
}

/// The search for a person; `None` without a first name and surname.
pub fn search_url(p: &Person) -> Option<String> {
    let (first, last) = (first_name(p), search_surname(p));
    if first.is_empty() || last.is_empty() {
        return None;
    }
    let mut params = vec![
        ("action", "searchPerson".to_owned()),
        ("FirstName", first.to_owned()),
        ("LastName", last.to_owned()),
    ];
    let year = |e: &Event| {
        e.date
            .as_ref()
            .and_then(|d| d.sort_point().year)
            .filter(|y| *y > 0)
    };
    let (born, died) = (year(&p.birth), year(&p.death));
    if let Some(y) = born {
        params.push(("BirthDate", format!("{y:04}-01-01")));
    }
    if let Some(y) = died {
        params.push(("DeathDate", format!("{y:04}-01-01")));
    }
    if born.is_some() || died.is_some() {
        params.push(("dateSpread", "2".into()));
    }
    match p.gender {
        Some(Gender::Male) => params.push(("Gender", "Male".into())),
        Some(Gender::Female) => params.push(("Gender", "Female".into())),
        _ => {}
    }
    params.push(("limit", "10".into()));
    params.push(("fields", FIELDS.into()));
    Some(url(&params))
}

/// The two requests for a profile's family: their nuclear family (parents, partners, children,
/// siblings), and three generations of ancestors. Asked separately: together, WikiTree returns
/// the nuclear family of every ancestor too.
pub fn family_urls(key: &str) -> [String; 2] {
    let people = |extra: (&'static str, &str)| {
        url(&[
            ("action", "getPeople".into()),
            ("keys", key.into()),
            (extra.0, extra.1.into()),
            ("fields", FIELDS.into()),
        ])
    };
    [people(("nuclear", "1")), people(("ancestors", "3"))]
}

/// The WikiTree profile web page, for "Open on WikiTree".
pub fn profile_page(key: &str) -> String {
    format!("https://www.wikitree.com/wiki/{}", encode(key))
}

// ---- Answers --------------------------------------------------------------------------------

/// One search result to choose from.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    /// The WikiTree ID, e.g. `Hart-1234`.
    pub key: String,
    /// "Joseph Hart (1871–1932)".
    pub title: String,
    /// The birthplace, or empty.
    pub detail: String,
}

fn parse(json: &str) -> Result<Value, String> {
    serde_json::from_str(json).map_err(|e| format!("WikiTree's answer couldn't be read: {e}"))
}

/// The matches of a search answer, in WikiTree's order. Private profiles are left out.
pub fn search_results(json: &str) -> Result<Vec<Found>, String> {
    let v = parse(json)?;
    let mut out = Vec::new();
    let answers = v.as_array().cloned().unwrap_or_else(|| vec![v.clone()]);
    for answer in &answers {
        if let Some(status) = error_status(answer) {
            return Err(status);
        }
        for m in answer
            .get("matches")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some(o) = m.as_object() else { continue };
            let Some(p) = person(o) else { continue };
            out.push(Found {
                key: text(o, "Name"),
                title: describe_person(&p),
                detail: p.birth.place.clone(),
            });
        }
    }
    Ok(out)
}

/// An answer's `status` when it is an error message (success is `0` or empty).
fn error_status(answer: &Value) -> Option<String> {
    match answer.get("status") {
        Some(Value::String(s)) if !s.is_empty() && s != "0" => Some(format!("WikiTree: {s}")),
        _ => None,
    }
}

/// The family answers (each the JSON of one request) as a tree. The profile `chosen` (a
/// WikiTree ID) gets the id `anchor`; everyone else a new one.
pub fn family_tree(
    answers: &[&str],
    chosen: &str,
    anchor: Id,
    ids: &mut IdSource,
    now: Timestamp,
) -> Result<Tree, String> {
    let mut profiles: BTreeMap<String, Map<String, Value>> = BTreeMap::new();
    let mut spouses: Vec<(String, String, Map<String, Value>)> = Vec::new();
    for json in answers {
        let v = parse(json)?;
        if let Some(status) = v.as_array().and_then(|a| a.first()).and_then(error_status) {
            return Err(status);
        }
        collect(&v, &mut profiles, &mut spouses);
    }

    let mut tree = Tree::new(ids.new_id(), "WikiTree", now);
    let mut id_of: BTreeMap<&str, Id> = BTreeMap::new();
    for (wt, o) in &profiles {
        let Some(mut p) = person(o) else { continue };
        let id = if text(o, "Name").eq_ignore_ascii_case(chosen) {
            anchor
        } else {
            ids.new_id()
        };
        p.meta = Meta::new(now);
        tree.people.insert(id, p);
        id_of.insert(wt.as_str(), id);
    }

    let mut couples: BTreeMap<(Id, Id), Partnership> = BTreeMap::new();
    for (a, b, info) in &spouses {
        let (Some(&a), Some(&b)) = (id_of.get(a.as_str()), id_of.get(b.as_str())) else {
            continue;
        };
        if a == b {
            continue;
        }
        let mut p = Partnership {
            meta: Meta::new(now),
            people: sorted(vec![a, b]),
            current: true,
            kind: Some(PartnershipKind::Married),
            ..Partnership::default()
        };
        p.events.marriage.date = date(&text(info, "marriage_date"), None);
        p.events.marriage.place = text(info, "marriage_location");
        let key = (p.people[0], p.people[1]);
        // Keep the copy that knows most.
        let keep = couples
            .get(&key)
            .is_none_or(|old| old.events.marriage.is_empty());
        if keep {
            couples.insert(key, p);
        }
    }
    for (wt, o) in &profiles {
        let Some(&child) = id_of.get(wt.as_str()) else {
            continue;
        };
        let parents: BTreeSet<Id> = ["Father", "Mother"]
            .iter()
            .filter_map(|k| o.get(*k).and_then(id_text))
            .filter_map(|p| id_of.get(p.as_str()).copied())
            .filter(|p| *p != child)
            .collect();
        if parents.is_empty() {
            continue;
        }
        let parents: Vec<Id> = parents.into_iter().collect();
        if let [a, b] = parents[..] {
            couples.entry((a, b)).or_insert_with(|| Partnership {
                meta: Meta::new(now),
                people: vec![a, b],
                current: true,
                ..Partnership::default()
            });
        }
        tree.parent_sets.insert(
            ids.new_id(),
            ParentSet {
                meta: Meta::new(now),
                child: Some(child),
                parents,
                rank: 1,
                ..ParentSet::default()
            },
        );
    }
    for p in couples.into_values() {
        tree.partnerships.insert(ids.new_id(), p);
    }
    Ok(tree)
}

/// Every profile anywhere in an answer, combined by `Id`, and every spouse entry as (person,
/// spouse, entry).
fn collect(
    v: &Value,
    out: &mut BTreeMap<String, Map<String, Value>>,
    spouses: &mut Vec<(String, String, Map<String, Value>)>,
) {
    match v {
        Value::Array(a) => a.iter().for_each(|x| collect(x, out, spouses)),
        Value::Object(o) => {
            if let Some(id) = o.get("Id").and_then(id_text)
                && o.contains_key("Name")
            {
                let entry = out.entry(id.clone()).or_default();
                for (k, val) in o {
                    let missing = entry.get(k).is_none_or(is_blank);
                    if missing && !RELATIVES.contains(&k.as_str()) {
                        entry.insert(k.clone(), val.clone());
                    }
                }
                let list: Vec<&Value> = match o.get("Spouses") {
                    Some(Value::Object(m)) => m.values().collect(),
                    Some(Value::Array(a)) => a.iter().collect(),
                    _ => Vec::new(),
                };
                for s in list {
                    if let (Some(sid), Some(m)) = (s.get("Id").and_then(id_text), s.as_object()) {
                        spouses.push((id.clone(), sid, m.clone()));
                    }
                }
            }
            o.values().for_each(|x| collect(x, out, spouses));
        }
        _ => {}
    }
}

/// Empty, null, or a 0 or 0000-00-00 that only means "unknown": a later copy may fill it.
fn is_blank(v: &Value) -> bool {
    match v {
        Value::Null => true,
        Value::Number(n) => n.as_i64() == Some(0),
        Value::String(s) => s.is_empty() || s == "0" || s == "0000-00-00",
        _ => false,
    }
}

/// A profile id as text; `None` for 0, empty or missing.
fn id_text(v: &Value) -> Option<String> {
    let s = match v {
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.trim().to_owned(),
        _ => return None,
    };
    (!s.is_empty() && s != "0" && !s.starts_with('-')).then_some(s)
}

fn text(o: &Map<String, Value>, key: &str) -> String {
    match o.get(key) {
        Some(Value::String(s)) => s.trim().to_owned(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

/// `YYYY-MM-DD` with `00` for unknown parts; a `DataStatus` of `guess`, `before` or `after`.
fn date(s: &str, status: Option<&str>) -> Option<FuzzyDate> {
    let mut parts = s.split('-').map(|x| x.trim().parse::<u32>().ok());
    let year = parts.next().flatten().filter(|y| *y > 0)?;
    let month = parts.next().flatten().filter(|m| (1..=12).contains(m));
    let day = parts.next().flatten().filter(|d| (1..=31).contains(d));
    let point = DatePoint {
        year: Some(i32::try_from(year).ok()?),
        month: month.and_then(|m| u8::try_from(m).ok()),
        day: day
            .and_then(|d| u8::try_from(d).ok())
            .filter(|_| month.is_some()),
        approximate: status == Some("guess"),
        uncertain: status == Some("uncertain"),
    };
    Some(match status {
        Some("before") => FuzzyDate::Before(point),
        Some("after") => FuzzyDate::After(point),
        _ => FuzzyDate::On(point),
    })
}

/// A profile as a person (without metadata); `None` for a privacy-limited one with no names.
fn person(o: &Map<String, Value>) -> Option<Person> {
    let first = [text(o, "FirstName"), text(o, "MiddleName")]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let at_birth = text(o, "LastNameAtBirth");
    let current = text(o, "LastNameCurrent");
    if first.is_empty() && at_birth.is_empty() && current.is_empty() {
        return None;
    }
    let status = |k: &str| {
        o.get("DataStatus")
            .and_then(|d| d.get(k))
            .and_then(Value::as_str)
            .map(str::to_owned)
    };
    let mut p = Person::default();
    p.name.given = first;
    p.name.surname = if current.is_empty() {
        at_birth.clone()
    } else {
        current
    };
    if !at_birth.is_empty() && at_birth != p.name.surname {
        p.name.birth_surname = at_birth;
    }
    p.name.nickname = text(o, "Nicknames");
    p.name.title = text(o, "Prefix");
    p.name.suffix = text(o, "Suffix");
    p.gender = match text(o, "Gender").as_str() {
        "Male" => Some(Gender::Male),
        "Female" => Some(Gender::Female),
        _ => None,
    };
    p.birth.date = date(&text(o, "BirthDate"), status("BirthDate").as_deref());
    p.birth.place = text(o, "BirthLocation");
    p.death.date = date(&text(o, "DeathDate"), status("DeathDate").as_deref());
    p.death.place = text(o, "DeathLocation");
    p.deceased = text(o, "IsLiving") == "0";
    let key = text(o, "Name");
    if !key.is_empty() {
        p.external_ids.insert("wikitree".into(), key);
    }
    Some(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(given: &str, surname: &str) -> Person {
        let mut p = Person::default();
        p.name.given = given.into();
        p.name.surname = surname.into();
        p
    }

    #[test]
    fn who_can_be_looked_up() {
        let mut p = named("Joseph", "Hart");
        assert!(!can_look_up(&p, 2026));
        p.birth.date = Some("1900".parse().unwrap());
        assert!(can_look_up(&p, 2026));
        p.birth.date = Some("1950".parse().unwrap());
        assert!(!can_look_up(&p, 2026));
        p.deceased = true;
        assert!(can_look_up(&p, 2026));
        p.name.surname.clear();
        assert!(!can_look_up(&p, 2026));
    }

    #[test]
    fn search_url_uses_birth_surname_years_and_gender() {
        let mut p = named("Mary Ann", "Lee");
        p.name.birth_surname = "O'Hart".into();
        p.gender = Some(Gender::Female);
        p.birth.date = Some("1875-03".parse().unwrap());
        assert_eq!(
            search_url(&p).unwrap(),
            format!(
                "{API}?appId=Famille&action=searchPerson&FirstName=Mary&LastName=O%27Hart\
                 &BirthDate=1875-01-01&dateSpread=2&Gender=Female&limit=10&fields={}",
                encode(FIELDS)
            )
        );
        assert_eq!(search_url(&named("", "Hart")), None);
    }

    #[test]
    fn family_urls_and_page() {
        let [rel, anc] = family_urls("Hart-12");
        assert!(rel.contains("action=getPeople&keys=Hart-12&nuclear=1"));
        assert!(anc.contains("action=getPeople&keys=Hart-12&ancestors=3"));
        assert_eq!(
            profile_page("Hart-12"),
            "https://www.wikitree.com/wiki/Hart-12"
        );
    }

    #[test]
    fn dates() {
        assert_eq!(date("1871-00-00", None), Some("1871".parse().unwrap()));
        assert_eq!(date("1871-05-00", None), Some("1871-05".parse().unwrap()));
        assert_eq!(
            date("1871-05-09", None),
            Some("1871-05-09".parse().unwrap())
        );
        assert_eq!(
            date("1871-00-00", Some("guess")),
            Some("1871~".parse().unwrap())
        );
        assert!(matches!(
            date("1871-00-00", Some("before")),
            Some(FuzzyDate::Before(_))
        ));
        assert_eq!(date("0000-00-00", None), None);
        assert_eq!(date("", None), None);
    }
}
