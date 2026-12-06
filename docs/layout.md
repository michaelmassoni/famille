# Tree layout

The core computes the tree drawing. Both apps receive a list of boxes, connector lines and fold
toggles with coordinates and draw them. Neither app positions anything itself, so the tree looks
the same on Linux and Android, in exports and in print.

## Input and output

```rust
layout(tree: &Tree, home: PersonId, folds: &Folds, opts: &LayoutOptions) -> Layout

LayoutOptions { show_labels: bool, show_photos: bool }

Layout {
    boxes: Vec<PersonBox>,      // person, x, y, w, h, role, name lines, unnamed, years, label, fill
    lines: Vec<Connector>,      // kind, polyline points
    toggles: Vec<Toggle>,       // fold, centre x and y, open, count
    width, height,
}
```

- **Units** are abstract points. Boxes are fixed size: 160 × 72, or 160 × 88 with labels shown.
  Gaps: 16 between siblings, 24 between partners (so the partner line is clearly visible), 56
  between generations.
- **Fixed-size boxes** keep the layout independent of fonts. Each app draws, top to bottom:
  - two name lines (ellipsised), worded by the core as described below,
  - years ("1931–2008", "b. 1990", "d. 1931"),
  - the optional relationship label.
- `role` is one of `home`, `ancestor`, `descendant`, `partner`, `collateral` or `ghost`, so
  the apps can style boxes (the home person's box is emphasised).
- Connector `kind` is one of `partner`, `exPartner`, `child` (kinship link), `childOther`
  (step, foster, and so on) or `ghostLink`. The core also says how each is drawn
  (`LineKind::stroke`: width, dash, opacity of the app's line colour), as in Family Echo:
  couples get a heavy line (3), solid while together and dashed once parted; parents and
  children a light one (1.5), dashed for non-kinship links; ghost links a faint dotted one.

### Names and colours

The tree's `settings.names` and `settings.colourBy` (`format.md`) decide what each box says and
its colour. The core works both out, so every app and export agrees:

- **Name parts.** A current name falls back to the birth name and the other way round, so a
  box is never blank when either is known.
- **Unnamed people** (no given name, surname, birth names or nickname, as when parents are added
  automatically for a sibling) are called after their nearest named relative, so their box and
  every list say who they are: "Ann Smith’s mother". The core looks first at their children,
  then partners, then parents, then full siblings, and in each group takes the first named
  person in birth order. The word follows the person's gender and link:
  - for a child's parent, the parent role in lower case (mother, father, parent, godmother,
    guardian and so on);
  - for a partner, wife, husband or spouse when married, otherwise partner, with "ex-" when the
    partnership is over;
  - for a parent's child, daughter, son or child;
  - for a sibling, sister, brother or sibling.

  The box's two name lines are "Ann Smith’s" and "mother", and its `unnamed` flag is set so
  apps draw them in italics, like a hint rather than a name. Initials are "?". Someone with no
  named relative is "Unnamed".
- **`names.show`** picks the given names and surname: `now` uses the current ones, `birth` the
  birth ones. `nowAndBirth` shows the current surname with a different birth surname after it
  in brackets ("Smith (Jones)"); `birthAndNow` the other way round ("Jones (Smith)"). Given
  names follow the first of the two.
- **`names.middleNames`** off keeps only the first given name.
- **`names.nicknames`** on adds the nickname after the given names in quotes
  ("Robert “Bob”"), unless it is the same as the first given name.
- **`names.givenFirst`** off puts the surname line above the given names.
- **Initials** (shown in place of a missing photo) are the first letters of the given names and
  surname that `names.show` picks, in that order.
- **`colourBy`** gives each box one fill:
  - `gender`: female, male, other or unknown;
  - `living`: living or deceased;
  - `colour`: the person's colour label as RGB, or plain when they have none;
  - `none`: plain.

  Apps map the gender, living, deceased and plain fills to their own light and dark palettes.
  Colour labels are drawn as given, with dark text.
- **Deceased people** keep their colour and get a small dove in the box's top right corner
  (`PersonBox::dove`: a square of `DOVE_SIZE`, drawn from the core's `DOVE` path in the box's
  secondary text colour). With photos shown it sits on the photo's lower right edge instead, as
  a badge on a disc of the box's fill.

## What is shown: the whole family, with folds

The tree is drawn around the **home person** H (`format.md`, `settings.defaultFocus`): everyone
connected to H through the families below, in one drawing. Selecting someone only selects them;
the drawing doesn't change. Folding branches away keeps big trees manageable.

- **H's line:** H's ancestors through rank-1 parent sets, as far as they go. Each ancestor has
  their siblings beside them on the outer side, and their other partners with those children
  (half-relatives).
- **Descendants:** everyone drawn gets all their partners beside them and all their children
  below, generation after generation: H, H's siblings and every collateral alike.
- **Partners:** current partners sit next to the person, then former partners, in `order` or
  date order, alternating right and left. Each partner has their own other partners beside them
  (outward), with those children below, labelled as step-children.
- **Married-in families:** anyone drawn as a partner can show their parents above them, with
  their siblings beside them (outward) and further ancestors in turn, one fold at a time.
- Each person is drawn at most once. If someone would appear twice (cousin marriage, pedigree
  collapse), the second place gets a small **ghost** box joined to the real one by a `ghostLink`
  line. Clicking the ghost selects the real box.
- **Secondary parent sets** (ranks 2 and 3) are drawn as `childOther` lines to those parents when
  they are already on screen. Otherwise they are listed in the sidebar only.

### Folds

There are two kinds of fold, each with a round toggle (`TOGGLE_SIZE` across) drawn on the tree:

- **Children** of a family (its one or two parents): the toggle sits just under where the child
  line leaves the parents, on that line. Open it shows "−"; folded it shows "+N" for the N
  children hidden, and the start of the child line still joins it to the parents. The hidden
  children go with everyone below them. Every family drawn downwards has one. The families on
  H's line don't: their children include H's ancestor, whose parents fold instead.
- **Parents** of a person: the toggle sits on the line into the top of their box. Open it shows
  "−"; folded it shows "↑". Folding hides their parents, their siblings and everything above.
  Only people whose parents can be drawn there have one: H, H's ancestors, partners, and the
  ancestors of partners whose parents are open.

A tree starts with **close family** shown, worked out from H, so it stays small however big the
tree is:

- **Parents** are open for H and H's parents, so the grandparents are drawn (with their other
  children: aunts and uncles) and carry a folded "↑". Everyone else's parents are folded.
