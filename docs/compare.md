# Comparing with another tree

"Compare with another tree" reads someone else's tree, finds the people it shares with yours, and
suggests what yours is missing: relatives you don't have, and facts you haven't recorded. Nothing
changes until you accept suggestions, and accepting them is one undoable step. It works on a file
(FamilyScript `.txt`, GEDCOM `.ged`, GEDZIP `.gdz`), so the other tree can be a cousin's export,
or an export from FamilySearch, MyHeritage or any other site. Everything happens on the device.

`famille-core` does all of it (`core/src/compare.rs`). The apps open the other file with the
usual importer, call `compare`, show the result, and call `Editor::apply_comparison` with what the
user ticked.

## Matching

Only live (not deleted) people take part. A person in your tree matches at most one person in
theirs, and the other way round. Matching runs in three passes. Each pass works through people in
id order, so the same two trees always give the same result.

### 1. Anchors

Two people match for certain when:

- they have the same id, or their person's `externalIds.gedcomUid` equals your person's id
  (their tree came from a GEDCOM that Famille exported from yours, and the GEDCOM importer kept
  the ids), or
- both have the same value for `externalIds.gedcomUid`, `wikitree` or `familyecho`.

`externalIds.gedcom` (a GEDCOM xref such as `@I12@`) is never used: it only means something
inside one file.

### 2. Scored seeds

Every remaining pair gets a score out of 90 from the parts below. A pair is **rejected**, whatever
its score, when:

- either person has no given name,
- the given names aren't compatible,
- both genders are known and differ,
- one is a pet and the other is not, or
- the birth or death years are too far apart (below).

| Part | Points |
|---|---|
| Given name: same first given name | 30 |
| Given name: compatible only (one is the other's initial, one starts with the other as in Ann/Anne, one's nickname equals the other's first given name, or one's first given name is among the other's given names, as in Ann/Mary Ann) | 15 |
| Surname: any of your surname and birth surname equals any of theirs, or neither person has one (single names, pets) | 25 |
| Birth year: same / 1 apart / 2 apart | 20 / 15 / 8 |
| Death year: same / 1 apart / 2 apart | 10 / 8 / 4 |
| Birth place: a shared word of 3+ letters | 5 |

Names and places are compared normalised: lower case, accents removed (é → e, ß → ss, ø → o …),
and punctuation treated as spaces. A year is the year of the date's sort point (`docs/format.md`,
Dates). Two years are **too far apart** when they differ by more than 5 and both dates are exact
(`On`) dates. When either is a range or before/after date, the limit is 15.

A pair with at least **70** points is a candidate. That means a full name and a birth year, or
equivalent evidence; a name alone is never enough. Candidates are taken best first: highest
score, then your id, then their id. A candidate is taken only if both people are still unmatched
and it is **clear**: neither person has another candidate within 5 points of it. Two "John Smith,
born 1900" in one tree, both matching yours equally well, give no match. The next pass may still
tell them apart by their relatives.

### 3. Spreading through relatives

Starting from the matched pairs (in id order, and then from each new match in the order made), the
relatives of each matched pair are compared by role: parents with parents, partners with
partners, children with children.

- Within a role, unmatched pairs are scored as above. A pair needs only **45** points here, since
  being the same relative of the same person is itself strong evidence. Pairs are taken best
  first, and a pair must be clear among that role's relatives.
- Each match made this way is compared in turn.
- A relative of theirs left unmatched becomes a **missing person** attached to your person in
  that role: "Their tree has Ann's father, Joseph Hart (born 1871)."
- From a missing person, the search goes on through their relatives in their tree. Each one that
  is neither matched nor already missing becomes a missing person attached to that missing
  person. A whole missing branch is suggested this way: a great-grandfather, his wife, their
  other children …

A parent's role is the same whatever the parent-set kind. The kind is copied when the link is
added (below).

## Suggestions

The result (`Comparison`) has:

- **matches**: your person, their person, how they matched (anchor, seed or relative), the score,
  and the reasons in words ("same given name", "both born 1900", "Ann's father in both trees").
- **missing people**: their person, whom they attach to (your person, or another missing person),
  the role (parent, partner or child of that person), and a one-line summary (name, birth and
  death years).
- **field suggestions**: for each match, each field that is filled in their tree and different in
  yours, with both values in words. A suggestion is a **conflict** when your value isn't empty.

The fields compared are:

- given name, surname, birth surname, nickname
- gender, deceased
- birth date, birth place, death date, death place, death cause
- burial date, burial place
- profession, notes
- WikiTree ID (`externalIds.wikitree`)

A date and its phrase (`datePhrase`) travel together.

## Applying

`Editor::apply_comparison(their_tree, comparison, selection)` applies the ticked suggestions as
one undoable step, "Add from other tree", and returns the ids of the people added. The selection
lists missing people and field suggestions.

1. **Missing people** are added with new ids:
   - Their person record is copied without metadata, photo or custom fields.
   - Their `externalIds` are copied without `gedcom`.
   - A missing person is added only when the person they attach to is in your tree or is added
     too; any others are skipped.
2. **Links.** Each link in their tree that involves at least one added person is copied, among
   the people now in yours (matched or added), unless yours already has it. Links between two
   people who were already in your tree are never added:
   - **Partnerships:** a partnership between two such people is added with their kind, events and
     `current` flag. It isn't added when the two are already partners.
   - **Parent sets:** for a child in yours and the parents of theirs that are in yours (at least
     one):
     - When yours already has a set of the same kind with all of those parents, nothing changes.
     - When yours has a set of the same kind with fewer parents, the set gains the missing parent
       (at most two parents).
     - Otherwise a new set is added at the child's next free rank. If ranks 1 to 3 are all taken,
       it is skipped.
     - A link that would make someone their own ancestor is skipped.
3. **Fields.** Each ticked field suggestion copies their value into your person, conflict or not
   (the user chose it).

Nothing is ever deleted, and nothing outside the ticked suggestions changes.

## Tests

`core/tests/compare.rs` builds small invented trees (with `core/tests/common`) and checks:

- an exact re-import (GEDCOM export of a tree, imported again) matches everyone by anchor and
  suggests nothing
- a married surname matches the birth surname
- a birth year one apart still matches
- a missing grandparent branch is suggested whole, attached correctly, and applying it links the
  co-parent of an existing parent
- a conflicting birth date is a conflict suggestion
- two people with the same name and year give no seed match, and are told apart through their
  parents
- applying then undoing gives a byte-identical `tree.json`, and the same input gives the same
  `Comparison`
