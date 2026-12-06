//! Layout checks: concrete placements on the fixture family, and properties that must hold for
//! any tree (no overlaps, deterministic, each person drawn once).

mod common;

use std::collections::BTreeMap;

use common::fixture;
use famille_core::edit::{Clock, Editor, IdSource, Relative};
use famille_core::layout::{
    BOX_WIDTH, DOVE_SIZE, Fill, Fold, Folds, Layout, LayoutOptions, LineKind, PARTNER_GAP,
    PersonBox, Role, SIBLING_GAP, TOGGLE_SIZE, Toggle, box_names, dove_svg, fill, layout, reveal,
};
use famille_core::model::{
    ColourBy, Gender, Id, NameSettings, NameShow, ParentKind, Person, Timestamp,
};

fn check_properties(l: &Layout, home: Id) {
    assert!(
        l.boxes
            .iter()
            .any(|b| b.person == home && b.role == Role::Home)
    );
    let mut seen = BTreeMap::new();
    for b in &l.boxes {
        assert!(
            b.x.is_finite() && b.y.is_finite() && b.x >= -0.001 && b.y >= -0.001,
            "{b:?}"
        );
        if b.role != Role::Ghost {
            assert!(
                seen.insert(b.person, ()).is_none(),
                "{} drawn twice",
                b.person
            );
        }
    }
    for (i, a) in l.boxes.iter().enumerate() {
        for b in &l.boxes[i + 1..] {
            if a.y == b.y {
                assert!(
                    (a.x - b.x).abs() >= BOX_WIDTH + SIBLING_GAP.min(PARTNER_GAP) - 0.001,
                    "overlap: {} at {} and {} at {}",
                    a.person,
                    a.x,
                    b.person,
                    b.x
                );
            }
        }
    }
    // Every children toggle sits on a child line, in a spot of its own: open or folded, it is
    // joined to its parents, and never drawn over another family's line or toggle.
    let r = TOGGLE_SIZE / 2.0;
    for t in l.toggles.iter() {
        if !matches!(t.fold, Fold::Children(_)) {
            continue;
        }
        let joined = l.lines.iter().any(|line| {
            matches!(line.kind, LineKind::Child | LineKind::ChildOther)
                && line.points.windows(2).any(|w| {
                    (w[0].0 - t.x).abs() < 0.001
                        && (w[1].0 - t.x).abs() < 0.001
                        && w[0].1.min(w[1].1) < t.y - r + 0.001
                        && w[0].1.max(w[1].1) > t.y - r - 0.001
                })
        });
        assert!(joined, "children toggle not on a line: {t:?}");
        for u in l.toggles.iter() {
            if u.fold != t.fold {
                assert!(
                    (u.x - t.x).abs() >= TOGGLE_SIZE || (u.y - t.y).abs() >= TOGGLE_SIZE,
                    "toggles on top of each other: {t:?} and {u:?}"
                );
            }
        }
    }
    for line in &l.lines {
        assert!(line.points.len() >= 2);
        assert!(
            line.points
                .iter()
                .all(|(x, y)| x.is_finite() && y.is_finite())
        );
        // No kinks: a child line's horizontal run is either absent or clearly visible.
        if matches!(line.kind, LineKind::Child | LineKind::ChildOther) {
            for w in line.points.windows(2) {
                let run = (w[0].0 - w[1].0).abs();
                assert!(
                    run < 0.001 || run > 12.0 || (w[0].1 - w[1].1).abs() > 0.001,
                    "a {run} kink in {line:?}"
                );
            }
        }
    }
}

fn find(l: &Layout, id: Id) -> &PersonBox {
    l.box_of(id).unwrap_or_else(|| panic!("{id} not in layout"))
}

fn toggle(l: &Layout, fold: &Fold) -> Toggle {
    l.toggles
        .iter()
        .find(|t| &t.fold == fold)
        .cloned()
        .unwrap_or_else(|| panic!("no toggle for {fold:?}"))
}

