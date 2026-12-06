//! Tree layout: the whole family around the home person, with folds. The rules are in
//! `docs/layout.md`.
//!
//! The layout is built from blocks: groups of boxes with a contour (the leftmost and rightmost
//! edge on each row). Blocks are packed side by side as tightly as their contours allow, so
//! boxes never overlap. Lines are routed at the end from the recorded family relations.

use std::collections::{BTreeMap, BTreeSet};

use crate::describe;
use crate::index::Index;
use crate::model::{ColourBy, Gender, Id, NameSettings, NameShow, ParentKind, Person, Tree};
use crate::relationship::Relations;

pub const BOX_WIDTH: f64 = 160.0;
pub const BOX_HEIGHT: f64 = 72.0;
pub const BOX_HEIGHT_WITH_LABEL: f64 = 88.0;
/// Extra height for the round photo at the top of each box when photos are shown.
pub const PHOTO_SPACE: f64 = 60.0;
pub const PHOTO_SIZE: f64 = 52.0;
pub const SIBLING_GAP: f64 = 16.0;
pub const PARTNER_GAP: f64 = 24.0;
pub const GENERATION_GAP: f64 = 56.0;
/// A child line within this distance of its parents' drop is drawn straight down from the drop.
const SNAP: f64 = 12.0;

/// A fold toggle's diameter (`layout.md`, "Folds").
pub const TOGGLE_SIZE: f64 = 16.0;
/// The dove marking a deceased person (`layout.md`, "Names and colours").
pub const DOVE_SIZE: f64 = 14.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LayoutOptions {
    pub show_labels: bool,
    pub show_photos: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// The home person, whom the tree is drawn around.
    Home,
    Ancestor,
    Descendant,
    Partner,
    Collateral,
    /// A second appearance of someone drawn elsewhere; see `ghost_of`.
    Ghost,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PersonBox {
    pub person: Id,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub role: Role,
    /// The two name lines, top to bottom, worded by the tree's name settings. Apps ellipsise
    /// them to fit.
    pub names: [String; 2],
    /// The person has no name: the name lines say who they are ("Ann Smith’s", "mother"), and
    /// apps draw them as a hint, in italics (`layout.md`, "Unnamed people").
    pub unnamed: bool,
    /// Shown in place of a missing photo.
    pub initials: String,
    pub years: String,
    /// Relationship to the focus person, when labels are shown.
    pub label: String,
    pub deceased: bool,
    pub fill: Fill,
    /// The media id of the person's profile photo, when photos are shown.
    pub photo: Option<Id>,
}

/// A box's fill colour, chosen by the tree's `colourBy` setting (`layout.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Fill {
    Female,
    Male,
    OtherGender,
    UnknownGender,
    Living,
    Deceased,
    /// A colour label, as RGB. Apps draw it as is, with dark text.
    Label(u32),
    Plain,
}

impl Fill {
    /// The fill as RGB on a light background: SVG, print and the light theme.
    pub fn light_rgb(self) -> u32 {
        match self {
            Fill::Female => 0xfbe3ec,
            Fill::Male => 0xdfeaf8,
            Fill::OtherGender => 0xeee6f6,
            Fill::UnknownGender | Fill::Plain => 0xefefef,
            Fill::Living => 0xdcefd8,
            Fill::Deceased => 0xe2e0dc,
            Fill::Label(rgb) => rgb,
        }
    }
}

impl PersonBox {
    /// Where a deceased person's dove goes: the top left corner of a [`DOVE_SIZE`] square, and
    /// whether it is a badge on the photo (apps draw a disc of the box's fill behind it,
    /// `DOVE_SIZE + 6` across). `None` for the living.
    pub fn dove(&self, show_photos: bool) -> Option<(f64, f64, bool)> {
        if !self.deceased {
            return None;
        }
        Some(if show_photos {
            // On the lower right of the photo's circle (centred, 8 below the top).
            let r = PHOTO_SIZE / 2.0;
            let (cx, cy) = (self.x + self.width / 2.0, self.y + 8.0 + r);
            let d = r * std::f64::consts::FRAC_1_SQRT_2;
            (cx + d - DOVE_SIZE / 2.0, cy + d - DOVE_SIZE / 2.0, true)
        } else {
            (self.x + self.width - DOVE_SIZE - 6.0, self.y + 6.0, false)
        })
    }

    /// The width the name lines are fitted (ellipsised) to: the box less a margin, and less
    /// the dove's corner on both sides (so the names stay centred) when it is in the corner.
    pub fn text_width(&self, show_photos: bool) -> f64 {
        match self.dove(show_photos) {
            Some((_, _, false)) => self.width - 2.0 * (DOVE_SIZE + 8.0),
            _ => self.width - 12.0,
        }
    }
}

/// One step of a drawn outline, in a 24 × 24 square.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PathOp {
    Move(f64, f64),
    Line(f64, f64),
    /// Two control points, then the end point.
    Cubic(f64, f64, f64, f64, f64, f64),
    Close,
}

/// The dove marking deceased people, a filled outline in a 24 × 24 square, flying left. Apps
/// scale it to [`DOVE_SIZE`] and fill it with the box's secondary text colour.
pub const DOVE: &[PathOp] = &[
    PathOp::Move(2.0, 10.6),
    PathOp::Line(4.6, 9.2),
    PathOp::Cubic(5.0, 7.3, 7.2, 6.5, 8.6, 7.6),
    PathOp::Cubic(9.3, 8.1, 9.7, 8.9, 10.1, 9.6),
    PathOp::Cubic(11.3, 6.6, 14.6, 3.6, 19.5, 2.4),
    PathOp::Cubic(18.6, 6.4, 16.8, 9.3, 14.2, 11.0),
    PathOp::Cubic(16.4, 11.4, 19.4, 12.4, 22.4, 15.2),
    PathOp::Cubic(19.2, 15.9, 16.3, 15.9, 13.8, 15.2),
    PathOp::Cubic(10.6, 17.4, 6.4, 16.4, 5.3, 12.8),
    PathOp::Cubic(5.0, 11.8, 4.6, 11.2, 4.3, 11.0),
    PathOp::Close,
];

