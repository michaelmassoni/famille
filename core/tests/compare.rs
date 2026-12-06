//! "Compare with another tree" (`docs/compare.md`): matching, suggestions and applying them,
//! on small invented trees.

use std::collections::BTreeMap;

use famille_core::compare::{Attach, Field, How, Role, Selection, compare};
use famille_core::edit::{Clock, Editor, IdSource};
use famille_core::gedcom::{Version, export, import};
use famille_core::model::{Gender, Id, ParentKind, Timestamp};
use famille_core::validate::validate;

/// A tree built by name. Ids start at `first_id`, so two trees never share ids by accident.
struct T {
    e: Editor,
    ids: BTreeMap<&'static str, Id>,
}

impl T {
    fn new(first_id: u128) -> Self {
        let (e, root) = Editor::new_tree(
            "T",
            IdSource::Sequential(first_id),
            Clock::Stepping(Timestamp::from_millis(0)),
        );
        let mut e = e;
        e.delete_person(root).unwrap();
        Self {
            e,
            ids: BTreeMap::new(),
        }
    }

    /// "Ann Hart", 'f'/'m', birth date ("" for none).
    fn person(&mut self, key: &'static str, name: &str, g: char, born: &str) -> &mut Self {
        let gender = match g {
            'f' => Some(Gender::Female),
            _ => Some(Gender::Male),
        };
        let id = self.e.add_person(gender).unwrap();
        let mut p = self.e.tree().people[&id].clone();
        let (given, surname) = name.split_once(' ').unwrap();
        p.name.given = given.into();
        p.name.surname = surname.into();
        if !born.is_empty() {
            p.birth.date = Some(born.parse().unwrap());
        }
        self.e.update_person(id, p).unwrap();
        self.ids.insert(key, id);
        self
    }

    fn edit(&mut self, key: &str, f: impl FnOnce(&mut famille_core::model::Person)) -> &mut Self {
        let id = self.id(key);
        let mut p = self.e.tree().people[&id].clone();
        f(&mut p);
        self.e.update_person(id, p).unwrap();
        self
    }

    fn parents(&mut self, child: &str, parents: &[&str]) -> &mut Self {
        let ps = parents.iter().map(|p| self.id(p)).collect();
        self.e
            .set_parents(self.id(child), 1, ps, ParentKind::Biological, String::new())
            .unwrap();
        self
    }

    fn couple(&mut self, a: &str, b: &str) -> &mut Self {
        self.e.link_partners(self.id(a), self.id(b), true).unwrap();
        self
    }

    fn id(&self, key: &str) -> Id {
        self.ids[key]
    }
}

fn name_of(t: &famille_core::Tree, id: Id) -> String {
    t.people[&id].display_name()
}

#[test]
fn an_exact_reimport_matches_everyone_by_anchor() {
    let mut mine = T::new(0);
    mine.person("ann", "Ann Hart", 'f', "1900-03-04")
        .person("tom", "Tom Lee", 'm', "1898")
        .person("joe", "Joe Lee", 'm', "1925")
        .couple("ann", "tom")
        .parents("joe", &["ann", "tom"]);
    let ged = export::export(mine.e.document(), Version::V7);
    let theirs = import::import(
        ged.as_bytes(),
        &mut IdSource::Sequential(5000),
        Timestamp::from_millis(0),
    )
    .document
    .tree;
    let c = compare(mine.e.tree(), &theirs);
    assert_eq!(c.matches.len(), 3);
    assert!(c.matches.iter().all(|m| m.how == How::Anchor));
    assert!(c.missing.is_empty());
    assert!(c.fields.is_empty(), "{:?}", c.fields);
}