const LABELS: LayoutOptions = LayoutOptions {
    show_labels: true,
    show_photos: false,
};

#[test]
fn fixture_from_me() {
    let f = fixture();
    let tree = f.e.tree();
    let me = f.id("Me");
    let l = layout(tree, me, &Folds::all(), &LABELS);
    check_properties(&l, me);

    let b = |n: &str| find(&l, f.id(n));
    // Parents a row up, father left of mother, centred over their children.
    assert!(b("Don").y < b("Me").y && b("Don").y == b("Mary").y);
    assert!(b("Don").x < b("Mary").x);
    // Siblings on my row, in birth order: Sue (1985) before me, twin Tom after.
    assert_eq!(b("Sue").y, b("Me").y);
    assert!(b("Sue").x < b("Me").x);
    // My husband sits right beside me.
    assert_eq!(b("Hugo").y, b("Me").y);
    assert!((b("Hugo").x - (b("Me").x + BOX_WIDTH + PARTNER_GAP)).abs() < 0.001);
    // Children below, grandchildren further down, and everyone below them: the whole family.
    assert!(b("Kim").y > b("Me").y && b("Gabe").y > b("Kim").y && b("Gia").y > b("Gabe").y);
    // Grandparents two rows up, great-grandparents three; the paternal ones on the left.
    assert!(b("Al").y < b("Don").y);
    assert!(b("Gus").y < b("Al").y);
    // Aunt Ann sits on the father's (left) side, with her descendants (no generation limit).
    assert!(b("Ann").x < b("Don").x);
    assert!(b("Cody").y > b("Cara").y);
    // Hugo's other family (step-son Stan) is drawn beside him, outwards.
    assert!(b("Xena").x > b("Hugo").x && b("Stan").y > b("Hugo").y);
    // Labels are from the home person.
    assert_eq!(b("Ann").label, "aunt");
    assert_eq!(b("Me").label, "home");
    // Fay is a foster child with Me as only parent: she hangs under me.
    assert!(b("Fay").y > b("Me").y);
    // Married-in families start folded: Hugo's mother Pat isn't drawn, Hugo has a ↑ toggle.
    assert!(l.box_of(f.id("Pat")).is_none());
    let up = toggle(&l, &Fold::Parents(f.id("Hugo")));
    assert!(!up.open && up.text() == "↑");
    assert!((up.x - (b("Hugo").x + BOX_WIDTH / 2.0)).abs() < 0.001 && up.y < b("Hugo").y);
    // The home person's own parents are open, with a "−" on the line into the top of the box.
    let mine = toggle(&l, &Fold::Parents(me));
    assert!(mine.open && mine.text() == "−");
    // Every family drawn downwards has a children toggle under its parents.
    let kids = toggle(&l, &Fold::children(&[me, f.id("Hugo")]));
    assert!(kids.open && kids.y > b("Me").y + b("Me").height);
    assert!(kids.y < b("Kim").y);
    // ... but not the families on my line, which fold from the child instead.
    assert!(
        !l.toggles
            .iter()
            .any(|t| t.fold == Fold::children(&[f.id("Don"), f.id("Mary")]))
    );
}

