//! How people and the links between them are put into words in the apps: the line under a
//! person's name, people lists for search and pickers, the names of partnership and parent
//! types and of the tree options, typed dates and birth order. Both apps use these, so they read the same.

use crate::date::FuzzyDate;
use crate::index::Index;
use crate::layout;
use crate::model::{
    ColourBy, Event, Gender, Id, NameShow, ParentKind, Partnership, PartnershipKind, Person, Tree,
};
use crate::relationship::Relations;

/// The tree's `names.show` setting in the order the apps' tree options offer it.
pub const NAME_SHOWS: [(&str, NameShow); 4] = [
    ("Current names", NameShow::Now),
    ("Birth names", NameShow::Birth),
    ("Current, then birth", NameShow::NowAndBirth),
    ("Birth, then current", NameShow::BirthAndNow),
];

/// The tree's `colourBy` setting in the order the apps' tree options offer it.
pub const COLOUR_BYS: [(&str, ColourBy); 4] = [
    ("Gender", ColourBy::Gender),
    ("Living or deceased", ColourBy::Living),
    ("Colour label", ColourBy::Colour),
    ("None", ColourBy::None),
];

/// Partnership types in the order the apps offer them. `None` is a plain "Partner".
pub const PARTNERSHIP_KINDS: [(&str, Option<PartnershipKind>); 11] = [
    ("Partner", None),
    ("Married", Some(PartnershipKind::Married)),
    ("Engaged", Some(PartnershipKind::Engaged)),
    ("Relationship", Some(PartnershipKind::Relationship)),
    ("Friendship", Some(PartnershipKind::Friendship)),
    ("Divorced", Some(PartnershipKind::Divorced)),
    ("Separated", Some(PartnershipKind::Separated)),
    ("Annulled", Some(PartnershipKind::Annulled)),
    ("Remarried", Some(PartnershipKind::Remarried)),
    ("Reconciled", Some(PartnershipKind::Reconciled)),
    ("Other", Some(PartnershipKind::Other)),
];

/// Parent-link types in the order the apps offer them.
pub const PARENT_KINDS: [(&str, ParentKind); 9] = [
    ("Biological", ParentKind::Biological),
    ("Adopted", ParentKind::Adopted),
    ("Foster", ParentKind::Foster),
    ("Step", ParentKind::Step),
    ("Guardian", ParentKind::Guardian),
    ("Surrogate", ParentKind::Surrogate),
    ("Godparent", ParentKind::Godparent),
    ("Owner (pets)", ParentKind::Owner),
    ("Other", ParentKind::Other),
];

/// Genders in the order the apps offer them; `None` is "Unknown".
pub const GENDERS: [(&str, Option<Gender>); 4] = [
    ("Unknown", None),
    ("Female", Some(Gender::Female)),
    ("Male", Some(Gender::Male)),
    ("Other", Some(Gender::Other)),
];

/// A partnership's type and whether it is over: "Married", "Partner · former".
pub fn partnership_status(p: &Partnership) -> String {
    let kind = PARTNERSHIP_KINDS
        .iter()
        .find(|(_, k)| *k == p.kind)
        .map_or("Partner", |(n, _)| n);
    if p.current {
        kind.to_owned()
    } else {
        format!("{kind} · former")
    }
}

/// Whether a person has any name to show: given names, a surname, birth names or a nickname.
pub fn has_name(p: &Person) -> bool {
    let n = &p.name;
    [
        &n.given,
        &n.surname,
        &n.birth_given,
        &n.birth_surname,
        &n.nickname,
    ]
    .iter()
    .any(|s| !s.trim().is_empty())
}

