# WikiTree lookup

WikiTree (wikitree.com) is a free, shared family tree with a public read-only API. "Find on
WikiTree…" looks a person up there and offers what WikiTree knows about them and their family,
through the same review as "Compare with another tree" (`docs/compare.md`). No account is
needed. Nothing is sent to WikiTree except the lookup the user asked for.

`famille-core` builds the request URLs and turns the answers into a tree
(`core/src/import/wikitree.rs`), so the core does no networking. The app fetches the URLs and
hands back the JSON.

## Who can be looked up

`wikitree::can_look_up(person, this_year)` is true when the person:

- is not a pet and has a given name and a surname (current or at birth), and
- has died (`deceased`, or a death or burial recorded) or was born more than 100 years before
  `this_year`.

WikiTree keeps living people private, and this rule also means living relatives' names are never
sent.

## Requests

All requests go to `https://api.wikitree.com/api.php` with `GET`, and all carry
`appId=Famille`. Values are percent-encoded (RFC 3986 unreserved characters are kept). Every
request asks for these person fields:

```
Id,Name,FirstName,MiddleName,LastNameAtBirth,LastNameCurrent,Nicknames,Prefix,Suffix,
BirthDate,DeathDate,BirthLocation,DeathLocation,Gender,IsLiving,Father,Mother,DataStatus,Spouses
```

1. **Search** (`search_url`). This step is skipped when the person already has
   `externalIds.wikitree`.
   - Uses `action=searchPerson&FirstName=…&LastName=…&limit=10`.
   - `LastName` is the birth surname when there is one, otherwise the surname.
   - Adds `BirthDate`/`DeathDate` as `YYYY-01-01` with `dateSpread=2`, when the year is known.
   - Adds `Gender=Male|Female` when known.
2. **Family** (`family_urls`) of the chosen WikiTree ID, as two `getPeople` requests:
   - `action=getPeople&keys=<id>&nuclear=1` gets parents, partners, children and siblings.
   - `action=getPeople&keys=<id>&ancestors=3` gets three generations of ancestors.

   They are asked separately because, together, WikiTree returns the nuclear family of every
   ancestor (about 100 people for a well-researched profile). `getRelatives` and `getAncestors`
   are deprecated.

## Answers

- `wikitree::search_results(json)` lists the search matches for the user to choose from. Each
  result has the WikiTree ID, "Joseph Hart (1871–1932)" as its title and the birthplace as its
  detail.
- `wikitree::family_tree(answers, chosen, anchor)` turns the family answers into a `Tree`:
  - Each answer is the top-level JSON array of one request.
  - Every object with an `Id` and a `Name` is a profile, wherever it appears: in `people`, in a
    profile's `Spouses` (an array or a map), or in the older `Parents`, `Children` and `Siblings`
    maps.
  - Profiles are combined by `Id`; later copies fill fields that earlier ones lacked or left
    unknown (empty, `0`, `0000-00-00`).
  - The chosen profile gets the id `anchor`: the id of your person who was looked up, so the
    comparison matches them for certain (`docs/compare.md`, Anchors). Everyone else gets new ids.
  - An `Id` may be a number or a string. Privacy-limited profiles (no names) are dropped.

| WikiTree | Famille |
|---|---|
| `Name` (e.g. `Hart-1234`) | `externalIds.wikitree` |
| `FirstName` + `MiddleName` | `name.given` |
| `LastNameCurrent` | `name.surname` (`LastNameAtBirth` when empty) |
| `LastNameAtBirth` | `name.birthSurname`, only when it differs from the surname |
| `Nicknames`, `Prefix`, `Suffix` | `name.nickname`, `title`, `suffix` |
| `Gender` `Male`/`Female` | `gender` |
| `BirthDate`, `DeathDate` `YYYY-MM-DD` (`00` unknown; `0000-00-00` none) | `birth.date`, `death.date` |
| `DataStatus.BirthDate` / `DeathDate`: `guess`, `before`, `after` | approximate (`~`), before, after |
| `BirthLocation`, `DeathLocation` | `birth.place`, `death.place` |
| `IsLiving` `0` | `deceased` |
| `Father`, `Mother` (profile ids, 0 for none) | a biological parent set, when that parent is in the answer |
| `Spouses` entries (`marriage_date`, `marriage_location`) | a partnership, kind married, with `events.marriage` |
| a child's `Father` and `Mother`, with no `Spouses` entry for them | a partnership with no kind |

## In the review

The comparison suggests a "WikiTree ID" field (`externalIds.wikitree`) for every matched
person who lacks one, so a later lookup goes straight to their profile. It also suggests their
missing relatives and facts, as for a file.

## Tests

`core/src/import/wikitree.rs` has unit tests for the URLs, dates and `can_look_up`. Fixture
answers with invented profiles in `core/tests/fixtures/wikitree/` drive
`core/tests/wikitree.rs`:

- the search results and their titles
- the family tree: parent sets from `Father`/`Mother`, partnerships with marriage dates, merged
  duplicates, dropped private profiles
- the anchor id
- a full comparison against a small tree, which suggests the missing grandparents and the WikiTree
  IDs