- **Children** are open for families with a parent who is H, an ancestor of H, a partner of H or
  a child of H: H's children and grandchildren, siblings and half-siblings, step-children, and
  the ancestors' other children. Every other family starts folded ("+N"): nieces and nephews,
  cousins, great-grandchildren, and so on.

So opening a grandparent's "↑" adds just their parents and siblings, and those siblings' children
start folded in turn.

**Expand All** switches the defaults instead: every family's children open, and H's and all H's
ancestors' parents open (married-in people's parents stay folded, so the drawing stays a tree).
**Reset View** goes back to close family. Both forget the choices made by hand.

`Folds` holds whether Expand All is on, plus the choices that differ from the defaults, per
device and per tree, not in the file (like zoom). Apps store them as the strings
`Folds::to_strings` gives (`all` for Expand All, then `+p:<uuid>`, `-c:<uuid>,<uuid>`) and pass
them back with every layout. Choices are stored as open or folded, not as "the other way round",
so they keep their meaning when the defaults change. `Folds::set` records a toggle press, and `reveal(tree, home, folds, opts, person)`
opens the folds between the drawing and someone folded away (for search and the people picker).
It returns false when they can't be reached that way; the app then offers to make them the home
person.

## Algorithm

The tree is laid out in two halves that share H's row.