/// Who an unnamed person is, after their nearest named relative (`layout.md`, "Unnamed
/// people"): ("Ann Smith", "mother"). `None` for someone named, or with no named relative.
pub fn placeholder(index: &Index, id: Id) -> Option<(String, String)> {
    let tree = index.tree();
    let me = tree.person(id).filter(|p| !has_name(p))?;
    // The first named person in birth order, with what `me` is to them.
    let first = |found: Vec<(Id, String)>| {
        found
            .into_iter()
            .filter(|(r, _)| tree.person(*r).is_some_and(has_name))
            .min_by_key(|(r, _)| tree.birth_key(*r))
            .and_then(|(r, word)| Some((tree.person(r)?.display_name(), word)))
    };
    let gendered = |female: &str, male: &str, other: &str| {
        match me.gender {
            Some(Gender::Female) => female,
            Some(Gender::Male) => male,
            _ => other,
        }
        .to_owned()
    };

    let children = index
        .child_sets_of(id)
        .into_iter()
        .filter_map(|(_, s)| Some((s.child?, parent_role(s.kind(), me.gender).to_lowercase())))
        .collect();
    let partners = index
        .partnerships_of(id)
        .into_iter()
        .filter_map(|(_, p)| {
            use PartnershipKind::*;
            let married = matches!(
                p.kind,
                Some(Married | Remarried | Divorced | Separated | Reconciled)
            );
            let word = if married {
                gendered("wife", "husband", "spouse")
            } else {
                "partner".to_owned()
            };
            let over = !p.current || matches!(p.kind, Some(Divorced | Annulled));
            Some((p.other(id)?, if over { format!("ex-{word}") } else { word }))
        })
        .collect();
    let parent_sets = index.parent_sets_of(id);
    let parents = parent_sets
        .iter()
        .take(1)
        .flat_map(|(_, s)| {
            s.parents
                .iter()
                .map(|p| (*p, gendered("daughter", "son", "child")))
        })
        .collect();
    let siblings = parent_sets
        .first()
        .and_then(|(_, primary)| {
            let parent = *primary.parents.first()?;
            Some(
                index
                    .child_sets_of(parent)
                    .into_iter()
                    .filter_map(|(_, s)| s.child)
                    .filter(|c| {
                        *c != id
                            && index
                                .parent_sets_of(*c)
                                .first()
                                .is_some_and(|(_, s)| s.parents == primary.parents)
                    })
                    .map(|c| (c, gendered("sister", "brother", "sibling")))
                    .collect(),
            )
        })
        .unwrap_or_default();
    first(children)
        .or_else(|| first(partners))
        .or_else(|| first(parents))
        .or_else(|| first(siblings))
}

/// A person's name for lists, headings and messages: their name, or for someone unnamed who
/// they are ("Ann Smith’s mother").
pub fn name(tree: &Tree, id: Id) -> String {
    match tree.person(id) {
        Some(p) if has_name(p) => p.display_name(),
        Some(_) => name_with(&Index::new(tree), id),
        None => String::new(),
    }
}

/// [`name`] with an index already built, for naming many people.
pub fn name_with(index: &Index, id: Id) -> String {
    match index.tree().person(id) {
        Some(p) if has_name(p) => p.display_name(),
        Some(_) => placeholder(index, id).map_or_else(
            || "Unnamed".to_owned(),
            |(who, word)| format!("{who}’s {word}"),
        ),
        None => String::new(),
    }
}

/// What a parent is called among someone's parents: "Mother", "Godfather", "Guardian".
pub fn parent_role(kind: ParentKind, gender: Option<Gender>) -> &'static str {
    match (kind, gender) {
        (ParentKind::Owner, _) => "Owner",
        (ParentKind::Godparent, Some(Gender::Female)) => "Godmother",
        (ParentKind::Godparent, Some(Gender::Male)) => "Godfather",
        (ParentKind::Godparent, _) => "Godparent",
        (ParentKind::Guardian, _) => "Guardian",
        (_, Some(Gender::Female)) => "Mother",
        (_, Some(Gender::Male)) => "Father",
        _ => "Parent",
    }
}

/// The heading over one of a child's parent sets: "Parents", or "First Parents" and so on when
/// the child has more than one set.
pub fn parents_heading(rank: u8, several: bool) -> &'static str {
    match (rank, several) {
        (1, false) => "Parents",
        (1, true) => "First Parents",
        (2, _) => "Second Parents",
        _ => "Third Parents",
    }
}

/// The line under a person's name: who they are to the home person and their years, for
/// example "Great-aunt · 1933–2001" or "Home person · b. 1990".
pub fn subtitle(tree: &Tree, id: Id) -> String {
    let Some(p) = tree.person(id) else {
        return String::new();
    };
    let mut parts = Vec::new();
    match tree.home() {
        Some(home) if home == id => parts.push("Home person".to_owned()),
        Some(home) => parts.push(capitalised(&Relations::new(tree, home).describe(id))),
        None => {}
    }
    let years = layout::years(p);
    if !years.is_empty() {
        parts.push(years);
    }
    parts.join(" · ")
}