/// Yours: Ann Lee (born Hart, 1900), her husband Tom and son Joe, and her mother Mary.
/// Theirs: Ann Hart (1901), her parents Mary and Joseph, her sister Rose, and Joseph's parents.
fn hart_family() -> (T, T) {
    let mut mine = T::new(0);
    mine.person("ann", "Ann Lee", 'f', "1900")
        .edit("ann", |p| p.name.birth_surname = "Hart".into())
        .person("tom", "Tom Lee", 'm', "1898")
        .person("joe", "Joe Lee", 'm', "1925")
        .person("mary", "Mary Hart", 'f', "1875")
        .couple("ann", "tom")
        .parents("joe", &["ann", "tom"])
        .parents("ann", &["mary"]);
    let mut theirs = T::new(1000);
    theirs
        .person("ann", "Ann Hart", 'f', "1901")
        .person("mary", "Mary Hart", 'f', "1875")
        .edit("mary", |p| p.death.date = Some("1950".parse().unwrap()))
        .person("joseph", "Joseph Hart", 'm', "1871")
        .person("rose", "Rose Hart", 'f', "1903")
        .person("william", "William Hart", 'm', "1840")
        .person("eliza", "Eliza Hart", 'f', "1845")
        .couple("mary", "joseph")
        .couple("william", "eliza")
        .parents("ann", &["mary", "joseph"])
        .parents("rose", &["mary", "joseph"])
        .parents("joseph", &["william", "eliza"]);
    (mine, theirs)
}

#[test]
fn married_surname_and_a_year_apart_still_match() {
    let (mine, theirs) = hart_family();
    let c = compare(mine.e.tree(), theirs.e.tree());
    let pairs: Vec<(Id, Id, How)> = c
        .matches
        .iter()
        .map(|m| (m.mine, m.theirs, m.how))
        .collect();
    assert_eq!(
        pairs,
        vec![
            (mine.id("ann"), theirs.id("ann"), How::Seed),
            (mine.id("mary"), theirs.id("mary"), How::Seed),
        ]
    );
}

#[test]
fn a_missing_branch_is_suggested_whole() {
    let (mine, theirs) = hart_family();
    let c = compare(mine.e.tree(), theirs.e.tree());
    let missing: Vec<(String, Attach, Role)> = c
        .missing
        .iter()
        .map(|m| (name_of(theirs.e.tree(), m.theirs), m.attach_to, m.role))
        .collect();
    let joseph = theirs.id("joseph");
    assert_eq!(missing.len(), 4, "{missing:?}");
    assert!(missing.contains(&(
        "Joseph Hart".into(),
        Attach::Mine(mine.id("mary")),
        Role::Partner
    )));
    assert!(missing.contains(&(
        "Rose Hart".into(),
        Attach::Mine(mine.id("mary")),
        Role::Child
    )));
    assert!(missing.contains(&("William Hart".into(), Attach::Theirs(joseph), Role::Parent)));
    assert!(missing.contains(&("Eliza Hart".into(), Attach::Theirs(joseph), Role::Parent)));
    // Everyone comes after the person they attach to.
    let pos = |id: Id| c.missing.iter().position(|m| m.theirs == id).unwrap();
    assert!(pos(joseph) < pos(theirs.id("william")));
}

#[test]
fn field_suggestions_and_conflicts() {
    let (mine, theirs) = hart_family();
    let c = compare(mine.e.tree(), theirs.e.tree());
    let ann_birth = c
        .fields
        .iter()
        .find(|f| f.mine == mine.id("ann") && f.field == Field::BirthDate)
        .unwrap();
    assert!(ann_birth.conflict);
    assert_eq!(
        (
            ann_birth.mine_value.as_str(),
            ann_birth.theirs_value.as_str()
        ),
        ("1900", "1901")
    );
    let mary_death = c
        .fields
        .iter()
        .find(|f| f.mine == mine.id("mary") && f.field == Field::DeathDate)
        .unwrap();
    assert!(!mary_death.conflict);
    // Ann's surname differs (Lee, Hart): that is a conflict too, never applied unasked.
    assert!(
        c.fields
            .iter()
            .any(|f| f.mine == mine.id("ann") && f.field == Field::Surname && f.conflict)
    );
}