#[test]
fn a_tree_starts_with_close_family() {
    let f = fixture();
    let tree = f.e.tree();
    let me = f.id("Me");
    let l = layout(tree, me, &Folds::default(), &LayoutOptions::default());
    check_properties(&l, me);
    let shown = |n: &str| l.box_of(f.id(n)).is_some();
    // Parents and siblings (half-sister Hattie too), grandparents with aunt Ann and half-uncle
    // Hal, partner Hugo with step-son Stan, children and grandchildren.
    for n in [
        "Don", "Mary", "Sue", "Tom", "Hattie", "Al", "Betty", "Ann", "Hal", "Hugo", "Stan", "Kim",
        "Ari", "Fay", "Gabe",
    ] {
        assert!(shown(n), "{n} is close family");
    }
    // Great-grandparents (and great-aunt Greta), cousins, nieces, great-grandchildren, and
    // Hugo's ex's other family start folded.
    for n in ["Gus", "Gwen", "Greta", "Cara", "Nia", "Gia", "Val"] {
        assert!(!shown(n), "{n} starts folded");
    }
    let t = |fold: Fold| toggle(&l, &fold);
    assert_eq!(t(Fold::Parents(f.id("Al"))).text(), "↑");
    assert_eq!(t(Fold::children(&[f.id("Ann"), f.id("Ulf")])).text(), "+1");
    assert_eq!(t(Fold::children(&[f.id("Sue"), f.id("Sam")])).text(), "+2");
    assert_eq!(t(Fold::children(&[f.id("Gabe")])).text(), "+1");

    // Opening a grandparent's parents adds them and their other children, whose own children
    // start folded.
    let mut folds = Folds::default();
    folds.set(Fold::Parents(f.id("Al")), true);
    let l = layout(tree, me, &folds, &LayoutOptions::default());
    check_properties(&l, me);
    assert!(l.box_of(f.id("Gus")).is_some() && l.box_of(f.id("Greta")).is_some());
    assert!(l.box_of(f.id("Cara")).is_none());

    // Expand All draws what used to be the default; choices on top of it still count, and
    // both survive being stored.
    let mut all = Folds::all();
    assert!(!all.is_empty() && Folds::default().is_empty());
    assert!(
        layout(tree, me, &all, &LayoutOptions::default())
            .box_of(f.id("Cody"))
            .is_some()
    );
    all.set(Fold::children(&[f.id("Ann"), f.id("Ulf")]), false);
    assert!(
        layout(tree, me, &all, &LayoutOptions::default())
            .box_of(f.id("Cara"))
            .is_none()
    );
    assert_eq!(all.to_strings()[0], "all");
    assert_eq!(Folds::from_strings(all.to_strings()), all);
    assert_eq!(Folds::from_strings(folds.to_strings()), folds);
}

#[test]
fn folds_hide_and_show_branches() {
    let f = fixture();
    let tree = f.e.tree();
    let me = f.id("Me");
    let mut folds = Folds::default();
    folds.set(Fold::children(&[f.id("Hugo"), me]), false);
    folds.set(Fold::Parents(f.id("Don")), false);
    folds.set(Fold::Parents(f.id("Hugo")), true);
    let l = layout(tree, me, &folds, &LayoutOptions::default());
    check_properties(&l, me);
    // My children with Hugo, and theirs, are folded away; the toggle counts the children.
    for gone in ["Kim", "Gabe", "Gia", "Al", "Ann", "Gus", "Cara"] {
        assert!(l.box_of(f.id(gone)).is_none(), "{gone} is folded away");
    }
    let kids = toggle(&l, &Fold::children(&[me, f.id("Hugo")]));
    assert_eq!(
        (kids.open, kids.count, kids.text().as_str()),
        (false, 2, "+2")
    );
    // Don's parents and siblings are folded, mine aren't.
    assert!(l.box_of(f.id("Don")).is_some() && l.box_of(f.id("Sue")).is_some());
    // Hugo's mother is open now, with his siblings beside him (outwards, right) and her own
    // parents folded.
    let b = |n: &str| find(&l, f.id(n));
    assert!(b("Pat").y < b("Hugo").y);
    assert!(b("Bert").y == b("Hugo").y && b("Bert").x > b("Hugo").x);
    assert!(l.box_of(f.id("Pam")).is_none());
    assert!(!toggle(&l, &Fold::Parents(f.id("Pat"))).open);

    // Folds survive being stored as strings.
    let again = Folds::from_strings(folds.to_strings());
    assert_eq!(again, folds);
    assert!(
        Folds::from_strings(["?nonsense", "+x:1", "-c:", "+p:not-a-uuid"]).is_empty(),
        "unreadable folds are skipped"
    );
}