/// `s` with its first letter in upper case: "Great-aunt".
pub fn capitalised(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(first) => first.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

/// One line of a person's read-only details: the section it goes under, a label and the value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fact {
    pub section: &'static str,
    pub label: String,
    pub value: String,
}

/// What is known about a person, for the read-only view that opens before Edit: only the
/// fields that have a value, worded for reading ("14 July 1968, Leeds"), in sections Name, Life,
/// Contact, About and Other (custom fields). Family is shown by the apps from the partners and
/// parents they already list.
pub fn facts(tree: &Tree, id: Id) -> Vec<Fact> {
    let Some(p) = tree.person(id) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut add = |section: &'static str, label: &str, value: String| {
        let value = value.trim().to_owned();
        if !value.is_empty() {
            out.push(Fact {
                section,
                label: label.to_owned(),
                value,
            });
        }
    };
    let n = &p.name;
    let full = [&n.title, &n.given, &n.surname, &n.suffix]
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    add("Name", "Name", full);
    let birth_name = [&n.birth_given, &n.birth_surname]
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let given_or_birth =
        |a: &str, b: &str| if b.trim().is_empty() { a } else { b }.trim().to_owned();
    if !birth_name.is_empty()
        && (given_or_birth(&n.given, &n.birth_given) != n.given.trim()
            || given_or_birth(&n.surname, &n.birth_surname) != n.surname.trim())
    {
        add("Name", "Birth name", birth_name);
    }
    add("Name", "Nickname", n.nickname.clone());

    let gender = match (p.gender, p.gender_description.trim()) {
        (Some(Gender::Other), d) if !d.is_empty() => d.to_owned(),
        (g, _) => GENDERS
            .iter()
            .find(|(_, x)| *x == g && g.is_some())
            .map(|(n, _)| (*n).to_owned())
            .unwrap_or_default(),
    };
    add("Life", "Gender", gender);
    let event = |e: &Event| {
        [date_text(e), e.place.trim().to_owned()]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(", ")
    };
    add("Life", "Born", event(&p.birth));
    let died = event(&p.death);
    if died.is_empty() && p.is_deceased() {
        add("Life", "Died", "Deceased".to_owned());
    } else {
        add("Life", "Died", died);
    }
    add("Life", "Cause of death", p.death_cause.clone());
    add("Life", "Buried", event(&p.burial));
    if let Some(order) = birth_order(tree, id) {
        add("Life", "Birth order", order.text);
    }

    let c = &p.contact;
    add("Contact", "Email", c.email.clone());
    add("Contact", "Mobile", c.mobile_phone.clone());
    add("Contact", "Home phone", c.home_phone.clone());
    add("Contact", "Work phone", c.work_phone.clone());
    add("Contact", "Website", c.website.clone());
    add("Contact", "Address", c.address.clone());

    let b = &p.bio;
    add("About", "Profession", b.profession.clone());
    add("About", "Company", b.company.clone());
    add("About", "Interests", b.interests.clone());
    add("About", "Activities", b.activities.clone());
    add("About", "Notes", b.notes.clone());

    for (fid, field) in tree.fields.iter().filter(|(_, f)| !f.meta.deleted) {
        if let Some(v) = p.custom.get(fid) {
            add("Other", &field.label, v.clone());
        }
    }
    out
}

/// A person's closest family for the read-only view, each with what they are to them: parents
/// ("Mother", "Godfather"), partners (their partnership, "Married · former") and children
/// ("Daughter"), in that order, children by birth.
pub fn family(tree: &Tree, id: Id) -> Vec<(String, Id)> {
    let mut out = Vec::new();
    for (_, set) in tree.parent_sets_of(id) {
        for p in &set.parents {
            if let Some(parent) = tree.person(*p) {
                out.push((parent_role(set.kind(), parent.gender).to_owned(), *p));
            }
        }
    }
    for (_, p) in tree.partnerships_of(id) {
        if let Some(other) = p.other(id).filter(|o| tree.person(*o).is_some()) {
            out.push((partnership_status(p), other));
        }
    }
    let mut children: Vec<Id> = tree
        .child_sets_of(id)
        .into_iter()
        .filter_map(|(_, s)| s.child)
        .filter(|c| tree.person(*c).is_some())
        .collect();
    children.sort_by_key(|c| tree.birth_key(*c));
    children.dedup();
    for c in children {
        let word = match tree.person(c).and_then(|p| p.gender) {
            Some(Gender::Female) => "Daughter",
            Some(Gender::Male) => "Son",
            _ => "Child",
        };
        out.push((word.to_owned(), c));
    }
    out
}

