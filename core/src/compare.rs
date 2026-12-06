//! "Compare with another tree": which people two trees share, which of their relatives yours is
//! missing, and which facts you haven't recorded. See `docs/compare.md`. Applying the
//! suggestions is [`crate::Editor::apply_comparison`].

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

use crate::date::FuzzyDate;
use crate::index::Index;
use crate::model::{Event, Gender, Id, Meta, Person, Tree};

/// Points a scored pair needs to be matched with no other evidence.
const SEED_THRESHOLD: u8 = 70;
/// Points a pair of relatives of an already matched pair needs, in the same role.
const RELATIVE_THRESHOLD: u8 = 45;
/// A candidate is clear when no other candidate for either person is within this many points.
const CLEAR_MARGIN: u8 = 5;
/// The score given to an anchor match.
const ANCHOR_SCORE: u8 = 90;
/// `externalIds` keys that identify the same person across two trees.
const ANCHOR_KEYS: [&str; 3] = ["gedcomUid", "wikitree", "familyecho"];

/// How one person is related to another.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Role {
    Parent,
    Partner,
    Child,
}

impl Role {
    const ALL: [Role; 3] = [Role::Parent, Role::Partner, Role::Child];

    pub fn word(self) -> &'static str {
        match self {
            Role::Parent => "parent",
            Role::Partner => "partner",
            Role::Child => "child",
        }
    }
}

/// How a match was made (`docs/compare.md`, Matching).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum How {
    Anchor,
    Seed,
    Relative,
}

/// One piece of evidence that two people are the same.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reason {
    SameId,
    /// The same value for this `externalIds` key.
    SameExternalId(String),
    SameGiven,
    CompatibleGiven,
    SameSurname,
    /// Birth years, yours then theirs.
    BirthYears(i32, i32),
    /// Death years, yours then theirs.
    DeathYears(i32, i32),
    BirthPlace,
    /// They are this kind of relative of your person `of` in both trees.
    SameRelative {
        of: Id,
        role: Role,
    },
}

impl Reason {
    /// The reason in words. `mine` is your tree, for the names of relatives.
    pub fn describe(&self, mine: &Tree) -> String {
        match self {
            Reason::SameId => "same person id".into(),
            Reason::SameExternalId(key) => format!("same {} id", source_name(key)),
            Reason::SameGiven => "same given name".into(),
            Reason::CompatibleGiven => "similar given name".into(),
            Reason::SameSurname => "same surname".into(),
            Reason::BirthYears(a, b) if a == b => format!("both born {a}"),
            Reason::BirthYears(a, b) => format!("born {a} and {b}"),
            Reason::DeathYears(a, b) if a == b => format!("both died {a}"),
            Reason::DeathYears(a, b) => format!("died {a} and {b}"),
            Reason::BirthPlace => "same birthplace".into(),
            Reason::SameRelative { of, role } => {
                let name = mine
                    .person(*of)
                    .map_or_else(String::new, Person::display_name);
                format!("a {} of {name} in both trees", role.word())
            }
        }
    }
}

fn source_name(key: &str) -> &str {
    match key {
        "gedcomUid" => "GEDCOM",
        "wikitree" => "WikiTree",
        "familyecho" => "Family Echo",
        other => other,
    }
}

/// A person in your tree and the same person in theirs.
#[derive(Debug, Clone, PartialEq)]
pub struct Match {
    pub mine: Id,
    pub theirs: Id,
    pub how: How,
    /// Out of 90.
    pub score: u8,
    pub reasons: Vec<Reason>,
}

/// Whom a missing person attaches to: a person in your tree, or another missing person (by
/// their id in their tree).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Attach {
    Mine(Id),
    Theirs(Id),
}

/// A person in their tree that yours doesn't have: the `role` (parent, partner or child) of
/// `attach_to`.
#[derive(Debug, Clone, PartialEq)]
pub struct MissingPerson {
    pub theirs: Id,
    pub attach_to: Attach,
    pub role: Role,
}