#[test]
fn reveal_opens_the_way_to_someone() {
    let f = fixture();
    let tree = f.e.tree();
    let me = f.id("Me");
    let mut folds = Folds::default();
    folds.set(Fold::children(&[f.id("Hugo"), me]), false);
    // Pia is Hugo's mother's half-sister: through Hugo's and Pat's parents, then Pam's children.
    for who in ["Gia", "Pia", "Bert"] {
        assert!(reveal(tree, me, &mut folds, f.id(who)), "{who}");
        let l = layout(tree, me, &folds, &LayoutOptions::default());
        check_properties(&l, me);
        assert!(l.box_of(f.id(who)).is_some(), "{who} revealed");
    }
    // Partners' partners are drawn too, so Val (Xena's partner Yuri's son) is one fold away.
    assert!(reveal(tree, me, &mut folds, f.id("Val")));
    // Gail is only my godmother, a second parent set, which the drawing doesn't follow: the
    // app offers to make her the home person instead.
    let before = folds.clone();
    assert!(!reveal(tree, me, &mut folds, f.id("Gail")));
    assert_eq!(folds, before);
}

#[test]
fn every_home_in_the_fixture() {
    let f = fixture();
    let tree = f.e.tree();
    let all = [
        LayoutOptions::default(),
        LABELS,
        LayoutOptions {
            show_labels: true,
            show_photos: true,
        },
    ];
    for opts in all {
        for (&id, _) in tree.living_people() {
            let expanded = layout(tree, id, &Folds::all(), &opts);
            check_properties(&expanded, id);
            let l = layout(tree, id, &Folds::default(), &opts);
            check_properties(&l, id);
            assert_eq!(
                l,
                layout(tree, id, &Folds::default(), &opts),
                "deterministic"
            );
        }
    }
}

/// A small deterministic random number generator, so the property test needs no crates.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 33) as usize) % n
    }
}

fn random_tree(seed: u64, steps: usize) -> (Editor, Vec<Id>) {
    let mut rng = Lcg(seed);
    let (mut e, me) = Editor::new_tree(
        "Random",
        IdSource::Sequential(seed as u128 * 1_000_000),
        Clock::Stepping(Timestamp::from_millis(0)),
    );
    let mut people = vec![me];
    for _ in 0..steps {
        let who = people[rng.next(people.len())];
        let gender = [Some(Gender::Female), Some(Gender::Male), None][rng.next(3)];
        let result = match rng.next(10) {
            0..=2 => e.add_relative(who, Relative::Parent, gender),
            3 | 4 => e.add_relative(
                who,
                Relative::Partner {
                    current: rng.next(3) > 0,
                },
                gender,
            ),
            5..=7 => {
                let partners = e.tree().partnerships_of(who);
                let with = partners
                    .get(rng.next(partners.len() + 1))
                    .and_then(|(_, p)| p.other(who));
                e.add_relative(who, Relative::Child { with }, gender)
            }
            8 => e.add_relative(who, Relative::Sibling, gender),
            _ => {
                // Occasional odd links: cousin marriages, step and adoptive parent sets.
                let other = people[rng.next(people.len())];
                if rng.next(2) == 0 {
                    e.link_partners(who, other, true).map(|_| other)
                } else {
                    e.set_parents(who, 2, vec![other], ParentKind::Step, String::new())
                        .map(|_| other)
                }
            }
        };
        if let Ok(id) = result
            && !people.contains(&id)
        {
            people.push(id);
        }
    }
    (e, people)
}

/// Flips some of the layout's toggles, chosen by `rng`.
fn random_folds(rng: &mut Lcg, l: &Layout, folds: &mut Folds) {
    for t in &l.toggles {
        if rng.next(4) == 0 {
            folds.set(t.fold.clone(), !t.open);
        }
    }
}