#[test]
fn applying_adds_and_links_then_undo_restores() {
    let (mut mine, theirs) = hart_family();
    let before = mine.e.tree().clone();
    let c = compare(mine.e.tree(), theirs.e.tree());
    let added = mine
        .e
        .apply_comparison(theirs.e.tree(), &c, &Selection::no_conflicts(&c))
        .unwrap();
    assert_eq!(added.len(), 4);
    let t = mine.e.tree();
    assert!(validate(t).is_empty(), "{:?}", validate(t));
    let by_name = |n: &str| {
        *t.living_people()
            .find(|(_, p)| p.display_name() == n)
            .unwrap()
            .0
    };
    let (joseph, rose) = (by_name("Joseph Hart"), by_name("Rose Hart"));
    // Ann's existing set with only Mary gains Joseph.
    let ann_sets = t.parent_sets_of(mine.id("ann"));
    assert_eq!(ann_sets.len(), 1);
    let mut expect = vec![mine.id("mary"), joseph];
    expect.sort();
    assert_eq!(ann_sets[0].1.parents, expect);
    assert_eq!(t.parent_sets_of(rose)[0].1.parents, expect);
    assert!(t.partnership_between(mine.id("mary"), joseph).is_some());
    let mut grandparents = vec![by_name("William Hart"), by_name("Eliza Hart")];
    grandparents.sort();
    assert_eq!(t.parent_sets_of(joseph)[0].1.parents, grandparents);
    // Only non-conflicting fields: Mary's death date, not Ann's birth date or surname.
    let ann = t.person(mine.id("ann")).unwrap();
    assert_eq!(ann.birth.date, Some("1900".parse().unwrap()));
    assert_eq!(ann.name.surname, "Lee");
    assert!(t.person(mine.id("mary")).unwrap().death.date.is_some());
    // The new people keep no GEDCOM xref, and nothing between existing people changed.
    assert!(
        t.partnership_between(mine.id("ann"), mine.id("tom"))
            .is_some()
    );

    assert_eq!(mine.e.undo(), Some("Add from other tree"));
    assert_eq!(mine.e.tree(), &before);
}

#[test]
fn a_missing_person_without_their_anchor_is_skipped() {
    let (mut mine, theirs) = hart_family();
    let c = compare(mine.e.tree(), theirs.e.tree());
    let mut sel = Selection::default();
    sel.people.insert(theirs.id("william"));
    let added = mine.e.apply_comparison(theirs.e.tree(), &c, &sel).unwrap();
    assert!(added.is_empty());
    // Nothing changed, so there is nothing to undo.
    assert_ne!(mine.e.undo_label(), Some("Add from other tree"));
}

#[test]
fn same_name_and_year_are_told_apart_by_parents() {
    let mut mine = T::new(0);
    mine.person("peter", "Peter Smith", 'm', "1870")
        .person("john", "John Smith", 'm', "1900")
        .parents("john", &["peter"]);
    let mut theirs = T::new(1000);
    theirs
        .person("peter", "Peter Smith", 'm', "1870")
        .person("john1", "John Smith", 'm', "1900")
        .person("paul", "Paul Smith", 'm', "1868")
        .person("john2", "John Smith", 'm', "1900")
        .parents("john1", &["peter"])
        .parents("john2", &["paul"]);
    let c = compare(mine.e.tree(), theirs.e.tree());
    let john = c
        .matches
        .iter()
        .find(|m| m.mine == mine.id("john"))
        .unwrap();
    assert_eq!(john.theirs, theirs.id("john1"));
    assert_eq!(john.how, How::Relative);
    // Same input, same result.
    assert_eq!(compare(mine.e.tree(), theirs.e.tree()), c);
}

#[test]
fn a_name_alone_is_not_a_match() {
    let mut mine = T::new(0);
    mine.person("a", "Ann Hart", 'f', "");
    let mut theirs = T::new(1000);
    theirs.person("a", "Ann Hart", 'f', "");
    assert!(compare(mine.e.tree(), theirs.e.tree()).matches.is_empty());
}

#[test]
fn missing_people_are_described() {
    let (mine, theirs) = hart_family();
    let c = compare(mine.e.tree(), theirs.e.tree());
    let words: Vec<String> = c
        .missing
        .iter()
        .map(|m| m.describe(mine.e.tree(), theirs.e.tree()))
        .collect();
    assert!(words.contains(&"partner of Mary Hart (born 1875)".to_owned()));
    assert!(words.contains(&"daughter of Mary Hart (born 1875)".to_owned()));
    assert!(words.contains(&"father of Joseph Hart (born 1871)".to_owned()));
}
