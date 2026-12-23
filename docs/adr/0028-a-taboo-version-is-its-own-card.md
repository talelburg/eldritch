# A taboo version is its own card

Skids' deck is on taboo list 10 and Daisy's is on none. In one game Skids' Elusive reaches only connecting locations, as the list has it, and Daisy's reaches any revealed one, as printed. A Dr. Milan Christopher from either deck stops the other's from being played, because they are one unique title.

**A printed card with the text a taboo list gives it is a card of its own, with its own code, metadata and registration. Seating picks it: turning a decklist into a roster entry replaces each printed code with its version on the deck's own list. Nothing in the engine knows about taboo.** Decided in #1063.

- **The code is the printed code and the first list with that text:** `01050-t4`, `01033-t1`. A list that repeats the text shares the version, and a new list that changes it adds one, so a code never changes what it means.
- **The pipeline generates the versions from `taboos.json`,** with the table `cards::taboo` looks them up in. A version's metadata is the printed card's, its printed text included. The list's words are kept beside it in the table, because they describe a change to the text (*"This card's \[reaction\] ability now reads: …"*) and aren't the new text itself.
- **The decklist and the database keep printed codes and the list's number.** A deck on a list newer than the snapshot plays by the newest one Eldritch has, and by its own from the first Start after the snapshot has it, without another import. A game keeps the cards it was seated with. An import that lists a version's code is refused.
- **What compares cards by title needs no change:** uniqueness, commit limits and *"the same investigator"* already do, and the two share a title. What compares codes sees two cards, so a rule that names a printed card by its code has to name its versions too.
- **Investigators have no versions.** The campaign record is keyed by the investigator's code, so Rex Murphy 02002's version needs a design of its own.

## Considered options

**A taboo list number per investigator, with one card that branches on it,** was rejected. Every lookup of a card's abilities, cost or limits would have to be asked for whom, in every zone and for a card nobody controls. With a version of its own, the zones already say which card it is.