#[test]
fn random_trees_hold_the_properties() {
    let mut rng = Lcg(7);
    for seed in 1..=40 {
        let (e, people) = random_tree(seed, 60);
        let tree = e.tree();
        for (i, &home) in people.iter().enumerate().step_by(7) {
            let opts = LayoutOptions {
                show_labels: i % 2 == 0,
                show_photos: false,
            };
            let mut folds = if i % 14 == 0 {
                Folds::all()
            } else {
                Folds::default()
            };
            for round in 0..3 {
                let l = layout(tree, home, &folds, &opts);
                check_properties(&l, home);
                // An open married-in family can push a couple apart (`layout.md`), so only
                // the starting folds promise this.
                if round == 0 {
                    check_parent_couples(&l, tree);
                }
                assert_eq!(
                    l,
                    layout(tree, home, &folds, &opts),
                    "seed {seed}: deterministic"
                );
                random_folds(&mut rng, &l, &mut folds);
            }
            // Anyone folded away can be revealed, or the app offers them as the home person.
            let target = people[rng.next(people.len())];
            if reveal(tree, home, &mut folds, target) {
                let l = layout(tree, home, &folds, &opts);
                assert!(l.box_of(target).is_some(), "seed {seed}: revealed");
            }
        }
    }
}

#[test]
fn labels_are_from_the_home_person() {
    let f = fixture();
    let l = layout(f.e.tree(), f.id("Al"), &Folds::default(), &LABELS);
    assert_eq!(find(&l, f.id("Al")).label, "home");
    assert_eq!(find(&l, f.id("Me")).label, "granddaughter");
    assert_eq!(find(&l, f.id("Don")).label, "son");
}

/// Nobody is drawn between two partners who are someone's parents in the view, so the line to
/// their children always starts between them.
fn check_parent_couples(l: &Layout, tree: &famille_core::Tree) {
    for a in l.boxes.iter().filter(|b| b.role == Role::Ancestor) {
        for (_, p) in tree.partnerships_of(a.person) {
            let Some(other) = p.other(a.person) else {
                continue;
            };
            let Some(b) = l
                .box_of(other)
                .filter(|b| b.role == Role::Ancestor && b.y == a.y)
            else {
                continue;
            };
            let (lo, hi) = (a.x.min(b.x), a.x.max(b.x));
            if let Some(between) = l.boxes.iter().find(|c| c.y == a.y && c.x > lo && c.x < hi) {
                panic!(
                    "{} is drawn between partners {} and {}",
                    tree.people[&between.person].display_name(),
                    tree.people[&a.person].display_name(),
                    tree.people[&other].display_name()
                );
            }
        }
    }
}

#[test]
fn nobody_between_parent_couples() {
    let f = fixture();
    let tree = f.e.tree();
    for (&id, _) in tree.living_people() {
        check_parent_couples(
            &layout(tree, id, &Folds::default(), &LayoutOptions::default()),
            tree,
        );
    }
}

fn named(given: &str, surname: &str, birth_given: &str, birth_surname: &str) -> Person {
    let mut p = Person::default();
    p.name.given = given.into();
    p.name.surname = surname.into();
    p.name.birth_given = birth_given.into();
    p.name.birth_surname = birth_surname.into();
    p
}

fn names(p: &Person, f: impl FnOnce(&mut NameSettings)) -> ([String; 2], String) {
    let mut s = NameSettings::default();
    f(&mut s);
    box_names(p, &s)
}

