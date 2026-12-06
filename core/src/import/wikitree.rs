//! "Find on WikiTree": who can be looked up, and the links the app opens in the browser. See
//! `docs/wikitree.md`.

use crate::model::Person;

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

/// WikiTree's person search for this person's name; `None` without a first name and surname.
pub fn search_page(p: &Person) -> Option<String> {
    let (first, last) = (first_name(p), search_surname(p));
    if first.is_empty() || last.is_empty() {
        return None;
    }
    Some(format!(
        "https://www.wikitree.com/index.php?title=Special:SearchPerson&wpFirst={}&wpLast={}",
        encode(first),
        encode(last)
    ))
}

/// A WikiTree profile's web page.
pub fn profile_page(key: &str) -> String {
    format!("https://www.wikitree.com/wiki/{}", encode(key))
}

/// Where "Find on WikiTree" goes: their profile when known, else a search for their name.
pub fn page_for(p: &Person) -> Option<String> {
    match p.external_ids.get("wikitree") {
        Some(key) if !key.trim().is_empty() => Some(profile_page(key.trim())),
        _ => search_page(p),
    }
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
    fn search_uses_first_given_name_and_birth_surname() {
        let mut p = named("Mary Ann", "Lee");
        p.name.birth_surname = "O'Hart".into();
        assert_eq!(
            search_page(&p).unwrap(),
            "https://www.wikitree.com/index.php?title=Special:SearchPerson&wpFirst=Mary&wpLast=O%27Hart"
        );
        assert_eq!(page_for(&p), search_page(&p));
        assert_eq!(search_page(&named("", "Hart")), None);
    }

    #[test]
    fn a_known_id_goes_to_the_profile() {
        let mut p = named("Joseph", "Hart");
        p.external_ids.insert("wikitree".into(), "Hart-12".into());
        assert_eq!(
            page_for(&p).unwrap(),
            "https://www.wikitree.com/wiki/Hart-12"
        );
    }
}
