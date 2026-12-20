# A campaign has the link, and Start creates a game under it

Tal presses New campaign and sends Sam `/campaigns/<id>`. It opens the lobby, where they take Roland and Daisy. Tal presses Start, both screens become the board of The Gathering, and the same link opens that board after any restart. Weeks later it is still the link they use for The Midnight Masks, which is another game with its own action log.

**A campaign is stored in its own rows: the campaign itself, with which campaign it plays, its creator, its lead and its current game; its members, in the order they joined; and its investigators, in seating order, with who took each and their weakness choice. All of them outlive Start. Start creates an ordinary game with an id of its own under the campaign, and makes it the campaign's current game, in one transaction. The link, the room and the socket are the campaign's.** Decided in #1661, superseding ADR 0024.

- **A campaign id is a type of its own, not a game id.** A campaign has a game per scenario played, so no one game's id can name it. The room registry is keyed by it, and so is the socket, `/ws/{campaign_id}`.
- **A `games` row still means "started and loadable"** (ADR 0022). It names its campaign and no longer stores a creator: the creator and the members are the campaign's, read through it when the game loads. The creation inputs and the log keep their shape, so `FORMAT_VERSION` doesn't move.
- **The current game is a nullable column on the campaign's row**, not "the campaign has a `games` row". A campaign that has finished a scenario keeps that game and, back on its page, has no current one (#1663).
- **The host passes the campaigns it knows in, beside the registries,** and a stored campaign names one by its id. The lobby's scenario is what that campaign's sequence names with none played. A stored campaign naming one this build doesn't know fails its load like a row that doesn't parse.
- **The assignment still sits beside the stored game, not among its creation inputs,** as ADR 0024 had it: a reassignment rewrites its rows and leaves the inputs and the log alone, and a game stored with no assignment is unresumable (`NoAssignment`). TODO(#1719): the holder moves to the campaign's investigator, and this bullet goes with the per-game rows.

## Considered options

**Keeping ADR 0024's shared id, the lobby's id becoming its first game's,** was rejected. The second scenario's game would need an id of its own anyway, so the link would equal one game's id and no other's, and every reader of an id would have to know which.
