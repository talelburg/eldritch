# A campaign has the link, and Start creates a game under it

Tal presses New campaign and sends Sam `/campaigns/<id>`. It opens the lobby, where they take Roland and Daisy. Tal presses Begin campaign and then, on the campaign page, Start; both screens become the board of The Gathering, and the same link opens that board after any restart. Weeks later it is still the link they use for The Midnight Masks, which is another game with its own action log.

**A campaign is stored in its own rows: the campaign itself, with which campaign it plays, its creator, its lead, from Begin campaign its record, and its current game; its members, in the order they joined; and its investigators, in seating order, each with its holder and its imported decklist. All of them outlive Start. Start creates an ordinary game with an id of its own under the campaign, and makes it the campaign's current game, in one transaction. The link, the room and the socket are the campaign's.** Decided in #1661, superseding ADR 0024.

- **A campaign id is a type of its own, not a game id.** A campaign has a game per scenario played, so no one game's id can name it. The room registry is keyed by it, and so is the socket, `/ws/{campaign_id}`.
- **A `games` row still means "started and loadable"** (ADR 0022). It names its campaign and no longer stores a creator: the creator and the members are the campaign's, read through it when the game loads. The creation inputs and the log keep their shape, so `FORMAT_VERSION` doesn't move.
- **The current game is a nullable column on the campaign's row**, not "the campaign has a `games` row". A campaign that has finished a scenario keeps that game and, back on its page, has no current one (#1663).
- **The host passes the campaigns it knows in, beside the registries,** and a stored campaign names one by its id. The lobby's scenario is what that campaign's sequence names with none played.
- **Who holds an investigator is stored once, on the campaign's investigator.** It is the member who took it until a reassignment during a game, or a handover between scenarios, hands it on. A live game's assignment is built from those rows, each seated investigator matched by its card code, since the campaign's seating needn't be the game's. A reassignment writes the row and leaves the game's inputs and log alone. A game that seats an investigator its campaign has none of fails its load like a row that doesn't parse, and nothing falls back to the creator holding everyone. Since a game stores no assignment, a missing one is no longer a reason a game can't be resumed.
- **A campaign loads even when its current game can't be resumed,** or when this build can't read the campaign itself: one naming a campaign this build doesn't know, or whose record is of another format. Its room then holds the reason, which the home page lists under Can't resume. Its link is closed as unresumable, and makes nobody a member. Its creator deletes it through the room, like any other campaign. The room registry keeps no failure: a game that fails to load for a passing reason, such as a database error, is loaded again by the next connection, and so is a corrupt row.

## Considered options

**Keeping ADR 0024's per-game assignment rows beside the campaign's** was rejected. Two copies of who holds Daisy disagree as soon as one is written and the other isn't. When Sam hands Daisy to Alex mid-game, a handover written to the game alone is lost when the next game starts from the campaign, or when this one is abandoned (#1665). Written to both, the two would have to be kept in step forever, for no reader that needs the game's copy.

**Keeping ADR 0024's shared id, the lobby's id becoming its first game's,** was rejected. The second scenario's game would need an id of its own anyway, so the link would equal one game's id and no other's, and every reader of an id would have to know which.

*Folded: #1730.*