1. **Down half:** family units. A unit is a person plus their partners in a row, with each
   partnership's children below. A person's children with no known co-parent hang from the
   person alone. The children are laid out first, left to right, each pushed against the right
   contour of the one before. The person goes as near the middle above them as the contours
   allow, then each partner, with their other families and (when open) their parents, as close
   beside them as the contours allow, only ever moving outwards. So an open married-in family
   never covers anyone, though it can push a couple apart; their line then routes over the top.
2. **Up half:** a tree growing upward. Each side of the family keeps all its relatives on its own outer side:
   within the father's ancestry everything (his siblings, cousins, his parents' other
   families) is placed left of the children, within the mother's everything goes right, and at
   H the father's side goes left and the mother's right. A partner's open family goes on the
   partner's outer side. Sides are placed as close to centred as the contours allow but only
   ever move outwards, so nobody is drawn between a couple whose children are shown, and their
   line always starts between them. Each side (and each partner in the down half) is placed by
   its own row; the rows above it and the rows below it then each move further out, separately,
   as far as they must. So a couple stays side by side over their child, and the families above
   and below route their lines around them. Two limits remain: on every ancestor couple one
   parent's siblings face inwards, and from about three generations up their descendants'
   lines can cross the other family's; and a married-in family opened beside the home person
   can push the home person's parents apart (their line then routes over the top).
3. **Join:** align both halves on H's box, then shift the up half's collateral subtrees apart
   wherever their contours collide with the down half's on H's row.
4. **Normalise:** translate so `bounds` starts at (0, 0), and route connectors as orthogonal
   polylines: partner bars at mid-box height, child lines dropping from the bar's midpoint to a
   sibling rail, then down to each child. A couple pushed apart (others between them on their
   row) has no bar to drop from, and their middle may be another couple's drop, so their child
   line leaves from the bottom of the parent nearer the children (the right-hand one when the
   children are folded, or the other one when another family already drops there), straight
   under where the over-the-top partner line comes into that box.
   A child whose centre is within 12 of the drop is
   joined straight down from the drop (still inside their box), so a few units of offset never
   shows as a kink or as two lines side by side. Rails are placed widest first, each at whichever
   of three heights (halfway between the rows, or 8 above or below it; 16 above and below is
   where the fold toggles sit) crosses, overlaps or nearly meets the fewest child lines
   already placed, so a family whose rail runs past a neighbouring family's drop sits below it
   rather than across it. In the up half the gap between the two parents is the partner gap,
   not the sibling gap, so the drop sits over the child.

**Ordering is fully deterministic:**
- siblings by sort key, then `birthOrder`, then uuid;
- partners by current first, then `order`, then start date, then uuid.

The same input always gives the same layout.

## Interaction contract

- Selecting someone doesn't change the layout. Opening or closing a fold, or changing the home
  person, gives a new `Layout`. Apps animate each box from its old position to its new one,
  matched by person id, over about 250 ms, and fade boxes in or out.
- Apps keep one box at the same screen position during the animation, so the tree changes
  around what was touched: the box whose toggle was pressed, or the new home person.
- Hit testing uses the box rectangles and the toggles (apps may enlarge a toggle's touch
  target). Apps don't need anything else from the core to draw.

## Later views

- Left-to-right or upward directions, which transform the output coordinates.

## Tests

- Golden snapshots of `Layout` (as JSON) and of the SVG render for fixture trees: a simple
  family, multiple marriages, half siblings, adoption, cousin marriage (ghosts), a deep
  pedigree, a wide sibship, and folds (closed children, an open married-in family).
- Property tests on random trees, with random folds:
  - boxes never overlap,
  - every connector ends on a box edge,
  - the same input gives the same output,
  - everyone connected to H through drawn families is shown exactly once (plus ghosts),
  - `reveal` makes a folded-away person visible.