#[test]
fn name_settings_word_the_box() {
    let p = named("Mary Alice", "Smith", "", "Jones");
    let lines = |r: ([String; 2], String)| r.0.map(|s| s.to_string());
    assert_eq!(lines(names(&p, |_| {})), ["Mary Alice", "Smith"]);
    assert_eq!(names(&p, |_| {}).1, "MS");
    let birth = names(&p, |s| s.show = NameShow::Birth);
    assert_eq!(birth.0, ["Mary Alice", "Jones"]);
    assert_eq!(birth.1, "MJ");
    assert_eq!(
        names(&p, |s| s.show = NameShow::NowAndBirth).0,
        ["Mary Alice", "Smith (Jones)"]
    );
    assert_eq!(
        names(&p, |s| s.show = NameShow::BirthAndNow).0,
        ["Mary Alice", "Jones (Smith)"]
    );
    assert_eq!(names(&p, |s| s.middle_names = false).0, ["Mary", "Smith"]);
    assert_eq!(
        names(&p, |s| s.given_first = false).0,
        ["Smith", "Mary Alice"]
    );

    // Unchanged surnames aren't repeated, and either name stands in for a missing other.
    let same = named("Tom", "Brown", "", "");
    assert_eq!(
        names(&same, |s| s.show = NameShow::NowAndBirth).0,
        ["Tom", "Brown"]
    );
    assert_eq!(
        names(&same, |s| s.show = NameShow::Birth).0,
        ["Tom", "Brown"]
    );
    let birth_only = named("", "", "Ann", "Lee");
    assert_eq!(names(&birth_only, |_| {}).0, ["Ann", "Lee"]);
    assert_eq!(
        names(&Person::default(), |_| {}),
        (["".into(), "".into()], "".into())
    );
}

#[test]
fn nicknames_follow_the_given_names() {
    let mut p = named("Robert James", "Hill", "", "");
    p.name.nickname = "Bob".into();
    assert_eq!(names(&p, |_| {}).0[0], "Robert James");
    assert_eq!(names(&p, |s| s.nicknames = true).0[0], "Robert James “Bob”");
    assert_eq!(
        names(&p, |s| {
            s.nicknames = true;
            s.middle_names = false;
        })
        .0[0],
        "Robert “Bob”"
    );
    p.name.nickname = "Robert".into();
    assert_eq!(names(&p, |s| s.nicknames = true).0[0], "Robert James");
}

#[test]
fn colour_by_picks_the_fill() {
    let mut p = Person {
        gender: Some(Gender::Female),
        colour: "Green".into(),
        ..Person::default()
    };
    assert_eq!(fill(&p, ColourBy::Gender), Fill::Female);
    assert_eq!(fill(&p, ColourBy::Living), Fill::Living);
    assert_eq!(fill(&p, ColourBy::Colour), Fill::Label(0xbfe3b4));
    assert_eq!(fill(&p, ColourBy::None), Fill::Plain);
    p.deceased = true;
    p.colour = "#C0392B".into();
    assert_eq!(fill(&p, ColourBy::Living), Fill::Deceased);
    assert_eq!(fill(&p, ColourBy::Colour), Fill::Label(0xc0392b));
    for bad in ["", "teal", "#12345", "#12345g", "c0392b"] {
        p.colour = bad.into();
        assert_eq!(fill(&p, ColourBy::Colour), Fill::Plain, "{bad}");
    }
    p.gender = None;
    assert_eq!(fill(&p, ColourBy::Gender), Fill::UnknownGender);
}

#[test]
fn layout_uses_the_tree_settings() {
    let mut f = fixture();
    let focus = f.ids["Ann"];
    let mut s = f.e.tree().settings.clone();
    s.names.given_first = false;
    s.colour_by = ColourBy::None;
    f.e.update_settings(s).unwrap();
    let l = layout(
        f.e.tree(),
        focus,
        &Folds::default(),
        &LayoutOptions::default(),
    );
    // Fixture people have only given names, so the surname line on top is empty.
    assert_eq!(find(&l, focus).names, ["", "Ann"]);
    assert!(l.boxes.iter().all(|b| b.fill == Fill::Plain));
}