impl MissingPerson {
    /// How they attach, in words: "father of Ann Lee (born 1900)". The word follows the
    /// missing person's gender.
    pub fn describe(&self, mine: &Tree, theirs: &Tree) -> String {
        let gender = theirs.person(self.theirs).and_then(|p| p.gender);
        let word = match (self.role, gender) {
            (Role::Parent, Some(Gender::Female)) => "mother",
            (Role::Parent, Some(Gender::Male)) => "father",
            (Role::Child, Some(Gender::Female)) => "daughter",
            (Role::Child, Some(Gender::Male)) => "son",
            (role, _) => role.word(),
        };
        let of = match self.attach_to {
            Attach::Mine(id) => mine.person(id),
            Attach::Theirs(id) => theirs.person(id),
        };
        format!("{word} of {}", of.map_or_else(String::new, describe_person))
    }
}

/// A field of a person that a comparison can suggest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Field {
    Given,
    Surname,
    BirthSurname,
    Nickname,
    Gender,
    Deceased,
    BirthDate,
    BirthPlace,
    DeathDate,
    DeathPlace,
    DeathCause,
    BurialDate,
    BurialPlace,
    Profession,
    Notes,
    WikiTree,
}

impl Field {
    pub const ALL: [Field; 16] = [
        Field::Given,
        Field::Surname,
        Field::BirthSurname,
        Field::Nickname,
        Field::Gender,
        Field::Deceased,
        Field::BirthDate,
        Field::BirthPlace,
        Field::DeathDate,
        Field::DeathPlace,
        Field::DeathCause,
        Field::BurialDate,
        Field::BurialPlace,
        Field::Profession,
        Field::Notes,
        Field::WikiTree,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Field::Given => "Given names",
            Field::Surname => "Surname",
            Field::BirthSurname => "Birth surname",
            Field::Nickname => "Nickname",
            Field::Gender => "Gender",
            Field::Deceased => "Deceased",
            Field::BirthDate => "Birth date",
            Field::BirthPlace => "Birthplace",
            Field::DeathDate => "Death date",
            Field::DeathPlace => "Death place",
            Field::DeathCause => "Cause of death",
            Field::BurialDate => "Burial date",
            Field::BurialPlace => "Burial place",
            Field::Profession => "Profession",
            Field::Notes => "Notes",
            Field::WikiTree => "WikiTree ID",
        }
    }

    /// The field's value in words; empty when not recorded.
    pub fn value(self, p: &Person) -> String {
        match self {
            Field::Given => p.name.given.clone(),
            Field::Surname => p.name.surname.clone(),
            Field::BirthSurname => p.name.birth_surname.clone(),
            Field::Nickname => p.name.nickname.clone(),
            Field::Gender => match p.gender {
                Some(Gender::Female) => "female".into(),
                Some(Gender::Male) => "male".into(),
                Some(Gender::Other) => "other".into(),
                None => String::new(),
            },
            Field::Deceased => {
                if p.is_deceased() {
                    "deceased".into()
                } else {
                    String::new()
                }
            }
            Field::BirthDate => date_text(&p.birth),
            Field::BirthPlace => p.birth.place.clone(),
            Field::DeathDate => date_text(&p.death),
            Field::DeathPlace => p.death.place.clone(),
            Field::DeathCause => p.death_cause.clone(),
            Field::BurialDate => date_text(&p.burial),
            Field::BurialPlace => p.burial.place.clone(),
            Field::Profession => p.bio.profession.clone(),
            Field::Notes => p.bio.notes.clone(),
            Field::WikiTree => p.external_ids.get("wikitree").cloned().unwrap_or_default(),
        }
    }

    /// Copies this field from `from` into `to`. A date carries its phrase with it.
    pub fn copy(self, from: &Person, to: &mut Person) {
        fn date(from: &Event, to: &mut Event) {
            to.date = from.date;
            to.date_phrase = from.date_phrase.clone();
        }
        match self {
            Field::Given => to.name.given = from.name.given.clone(),
            Field::Surname => to.name.surname = from.name.surname.clone(),
            Field::BirthSurname => to.name.birth_surname = from.name.birth_surname.clone(),
            Field::Nickname => to.name.nickname = from.name.nickname.clone(),
            Field::Gender => {
                to.gender = from.gender;
                to.gender_description = from.gender_description.clone();
            }
            Field::Deceased => to.deceased = from.is_deceased(),
            Field::BirthDate => date(&from.birth, &mut to.birth),
            Field::BirthPlace => to.birth.place = from.birth.place.clone(),
            Field::DeathDate => date(&from.death, &mut to.death),
            Field::DeathPlace => to.death.place = from.death.place.clone(),
            Field::DeathCause => to.death_cause = from.death_cause.clone(),
            Field::BurialDate => date(&from.burial, &mut to.burial),
            Field::BurialPlace => to.burial.place = from.burial.place.clone(),
            Field::Profession => to.bio.profession = from.bio.profession.clone(),
            Field::Notes => to.bio.notes = from.bio.notes.clone(),
            Field::WikiTree => match from.external_ids.get("wikitree") {
                Some(v) => {
                    to.external_ids.insert("wikitree".into(), v.clone());
                }
                None => {
                    to.external_ids.remove("wikitree");
                }
            },
        }
    }
}

