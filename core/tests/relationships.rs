//! Relationship labels on the invented fixture family (tests/common), covering every row of
//! `docs/relationships.md`.

mod common;

use common::fixture;

#[test]
fn labels_from_the_home_person() {
    let f = fixture();
    let expect = [
        ("Me", "home"),
        ("Don", "father"),
        ("Mary", "mother"),
        ("Al", "grandfather"),
        ("Betty", "grandmother"),
        ("Gus", "great-grandfather"),
        ("Ann", "aunt"),
        ("Hal", "half-uncle"),
        ("Greta", "great-aunt"),
        ("Sue", "sister"),
        ("Tom", "twin brother"),
        ("Hattie", "half-sister"),
        ("Cara", "first cousin"),
        ("Cody", "first cousin once removed"),
        ("Gil", "first cousin once removed"),
        ("Gina", "second cousin"),
        ("Ulf", "uncle by marriage"),
        ("Hugo", "husband"),
        ("Pat", "mother-in-law"),
        ("Bert", "brother-in-law"),
        ("Pip", "sibling-in-law"),
        ("Stan", "stepson"),
        ("Kim", "daughter"),
        ("Ken", "son-in-law"),
        ("Gabe", "grandson"),
        ("Gia", "great-granddaughter"),
        ("Sam", "brother-in-law"),
        ("Nia", "niece"),
        ("Nix", "sibling's child"),
        ("Nora", "grandniece"),
        ("Ari", "son"),
        ("Fay", "foster daughter"),
        ("Gail", "godmother"),
        ("Cora", "first cousin's wife"),
        ("Erin", "father's ex-wife"),
        ("Pam", "husband's grandmother"),
        ("Pia", "husband's aunt"),
        ("Sara", "sister's husband's mother"),
        ("Una", "aunt's husband's mother"),
        ("Xena", "husband's ex-partner"),
        ("Uma", "not related"),
    ];
    let mut wrong = Vec::new();
    for (who, want) in expect {
        let got = f.label("Me", who);
        if got != want {
            wrong.push(format!("{who}: got {got:?}, want {want:?}"));
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

#[test]
fn labels_from_other_people() {
    let f = fixture();
    for (focus, who, want) in [
        ("Kim", "Gus", "great-great-grandfather"),
        ("Kim", "Ari", "brother"),
        ("Kim", "Stan", "half-brother"),
        ("Stan", "Me", "stepmother"),
        ("Stan", "Xena", "mother"),
        ("Stan", "Yuri", "stepfather"),
        ("Stan", "Val", "stepbrother"),
        ("Fay", "Me", "foster mother"),
        ("Gina", "Me", "second cousin"),
        ("Gia", "Gus", "4× great-grandfather"),
        ("Gus", "Gia", "4× great-granddaughter"),
        ("Cody", "Me", "first cousin once removed"),
        ("Nora", "Me", "great-aunt"),
        ("Hal", "Me", "half-niece"),
        ("Cody", "Gus", "great-great-grandfather"),
    ] {
        assert_eq!(f.label(focus, who), want, "{who} from {focus}'s view");
    }
}

#[test]
fn deceased_people_are_late() {
    let mut f = fixture();
    for who in [
        "Al", "Hal", "Cody", "Nix", "Pia", "Una", "Erin", "Xena", "Ulf", "Ann", "Hugo", "Mary",
    ] {
        f.die(who);
    }
    for (focus, who, want) in [
        ("Me", "Al", "late grandfather"),
        ("Me", "Hal", "late half-uncle"),
        ("Me", "Cody", "late first cousin once removed"),
        ("Me", "Nix", "sibling's late child"),
        ("Me", "Ulf", "late uncle by marriage"),
        ("Me", "Ann", "late aunt"),
        ("Me", "Cara", "first cousin"),
        ("Me", "Hugo", "late husband"),
        ("Me", "Mary", "late mother"),
        // Relatives along a chain don't get "late", only the person labelled.
        ("Me", "Pia", "husband's late aunt"),
        ("Me", "Una", "aunt's husband's late mother"),
        // An ex who died keeps "ex-" only after a divorce, separation or annulment.
        ("Me", "Erin", "father's late ex-wife"),
        ("Me", "Xena", "husband's late partner"),
        ("Kim", "Me", "mother"),
        ("Me", "Me", "home"),
        ("Me", "Uma", "not related"),
    ] {
        assert_eq!(f.label(focus, who), want, "{who} from {focus}'s view");
    }
}