/// An event's date as the user typed it or as Famille words it ("14 July 1968").
pub fn date_text(e: &Event) -> String {
    match &e.date {
        Some(d) => d.to_human(),
        None => e.date_phrase.clone(),
    }
}

/// Sets an event's date from typed text. Text Famille understands is stored as a date;
/// anything else is kept as written (and not used for sorting), and `false` is returned so the
/// app can say so. Empty text clears the date.
pub fn set_date_text(e: &mut Event, text: &str) -> bool {
    let text = text.trim();
    if text.is_empty() {
        e.date = None;
        e.date_phrase.clear();
        true
    } else if let Some(d) = FuzzyDate::parse_human(text) {
        e.date = Some(d);
        e.date_phrase.clear();
        true
    } else {
        e.date = None;
        e.date_phrase = text.to_owned();
        false
    }
}

/// What the apps say when a typed date was kept as text.
pub const DATE_KEPT_AS_TEXT: &str = "Saved the date as text: Famille didn't recognise it as a date";

/// Examples of dates Famille understands, for hints under date fields.
pub const DATE_HINT: &str = "For example: 14 July 1968, July 1968, about 1920, before 1953";

/// A person in a list (search results, "Existing partner…").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    pub id: Id,
    pub name: String,
    /// Who they are to "me" and their years: [`subtitle`].
    pub detail: String,
    /// Every name and the detail, lowercased, for matching.
    words: String,
}

impl Listed {
    /// Whether every word of `query` appears in the person's names or detail (ignoring case).
    /// An empty query matches everyone.
    pub fn matches(&self, query: &str) -> bool {
        query
            .to_lowercase()
            .split_whitespace()
            .all(|w| self.words.contains(w))
    }
}

fn listed(index: &Index, rel: Option<&Relations>, id: Id, p: &Person) -> Listed {
    let tree = index.tree();
    let name = name_with(index, id);
    let mut detail = Vec::new();
    if let Some(r) = rel {
        if tree.home() == Some(id) {
            detail.push("Home person".to_owned());
        } else {
            detail.push(r.describe(id));
        }
    }
    let years = layout::years(p);
    if !years.is_empty() {
        detail.push(years);
    }
    let detail = detail.join(" · ");
    let n = &p.name;
    let words = [
        &n.given,
        &n.surname,
        &n.birth_given,
        &n.birth_surname,
        &n.nickname,
        &name,
        &detail,
    ]
    .iter()
    .map(|s| s.to_lowercase())
    .collect::<Vec<_>>()
    .join(" ");
    Listed {
        id,
        name,
        detail,
        words,
    }
}

/// Everyone in the tree except `exclude`, sorted by name, for pickers and search.
pub fn people(tree: &Tree, exclude: &[Id]) -> Vec<Listed> {
    let rel = tree.home().map(|home| Relations::new(tree, home));
    let index = Index::new(tree);
    let mut out: Vec<Listed> = tree
        .living_people()
        .filter(|(id, _)| !exclude.contains(id))
        .map(|(id, p)| listed(&index, rel.as_ref(), *id, p))
        .collect();
    out.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then(a.id.cmp(&b.id))
    });
    out
}

/// The people matching `query` (see [`Listed::matches`]), sorted by name.
pub fn search(tree: &Tree, query: &str, exclude: &[Id]) -> Vec<Listed> {
    people(tree, exclude)
        .into_iter()
        .filter(|l| l.matches(query))
        .collect()
}

/// Where a person comes among their siblings, and whether it can be changed by hand.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BirthOrder {
    /// "2nd of 4".
    pub text: String,
    /// Whether "Born earlier" and "Born later" apply: only between siblings without birth
    /// dates, since dates decide the order otherwise.
    pub can_move_earlier: bool,
    pub can_move_later: bool,
}