fn date_text(e: &Event) -> String {
    let phrase = e.date_phrase.trim();
    match (&e.date, phrase) {
        (Some(d), "") => d.to_human(),
        (Some(d), _) => format!("{} ({phrase})", d.to_human()),
        (None, _) => phrase.to_owned(),
    }
}

/// A field filled in their tree that differs from yours.
#[derive(Debug, Clone, PartialEq)]
pub struct FieldSuggestion {
    pub mine: Id,
    pub theirs: Id,
    pub field: Field,
    pub mine_value: String,
    pub theirs_value: String,
    /// Your value isn't empty: accepting replaces it.
    pub conflict: bool,
}

/// The result of comparing your tree with theirs.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Comparison {
    /// By your person's id.
    pub matches: Vec<Match>,
    /// In the order found: everyone comes after the person they attach to.
    pub missing: Vec<MissingPerson>,
    /// By your person's id, then field.
    pub fields: Vec<FieldSuggestion>,
}

/// The suggestions the user ticked.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Selection {
    /// Missing people, by their id in their tree.
    pub people: BTreeSet<Id>,
    /// Field suggestions, by your person's id.
    pub fields: BTreeSet<(Id, Field)>,
}

impl Selection {
    /// Every suggestion of a comparison.
    pub fn all(c: &Comparison) -> Self {
        Self {
            people: c.missing.iter().map(|m| m.theirs).collect(),
            fields: c.fields.iter().map(|f| (f.mine, f.field)).collect(),
        }
    }

    /// Every missing person and every field suggestion that fills an empty field.
    pub fn no_conflicts(c: &Comparison) -> Self {
        Self {
            people: c.missing.iter().map(|m| m.theirs).collect(),
            fields: c
                .fields
                .iter()
                .filter(|f| !f.conflict)
                .map(|f| (f.mine, f.field))
                .collect(),
        }
    }
}

/// "Joseph Hart (1871–1932)": a name and life years, for lists of suggestions.
pub fn describe_person(p: &Person) -> String {
    let year = |e: &Event| e.date.as_ref().and_then(|d| d.sort_point().year);
    let name = p.display_name();
    match (year(&p.birth), year(&p.death)) {
        (Some(b), Some(d)) => format!("{name} ({b}–{d})"),
        (Some(b), None) => format!("{name} (born {b})"),
        (None, Some(d)) => format!("{name} (died {d})"),
        (None, None) => name,
    }
}

/// A copy of their person to add to your tree: no metadata, photo or custom fields, and no
/// `externalIds.gedcom` (a GEDCOM xref only means something inside its own file).
pub fn copy_person(p: &Person) -> Person {
    let mut out = p.clone();
    out.meta = Meta::default();
    out.photo = None;
    out.custom.clear();
    out.external_ids.remove("gedcom");
    out
}

// ---- Normalising and scoring ----------------------------------------------------------------

