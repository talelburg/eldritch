# Deck sources: what arkham.build returns for a deck link

Research for [#1630](https://github.com/talelburg/eldritch/issues/1630), part of the phase 9 map [#1629](https://github.com/talelburg/eldritch/issues/1629). Facts only: whether the server fetches or the player pastes is for the ticket that waits on this one.

**Evidence.** Source claims are read from [arkham-build/arkham.build](https://github.com/arkham-build/arkham.build) at commit `f4127add` (2026-12-19). "Live" marks a request made on 2026-12-19 to `https://api.arkham.build`, unauthenticated, with the user agent `curl/8`. That the live service runs exactly that commit is not verified; every live response matched it.

## Summary

- **Fetch.** `GET https://api.arkham.build/v1/public/share_history/<id>` returns a JSON array of deck versions, newest first, with no sign-in. `GET /v1/public/share/<id>` returns one version as an object.
- **Links.** Sam's link is `https://arkham.build/deck/view/<id>`. It works for others only once the deck is saved to an arkham.build account. A deck kept only on the device has a URL of the same form that returns 404 from the API.
- **Old `/share/<id>` links are frozen.** They still resolve, but nobody can update them, so an upgrade never shows behind one unless the deck is also uploaded to an account.
- **An upgrade is a new deck with a new id.** The old version stays readable and gains `next_deck`; the new one has `previous_deck`. Given an account deck's old link, `share_history` returns the new version first, so **the same link finds the upgrade**.
- **An ordinary edit changes the deck in place**: same id, higher `version`, later `date_update`.
- **Cards are in `slots`**, a map of card code to count, with signatures, weaknesses and story assets mixed in. `01000` in `slots` is an undrawn random basic weakness.
- **Lita Chantler 01117 can be in `slots`** as an ordinary entry. Nothing marks her as earned.
- **A deck can carry a reprint's code.** Revised Core Roland's *.45 Automatic* is `01516`, not `01016`, and Eldritch's corpus has no `01516`.
- **The browser can fetch it too**: both endpoints send `access-control-allow-origin: *`. The limit is 100 requests a minute per IP.
- **The endpoint is public but undocumented**, and the terms promise no stability. The site also exports the same JSON as a file, even for a device-only deck.

## Links

| What Sam copies | Where the deck is | Readable without signing in |
|---|---|---|
| `arkham.build/deck/view/<15 letters and digits>` | saved to their arkham.build account (`source: "account"`) | Yes |
| the same form | only on their device | No: the API has no copy |
| `arkham.build/share/<id>` | the share system retired in June 2026 (`source: "shared"`) | Yes, but frozen |
| `arkham.build/deck/view/<number>` | ArkhamDB (`source: "arkhamdb"`) | Yes, if ArkhamDB will serve it |
| `arkham.build/decklist/view/<number>` | a published ArkhamDB decklist | Yes, with `?type=decklist` on `share` |

- **Routes.** The site routes [`/:type/view/:id`, `/:type/view/:id/:slug`](https://github.com/arkham-build/arkham.build/blob/f4127add08b8a81bb20b0d4b591a5c8189fa9c0d/frontend/src/app.tsx#L188-L189) and [`/share/:id`](https://github.com/arkham-build/arkham.build/blob/f4127add08b8a81bb20b0d4b591a5c8189fa9c0d/frontend/src/app.tsx#L196). An importer should tolerate a trailing slug. The page itself also shows the bare deck id [with a copy button](https://github.com/arkham-build/arkham.build/blob/f4127add08b8a81bb20b0d4b591a5c8189fa9c0d/frontend/src/components/deck-display/sidebar.tsx#L572-L615).
- **Ids.** arkham.build's own are [15 characters of `0-9A-Za-z`](https://github.com/arkham-build/arkham.build/blob/f4127add08b8a81bb20b0d4b591a5c8189fa9c0d/frontend/src/utils/crypto.ts). Account decks made through its OAuth API can have other strings: the column [defaults to a UUID and allows 255 characters](https://github.com/arkham-build/arkham.build/blob/f4127add08b8a81bb20b0d4b591a5c8189fa9c0d/backend/src/db/schema.sql#L1055-L1087). An all-digit id [is treated as ArkhamDB's](https://github.com/arkham-build/arkham.build/blob/f4127add08b8a81bb20b0d4b591a5c8189fa9c0d/backend/src/lib/resolve-public-deck.ts#L25-L33).
- **Privacy.** The lookup for an account deck is [by id alone](https://github.com/arkham-build/arkham.build/blob/f4127add08b8a81bb20b0d4b591a5c8189fa9c0d/backend/src/lib/resolve-public-deck.ts#L57-L66), with no owner or visibility check, and the `deck` table has no visibility column. Anyone with the id can read the deck.
- **Device-only decks.** Their page says *"Deck is stored on this device."* and [offers an upload button instead of a share link](https://github.com/arkham-build/arkham.build/blob/f4127add08b8a81bb20b0d4b591a5c8189fa9c0d/frontend/src/components/deck-display/sidebar.tsx#L477-L561). Uploading to an account [keeps the id](https://github.com/arkham-build/arkham.build/blob/f4127add08b8a81bb20b0d4b591a5c8189fa9c0d/backend/src/features/decks/routes.ts#L306-L327), so the address-bar URL starts working.
- **Old shares.** The site's [announcement](https://github.com/arkham-build/arkham.build/blob/f4127add08b8a81bb20b0d4b591a5c8189fa9c0d/frontend/src/pages/account-migration/account-migration.tsx#L88-L109) says: *"Old share URLs will keep working, so public links and ongoing game sessions do not break. However, old shares can no longer be created, updated, or deleted."* Each was converted to a device-only deck. Since the API [looks in account decks before the old store](https://github.com/arkham-build/arkham.build/blob/f4127add08b8a81bb20b0d4b591a5c8189fa9c0d/backend/src/features/v1-public/routes.ts#L24-L47), uploading that deck under its kept id should make the old link live again (inferred from source, not tried).
- **Synced from ArkhamDB.** arkham.build fetches these from [ArkhamDB's public API on each request](https://github.com/arkham-build/arkham.build/blob/f4127add08b8a81bb20b0d4b591a5c8189fa9c0d/backend/src/lib/arkhamdb/api-client/api-public.ts#L16-L35), so they depend on ArkhamDB being up. arkham.build's own tests [turn on the user's `share_decks` setting there](https://github.com/arkham-build/arkham.build/blob/f4127add08b8a81bb20b0d4b591a5c8189fa9c0d/test/fullstack/lib/arkhamdb.ts#L103-L120), which suggests it is needed. Importing these links is out of scope, but a friend who syncs to ArkhamDB has only this kind. The response's `source` field, or the all-digit id, tells them apart.

A missing id is a 404 with a JSON body. Live:

```
GET /v1/public/share/nonexistentdeck000  →  404
{"message":"No share was found for this deck"}
```

That is also what a device-only deck's link looks like: the API cannot tell the two cases apart.

## The response

Both endpoints are in [`v1-public/routes.ts`](https://github.com/arkham-build/arkham.build/blob/f4127add08b8a81bb20b0d4b591a5c8189fa9c0d/backend/src/features/v1-public/routes.ts#L24-L47). The deck's shape is [`DeckSchema`](https://github.com/arkham-build/arkham.build/blob/f4127add08b8a81bb20b0d4b591a5c8189fa9c0d/shared/src/schemas/deck.schema.ts#L45-L69), ArkhamDB's deck format [plus extra `meta` keys](https://github.com/arkham-build/arkham.build/blob/f4127add08b8a81bb20b0d4b591a5c8189fa9c0d/docs/metadata.md).

### A real sample

Live, `GET /v1/public/share/2624931`: the site's own Roland starter deck, all Core cards. It is served from [a file in arkham.build](https://github.com/arkham-build/arkham.build/blob/f4127add08b8a81bb20b0d4b591a5c8189fa9c0d/backend/src/data/starter_decks.json) rather than fetched from ArkhamDB. Reproduced whole except that the author's `user_id` is zeroed.

```json
{
  "date_creation": "2022-12-29T09:29:13+00:00",
  "date_update": "2022-12-29T09:32:33+00:00",
  "description_md": "",
  "exile_string": null,
  "ignoreDeckLimitSlots": null,
  "id": 2624931,
  "investigator_code": "01001",
  "investigator_name": "Roland Banks",
  "meta": "{}",
  "name": "Roalnd Banks Starter Deck",
  "next_deck": null,
  "previous_deck": null,
  "problem": null,
  "sideSlots": {},
  "slots": {
    "01006": 1, "01007": 1, "01016": 1, "01017": 1, "01018": 1,
    "01019": 1, "01020": 1, "01021": 1, "01022": 1, "01023": 1,
    "01024": 1, "01025": 1, "01030": 1, "01031": 1, "01032": 1,
    "01033": 1, "01034": 1, "01035": 1, "01036": 1, "01037": 1,
    "01038": 1, "01039": 1, "01086": 2, "01087": 2, "01088": 2,
    "01089": 2, "01092": 2, "01000": 1
  },
  "source": "arkhamdb",
  "taboo_id": null,
  "tags": "guardian",
  "user_id": 0,
  "version": "0.1",
  "xp_adjustment": 0,
  "xp_spent": null,
  "xp": null
}
```

Those slots add up to 33: 30 counted cards, the two signatures 01006 and 01007, and one `01000`.

Live, `GET /v1/public/share_history/p38sknutdxLtliV`, a player's old share linked from a public GitHub issue, returned an array of one deck with a string id. The fields that differ from the sample above in kind:

```json
[{
  "id": "p38sknutdxLtliV",
  "investigator_code": "01004",
  "exile_string": "",
  "ignoreDeckLimitSlots": {},
  "next_deck": null,
  "previous_deck": null,
  "source": "shared",
  "taboo_id": 9,
  "version": "0.2",
  "xp": 5,
  "xp_adjustment": 0,
  "xp_spent": 0
}]
```

No live account deck was found to sample. Its shape is read from [the code that builds it](https://github.com/arkham-build/arkham.build/blob/f4127add08b8a81bb20b0d4b591a5c8189fa9c0d/backend/src/lib/deck-mapping.ts#L9-L34): the same fields, a string `id`, `source: "account"`, `user_id: null`.

### Field by field, against `RosterEntry`

`RosterEntry` (`crates/game-core/src/action.rs`) is an investigator code, a flat list of card codes, and a count of random basic weaknesses.

| Field | Holds | For Eldritch |
|---|---|---|
| `investigator_code` | the investigator's code | `investigator`. Not repeated in `slots` |
| `slots` | card code → count, for the whole deck | `deck`, each code repeated by its count, less `01000` |
| `slots["01000"]` | undrawn random basic weaknesses | `random_basic_weaknesses` |
| `sideSlots` | the side deck: cards set aside as upgrade ideas; may be `null` | not played. No counterpart |
| `ignoreDeckLimitSlots` | how many of a card's copies in `slots` don't count toward the deck limit; may be `null` | a note on `slots`, not extra cards |
| `meta` | **a string** holding JSON, sometimes `""` | needs a second parse. See the markers below |
| `taboo_id` | the taboo list's number, or `null` | set means the deck uses a list |
| `xp`, `xp_spent`, `xp_adjustment` | the experience this version had, spent and was corrected by | no counterpart |
| `exile_string` | codes exiled by this upgrade, comma-separated | no counterpart |
| `version`, `date_update` | `"0.2"`-style edit counter, and a timestamp | enough to say "this changed since import" |
| `previous_deck`, `next_deck` | ids of the neighbouring versions | no counterpart. See [Upgrades](#upgrades) |
| `problem` | the site's last deckbuilding complaint, or `null` | advisory |

- **Absent and null.** A live old share lacked `source` and `investigator_name` altogether, and most other fields are nullable in the schema. Only `slots`, `investigator_code`, `id`, `meta`, `name`, `version`, `tags`, `description_md` and the dates are required.
- **Random basic weakness.** A new deck starts with [as many `01000` as the investigator's back asks for](https://github.com/arkham-build/arkham.build/blob/f4127add08b8a81bb20b0d4b591a5c8189fa9c0d/frontend/src/store/selectors/deck-create.ts#L225-L242). The editor can [draw one](https://github.com/arkham-build/arkham.build/blob/f4127add08b8a81bb20b0d4b591a5c8189fa9c0d/frontend/src/store/slices/deck-edits.ts#L205-L256), which swaps `01000` for the drawn card's code. So a deck arrives either way, and after Eldritch draws a weakness the player's arkham.build deck **still says `01000`** unless they change it by hand. A re-import would then ask for another draw.
- **Bad counts.** A comment in the site's code warns of [ArkhamDB decks where the placeholder *"has a negative quantity"*](https://github.com/arkham-build/arkham.build/blob/f4127add08b8a81bb20b0d4b591a5c8189fa9c0d/frontend/src/store/lib/deck-upgrades.ts#L127-L130). The schema accepts any number, so the importer has to check.
- **Taboo.** `taboo_id` is a setting on the deck. It is non-null even when no card in the deck is on the list, so "uses a taboo list" and "holds a card whose text changed" are different tests. Both real player decks sampled carry `9`. New players [start with none](https://github.com/arkham-build/arkham.build/blob/f4127add08b8a81bb20b0d4b591a5c8189fa9c0d/frontend/src/store/slices/settings.ts#L130), and can set a default applied to every new deck.

### Parallel, custom and changed investigators

`investigator_code` alone does not settle who is being played. The markers are keys in `meta` ([type](https://github.com/arkham-build/arkham.build/blob/f4127add08b8a81bb20b0d4b591a5c8189fa9c0d/shared/src/schemas/deck.schema.ts#L97-L129), [docs](https://github.com/arkham-build/arkham.build/blob/f4127add08b8a81bb20b0d4b591a5c8189fa9c0d/docs/metadata.md)):

- **Parallel**: the code stays `01001`, and `alternate_front` or `alternate_back` is [set to the parallel card's code](https://github.com/arkham-build/arkham.build/blob/f4127add08b8a81bb20b0d4b591a5c8189fa9c0d/frontend/src/store/lib/deck-crud.ts#L92-L98), for example `90024`. Either side can be swapped alone. Ignoring these keys would seat the ordinary Roland without a word. A key being set is not enough to call the deck parallel, though: one of the site's own [test decks](https://github.com/arkham-build/arkham.build/blob/f4127add08b8a81bb20b0d4b591a5c8189fa9c0d/test/fixtures/decks/validation/required_advanced.json#L48) is `01001` with both keys set to `01501`, the Revised Core printing of the same Roland.
- **Fan-made**: `fan_made_content` carries the custom cards themselves. Their codes can be UUIDs.
- **Transformed**: `transform_into`, the investigator this one became.
- **Other rules-bearing keys**: `extra_deck` (a parallel Jim's second deck), `cus_<code>` (customizable cards), `attachments_<code>`. None concerns a Core deck. `annotation_<code>`, `intro_md` and `banner_url` are decoration, and both `meta` and `description_md` can run to many kilobytes.

### Reprint codes

The same card has a different code in each printing, and a deck stores the printing that was added. For an unadded card with several printings, the editor [shows one: the one the player owns most copies of](https://github.com/arkham-build/arkham.build/blob/f4127add08b8a81bb20b0d4b591a5c8189fa9c0d/frontend/src/store/lib/filtering.ts#L1519-L1567), falling back to the earliest. A player who has only the Revised Core Set in their collection settings would therefore add `01516`, not `01016` (inferred from source).

It happens in practice: the live deck [`mythYWGvtWuSfhh`](https://arkham.build/deck/view/mythYWGvtWuSfhh) holds `01695`, a Revised Core code for `02157`.

Eldritch leaves the Revised Core Set out on purpose: `crates/card-data-pipeline/src/manifest.rs` lists `rcore.json` as out of scope because all 116 entries are skeletons that point at the original card. So such a deck would fail the "every card has an implementation" check on cards that are implemented. The mapping is in the vendored snapshot: each `data/arkhamdb-snapshot/pack/core/rcore.json` entry names its original in `duplicate_of`. The 2026 Core Set (`core_2026.json`) has `duplicate_of` entries for Core cards too, such as `12020` for `01020`. An investigator can be a reprint as well: `01501` is Roland.

## Upgrades

**An upgrade makes a new deck.** The site [copies the deck under a new id](https://github.com/arkham-build/arkham.build/blob/f4127add08b8a81bb20b0d4b591a5c8189fa9c0d/frontend/src/store/lib/deck-crud.ts#L600-L627), resets `version` to `0.1`, sets `previous_deck`, and puts the experience earned plus any left over in `xp`. For an account deck the server [stores the new deck and sets the old one's `next_deck`](https://github.com/arkham-build/arkham.build/blob/f4127add08b8a81bb20b0d4b591a5c8189fa9c0d/backend/src/features/decks/routes.ts#L409-L464) in one transaction. The old version stays at its own link and [can no longer be edited](https://github.com/arkham-build/arkham.build/blob/f4127add08b8a81bb20b0d4b591a5c8189fa9c0d/frontend/src/components/deck-display/sidebar.tsx#L215). It can't be upgraded a second time.

**Either link finds the newest.** `share_history` [walks `next_deck` and `previous_deck` from the id given](https://github.com/arkham-build/arkham.build/blob/f4127add08b8a81bb20b0d4b591a5c8189fa9c0d/backend/src/lib/resolve-public-deck.ts#L35-L55) and returns `[newest, …, the one asked for, …, oldest]`. Taking the first element gets the latest version; finding the element whose `id` was asked for gets exactly the link's version. `share` returns only the one asked for, with both pointers.

So if Sam upgrades an account deck on Friday, Tuesday's link works unchanged and Friday's works too. This is read from source and not seen live: no upgraded account deck was found to sample.

What breaks or blurs it:

- **An old share always returns one version.** The server [keeps the deck and drops the history](https://github.com/arkham-build/arkham.build/blob/f4127add08b8a81bb20b0d4b591a5c8189fa9c0d/backend/src/features/v1-public/routes.ts#L80-L109). The live sample has `xp: 5`, as an upgraded deck would, but a null `previous_deck`.
- **Upgrading is a choice.** A player who edits the cards without pressing Upgrade gets the same id, a higher `version`, and no new `xp`.
- **Importing a deck breaks the chain.** Copying someone's shared deck into your own collection [gives it a new id and clears both links and the experience](https://github.com/arkham-build/arkham.build/blob/f4127add08b8a81bb20b0d4b591a5c8189fa9c0d/frontend/src/store/lib/deck-io.ts#L50-L100), as does duplicating one.
- **An upgrade can be deleted.** The old deck's `next_deck` [goes back to null](https://github.com/arkham-build/arkham.build/blob/f4127add08b8a81bb20b0d4b591a5c8189fa9c0d/backend/src/db/schema.sql#L3248-L3252) and the newer link becomes a 404.
- **The newest version may be half-finished.** An upgrade is saved before its cards are chosen if the player picks *"Save upgrade and edit"*. Nothing marks a version as final; `problem` is the nearest hint.

Experience is exposed but self-reported: `xp` is what the player typed plus the carry-over, and `xp_spent` is the site's own count.

## Access

- **CORS.** Any page may read these endpoints. The server sends `*` for [`GET` paths starting `/v1/public/share`](https://github.com/arkham-build/arkham.build/blob/f4127add08b8a81bb20b0d4b591a5c8189fa9c0d/backend/src/lib/cors.ts#L17-L31), which covers both, and only those: every other route allows just arkham.build's own origins and `http://localhost:3000`. Live, with `Origin: https://example.com`, both endpoints answered `access-control-allow-origin: *`, on the 404s too. A request with a custom header would need a preflight, which is answered by the narrower rule, so a browser fetch must be a plain `GET`.
- **Rate limit.** [100 requests per 60 seconds per client IP, then 429 for 60 seconds](https://github.com/arkham-build/arkham.build/blob/f4127add08b8a81bb20b0d4b591a5c8189fa9c0d/docs/oauth-integration.md#L168-L171), applied [at Cloudflare to `/v1/public`](https://github.com/arkham-build/arkham.build/blob/f4127add08b8a81bb20b0d4b591a5c8189fa9c0d/opentofu/cloudflare/rulesets-rate-limiting.tf#L8-L31). A server fetch shares one allowance across all players; at four decks a game that is far off. Not tested live.
- **Terms.** [The terms](https://github.com/arkham-build/arkham.build/blob/f4127add08b8a81bb20b0d4b591a5c8189fa9c0d/frontend/src/pages/legal/terms.tsx) (last updated 2026-06-11) say nothing about automated or third-party use. They forbid disrupting the service, and say *"Features may change, be limited, or be discontinued."* They add that accounts with no activity for two years are deleted, which would take their deck links along. The code is AGPL-3.0, which governs copying the code, not calling the service.
- **Stability.** No documentation covers these two endpoints for outside use. The site exposes the URL itself, as a ["Json API" button](https://github.com/arkham-build/arkham.build/blob/f4127add08b8a81bb20b0d4b591a5c8189fa9c0d/frontend/src/components/deck-display/sidebar.tsx#L617-L640) shown in its developer mode, pointing at `share`. The path is versioned `v1`. Both were [rebuilt in June 2026](https://github.com/arkham-build/arkham.build/commit/4f7ad84b9b5600d609a90a179e08a9cb626f91ef) when accounts arrived, and `share_history` can return an array where the older backend returned `{data, history}`. `share` is the likelier of the two to hold still; `share_history` is what the site's own page uses.
- **The supported API.** arkham.build has [a documented OAuth API](https://github.com/arkham-build/arkham.build/blob/f4127add08b8a81bb20b0d4b591a5c8189fa9c0d/docs/oauth-integration.md) that lists and reads a signed-in user's decks. An arkham.build administrator must register the client, and every player must grant access.

### File export

Every deck page has **Export JSON** and **Export text**, on device-only decks and on a deck opened from someone else's link.

- **JSON** is `arkhambuild-<id>.json`, [the same deck object](https://github.com/arkham-build/arkham.build/blob/f4127add08b8a81bb20b0d4b591a5c8189fa9c0d/frontend/src/components/deck-display/hooks.ts#L143-L166) with [`previous_deck` and `next_deck` nulled and `source` removed](https://github.com/arkham-build/arkham.build/blob/f4127add08b8a81bb20b0d4b591a5c8189fa9c0d/frontend/src/store/lib/deck-io.ts#L102-L111). It keeps the `id`, so a file can be matched to a link, but it cannot say which deck it upgrades.
- **Text** is Markdown for reading: card names with level and count, no codes.

### What each route to a deck gives

| | Server fetches the link | Browser fetches the link | Player pastes or uploads the JSON |
|---|---|---|---|
| Same link finds an upgrade | account decks | account decks | never |
| Device-only decks | no | no | yes |
| Who can alter the deck on the way | nobody | the player's client | the player |
| If arkham.build is down or changes | import fails | import fails | works with any file already saved |
| Parser | `DeckSchema`, as an array or an object | the same | the same object |

Since the object is the same, fetching and pasting can share one parser.

## Story cards

**Yes, a deck can hold Lita.** arkham.build's editor lists campaign cards under its encounter-card tab, and the site's own test [adds `01117` to a deck](https://github.com/arkham-build/arkham.build/blob/f4127add08b8a81bb20b0d4b591a5c8189fa9c0d/test/e2e/tests/deck-edit.spec.ts#L475-L490). She goes into `slots` like any card:

```json
"slots": { "01006": 1, "01007": 1, "01117": 1 }
```

(Derived from that test; no live deck with her was found.)

- **Nothing in the deck marks her.** No field says "earned", "story", or which scenario she came from. The site works it out from its card data: a card with an encounter set that isn't a mythos card is [a story asset, and skips deckbuilding checks](https://github.com/arkham-build/arkham.build/blob/f4127add08b8a81bb20b0d4b591a5c8189fa9c0d/frontend/src/store/lib/deck-validation.ts#L478-L485). It [doesn't count toward deck size](https://github.com/arkham-build/arkham.build/blob/f4127add08b8a81bb20b0d4b591a5c8189fa9c0d/frontend/src/store/lib/deck-stats.ts#L55-L62) and [costs no experience](https://github.com/arkham-build/arkham.build/blob/f4127add08b8a81bb20b0d4b591a5c8189fa9c0d/frontend/src/store/lib/deck-upgrades.ts#L362-L365).
- **Eldritch can make the same test.** The snapshot gives 01117 `encounter_code: "torch"` and `faction_code: "neutral"`. She is the only Core card that passes it.
- **Adding her is up to the player.** Sam may add her before earning her, or earn her in Eldritch and never add her on the site. A re-imported deck can therefore hold her while Eldritch's own record holds her too, and counting both would seat two.
- **`ignoreDeckLimitSlots` is not a story marker** for her. The one use of it that way is [an earned copy of a player card](https://github.com/arkham-build/arkham.build/blob/f4127add08b8a81bb20b0d4b591a5c8189fa9c0d/frontend/src/store/lib/deck-upgrades.ts#L348-L359), The Circle Undone's Ace of Rods 05040.
- **Trauma is not in the format.** No field holds it, nor anything else from the campaign log.

## Not verified

- A live **account** deck, and a live **upgraded** pair. Both endpoints' behaviour for them is from source. Publishing and upgrading one throwaway deck by hand would settle it.
- A live deck holding **Lita**, a **parallel** investigator, or an ArkhamDB-synced deck.
- Whether an **old share** ever has a usable `previous_deck`. The old store's code is not in this repository.
- The **rate limit** in practice, and that the live site's terms page matches the source.
- Whether uploading the converted copy of an old share revives its link.
