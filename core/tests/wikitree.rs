//! WikiTree answers into a tree, and a lookup's comparison (`docs/wikitree.md`). The fixture
//! answers are shaped like WikiTree's and hold invented people only.

use famille_core::compare::{Field, How, Selection, compare};
use famille_core::edit::{Clock, Editor, IdSource};
use famille_core::import::wikitree::{family_tree, search_results};
use famille_core::model::{Gender, Id, PartnershipKind, Timestamp, Tree};

fn fixture(name: &str) -> String {
    std::fs::read_to_string(format!(
        "{}/tests/fixtures/wikitree/{name}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap()
}

fn now() -> Timestamp {
    Timestamp::from_millis(0)
}

fn family(anchor: Id) -> Tree {
    let (rel, anc) = (fixture("nuclear.json"), fixture("ancestors.json"));
    family_tree(
        &[&rel, &anc],
        "Hart-101",
        anchor,
        &mut IdSource::Sequential(9000),
        now(),
    )
    .unwrap()
}

fn by_key(t: &Tree, key: &str) -> Id {
    *t.living_people()
        .find(|(_, p)| p.external_ids.get("wikitree").map(String::as_str) == Some(key))
        .unwrap_or_else(|| panic!("no {key}"))
        .0
}

#[test]
fn search_results_list_named_matches() {
    let found = search_results(&fixture("search.json")).unwrap();
    let titles: Vec<(&str, &str)> = found
        .iter()
        .map(|f| (f.key.as_str(), f.title.as_str()))
        .collect();
    assert_eq!(
        titles,
        vec![
            ("Hart-101", "Joseph Hart (1871–1932)"),
            ("Hart-330", "Joseph Hart (born 1869)"),
        ]
    );
    assert_eq!(found[0].detail, "Leeds, Yorkshire, England");
    assert!(search_results("[{\"status\":\"Illegal WikiTree ID\"}]").is_err());
    assert!(search_results("not json").is_err());
}

#[test]
fn the_family_becomes_a_tree() {
    let anchor = Id::from_u128(42);
    let t = family(anchor);
    // Ten profiles, less the private one.
    assert_eq!(t.living_people().count(), 9);
    assert!(famille_core::validate::validate(&t).is_empty());

    let joseph = &t.people[&anchor];
    assert_eq!(joseph.external_ids["wikitree"], "Hart-101");
    assert_eq!(joseph.name.given, "Joseph Henry");
    assert_eq!(joseph.name.nickname, "Joe");
    assert_eq!(joseph.gender, Some(Gender::Male));
    assert_eq!(joseph.birth.date, Some("1871-04-02".parse().unwrap()));
    assert_eq!(joseph.death.date, Some("1932~".parse().unwrap()));
    assert!(joseph.deceased);

    // Merged from both answers: the ancestors answer added William's birthplace.
    let william = by_key(&t, "Hart-90");
    assert_eq!(t.people[&william].birth.place, "Bradford");
    let eliza = by_key(&t, "Pratt-7");
    assert_eq!(t.people[&eliza].name.surname, "Hart");
    assert_eq!(t.people[&eliza].name.birth_surname, "Pratt");
    assert_eq!(t.people[&eliza].birth.date, Some("1845~".parse().unwrap()));

    // Parents from Father/Mother; grandparents three generations up.
    let mut parents = vec![william, eliza];
    parents.sort();
    assert_eq!(t.parent_sets_of(anchor)[0].1.parents, parents);
    let mut grand = vec![by_key(&t, "Hart-80"), by_key(&t, "Webb-5")];
    grand.sort();
    assert_eq!(t.parent_sets_of(william)[0].1.parents, grand);
    assert_eq!(
        t.parent_sets_of(by_key(&t, "Hart-104"))[0].1.parents,
        parents
    );

    // The marriage from Spouses; co-parents without one are partners too.
    let mary = by_key(&t, "Lumb-55");
    let (_, m) = t.partnership_between(anchor, mary).unwrap();
    assert_eq!(m.kind, Some(PartnershipKind::Married));
    assert_eq!(m.events.marriage.date, Some("1898-06".parse().unwrap()));
    assert_eq!(m.events.marriage.place, "Leeds");
    assert!(t.partnership_between(william, eliza).is_some());

    // Same answers, same tree.
    assert_eq!(family(anchor), t);
}

#[test]
fn a_lookup_compares_against_your_tree() {
    let (mut e, me) = Editor::new_tree(
        "Mine",
        IdSource::Sequential(0),
        Clock::Stepping(Timestamp::from_millis(0)),
    );
    let mut p = e.tree().people[&me].clone();
    p.name.given = "Joseph".into();
    p.name.surname = "Hart".into();
    p.deceased = true;
    p.gender = Some(Gender::Male);
    e.update_person(me, p).unwrap();
    let ann = e
        .add_relative(
            me,
            famille_core::Relative::Child { with: None },
            Some(Gender::Female),
        )
        .unwrap();
    let mut a = e.tree().people[&ann].clone();
    a.name.given = "Ann".into();
    a.name.surname = "Lee".into();
    a.name.birth_surname = "Hart".into();
    e.update_person(ann, a).unwrap();

    let theirs = family(me);
    let c = compare(e.tree(), &theirs);
    let joseph = c.matches.iter().find(|m| m.mine == me).unwrap();
    assert_eq!(joseph.how, How::Anchor);
    let ann_match = c.matches.iter().find(|m| m.mine == ann).unwrap();
    assert_eq!(ann_match.how, How::Relative);
    // Joseph's wife, other daughter, parents, brother and grandparents.
    assert_eq!(c.missing.len(), 7);
    // Both matched people are offered their WikiTree ID.
    for id in [me, ann] {
        assert!(
            c.fields
                .iter()
                .any(|f| f.mine == id && f.field == Field::WikiTree && !f.conflict)
        );
    }
    let added = e
        .apply_comparison(&theirs, &c, &Selection::no_conflicts(&c))
        .unwrap();
    assert_eq!(added.len(), 7);
    assert_eq!(e.tree().people[&me].external_ids["wikitree"], "Hart-101");
    assert!(famille_core::validate::validate(e.tree()).is_empty());
}