/// Lower case, accents removed, apostrophes dropped and other punctuation as single spaces.
pub fn normalise(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars().flat_map(char::to_lowercase) {
        let plain = match c {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' => "a",
            'æ' => "ae",
            'ç' | 'ć' | 'č' => "c",
            'ď' | 'đ' | 'ð' => "d",
            'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ė' | 'ę' | 'ě' => "e",
            'ì' | 'í' | 'î' | 'ï' | 'ī' | 'į' | 'ı' => "i",
            'ł' | 'ľ' | 'ĺ' => "l",
            'ñ' | 'ń' | 'ň' => "n",
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ő' => "o",
            'œ' => "oe",
            'ŕ' | 'ř' => "r",
            'ś' | 'š' | 'ş' | 'ș' => "s",
            'ß' => "ss",
            'ť' | 'ţ' | 'ț' => "t",
            'ù' | 'ú' | 'û' | 'ü' | 'ū' | 'ů' | 'ű' | 'ų' => "u",
            'ý' | 'ÿ' => "y",
            'ź' | 'ż' | 'ž' => "z",
            'þ' => "th",
            '\'' | '’' | '`' => "",
            c if c.is_alphanumeric() => {
                out.push(c);
                continue;
            }
            _ => " ",
        };
        out.push_str(plain);
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What scoring looks at, normalised once per person.
struct Facts {
    given: Vec<String>,
    nickname: String,
    surnames: Vec<String>,
    gender: Option<Gender>,
    pet: bool,
    /// Year, and whether the date is exact (an `On` date that isn't approximate).
    birth: Option<(i32, bool)>,
    death: Option<(i32, bool)>,
    places: BTreeSet<String>,
}

fn facts(p: &Person) -> Facts {
    let given = if p.name.given.trim().is_empty() {
        &p.name.birth_given
    } else {
        &p.name.given
    };
    let mut surnames: Vec<String> = [&p.name.surname, &p.name.birth_surname]
        .into_iter()
        .map(|s| normalise(s))
        .filter(|s| !s.is_empty())
        .collect();
    surnames.dedup();
    Facts {
        given: normalise(given)
            .split(' ')
            .filter(|w| !w.is_empty())
            .map(str::to_owned)
            .collect(),
        nickname: normalise(&p.name.nickname),
        surnames,
        gender: p.gender,
        pet: p.pet.is_some(),
        birth: year(&p.birth),
        death: year(&p.death),
        places: normalise(&p.birth.place)
            .split(' ')
            .filter(|w| w.chars().count() >= 3)
            .map(str::to_owned)
            .collect(),
    }
}

fn year(e: &Event) -> Option<(i32, bool)> {
    let date = e.date.as_ref()?;
    let point = date.sort_point();
    let exact = matches!(date, FuzzyDate::On(_)) && !point.approximate;
    Some((point.year?, exact))
}

/// Points for two years from `points` (same, 1 apart, 2 apart); `Err` when too far apart.
fn year_points(
    a: Option<(i32, bool)>,
    b: Option<(i32, bool)>,
    points: [u8; 3],
) -> Result<Option<(u8, i32, i32)>, ()> {
    let (Some((x, x_exact)), Some((y, y_exact))) = (a, b) else {
        return Ok(None);
    };
    let apart = x.abs_diff(y);
    let limit = if x_exact && y_exact { 5 } else { 15 };
    if apart > limit {
        return Err(());
    }
    let p = points.get(apart as usize).copied().unwrap_or(0);
    Ok(Some((p, x, y)))
}

fn given_compatible(a: &Facts, b: &Facts) -> bool {
    let (Some(a0), Some(b0)) = (a.given.first(), b.given.first()) else {
        return false;
    };
    a0.starts_with(b0.as_str())
        || b0.starts_with(a0.as_str())
        || (!a.nickname.is_empty() && a.nickname == *b0)
        || (!b.nickname.is_empty() && b.nickname == *a0)
        || a.given.contains(b0)
        || b.given.contains(a0)
}

/// The score of a pair out of 90, with the reasons; `None` when the pair is rejected.
fn score(mine: &Facts, theirs: &Facts) -> Option<(u8, Vec<Reason>)> {
    let (a0, b0) = (mine.given.first()?, theirs.given.first()?);
    if mine.pet != theirs.pet {
        return None;
    }
    if let (Some(x), Some(y)) = (mine.gender, theirs.gender)
        && x != y
    {
        return None;
    }
    let mut points = 0;
    let mut reasons = Vec::new();
    if a0 == b0 {
        points += 30;
        reasons.push(Reason::SameGiven);
    } else if given_compatible(mine, theirs) {
        points += 15;
        reasons.push(Reason::CompatibleGiven);
    } else {
        return None;
    }
    let no_surnames = mine.surnames.is_empty() && theirs.surnames.is_empty();
    if no_surnames || mine.surnames.iter().any(|s| theirs.surnames.contains(s)) {
        points += 25;
        if !no_surnames {
            reasons.push(Reason::SameSurname);
        }
    }
    if let Some((p, x, y)) = year_points(mine.birth, theirs.birth, [20, 15, 8]).ok()? {
        points += p;
        reasons.push(Reason::BirthYears(x, y));
    }
    if let Some((p, x, y)) = year_points(mine.death, theirs.death, [10, 8, 4]).ok()? {
        points += p;
        reasons.push(Reason::DeathYears(x, y));
    }
    if !mine.places.is_disjoint(&theirs.places) {
        points += 5;
        reasons.push(Reason::BirthPlace);
    }
    Some((points, reasons))
}

/// Candidate pairs, taken best first when clear (`docs/compare.md`, Scored seeds).
struct Candidate {
    score: u8,
    mine: Id,
    theirs: Id,
    reasons: Vec<Reason>,
}

/// The candidates to take, in order: best first, and clear of every other candidate for either
/// person. Whether both people are still free is checked by the caller.
fn clear_best_first(mut candidates: Vec<Candidate>) -> Vec<Candidate> {
    let mut by_mine: HashMap<Id, Vec<u8>> = HashMap::new();
    let mut by_theirs: HashMap<Id, Vec<u8>> = HashMap::new();
    for c in &candidates {
        by_mine.entry(c.mine).or_default().push(c.score);
        by_theirs.entry(c.theirs).or_default().push(c.score);
    }
    let close = |scores: &[u8], score: u8| {
        scores
            .iter()
            .filter(|s| **s + CLEAR_MARGIN >= score)
            .count()
    };
    candidates.retain(|c| {
        close(&by_mine[&c.mine], c.score) == 1 && close(&by_theirs[&c.theirs], c.score) == 1
    });
    candidates.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then(a.mine.cmp(&b.mine))
            .then(a.theirs.cmp(&b.theirs))
    });
    candidates
}