/// [`DOVE`] as SVG path data, scaled to `size` and moved to (`x`, `y`).
pub fn dove_svg(x: f64, y: f64, size: f64) -> String {
    let k = size / 24.0;
    let p = |px: f64, py: f64| format!("{:.2} {:.2}", x + px * k, y + py * k);
    DOVE.iter()
        .map(|op| match *op {
            PathOp::Move(a, b) => format!("M{}", p(a, b)),
            PathOp::Line(a, b) => format!("L{}", p(a, b)),
            PathOp::Cubic(a, b, c, d, e, f) => format!("C{} {} {}", p(a, b), p(c, d), p(e, f)),
            PathOp::Close => "Z".to_owned(),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

// ---- Folds ----------------------------------------------------------------------------------

/// A branch of the tree that can be folded away (`layout.md`, "Folds").
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Fold {
    /// A family's children, by the family's parents' ids in order.
    Children(Vec<Id>),
    /// A person's parents, with their siblings and everything above.
    Parents(Id),
}

impl Fold {
    /// The fold of the children of `parents`, in any order.
    pub fn children(parents: &[Id]) -> Self {
        let mut p = parents.to_vec();
        p.sort();
        p.dedup();
        Fold::Children(p)
    }

    /// `c:<uuid>,<uuid>` or `p:<uuid>`.
    pub fn key(&self) -> String {
        match self {
            Fold::Children(p) => {
                let ids: Vec<String> = p.iter().map(Id::to_string).collect();
                format!("c:{}", ids.join(","))
            }
            Fold::Parents(p) => format!("p:{p}"),
        }
    }

    pub fn parse(key: &str) -> Option<Self> {
        let (kind, ids) = key.split_once(':')?;
        match kind {
            "c" => {
                let ids: Vec<Id> = ids
                    .split(',')
                    .map(|s| s.parse().ok())
                    .collect::<Option<_>>()?;
                Some(Fold::children(&ids))
            }
            "p" => ids.parse().ok().map(Fold::Parents),
            _ => None,
        }
    }
}

/// Whether Expand All is on, and the folds that differ from the defaults; kept per device and per
/// tree, not in the file. The default is the close-family view (`layout.md`, "Folds").
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Folds {
    all: bool,
    choices: BTreeMap<Fold, bool>,
}

impl Folds {
    /// Expand All, with no choices made: every family's children and every ancestor open.
    pub fn all() -> Self {
        Folds {
            all: true,
            choices: BTreeMap::new(),
        }
    }

    /// Whether Expand All is on.
    pub fn expanded(&self) -> bool {
        self.all
    }

    /// Whether `fold` was set open (`Some(true)`) or folded, or `None` for the default.
    pub fn open(&self, fold: &Fold) -> Option<bool> {
        self.choices.get(fold).copied()
    }

    /// Records a toggle press: `fold` is now `open` or folded.
    pub fn set(&mut self, fold: Fold, open: bool) {
        self.choices.insert(fold, open);
    }

    /// The close-family view with no choices made: what a tree starts with.
    pub fn is_empty(&self) -> bool {
        !self.all && self.choices.is_empty()
    }

    /// For storing: `all` when expanded, then `+` (open) or `-` (folded) and the fold's
    /// [`key`](Fold::key) for each choice.
    pub fn to_strings(&self) -> Vec<String> {
        let choices = self
            .choices
            .iter()
            .map(|(f, open)| format!("{}{}", if *open { '+' } else { '-' }, f.key()));
        self.all
            .then(|| "all".to_owned())
            .into_iter()
            .chain(choices)
            .collect()
    }

    /// Reads [`to_strings`](Self::to_strings), skipping anything it doesn't understand.
    pub fn from_strings<S: AsRef<str>>(items: impl IntoIterator<Item = S>) -> Self {
        let mut folds = Folds::default();
        for s in items {
            let s = s.as_ref();
            if s == "all" {
                folds.all = true;
                continue;
            }
            let open = match s.chars().next() {
                Some('+') => true,
                Some('-') => false,
                _ => continue,
            };
            if let Some(fold) = Fold::parse(&s[1..]) {
                folds.set(fold, open);
            }
        }
        folds
    }
}

/// A fold's round toggle on the tree.
#[derive(Debug, Clone, PartialEq)]
pub struct Toggle {
    pub fold: Fold,
    /// The toggle's centre; it is [`TOGGLE_SIZE`] across.
    pub x: f64,
    pub y: f64,
    pub open: bool,
    /// For children, how many the family has; for parents, how many parents.
    pub count: usize,
    /// The box it belongs to (the person, or the family's first parent), which apps keep still
    /// on screen when it is pressed.
    pub person: Id,
}

impl Toggle {
    /// "−" when open; folded, "+N" for children and "↑" for parents.
    pub fn text(&self) -> String {
        match (&self.fold, self.open) {
            (_, true) => "−".to_owned(),
            (Fold::Children(_), false) => format!("+{}", self.count),
            (Fold::Parents(_), false) => "↑".to_owned(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    Partner,
    ExPartner,
    /// A kinship parent-child line.
    Child,
    /// A non-kinship parent-child line (step, foster …), drawn dashed.
    ChildOther,
    GhostLink,
}

/// How a line is drawn, so every app and export agrees (`layout.md`). Apps pick the colour.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stroke {
    pub width: f64,
    /// Dash and gap lengths; empty for a solid line.
    pub dash: &'static [f64],
    /// Applied to the app's line colour.
    pub opacity: f64,
}

impl LineKind {
    pub fn stroke(self) -> Stroke {
        let (width, dash, opacity): (f64, &'static [f64], f64) = match self {
            // Couples are joined by a heavy line, broken once they have parted; parents and
            // children by a light one, dashed for step, foster and other non-kinship links.
            LineKind::Partner => (3.0, &[], 1.0),
            LineKind::ExPartner => (3.0, &[5.0, 4.0], 0.7),
            LineKind::Child => (1.5, &[], 1.0),
            LineKind::ChildOther => (1.5, &[4.0, 3.0], 1.0),
            LineKind::GhostLink => (1.0, &[2.0, 4.0], 0.5),
        };
        Stroke {
            width,
            dash,
            opacity,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Connector {
    pub kind: LineKind,
    pub points: Vec<(f64, f64)>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Layout {
    pub boxes: Vec<PersonBox>,
    pub lines: Vec<Connector>,
    pub toggles: Vec<Toggle>,
    pub width: f64,
    pub height: f64,
    /// Whether boxes have room for a photo at the top (see [`PHOTO_SPACE`]).
    pub show_photos: bool,
}

impl Layout {
    /// The box under a point, for hit testing.
    pub fn hit(&self, x: f64, y: f64) -> Option<&PersonBox> {
        self.boxes
            .iter()
            .find(|b| x >= b.x && x <= b.x + b.width && y >= b.y && y <= b.y + b.height)
    }

    /// The fold toggle under a point, for hit testing, with `slop` added around it (apps make
    /// the touch target bigger than the drawn toggle).
    pub fn hit_toggle(&self, x: f64, y: f64, slop: f64) -> Option<&Toggle> {
        let r = TOGGLE_SIZE / 2.0 + slop;
        self.toggles
            .iter()
            .find(|t| (x - t.x).abs() <= r && (y - t.y).abs() <= r)
    }

    /// The box of the person themselves (not a ghost).
    pub fn box_of(&self, person: Id) -> Option<&PersonBox> {
        self.boxes
            .iter()
            .find(|b| b.person == person && b.role != Role::Ghost)
    }
}

// ---- Blocks ---------------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct Placed {
    person: Id,
    x: f64,
    row: i32,
    role: Role,
}

#[derive(Debug, Clone)]
enum Rel {
    Couple {
        a: usize,
        b: usize,
        current: bool,
    },
    Family {
        parents: Vec<usize>,
        children: Vec<(usize, bool)>,
    },
}

/// A fold toggle waiting for its position: on the family whose parents are the boxes `at`, or
/// on the person in the box `at[0]`.
#[derive(Debug, Clone)]
struct Mark {
    fold: Fold,
    at: Vec<usize>,
    open: bool,
    count: usize,
}

#[derive(Debug, Clone, Default)]
struct Block {
    boxes: Vec<Placed>,
    rels: Vec<Rel>,
    marks: Vec<Mark>,
    /// Per row: (left edge, right edge).
    contour: BTreeMap<i32, (f64, f64)>,
}

impl Block {
    fn single(person: Id, row: i32, role: Role) -> (Self, usize) {
        let mut b = Block::default();
        b.push(person, 0.0, row, role);
        (b, 0)
    }

    fn push(&mut self, person: Id, x: f64, row: i32, role: Role) -> usize {
        self.boxes.push(Placed {
            person,
            x,
            row,
            role,
        });
        let e = self.contour.entry(row).or_insert((x, x + BOX_WIDTH));
        e.0 = e.0.min(x);
        e.1 = e.1.max(x + BOX_WIDTH);
        self.boxes.len() - 1
    }

    fn shift(&mut self, dx: f64) {
        for b in &mut self.boxes {
            b.x += dx;
        }
        for e in self.contour.values_mut() {
            e.0 += dx;
            e.1 += dx;
        }
    }

    /// Adds `other` without moving it. Returns the index offset of its boxes.
    fn absorb(&mut self, other: Block) -> usize {
        let offset = self.boxes.len();
        for b in other.boxes {
            self.push(b.person, b.x, b.row, b.role);
        }
        for r in other.rels {
            self.rels.push(match r {
                Rel::Couple { a, b, current } => Rel::Couple {
                    a: a + offset,
                    b: b + offset,
                    current,
                },
                Rel::Family { parents, children } => Rel::Family {
                    parents: parents.iter().map(|p| p + offset).collect(),
                    children: children.iter().map(|(c, k)| (c + offset, *k)).collect(),
                },
            });
        }
        for m in other.marks {
            self.marks.push(Mark {
                at: m.at.iter().map(|i| i + offset).collect(),
                ..m
            });
        }
        offset
    }

    /// Places `other` to the right of this block, as close as the contours allow with `gap`
    /// between them on every shared row. Returns the index offset of its boxes.
    fn append(&mut self, mut other: Block, gap: f64) -> usize {
        if self.boxes.is_empty() {
            return self.absorb(other);
        }
        let shared = self
            .contour
            .iter()
            .filter_map(|(row, (_, right))| other.contour.get(row).map(|(left, _)| right - left))
            .fold(None, |acc: Option<f64>, d| {
                Some(acc.map_or(d, |a| a.max(d)))
            });
        let dx = match shared {
            Some(d) => d + gap,
            // No shared rows: put it just right of everything, so lines stay readable.
            None => {
                let right = self.contour.values().map(|c| c.1).fold(f64::MIN, f64::max);
                let left = other.contour.values().map(|c| c.0).fold(f64::MAX, f64::min);
                right - left + gap
            }
        };
        other.shift(dx);
        self.absorb(other)
    }

    /// Moves only the boxes on the rows `rows` picks, leaving the rest where they are.
    fn shift_rows(&mut self, rows: impl Fn(i32) -> bool, dx: f64) {
        for b in self.boxes.iter_mut().filter(|b| rows(b.row)) {
            b.x += dx;
        }
        for (_, e) in self.contour.iter_mut().filter(|(r, _)| rows(**r)) {
            e.0 += dx;
            e.1 += dx;
        }
    }

    fn centre_of(&self, indices: &[usize]) -> f64 {
        let lo = indices
            .iter()
            .map(|&i| self.boxes[i].x)
            .fold(f64::MAX, f64::min);
        let hi = indices
            .iter()
            .map(|&i| self.boxes[i].x)
            .fold(f64::MIN, f64::max);
        (lo + hi + BOX_WIDTH) / 2.0
    }
}

// ---- The builder ----------------------------------------------------------------------------

/// One of a person's families in the down half, while their children are laid out.
struct Family {
    /// The partner (an index into the person's partners), or `None` for children alone.
    partner: Option<usize>,
    parents: Vec<Id>,
    open: bool,
    /// How many children the family has, drawn or folded.
    count: usize,
    /// The children's boxes in the children's block, with whether each is a kinship link.
    heads: Vec<(usize, bool)>,
}

struct Builder<'a> {
    tree: Index<'a>,
    folds: &'a Folds,
    /// The home person and their ancestors.
    line: BTreeSet<Id>,
    /// The home person and their parents, whose parents are open by default.
    near_line: BTreeSet<Id>,
    /// The home person, their ancestors, partners and children: close family, whose families'
    /// children are open by default.
    close: BTreeSet<Id>,
    placed: BTreeSet<Id>,
    /// Ghost box person ids, so lines can join them to the real box at the end.
    ghosts: Vec<Id>,
}

/// Sort key for siblings: birth date, then birth order, then id.
fn birth_key(tree: &Tree, id: Id) -> (i64, i64, Id) {
    tree.birth_key(id)
}

impl Builder<'_> {
    /// Takes a person for drawing; returns `Role::Ghost` if they are already drawn.
    fn claim(&mut self, person: Id, role: Role) -> Role {
        if self.placed.insert(person) {
            role
        } else {
            self.ghosts.push(person);
            Role::Ghost
        }
    }

    /// The primary (rank 1) parent set of a child: its parents, left to right, and whether it
    /// is a kinship link.
    fn primary_parents(&self, child: Id) -> Option<(Vec<Id>, bool)> {
        let sets = self.tree.parent_sets_of(child);
        let (_, set) = sets.first()?;
        let mut parents = set.parents.clone();
        // Father left, mother right; otherwise lower id left (they are already sorted).
        let g = |p: &Id| self.tree.person(*p).and_then(|p| p.gender);
        if parents.len() == 2
            && (g(&parents[0]) == Some(Gender::Female) || g(&parents[1]) == Some(Gender::Male))
            && g(&parents[0]) != g(&parents[1])
        {
            parents.swap(0, 1);
        }
        Some((parents, set.kind().is_kinship()))
    }

    /// Children whose primary parent set is exactly `parents` (in any order).
    fn children_of(&self, parents: &[Id]) -> Vec<(Id, bool)> {
        let want: BTreeSet<Id> = parents.iter().copied().collect();
        let mut kids: Vec<(Id, bool)> = self
            .tree
            .child_sets_of(parents[0])
            .into_iter()
            .filter_map(|(_, s)| {
                let child = s.child?;
                let primary = self.tree.parent_sets_of(child).first().map(|(id, _)| *id)?;
                let this = self.tree.parent_sets.get(&primary)?;
                (this.parents.iter().copied().collect::<BTreeSet<_>>() == want
                    && self.tree.person(child).is_some())
                .then_some((child, this.kind().is_kinship()))
            })
            .collect();
        kids.sort_by_key(|(c, _)| birth_key(&self.tree, *c));
        kids.dedup();
        kids
    }

    /// A person's partners in drawing order, with whether each is current. Co-parents without
    /// a partnership record count as former partners.
    fn partners_of(&self, person: Id) -> Vec<(Id, bool)> {
        let mut list: Vec<((bool, i64, i64, Id), bool)> = self
            .tree
            .partnerships_of(person)
            .into_iter()
            .filter_map(|(_, p)| {
                let other = p.other(person)?;
                self.tree.person(other)?;
                let start = [&p.events.start, &p.events.marriage]
                    .iter()
                    .find_map(|e| e.date.and_then(|d| d.sort_key()))
                    .unwrap_or(i64::MAX);
                let order = p.order.map_or(i64::MAX, |o| (o * 1000.0) as i64);
                Some(((!p.current, order, start, other), p.current))
            })
            .collect();
        let known: BTreeSet<Id> = list.iter().map(|((_, _, _, id), _)| *id).collect();
        let mut co_parents = BTreeSet::new();
        for (_, s) in self.tree.child_sets_of(person) {
            let Some(child) = s.child else { continue };
            if self
                .tree
                .parent_sets_of(child)
                .first()
                .map(|(_, f)| f.parents.clone())
                != Some(s.parents.clone())
            {
                continue; // only primary sets shape the tree
            }
            for p in &s.parents {
                if *p != person && !known.contains(p) && self.tree.person(*p).is_some() {
                    co_parents.insert(*p);
                }
            }
        }
        list.extend(
            co_parents
                .into_iter()
                .map(|id| ((true, i64::MAX, i64::MAX, id), false)),
        );
        list.sort_by_key(|(k, _)| *k);
        list.into_iter().map(|((_, _, _, id), c)| (id, c)).collect()
    }
    /// Whether `person`'s parents are drawn: open by default for the home person and their
    /// parents (with Expand All, all their ancestors), folded for everyone else (`layout.md`,
    /// "Folds").
    fn parents_open(&self, person: Id) -> bool {
        self.folds.open(&Fold::Parents(person)).unwrap_or_else(|| {
            if self.folds.expanded() {
                self.line.contains(&person)
            } else {
                self.near_line.contains(&person)
            }
        })
    }

    /// Whether a family's children are drawn: open by default when a parent is close family
    /// (with Expand All, always).
    fn children_open(&self, parents: &[Id]) -> bool {
        self.folds
            .open(&Fold::children(parents))
            .unwrap_or_else(|| {
                self.folds.expanded() || parents.iter().any(|p| self.close.contains(p))
            })
    }

    /// A person with their partners beside them and their children below, generation after
    /// generation, as far as the folds allow.
    ///
    /// `skip` is a family drawn elsewhere, which is left out with its other parent: an
    /// ancestor's own family on the home person's line, or a partner's family with the person
    /// they are drawn beside. `side` puts every partner on that side, outwards; otherwise they
    /// alternate right and left.
    fn down(
        &mut self,
        person: Id,
        row: i32,
        role: Role,
        skip: Option<&[Id]>,
        side: Option<Side>,
    ) -> (Block, usize) {
        let role = self.claim(person, role);
        let (mut block, me) = Block::single(person, row, role);
        if role == Role::Ghost {
            return (block, me);
        }
        let skipped: BTreeSet<Id> = skip.unwrap_or_default().iter().copied().collect();
        let partners: Vec<(Id, bool)> = self
            .partners_of(person)
            .into_iter()
            .filter(|(p, _)| !skipped.contains(p))
            .collect();
        let on_right: Vec<bool> = (0..partners.len())
            .map(|i| match side {
                Some(Side::Left) => false,
                Some(Side::Right) => true,
                _ => i % 2 == 0,
            })
            .collect();

        // Children first, family by family, left to right like the partners above them: left
        // partners outermost first, then the person's children alone, then right partners.
        let left = (0..partners.len()).filter(|&i| !on_right[i]).rev();
        let right = (0..partners.len()).filter(|&i| on_right[i]);
        let order: Vec<Option<usize>> = left
            .map(Some)
            .chain([None])
            .chain(right.map(Some))
            .collect();
        let kid_role = match role {
            Role::Home | Role::Descendant => Role::Descendant,
            _ => Role::Collateral,
        };
        let mut kids_block = Block::default();
        let mut families: Vec<Family> = Vec::new();
        for f in order {
            let parents = match f {
                Some(i) => vec![person, partners[i].0],
                None => vec![person],
            };
            if parents.iter().copied().collect::<BTreeSet<_>>() == skipped {
                continue;
            }
            let kids = self.children_of(&parents);
            if kids.is_empty() {
                continue;
            }
            let open = self.children_open(&parents);
            let mut heads = Vec::new();
            if open {
                for &(kid, kinship) in &kids {
                    let (kb, head) = self.down(kid, row + 1, kid_role, None, None);
                    let offset = kids_block.append(kb, SIBLING_GAP);
                    heads.push((head + offset, kinship));
                }
            }
            families.push(Family {
                partner: f,
                parents,
                open,
                count: kids.len(),
                heads,
            });
        }

        // The person as near the middle above their children as the contours allow, leaving
        // room for their partners on either side.
        let step = BOX_WIDTH + PARTNER_GAP;
        let heads: Vec<usize> = families
            .iter()
            .flat_map(|f| f.heads.iter().map(|(i, _)| *i))
            .collect();
        let mut offset = 0;
        if !heads.is_empty() {
            let n_left = on_right.iter().filter(|r| !**r).count() as f64;
            let width = (partners.len() + 1) as f64 * step - PARTNER_GAP;
            let target = kids_block.centre_of(&heads) - width / 2.0 + n_left * step;
            block.shift(nearest_free(&kids_block, &block, target, row));
            offset = block.absorb(kids_block);
        }

        // Then each partner, with their other families and (when open) their parents, as close
        // beside the person as the contours allow, moving only outwards.
        let mut partner_idx = vec![0; partners.len()];
        let (mut next_right, mut next_left) = (block.boxes[me].x + step, block.boxes[me].x - step);
        for (i, &(partner, current)) in partners.iter().enumerate() {
            let side = if on_right[i] { Side::Right } else { Side::Left };
            let (mut pb, pidx) =
                self.with_relatives(partner, row, Role::Partner, side, vec![person, partner]);
            let x = pb.boxes[pidx].x;
            let target = if on_right[i] { next_right } else { next_left } - x;
            let dx = place_outward(&block, &mut pb, row, target, !on_right[i]);
            if on_right[i] {
                next_right = x + dx + step;
            } else {
                next_left = x + dx - step;
            }
            partner_idx[i] = pidx + block.absorb(pb);
            block.rels.push(Rel::Couple {
                a: me,
                b: partner_idx[i],
                current,
            });
        }

        for Family {
            partner,
            parents,
            open,
            count,
            heads,
        } in families
        {
            let boxes: Vec<usize> = [Some(me), partner.map(|i| partner_idx[i])]
                .into_iter()
                .flatten()
                .collect();
            block.marks.push(Mark {
                fold: Fold::children(&parents),
                at: boxes.clone(),
                open,
                count,
            });
            if !heads.is_empty() {
                block.rels.push(Rel::Family {
                    parents: boxes,
                    children: heads.into_iter().map(|(h, k)| (h + offset, k)).collect(),
                });
            }
        }
        (block, me)
    }

    /// Adds the parents of `group`'s boxes `heads` (and their siblings and ancestors) above it.
    fn add_ancestors(
        &mut self,
        mut group: Block,
        heads: Vec<(usize, bool)>,
        parents: Vec<Id>,
        row: i32,
        outer: Side,
    ) -> Block {
        let head_idx: Vec<usize> = heads.iter().map(|(h, _)| *h).collect();
        let centre = group.centre_of(&head_idx);
        // Build both sides first (left parent first, so who is drawn and who is a ghost doesn't
        // depend on the placement order below).
        let mut built: Vec<Option<(Block, usize)>> = parents
            .iter()
            .enumerate()
            .map(|(i, parent)| {
                let side = if i == 0 { Side::Left } else { Side::Right };
                let role = if self.line.contains(parent) {
                    Role::Ancestor
                } else {
                    Role::Collateral
                };
                Some(self.with_relatives(*parent, row, role, side, parents.clone()))
            })
            .collect();
        // The group stays where it is (so the home person stays put). Each parent's side is
        // placed as close to centred over the children as it can be without overlapping
        // anything already placed, and only ever moves outwards: within the father's side of
        // the family (`outer` Left) everything goes left of the children, within the mother's
        // everything goes right, and at the home person the father's side goes left and the
        // mother's right. So nobody ends up between a couple, and their line to the children
        // stays clear.
        let two = parents.len() == 2;
        let order: &[usize] = match (outer, two) {
            (_, false) => &[0],
            (Side::Left, true) => &[1, 0],
            _ => &[0, 1],
        };
        let mut pidx = vec![0; parents.len()];
        let mut placed_x: Vec<Option<f64>> = vec![None; parents.len()];
        for &i in order {
            let (mut b, idx) = built[i].take().expect("built once");
            let x = b.boxes[idx].x;
            let other = if two { placed_x[1 - i] } else { None };
            let target = match (two, i, other) {
                (false, _, _) => centre - BOX_WIDTH / 2.0,
                (true, 0, None) => centre - PARTNER_GAP / 2.0 - BOX_WIDTH,
                (true, 0, Some(rx)) => rx - PARTNER_GAP - BOX_WIDTH,
                (true, _, None) => centre + PARTNER_GAP / 2.0,
                (true, _, Some(lx)) => {
                    (lx + BOX_WIDTH).min(centre - PARTNER_GAP / 2.0) + PARTNER_GAP
                }
            };
            let leftwards = match outer {
                Side::Left => true,
                Side::Right => false,
                Side::ByAge => i == 0,
            };
            let dx = place_outward(&group, &mut b, row, target - x, leftwards);
            placed_x[i] = Some(x + dx);
            pidx[i] = idx + group.absorb(b);
        }
        if pidx.len() == 2 {
            let current = self
                .tree
                .partnership_between(parents[0], parents[1])
                .is_none_or(|(_, p)| p.current);
            group.rels.push(Rel::Couple {
                a: pidx[0],
                b: pidx[1],
                current,
            });
        }
        group.rels.push(Rel::Family {
            parents: pidx,
            children: heads,
        });
        group
    }

    /// Someone drawn beside a family they belong to (`skip`): an ancestor beside their partner
    /// over their children, or a partner beside the person they are with. Their other partners
    /// and children go on the outer `side`, then (when open) their siblings, with their parents
    /// and further ancestors above.
    fn with_relatives(
        &mut self,
        person: Id,
        row: i32,
        role: Role,
        side: Side,
        skip: Vec<Id>,
    ) -> (Block, usize) {
        let (core, me) = self.down(person, row, role, Some(&skip), Some(side));
        if core.boxes[me].role == Role::Ghost {
            return (core, me);
        }
        self.siblings_and_parents(person, core, me, row, side)
    }

    /// Lays out `person`'s siblings around `core` (which holds `person` at index `me`), then
    /// their parents above, when their parents are open.
    fn siblings_and_parents(
        &mut self,
        person: Id,
        mut core: Block,
        me: usize,
        row: i32,
        side: Side,
    ) -> (Block, usize) {
        let Some((parents, kinship)) = self.primary_parents(person) else {
            return (core, me);
        };
        let open = self.parents_open(person);
        core.marks.push(Mark {
            fold: Fold::Parents(person),
            at: vec![me],
            open,
            count: parents.len(),
        });
        if !open {
            return (core, me);
        }
        let mut siblings: Vec<(Id, bool)> = self
            .children_of(&parents)
            .into_iter()
            .filter(|(c, _)| *c != person)
            .collect();
        siblings.sort_by_key(|(c, _)| birth_key(&self.tree, *c));
        let my_key = birth_key(&self.tree, person);
        let (before, after): (Vec<_>, Vec<_>) = match side {
            Side::Left => (siblings, Vec::new()),
            Side::Right => (Vec::new(), siblings),
            Side::ByAge => siblings
                .into_iter()
                .partition(|(c, _)| birth_key(&self.tree, *c) < my_key),
        };
        let mut group = Block::default();
        let mut heads = Vec::new();
        for (sib, k) in &before {
            let (b, h) = self.down(*sib, row, Role::Collateral, None, None);
            let off = group.append(b, SIBLING_GAP);
            heads.push((h + off, *k));
        }
        let off = group.append(core, SIBLING_GAP);
        let me = me + off;
        heads.push((me, kinship));
        for (sib, k) in &after {
            let (b, h) = self.down(*sib, row, Role::Collateral, None, None);
            let off = group.append(b, SIBLING_GAP);
            heads.push((h + off, *k));
        }
        let block = self.add_ancestors(group, heads, parents, row - 1, side);
        (block, me)
    }
}

/// The shift of `b`, nearest to `target` (as an absolute x of its first box's row extent) that
/// keeps it clear of `placed` on every shared row, by the partner gap on `couple_row`.
fn nearest_free(placed: &Block, b: &Block, target: f64, couple_row: i32) -> f64 {
    // `target` is where b's own origin (its box 0) should go.
    let want = target - b.boxes.first().map_or(0.0, |p| p.x);
    let clear = |dx: f64| {
        b.contour.iter().all(|(row, (l, r))| {
            placed.contour.get(row).is_none_or(|(pl, pr)| {
                let gap = gap_on(*row, couple_row);
                r + dx + gap <= pl + 0.001 || l + dx >= pr + gap - 0.001
            })
        })
    };
    if clear(want) {
        return want;
    }
    // Otherwise just clear of something on a shared row, on whichever side is nearest.
    let mut candidates: Vec<f64> = b
        .contour
        .iter()
        .flat_map(|(row, (l, r))| {
            let gap = gap_on(*row, couple_row);
            placed
                .contour
                .values()
                .flat_map(move |(pl, pr)| [pl - gap - r, pr + gap - l])
        })
        .filter(|dx| clear(*dx))
        .collect();
    candidates.sort_by(|a, b| {
        (a - want)
            .abs()
            .total_cmp(&(b - want).abs())
            .then(a.total_cmp(b))
    });
    candidates.first().copied().unwrap_or(want)
}

/// The gap between two blocks on `row`: the partner gap on `couple_row`, where a family's two
/// parents meet (each is the inner edge of their side of the family), else the sibling gap.
fn gap_on(row: i32, couple_row: i32) -> f64 {
    if row == couple_row {
        PARTNER_GAP
    } else {
        SIBLING_GAP
    }
}

/// The largest shift of `b` that keeps it left of `placed` on every shared row.
/// Moves `b` beside `placed`, only ever outwards (left when `leftwards`): its row `row` as near
/// `target` (a shift) as the contours allow, then the rows above it and the rows below it
/// separately, each as far out as they must go to clear `placed`. So a couple stays side by
/// side, and the families above and below them route their lines around instead of pushing
/// them apart. Returns the shift of row `row`.
fn place_outward(placed: &Block, b: &mut Block, row: i32, target: f64, leftwards: bool) -> f64 {
    let dx = if leftwards {
        target.min(max_left_shift_rows(placed, b, row, |r| r == row))
    } else {
        target.max(min_right_shift_rows(placed, b, row, |r| r == row))
    };
    b.shift(dx);
    for part in [|r: i32, row: i32| r < row, |r: i32, row: i32| r > row] {
        let rows = |r: i32| part(r, row);
        let more = if leftwards {
            max_left_shift_rows(placed, b, row, rows).min(0.0)
        } else {
            min_right_shift_rows(placed, b, row, rows).max(0.0)
        };
        b.shift_rows(rows, more);
    }
    dx
}

/// The largest shift of `b` that keeps it left of `placed` on every shared row that `rows`
/// picks.
fn max_left_shift_rows(
    placed: &Block,
    b: &Block,
    couple_row: i32,
    rows: impl Fn(i32) -> bool,
) -> f64 {
    b.contour
        .iter()
        .filter(|(row, _)| rows(**row))
        .filter_map(|(row, (_, right))| {
            placed
                .contour
                .get(row)
                .map(|(left, _)| left - gap_on(*row, couple_row) - right)
        })
        .fold(f64::INFINITY, f64::min)
}

/// The smallest shift of `b` that keeps it right of `placed` on every shared row that `rows`
/// picks.
fn min_right_shift_rows(
    placed: &Block,
    b: &Block,
    couple_row: i32,
    rows: impl Fn(i32) -> bool,
) -> f64 {
    b.contour
        .iter()
        .filter(|(row, _)| rows(**row))
        .filter_map(|(row, (left, _))| {
            placed
                .contour
                .get(row)
                .map(|(_, right)| right + gap_on(*row, couple_row) - left)
        })
        .fold(f64::NEG_INFINITY, f64::max)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    Left,
    Right,
    ByAge,
}

// ---- Public entry ---------------------------------------------------------------------------

/// A box's two name lines and initials, worded by the tree's name settings (`layout.md`,
/// "Names and colours").
pub fn box_names(p: &Person, settings: &NameSettings) -> ([String; 2], String) {
    let n = &p.name;
    let or = |a: &str, b: &str| if a.is_empty() { b } else { a }.trim().to_owned();
    let (now_given, now_surname) = (
        or(&n.given, &n.birth_given),
        or(&n.surname, &n.birth_surname),
    );
    let (birth_given, birth_surname) = (
        or(&n.birth_given, &n.given),
        or(&n.birth_surname, &n.surname),
    );
    let with = |first: &str, second: &str| {
        if second.is_empty() || first == second {
            first.to_owned()
        } else if first.is_empty() {
            second.to_owned()
        } else {
            format!("{first} ({second})")
        }
    };
    let (given, surname_initial, surname) = match settings.show {
        NameShow::Now => (now_given, now_surname.clone(), now_surname),
        NameShow::Birth => (birth_given, birth_surname.clone(), birth_surname),
        NameShow::NowAndBirth => {
            let s = with(&now_surname, &birth_surname);
            (now_given, now_surname, s)
        }
        NameShow::BirthAndNow => {
            let s = with(&birth_surname, &now_surname);
            (birth_given, birth_surname, s)
        }
    };
    let first = given.split_whitespace().next().unwrap_or("");
    let initials = [first, surname_initial.as_str()]
        .iter()
        .filter_map(|s| s.chars().next())
        .flat_map(char::to_uppercase)
        .collect();
    let mut given = if settings.middle_names {
        given.split_whitespace().collect::<Vec<_>>().join(" ")
    } else {
        first.to_owned()
    };
    let nickname = n.nickname.trim();
    if settings.nicknames && !nickname.is_empty() && nickname != first {
        if !given.is_empty() {
            given.push(' ');
        }
        given.push_str(&format!("“{nickname}”"));
    }
    let lines = if settings.given_first {
        [given, surname]
    } else {
        [surname, given]
    };
    (lines, initials)
}

/// A box's fill under the tree's `colourBy` setting.
pub fn fill(p: &Person, by: ColourBy) -> Fill {
    match by {
        ColourBy::Gender => match p.gender {
            Some(Gender::Female) => Fill::Female,
            Some(Gender::Male) => Fill::Male,
            Some(Gender::Other) => Fill::OtherGender,
            None => Fill::UnknownGender,
        },
        ColourBy::Living if p.is_deceased() => Fill::Deceased,
        ColourBy::Living => Fill::Living,
        ColourBy::Colour => p.colour_rgb().map_or(Fill::Plain, Fill::Label),
        ColourBy::None => Fill::Plain,
    }
}

/// "1931–2008", "b. 1990", "d. 1931" or "".
pub fn years(p: &Person) -> String {
    let year = |e: &crate::model::Event| {
        e.date.and_then(|d| d.sort_point().year).map(|y| {
            if y < 0 {
                format!("{} BCE", -y)
            } else {
                y.to_string()
            }
        })
    };
    match (year(&p.birth), year(&p.death)) {
        (Some(b), Some(d)) => format!("{b}–{d}"),
        (Some(b), None) => format!("b. {b}"),
        (None, Some(d)) => format!("d. {d}"),
        (None, None) if p.is_deceased() => "deceased".into(),
        (None, None) => String::new(),
    }
}

/// Lays out the whole family around the `home` person, as far as `folds` allow (`layout.md`).
/// Returns an empty layout if `home` doesn't exist.
pub fn layout(tree: &Tree, home: Id, folds: &Folds, opts: &LayoutOptions) -> Layout {
    if tree.person(home).is_none() {
        return Layout::default();
    }
    let mut builder = Builder {
        tree: Index::new(tree),
        folds,
        line: BTreeSet::new(),
        near_line: BTreeSet::new(),
        close: BTreeSet::new(),
        placed: BTreeSet::new(),
        ghosts: Vec::new(),
    };
    let mut todo = vec![home];
    while let Some(p) = todo.pop() {
        if builder.line.insert(p) {
            todo.extend(
                builder
                    .primary_parents(p)
                    .map(|(ps, _)| ps)
                    .unwrap_or_default(),
            );
        }
    }
    let parents = builder.primary_parents(home).map(|(ps, _)| ps);
    builder.near_line = parents.into_iter().flatten().chain([home]).collect();
    let partners: Vec<Id> = builder
        .partners_of(home)
        .into_iter()
        .map(|(p, _)| p)
        .collect();
    let children: Vec<Id> = builder
        .tree
        .child_sets_of(home)
        .into_iter()
        .filter_map(|(_, s)| s.child)
        .collect();
    builder.close = (builder.line.iter().copied())
        .chain(partners)
        .chain(children)
        .collect();
    let (core, me) = builder.down(home, 0, Role::Home, None, None);
    let (block, _) = builder.siblings_and_parents(home, core, me, 0, Side::ByAge);
    finish(tree, home, opts, block)
}

/// Opens the folds between the drawing and `person`, for search and pickers (`layout.md`,
/// "Folds"). Returns whether they are drawn now. When they can't be reached by opening folds,
/// `folds` is left as it was.
pub fn reveal(tree: &Tree, home: Id, folds: &mut Folds, person: Id) -> bool {
    if tree.person(person).is_none() {
        return false;
    }
    let index = Index::new(tree);
    let primary = |child: Id| -> Vec<Id> {
        index
            .parent_sets_of(child)
            .first()
            .map(|(_, s)| s.parents.clone())
            .unwrap_or_default()
    };
    let mut trial = folds.clone();
    // Each round opens one fold, one step nearer to them.
    for _ in 0..tree.people.len() + 1 {
        let l = layout(tree, home, &trial, &LayoutOptions::default());
        let drawn: BTreeSet<Id> = l
            .boxes
            .iter()
            .filter(|b| b.role != Role::Ghost)
            .map(|b| b.person)
            .collect();
        if drawn.contains(&person) {
            *folds = trial;
            return true;
        }
        // Search outwards from them for the nearest drawn relative; `towards[x]` is the next
        // person on the way from x back to them.
        let mut towards: BTreeMap<Id, Id> = BTreeMap::new();
        let mut queue = std::collections::VecDeque::from([person]);
        let mut seen = BTreeSet::from([person]);
        let mut step = None;
        while let Some(x) = queue.pop_front() {
            if drawn.contains(&x) {
                step = Some((x, towards[&x]));
                break;
            }
            let mut next = primary(x);
            next.extend(
                index
                    .child_sets_of(x)
                    .into_iter()
                    .filter_map(|(_, s)| s.child.filter(|c| primary(*c) == s.parents)),
            );
            next.extend(
                index
                    .partnerships_of(x)
                    .into_iter()
                    .filter_map(|(_, p)| p.other(x)),
            );
            for n in next {
                if tree.person(n).is_some() && seen.insert(n) {
                    towards.insert(n, x);
                    queue.push_back(n);
                }
            }
        }
        let Some((from, to)) = step else { return false };
        let fold = if primary(to).contains(&from) {
            Fold::children(&primary(to))
        } else if primary(from).contains(&to) {
            Fold::Parents(from)
        } else {
            return false; // a partner who isn't drawn beside them
        };
        match l.toggles.iter().find(|t| t.fold == fold) {
            Some(t) if !t.open => trial.set(fold, true),
            _ => return false,
        }
    }
    false
}

fn finish(tree: &Tree, home: Id, opts: &LayoutOptions, block: Block) -> Layout {
    let index = Index::new(tree);
    let height = if opts.show_labels {
        BOX_HEIGHT_WITH_LABEL
    } else {
        BOX_HEIGHT
    } + if opts.show_photos { PHOTO_SPACE } else { 0.0 };
    let min_x = block.contour.values().map(|c| c.0).fold(f64::MAX, f64::min);
    let min_row = block.contour.keys().next().copied().unwrap_or(0);
    let row_y = |row: i32| f64::from(row - min_row) * (height + GENERATION_GAP);
    // Labels describe everyone from the home person's point of view.
    let relations = opts.show_labels.then(|| Relations::new(tree, home));

    let boxes: Vec<PersonBox> = block
        .boxes
        .iter()
        .map(|b| {
            let p = tree.person(b.person);
            let unnamed = p.is_some_and(|p| !describe::has_name(p));
            let (names, initials) = if unnamed {
                let lines = match describe::placeholder(&index, b.person) {
                    Some((who, word)) => [format!("{who}’s"), word],
                    None => ["Unnamed".to_owned(), String::new()],
                };
                (lines, "?".to_owned())
            } else {
                p.map(|p| box_names(p, &tree.settings.names))
                    .unwrap_or_default()
            };
            PersonBox {
                person: b.person,
                x: b.x - min_x,
                y: row_y(b.row),
                width: BOX_WIDTH,
                height,
                role: b.role,
                names,
                unnamed,
                initials,
                years: p.map(years).unwrap_or_default(),
                label: relations
                    .as_ref()
                    .map(|r| r.describe(b.person))
                    .unwrap_or_default(),
                deceased: p.is_some_and(Person::is_deceased),
                fill: p.map_or(Fill::Plain, |p| fill(p, tree.settings.colour_by)),
                photo: p.and_then(|p| p.photo).filter(|_| opts.show_photos),
            }
        })
        .collect();

    let mut lines = Vec::new();
    // Child lines, family by family, drawn once every rail can be placed.
    let mut pending: Vec<Sibship> = Vec::new();
    let mid_y = |b: &PersonBox| b.y + b.height / 2.0;
    // Where a family's child line can leave the parents, best first: between a couple side by
    // side. A couple pushed apart has other boxes between them, and the middle may be another
    // couple's drop, so the line leaves from under one parent, below where the couple's line
    // comes into that box: the parent nearer the children (`near`, their centre; the right one
    // when folded), else the other when another family already drops there.
    let drop_options = |parents: &[usize], near: Option<f64>| match parents {
        [p] => vec![(boxes[*p].x + BOX_WIDTH / 2.0, boxes[*p].y + height)],
        [p, q] => {
            let (l, r) = if boxes[*p].x < boxes[*q].x {
                (&boxes[*p], &boxes[*q])
            } else {
                (&boxes[*q], &boxes[*p])
            };
            if clear_between(&boxes, l, r) {
                return vec![((l.x + l.width + r.x) / 2.0, mid_y(l))];
            }
            let left = (l.x + l.width * 0.75, l.y + height);
            let right = (r.x + r.width * 0.25, r.y + height);
            if near.is_some_and(|n| (n - left.0).abs() < (n - right.0).abs()) {
                vec![left, right]
            } else {
                vec![right, left]
            }
        }
        _ => Vec::new(),
    };
    // Each family's drop, worked out before any line so no two families (drawn ones first, in
    // order, then folded ones) share one, and each fold toggle sits on its family's.
    let mut drops: BTreeMap<Vec<usize>, (f64, f64)> = BTreeMap::new();
    let mut taken: Vec<(f64, f64)> = Vec::new();
    let families = block.rels.iter().filter_map(|rel| match rel {
        Rel::Family { parents, children } if !children.is_empty() => {
            let sum: f64 = children
                .iter()
                .map(|(c, _)| boxes[*c].x + BOX_WIDTH / 2.0)
                .sum();
            Some((parents, Some(sum / children.len() as f64)))
        }
        _ => None,
    });
    let folded = block
        .marks
        .iter()
        .filter(|m| matches!(m.fold, Fold::Children(_)))
        .map(|m| (&m.at, None));
    for (parents, near) in families.chain(folded) {
        let mut key = parents.clone();
        key.sort_unstable();
        if drops.contains_key(&key) {
            continue;
        }
        let options = drop_options(parents, near);
        // Families on the same row whose drops are closer than a toggle would overlap.
        let row = boxes[parents[0]].y;
        let free = |&(x, _): &(f64, f64)| {
            !taken
                .iter()
                .any(|&(tx, ty)| ty == row && (tx - x).abs() < TOGGLE_SIZE)
        };
        let Some(&drop) = options.iter().find(|o| free(o)).or(options.first()) else {
            continue;
        };
        taken.push((drop.0, row));
        drops.insert(key, drop);
    }
    // Where each child's line comes into the top of their box.
    let mut entry_x: BTreeMap<usize, f64> = BTreeMap::new();
    for rel in &block.rels {
        match rel {
            Rel::Couple { a, b, current } => {
                let (l, r) = if boxes[*a].x < boxes[*b].x {
                    (&boxes[*a], &boxes[*b])
                } else {
                    (&boxes[*b], &boxes[*a])
                };
                let kind = if *current {
                    LineKind::Partner
                } else {
                    LineKind::ExPartner
                };
                let adjacent = clear_between(&boxes, l, r);
                let points = if adjacent {
                    vec![(l.x + l.width, mid_y(l)), (r.x, mid_y(r))]
                } else {
                    // Not side by side: route over the top of the boxes between them.
                    let top = l.y - GENERATION_GAP / 4.0;
                    let (lx, rx) = (l.x + l.width * 0.75, r.x + r.width * 0.25);
                    vec![(lx, l.y), (lx, top), (rx, top), (rx, r.y)]
                };
                lines.push(Connector { kind, points });
            }
            Rel::Family { parents, children } => {
                let mut key = parents.clone();
                key.sort_unstable();
                let Some(&(ax, ay)) = drops.get(&key) else {
                    continue;
                };
                let child_top = children
                    .iter()
                    .map(|(c, _)| boxes[*c].y)
                    .fold(f64::MAX, f64::min);
                let base = child_top - GENERATION_GAP / 2.0;
                for (kind, group) in [(LineKind::Child, true), (LineKind::ChildOther, false)] {
                    let xs: Vec<f64> = children
                        .iter()
                        .filter(|(_, k)| *k == group)
                        .map(|(c, _)| {
                            let x = boxes[*c].x + BOX_WIDTH / 2.0;
                            // A child just off the drop joins it straight down, inside their
                            // box.
                            let x = if (x - ax).abs() <= SNAP { ax } else { x };
                            entry_x.insert(*c, x);
                            x
                        })
                        .collect();
                    if xs.is_empty() {
                        continue;
                    }
                    let lo = xs.iter().copied().fold(ax, f64::min);
                    let hi = xs.iter().copied().fold(ax, f64::max);
                    pending.push(Sibship {
                        kind,
                        drop: (ax, ay),
                        xs,
                        lo,
                        hi,
                        base,
                        child_top,
                    });
                }
            }
        }
    }
    // Rails go in widest first, each at the level that crosses the fewest lines already drawn:
    // a family whose rail runs past a neighbouring family's drop sits below it.
    pending.sort_by(|a, b| (b.hi - b.lo).total_cmp(&(a.hi - a.lo)));
    // Only lines into the same row of children, and near this family, can meet its lines.
    let mut drawn: BTreeMap<i64, Segments> = BTreeMap::new();
    for s in pending {
        let row = drawn.entry(s.child_top.round() as i64).or_default();
        let near = row.near(s.lo - SIBLING_GAP, s.hi + SIBLING_GAP);
        // Not 16 above or below: that is where the fold toggles sit.
        let rail = [0.0, -8.0, 8.0]
            .iter()
            .map(|d| s.base + d)
            .min_by_key(|&y| near.conflicts(&s.segments(y)))
            .unwrap_or(s.base);
        let segs = s.segments(rail);
        for &(a, b) in &segs {
            lines.push(Connector {
                kind: s.kind,
                points: vec![a, b],
            });
        }
        row.0.extend(segs);
    }

    // Secondary parent sets, when both ends are on screen.
    let visible: BTreeMap<Id, &PersonBox> = boxes
        .iter()
        .filter(|b| b.role != Role::Ghost)
        .map(|b| (b.person, b))
        .collect();
    for (&child, cbox) in &visible {
        for (_, set) in index.parent_sets_of(child).iter().skip(1) {
            for parent in &set.parents {
                if let Some(pbox) = visible.get(parent) {
                    let kind = if set.kind() == ParentKind::Biological {
                        LineKind::Child
                    } else {
                        LineKind::ChildOther
                    };
                    let (px, py) = (pbox.x + BOX_WIDTH / 2.0, pbox.y + height);
                    let (cx, cy) = (cbox.x + BOX_WIDTH / 2.0, cbox.y);
                    let mid = (py + cy) / 2.0;
                    // Nearly in line: straight down (still inside the parent's box), no kink.
                    let points = if (px - cx).abs() <= SNAP {
                        vec![(cx, py), (cx, cy)]
                    } else {
                        vec![(px, py), (px, mid), (cx, mid), (cx, cy)]
                    };
                    lines.push(Connector { kind, points });
                }
            }
        }
    }

    // Ghosts point at the real box.
    for g in boxes.iter().filter(|b| b.role == Role::Ghost) {
        if let Some(real) = visible.get(&g.person) {
            lines.push(Connector {
                kind: LineKind::GhostLink,
                points: vec![
                    (g.x + BOX_WIDTH / 2.0, g.y + height / 2.0),
                    (real.x + BOX_WIDTH / 2.0, real.y + height / 2.0),
                ],
            });
        }
    }

    // Fold toggles: a family's just under where its child line leaves the parents (a folded
    // family's joined to them by the start of that line), a person's parents' on the line into
    // the top of their box.
    let r = TOGGLE_SIZE / 2.0;
    let mut toggles: Vec<(Toggle, Option<Connector>)> = block
        .marks
        .iter()
        .filter_map(|m| {
            let mut stub = None;
            let (x, y) = match m.fold {
                Fold::Children(_) => {
                    let mut key = m.at.clone();
                    key.sort_unstable();
                    let &(x, ay) = drops.get(&key)?;
                    let y = boxes[m.at[0]].y + height + r + 1.0;
                    if !m.open && y - r > ay {
                        stub = Some(Connector {
                            kind: LineKind::Child,
                            points: vec![(x, ay), (x, y - r)],
                        });
                    }
                    (x, y)
                }
                Fold::Parents(_) => {
                    let b = &boxes[m.at[0]];
                    let x = entry_x
                        .get(&m.at[0])
                        .copied()
                        .unwrap_or(b.x + BOX_WIDTH / 2.0);
                    (x, b.y - r - 1.0)
                }
            };
            let toggle = Toggle {
                fold: m.fold.clone(),
                x,
                y,
                open: m.open,
                count: m.count,
                person: boxes[m.at[0]].person,
            };
            Some((toggle, stub))
        })
        .collect();
    toggles.sort_by(|a, b| a.0.fold.cmp(&b.0.fold));
    toggles.dedup_by(|a, b| a.0.fold == b.0.fold);
    let mut toggles: Vec<Toggle> = toggles
        .into_iter()
        .map(|(t, stub)| {
            lines.extend(stub);
            t
        })
        .collect();

    // Make room for toggles above the top row.
    let mut boxes = boxes;
    let top = toggles.iter().map(|t| t.y - r).fold(0.0, f64::min);
    if top < 0.0 {
        for b in &mut boxes {
            b.y -= top;
        }
        for l in &mut lines {
            for p in &mut l.points {
                p.1 -= top;
            }
        }
        for t in &mut toggles {
            t.y -= top;
        }
    }

    let width = boxes.iter().map(|b| b.x + b.width).fold(0.0, f64::max);
    let height_total = boxes.iter().map(|b| b.y + b.height).fold(0.0, f64::max);
    let height_total = toggles.iter().map(|t| t.y + r).fold(height_total, f64::max);
    Layout {
        boxes,
        lines,
        toggles,
        width,
        height: height_total,
        show_photos: opts.show_photos,
    }
}

type Segment = ((f64, f64), (f64, f64));

/// One family's children of one kind (kinship or not), waiting for their rail's height.
struct Sibship {
    kind: LineKind,
    /// Where the line leaves the parents.
    drop: (f64, f64),
    /// Where each child's line meets them, left to right.
    xs: Vec<f64>,
    lo: f64,
    hi: f64,
    /// The rail's default height, halfway between the rows.
    base: f64,
    child_top: f64,
}

impl Sibship {
    /// The drop, the rail and the line down to each child, with the rail at `rail`.
    fn segments(&self, rail: f64) -> Vec<Segment> {
        let (ax, ay) = self.drop;
        let mut out = vec![((ax, ay), (ax, rail))];
        if self.hi > self.lo {
            out.push(((self.lo, rail), (self.hi, rail)));
        }
        out.extend(self.xs.iter().map(|&x| ((x, rail), (x, self.child_top))));
        out
    }
}

/// Child line segments already drawn, each horizontal or vertical.
#[derive(Default)]
struct Segments(Vec<Segment>);

impl Segments {
    /// The segments reaching into the band from `lo` to `hi` across.
    fn near(&self, lo: f64, hi: f64) -> Segments {
        Segments(
            self.0
                .iter()
                .filter(|s| s.0.0.max(s.1.0) >= lo && s.0.0.min(s.1.0) <= hi)
                .copied()
                .collect(),
        )
    }

    /// How many times `new` crosses or runs along the drawn lines.
    fn conflicts(&self, new: &[Segment]) -> usize {
        let horizontal = |s: &Segment| (s.0.1 - s.1.1).abs() < 0.5;
        let within = |v: f64, a: f64, b: f64| v > a.min(b) + 0.5 && v < a.max(b) - 0.5;
        let crosses =
            |h: &Segment, v: &Segment| within(v.0.0, h.0.0, h.1.0) && within(h.0.1, v.0.1, v.1.1);
        let mut n = 0;
        for a in new {
            for b in &self.0 {
                n += match (horizontal(a), horizontal(b)) {
                    (true, false) => usize::from(crosses(a, b)),
                    (false, true) => usize::from(crosses(b, a)),
                    // Two rails on one level that overlap or nearly meet read as one.
                    (true, true) => usize::from(
                        (a.0.1 - b.0.1).abs() < 0.5
                            && a.0.0.min(a.1.0) < b.0.0.max(b.1.0) + SIBLING_GAP
                            && a.0.0.max(a.1.0) > b.0.0.min(b.1.0) - SIBLING_GAP,
                    ),
                    (false, false) => 0,
                };
            }
        }
        n
    }
}

/// True when no other box sits between `l` and `r` on their row.
fn clear_between(boxes: &[PersonBox], l: &PersonBox, r: &PersonBox) -> bool {
    !boxes.iter().any(|b| b.y == l.y && b.x > l.x && b.x < r.x)
}
