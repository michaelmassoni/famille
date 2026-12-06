# Find on WikiTree

WikiTree (wikitree.com) is a free, shared family tree. "Find on WikiTree" in the person sidebar
opens WikiTree in the user's web browser: the person's profile when their WikiTree ID is known,
otherwise WikiTree's person search filled in with their name. The app itself fetches nothing; what
the user finds there they add by hand, or by comparing with a GEDCOM they download
(`docs/compare.md`).

`famille-core` builds the links (`core/src/import/wikitree.rs`).

## Who can be looked up

`wikitree::can_look_up(person, this_year)` is true, and the button shown, when the person:

- is not a pet and has a given name and a surname (current or at birth), and
- has died (`deceased`, or a death or burial recorded) or was born more than 100 years before
  `this_year`.

WikiTree keeps living people private, so a search for them finds nothing, and living relatives'
names are never sent.

## Links

- `profile_page(id)`: `https://www.wikitree.com/wiki/<id>`, used when the person has
  `externalIds.wikitree` (e.g. `Hart-1234`).
- `search_page(person)`:
  `https://www.wikitree.com/index.php?title=Special:SearchPerson&wpFirst=<first>&wpLast=<last>`.
  - `<first>` is the first word of the given name (the birth given name when there is no given
    name).
  - `<last>` is the birth surname when there is one, otherwise the surname.
  - Values are percent-encoded; RFC 3986 unreserved characters are kept.

## Tests

`core/src/import/wikitree.rs` has unit tests for `can_look_up` and both links.