/// A person's live relatives in one role, by id.
fn relatives(idx: &Index, id: Id, role: Role) -> Vec<Id> {
    let mut out: Vec<Id> = match role {
        Role::Parent => idx
            .parent_sets_of(id)
            .iter()
            .flat_map(|(_, s)| s.parents.iter().copied())
            .collect(),
        Role::Partner => idx
            .partnerships_of(id)
            .iter()
            .filter_map(|(_, p)| p.other(id))
            .collect(),
        Role::Child => idx
            .child_sets_of(id)
            .iter()
            .filter_map(|(_, s)| s.child)
            .collect(),
    };
    out.retain(|x| *x != id && idx.person(*x).is_some());
    out.sort();
    out.dedup();
    out
}

// ---- Comparing ------------------------------------------------------------------------------

/// The matches between two trees, and what theirs suggests for yours (`docs/compare.md`).
pub fn compare(mine: &Tree, theirs: &Tree) -> Comparison {
    let mi = Index::new(mine);
    let ti = Index::new(theirs);
    let mf: BTreeMap<Id, Facts> = mine
        .living_people()
        .map(|(id, p)| (*id, facts(p)))
        .collect();
    let tf: BTreeMap<Id, Facts> = theirs
        .living_people()
        .map(|(id, p)| (*id, facts(p)))
        .collect();

    let mut matches: Vec<Match> = Vec::new();
    let mut m2t: HashMap<Id, Id> = HashMap::new();
    let mut t2m: HashMap<Id, Id> = HashMap::new();
    fn take(
        m: Match,
        matches: &mut Vec<Match>,
        m2t: &mut HashMap<Id, Id>,
        t2m: &mut HashMap<Id, Id>,
    ) {
        m2t.insert(m.mine, m.theirs);
        t2m.insert(m.theirs, m.mine);
        matches.push(m);
    }

    // 1. Anchors.
    let mut by_uid: HashMap<&str, Id> = HashMap::new();
    let mut by_external: HashMap<(&str, &str), Id> = HashMap::new();
    for (id, p) in theirs.living_people() {
        if let Some(uid) = p.external_ids.get("gedcomUid") {
            by_uid.entry(uid.as_str()).or_insert(*id);
        }
        for key in ANCHOR_KEYS {
            if let Some(v) = p.external_ids.get(key) {
                by_external.entry((key, v.as_str())).or_insert(*id);
            }
        }
    }
    for (id, p) in mine.living_people() {
        let own = id.to_string();
        let found = theirs
            .person(*id)
            .map(|_| (*id, Reason::SameId))
            .or_else(|| by_uid.get(own.as_str()).map(|t| (*t, Reason::SameId)))
            .or_else(|| {
                ANCHOR_KEYS.iter().find_map(|key| {
                    let v = p.external_ids.get(*key)?;
                    let t = by_external.get(&(*key, v.as_str()))?;
                    Some((*t, Reason::SameExternalId((*key).to_owned())))
                })
            });
        if let Some((t, reason)) = found
            && !t2m.contains_key(&t)
        {
            take(
                Match {
                    mine: *id,
                    theirs: t,
                    how: How::Anchor,
                    score: ANCHOR_SCORE,
                    reasons: vec![reason],
                },
                &mut matches,
                &mut m2t,
                &mut t2m,
            );
        }
    }

    // 2. Scored seeds, blocked by the first letter of each given name and nickname.
    let initials = |f: &Facts| -> Vec<char> {
        let mut out: Vec<char> = f
            .given
            .iter()
            .chain(std::iter::once(&f.nickname))
            .filter_map(|w| w.chars().next())
            .collect();
        out.sort();
        out.dedup();
        out
    };
    let mut by_initial: HashMap<char, Vec<Id>> = HashMap::new();
    for (id, f) in &tf {
        if !t2m.contains_key(id) {
            for c in initials(f) {
                by_initial.entry(c).or_default().push(*id);
            }
        }
    }
    let mut candidates = Vec::new();
    for (m, f) in mf.iter().filter(|(m, _)| !m2t.contains_key(m)) {
        let theirs_ids: BTreeSet<Id> = initials(f)
            .iter()
            .filter_map(|c| by_initial.get(c))
            .flatten()
            .copied()
            .collect();
        for t in theirs_ids {
            if let Some((score, reasons)) = score(f, &tf[&t])
                && score >= SEED_THRESHOLD
            {
                candidates.push(Candidate {
                    score,
                    mine: *m,
                    theirs: t,
                    reasons,
                });
            }
        }
    }
    for c in clear_best_first(candidates) {
        if !m2t.contains_key(&c.mine) && !t2m.contains_key(&c.theirs) {
            take(
                Match {
                    mine: c.mine,
                    theirs: c.theirs,
                    how: How::Seed,
                    score: c.score,
                    reasons: c.reasons,
                },
                &mut matches,
                &mut m2t,
                &mut t2m,
            );
        }
    }

    // 3. Spreading through relatives.
    let mut queue: VecDeque<(Id, Id)> = {
        let mut start: Vec<(Id, Id)> = matches.iter().map(|m| (m.mine, m.theirs)).collect();
        start.sort();
        start.into()
    };
    while let Some((m, t)) = queue.pop_front() {
        for role in Role::ALL {
            let theirs_rel: Vec<Id> = relatives(&ti, t, role)
                .into_iter()
                .filter(|x| !t2m.contains_key(x))
                .collect();
            if theirs_rel.is_empty() {
                continue;
            }
            let mut candidates = Vec::new();
            for a in relatives(&mi, m, role)
                .into_iter()
                .filter(|x| !m2t.contains_key(x))
            {
                for b in &theirs_rel {
                    if let Some((score, mut reasons)) = score(&mf[&a], &tf[b])
                        && score >= RELATIVE_THRESHOLD
                    {
                        reasons.push(Reason::SameRelative { of: m, role });
                        candidates.push(Candidate {
                            score,
                            mine: a,
                            theirs: *b,
                            reasons,
                        });
                    }
                }
            }
            for c in clear_best_first(candidates) {
                if !m2t.contains_key(&c.mine) && !t2m.contains_key(&c.theirs) {
                    queue.push_back((c.mine, c.theirs));
                    take(
                        Match {
                            mine: c.mine,
                            theirs: c.theirs,
                            how: How::Relative,
                            score: c.score,
                            reasons: c.reasons,
                        },
                        &mut matches,
                        &mut m2t,
                        &mut t2m,
                    );
                }
            }
        }
    }

    // Missing people: outward from every match, nearest first.
    let mut missing = Vec::new();
    let mut seen: BTreeSet<Id> = BTreeSet::new();
    let mut queue: VecDeque<(Id, Attach)> = matches
        .iter()
        .map(|m| (m.theirs, Attach::Mine(m.mine)))
        .collect();
    while let Some((t, attach)) = queue.pop_front() {
        for role in Role::ALL {
            for r in relatives(&ti, t, role) {
                if t2m.contains_key(&r) || !seen.insert(r) {
                    continue;
                }
                missing.push(MissingPerson {
                    theirs: r,
                    attach_to: attach,
                    role,
                });
                queue.push_back((r, Attach::Theirs(r)));
            }
        }
    }

    // Field suggestions.
    matches.sort_by_key(|m| m.mine);
    let mut fields = Vec::new();
    for m in &matches {
        let (Some(mp), Some(tp)) = (mine.person(m.mine), theirs.person(m.theirs)) else {
            continue;
        };
        for field in Field::ALL {
            let theirs_value = field.value(tp);
            if theirs_value.trim().is_empty() {
                continue;
            }
            let mine_value = field.value(mp);
            if normalise(&theirs_value) == normalise(&mine_value) {
                continue;
            }
            fields.push(FieldSuggestion {
                mine: m.mine,
                theirs: m.theirs,
                field,
                conflict: !mine_value.trim().is_empty(),
                mine_value,
                theirs_value,
            });
        }
    }

    Comparison {
        matches,
        missing,
        fields,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn person(given: &str, surname: &str, born: Option<&str>) -> Person {
        let mut p = Person::default();
        p.name.given = given.into();
        p.name.surname = surname.into();
        p.birth.date = born.map(|b| b.parse().unwrap());
        p
    }

    fn pair(a: &Person, b: &Person) -> Option<u8> {
        score(&facts(a), &facts(b)).map(|(s, _)| s)
    }

    #[test]
    fn normalises_names_and_places() {
        assert_eq!(normalise("  José-María  O'Brien "), "jose maria obrien");
        assert_eq!(normalise("Straße, Køge"), "strasse koge");
        assert_eq!(normalise("ÆLFRED"), "aelfred");
    }

    #[test]
    fn scores_names_and_years() {
        let ann = person("Ann", "Hart", Some("1900"));
        assert_eq!(pair(&ann, &ann), Some(75));
        assert_eq!(pair(&ann, &person("Anne", "Hart", Some("1901"))), Some(55));
        assert_eq!(pair(&ann, &person("Ann", "Hart", None)), Some(55));
        assert_eq!(pair(&ann, &person("Ann", "Hart", Some("1909"))), None);
        assert_eq!(pair(&ann, &person("Ann", "Hart", Some("1909~"))), Some(55));
        assert_eq!(pair(&ann, &person("Mary", "Hart", Some("1900"))), None);
        assert_eq!(
            pair(&ann, &person("Mary Ann", "Hart", Some("1900"))),
            Some(60)
        );
        assert_eq!(pair(&ann, &person("", "Hart", Some("1900"))), None);
        // Neither has a surname: as good as the same one, still not enough to seed alone.
        assert_eq!(
            pair(&person("Rex", "", None), &person("Rex", "", None)),
            Some(55)
        );
    }

    #[test]
    fn married_surname_and_gender_and_pets() {
        let mut ann = person("Ann", "Lee", Some("1900"));
        ann.name.birth_surname = "Hart".into();
        assert_eq!(pair(&ann, &person("Ann", "Hart", Some("1900"))), Some(75));
        let mut f = ann.clone();
        f.gender = Some(Gender::Female);
        let mut m = ann.clone();
        m.gender = Some(Gender::Male);
        assert_eq!(pair(&f, &m), None);
        let mut pet = ann.clone();
        pet.pet = Some("Dog".into());
        assert_eq!(pair(&ann, &pet), None);
    }

    #[test]
    fn ambiguous_candidates_are_not_clear() {
        let id = |n: u128| Id::from_u128(n);
        let c = |score, m, t| Candidate {
            score,
            mine: id(m),
            theirs: id(t),
            reasons: vec![],
        };
        let taken = clear_best_first(vec![c(75, 1, 10), c(75, 1, 11), c(80, 2, 12), c(70, 3, 12)]);
        let pairs: Vec<(Id, Id)> = taken.iter().map(|c| (c.mine, c.theirs)).collect();
        assert_eq!(pairs, vec![(id(2), id(12))]);
    }

    #[test]
    fn describes_people() {
        let mut p = person("Joseph", "Hart", Some("1871"));
        assert_eq!(describe_person(&p), "Joseph Hart (born 1871)");
        p.death.date = Some("1932-05".parse().unwrap());
        assert_eq!(describe_person(&p), "Joseph Hart (1871–1932)");
    }
}