/// The person's place among their siblings, or `None` without siblings.
pub fn birth_order(tree: &Tree, id: Id) -> Option<BirthOrder> {
    let order = tree.siblings_in_order(id);
    if order.len() < 2 {
        return None;
    }
    let at = order.iter().position(|p| *p == id)?;
    let dated = |p: Id| {
        tree.person(p)
            .and_then(|p| p.birth.date)
            .and_then(|d| d.sort_key())
            .is_some()
    };
    let movable = |n: Option<usize>| n.is_some_and(|n| !dated(order[n])) && !dated(id);
    Some(BirthOrder {
        text: format!("{} of {}", ordinal(at + 1), order.len()),
        can_move_earlier: movable(at.checked_sub(1)),
        can_move_later: movable(Some(at + 1).filter(|i| *i < order.len())),
    })
}

/// "1st", "2nd", "11th", "23rd".
pub fn ordinal(n: usize) -> String {
    match n {
        n if (11..=13).contains(&(n % 100)) => format!("{n}th"),
        n if n % 10 == 1 => format!("{n}st"),
        n if n % 10 == 2 => format!("{n}nd"),
        n if n % 10 == 3 => format!("{n}rd"),
        n => format!("{n}th"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::{Clock, Editor, IdSource, Relative};
    use crate::model::Timestamp;

    fn editor() -> (Editor, Id) {
        Editor::new_tree(
            "Test",
            IdSource::Sequential(0),
            Clock::Stepping(Timestamp::from_millis(1_700_000_000_000)),
        )
    }

    fn name(e: &mut Editor, id: Id, given: &str, surname: &str, birth: &str) {
        let mut p = e.tree().people[&id].clone();
        p.name.given = given.into();
        p.name.surname = surname.into();
        p.birth.date = FuzzyDate::parse_human(birth);
        e.update_person(id, p).unwrap();
    }

    #[test]
    fn subtitles_and_lists() {
        let (mut e, me) = editor();
        name(&mut e, me, "Jane", "Hale", "1990");
        let dad = e
            .add_relative(me, Relative::Parent, Some(Gender::Male))
            .unwrap();
        name(&mut e, dad, "Donald", "Hale", "1955");
        let t = e.tree();
        assert_eq!(subtitle(t, me), "Home person · b. 1990");
        assert_eq!(subtitle(t, dad), "Father · b. 1955");

        let all = people(t, &[]);
        assert_eq!(
            all.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(),
            ["Donald Hale", "Jane Hale"]
        );
        assert_eq!(all[1].detail, "Home person · b. 1990");
        assert_eq!(people(t, &[me]).len(), 1);
        let found = search(t, "hale FATHER", &[]);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, dad);
        assert_eq!(search(t, "", &[]).len(), 2);
        assert!(search(t, "smith", &[]).is_empty());
    }

    #[test]
    fn facts_list_only_what_is_known() {
        let (mut e, me) = editor();
        assert!(
            facts(e.tree(), me).is_empty(),
            "a new person has nothing to show"
        );
        let mut p = e.tree().people[&me].clone();
        p.name.title = "Dr".into();
        p.name.given = "Jane".into();
        p.name.surname = "Hale".into();
        p.name.birth_surname = "Moss".into();
        p.gender = Some(Gender::Female);
        p.birth.date = FuzzyDate::parse_human("14 Jul 1968");
        p.birth.place = "Leeds".into();
        p.deceased = true;
        p.contact.email = "jane@example.org".into();
        p.bio.notes = "  ".into();
        e.update_person(me, p).unwrap();
        let got: Vec<(&str, String, String)> = facts(e.tree(), me)
            .into_iter()
            .map(|f| (f.section, f.label, f.value))
            .collect();
        let want = [
            ("Name", "Name", "Dr Jane Hale"),
            ("Name", "Birth name", "Moss"),
            ("Life", "Gender", "Female"),
            ("Life", "Born", "14 July 1968, Leeds"),
            ("Life", "Died", "Deceased"),
            ("Contact", "Email", "jane@example.org"),
        ];
        assert_eq!(got, want.map(|(s, l, v)| (s, l.to_owned(), v.to_owned())));
        let dad = e
            .add_relative(me, Relative::Parent, Some(Gender::Male))
            .unwrap();
        let son = e
            .add_relative(me, Relative::Child { with: None }, Some(Gender::Male))
            .unwrap();
        assert_eq!(
            family(e.tree(), me),
            [("Father".to_owned(), dad), ("Son".to_owned(), son)]
        );
    }

    #[test]
    fn unnamed_people_are_named_after_a_relative() {
        let (mut e, me) = editor();
        assert_eq!(super::name(e.tree(), me), "Unnamed");
        name(&mut e, me, "Jane", "Hale", "1990");
        let mum = e
            .add_relative(me, Relative::Parent, Some(Gender::Female))
            .unwrap();
        let dad = e.add_relative(me, Relative::Parent, None).unwrap();
        let brother = e
            .add_relative(me, Relative::Sibling, Some(Gender::Male))
            .unwrap();
        let partner = e
            .add_relative(me, Relative::Partner { current: false }, Some(Gender::Male))
            .unwrap();
        let son = e
            .add_relative(me, Relative::Child { with: None }, Some(Gender::Male))
            .unwrap();
        let t = e.tree();
        assert_eq!(super::name(t, mum), "Jane Hale’s mother");
        assert_eq!(super::name(t, dad), "Jane Hale’s parent");
        assert_eq!(super::name(t, brother), "Jane Hale’s brother");
        assert_eq!(super::name(t, partner), "Jane Hale’s ex-partner");
        assert_eq!(super::name(t, son), "Jane Hale’s son");
        // Lists and search use the same words.
        assert_eq!(
            search(t, "hale mother", &[]).first().map(|l| l.id),
            Some(mum)
        );

        // Children come first: once the brother has a named son, he is that son's father.
        let nephew = e
            .add_relative(brother, Relative::Child { with: None }, Some(Gender::Male))
            .unwrap();
        name(&mut e, nephew, "Tom", "Hale", "2015");
        assert_eq!(super::name(e.tree(), brother), "Tom Hale’s father");

        let l = layout::layout(
            e.tree(),
            me,
            &layout::Folds::default(),
            &layout::LayoutOptions::default(),
        );
        let b = l.boxes.iter().find(|b| b.person == mum).unwrap();
        assert!(b.unnamed);
        assert_eq!(b.names, ["Jane Hale’s".to_owned(), "mother".to_owned()]);
        assert_eq!(b.initials, "?");
        assert!(!l.boxes.iter().find(|b| b.person == me).unwrap().unnamed);
    }

    #[test]
    fn dates_typed_by_hand() {
        let mut e = Event::default();
        assert!(set_date_text(&mut e, " 14 July 1968 "));
        assert_eq!(date_text(&e), "14 July 1968");
        assert!(!set_date_text(&mut e, "the summer after the war"));
        assert_eq!(e.date, None);
        assert_eq!(date_text(&e), "the summer after the war");
        assert!(set_date_text(&mut e, ""));
        assert!(e.is_empty());
    }

    #[test]
    fn labels() {
        let p = Partnership {
            kind: Some(PartnershipKind::Married),
            current: false,
            ..Partnership::default()
        };
        assert_eq!(partnership_status(&p), "Married · former");
        assert_eq!(
            parent_role(ParentKind::Godparent, Some(Gender::Male)),
            "Godfather"
        );
        assert_eq!(
            parent_role(ParentKind::Adopted, Some(Gender::Female)),
            "Mother"
        );
        assert_eq!(parents_heading(1, false), "Parents");
        assert_eq!(parents_heading(2, true), "Second Parents");
        assert_eq!(
            [1, 2, 3, 4, 11, 12, 13, 21, 22, 111].map(ordinal),
            [
                "1st", "2nd", "3rd", "4th", "11th", "12th", "13th", "21st", "22nd", "111th"
            ]
        );
    }

    #[test]
    fn birth_order_of_undated_siblings() {
        let (mut e, me) = editor();
        e.add_relative(me, Relative::Parent, None).unwrap();
        assert_eq!(birth_order(e.tree(), me), None);
        let sib = e.add_relative(me, Relative::Sibling, None).unwrap();
        let o = birth_order(e.tree(), me).unwrap();
        assert_eq!(o.text, "1st of 2");
        assert!(!o.can_move_earlier && o.can_move_later);
        name(&mut e, sib, "Tom", "Hale", "1990");
        let o = birth_order(e.tree(), me).unwrap();
        assert!(!o.can_move_earlier && !o.can_move_later);
    }
}