#[test]
fn parents_sit_a_partner_gap_apart_over_their_child() {
    let (mut e, me) = Editor::new_tree(
        "Parents",
        IdSource::Sequential(0),
        Clock::Stepping(Timestamp::from_millis(0)),
    );
    let dad = e
        .add_relative(me, Relative::Parent, Some(Gender::Male))
        .unwrap();
    let mum = e
        .add_relative(me, Relative::Parent, Some(Gender::Female))
        .unwrap();
    let l = layout(e.tree(), me, &Folds::default(), &LayoutOptions::default());
    let (d, m, c) = (find(&l, dad), find(&l, mum), find(&l, me));
    assert_eq!(m.x - (d.x + d.width), PARTNER_GAP);
    let drop = (d.x + d.width + m.x) / 2.0;
    assert_eq!(drop, c.x + c.width / 2.0, "the drop sits over the child");
}

#[test]
fn deceased_people_get_a_dove() {
    let mut f = fixture();
    let ann = f.ids["Ann"];
    let mut p = f.e.tree().people[&ann].clone();
    p.deceased = true;
    f.e.update_person(ann, p).unwrap();
    let l = layout(
        f.e.tree(),
        ann,
        &Folds::default(),
        &LayoutOptions::default(),
    );
    let b = find(&l, ann);
    // The colour stays; the dove sits in the top right corner and the names make room for it.
    assert_eq!(b.fill, Fill::Female);
    let (x, y, badge) = b.dove(false).unwrap();
    assert!(!badge);
    assert!(
        (x + DOVE_SIZE - (b.x + b.width - 6.0)).abs() < 0.001 && (y - (b.y + 6.0)).abs() < 0.001
    );
    assert!(b.text_width(false) < b.width - 12.0);
    // With photos it is a badge on the photo, and the names get the full width.
    let (_, _, badge) = b.dove(true).unwrap();
    assert!(badge && b.text_width(true) == b.width - 12.0);
    assert!(
        l.boxes
            .iter()
            .all(|b| b.dove(false).is_some() == b.deceased)
    );
    assert!(dove_svg(0.0, 0.0, 24.0).starts_with("M2.00 10.60 L"));
}

/// Places where one family's child line crosses another's: a horizontal run passing through the
/// inside of a vertical one.
fn crossings(l: &Layout) -> usize {
    let segs: Vec<((f64, f64), (f64, f64))> = l
        .lines
        .iter()
        .filter(|c| matches!(c.kind, LineKind::Child | LineKind::ChildOther) && c.points.len() == 2)
        .map(|c| (c.points[0], c.points[1]))
        .collect();
    let inside = |v: f64, a: f64, b: f64| v > a.min(b) + 0.5 && v < a.max(b) - 0.5;
    let mut n = 0;
    for h in segs.iter().filter(|s| (s.0.1 - s.1.1).abs() < 0.001) {
        for v in segs.iter().filter(|s| (s.0.0 - s.1.0).abs() < 0.001) {
            if inside(v.0.0, h.0.0, h.1.0) && inside(h.0.1, v.0.1, v.1.1) {
                n += 1;
            }
        }
    }
    n
}

#[test]
fn child_lines_do_not_cross() {
    // The fixture has a son with an ex-partner and a wife whose children spread wide (Albert,
    // Olive and Betty): their rail used to run across the ex-partner's drop.
    let f = fixture();
    let tree = f.e.tree();
    // Deeper down, the inward-facing side of an ancestor couple (the mother's father's
    // siblings, say) has descendants that must pass the other family's line: a known limit
    // (`layout.md`, "Algorithm").
    for who in [
        "Me", "Tom", "Sue", "Don", "Ann", "Hugo", "Al", "Gus", "Greta", "Gil", "Hal",
    ] {
        let id = f.id(who);
        let l = layout(tree, id, &Folds::default(), &LayoutOptions::default());
        let n = crossings(&l);
        assert_eq!(n, 0, "{n} crossings from {who}");
    }
}
