//! A deck as arkham.build's JSON has it, read the same way at both ends of
//! the wire.
//!
//! [`DeckJson`] holds only the fields the importer reads. The web client
//! trims an export pasted into an import box to them, by reading it into a
//! `DeckJson` and writing that back out, so a deck with a long guide still
//! fits the socket's cap on a message. The server reads the same type from
//! a pasted export and from a deck it fetched, then hands its
//! [`ArkhamBuildDeck`] to the importer. Adding a field is one change here.

use std::collections::BTreeMap;

use card_dsl::card_data::CardCode;
use cards::decklist::ArkhamBuildDeck;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

/// The fields the importer reads of a deck arkham.build serves, or exports as
/// JSON. Every other field is left out when one is read.
///
/// Only `investigator_code` and `slots` are needed. Every other field reads
/// as unset when it is missing, or isn't what arkham.build writes there.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeckJson {
    /// The investigator's card code, as listed.
    pub investigator_code: String,
    /// Each card's code, as listed, with its count. A count that isn't a
    /// whole number is kept here, and left out of the
    /// [`deck`](Self::deck).
    pub slots: BTreeMap<String, Value>,
    /// The deck's name on arkham.build.
    #[serde(
        default,
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub name: Option<String>,
    /// The taboo list the deck is built on.
    #[serde(
        default,
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub taboo_id: Option<u32>,
    /// arkham.build's last complaint about how the deck is built, such as
    /// `too_few_cards`.
    #[serde(
        default,
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub problem: Option<String>,
    /// The sides the investigator is played as. arkham.build writes `meta`
    /// as a string holding JSON; an object is read too.
    #[serde(
        default,
        deserialize_with = "meta",
        skip_serializing_if = "Meta::is_empty"
    )]
    pub meta: Meta,
}

/// What the importer reads of a deck's `meta`: the card each side of the
/// investigator is played as.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Meta {
    /// The card the investigator's front is played as.
    #[serde(
        default,
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub alternate_front: Option<String>,
    /// The card the investigator's back is played as.
    #[serde(
        default,
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub alternate_back: Option<String>,
}

impl Meta {
    /// Whether neither side is set.
    fn is_empty(&self) -> bool {
        self.alternate_front.is_none() && self.alternate_back.is_none()
    }
}

impl DeckJson {
    /// What the importer reads: every code as listed, a count that isn't a
    /// whole number left out, and a side or `problem` that is empty unset.
    #[must_use]
    pub fn deck(&self) -> ArkhamBuildDeck {
        ArkhamBuildDeck {
            investigator: CardCode::new(self.investigator_code.clone()),
            slots: self
                .slots
                .iter()
                .filter_map(|(code, count)| Some((CardCode::new(code.clone()), count.as_i64()?)))
                .collect(),
            sides: [&self.meta.alternate_front, &self.meta.alternate_back]
                .into_iter()
                .flatten()
                .filter(|code| !code.is_empty())
                .map(|code| CardCode::new(code.clone()))
                .collect(),
            taboo: self.taboo_id,
            problem: self.problem.clone().filter(|problem| !problem.is_empty()),
        }
    }
}

/// A field read as unset when it isn't what arkham.build writes there,
/// rather than failing the whole deck.
fn lenient<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned,
{
    Ok(Option::<Value>::deserialize(deserializer)?
        .and_then(|value| serde_json::from_value(value).ok()))
}

/// `meta`, a string holding JSON or an object, read as unset when it is
/// neither.
fn meta<'de, D>(deserializer: D) -> Result<Meta, D::Error>
where
    D: Deserializer<'de>,
{
    let meta = match Option::<Value>::deserialize(deserializer)? {
        Some(Value::String(meta)) => serde_json::from_str(&meta).ok(),
        Some(meta @ Value::Object(_)) => serde_json::from_value(meta).ok(),
        _ => None,
    };
    Ok(meta.unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use cards::codes::{RANDOM_BASIC_WEAKNESS, REVISED_CORE_ROLAND};
    use cards::impls::{daisy_walker, magnifying_glass, roland_banks};
    use serde_json::json;

    use super::*;

    /// Read `json` as a deck.
    fn read(json: &Value) -> DeckJson {
        serde_json::from_value(json.clone()).expect("a deck")
    }

    #[test]
    fn an_export_keeps_only_what_the_importer_reads() {
        let daisy: &str = &daisy_walker::CODE.to_string();
        let glass: &str = &magnifying_glass::CODE.to_string();
        let exported = json!({
            "id": "abc",
            "investigator_code": daisy,
            "name": "Daisy",
            "slots": { daisy: 1, glass: 2 },
            "sideSlots": { glass: 1 },
            "meta": format!(r#"{{"alternate_front":"{daisy}","intro_md":"a long intro"}}"#),
            "taboo_id": 9,
            "problem": null,
            "description_md": "a very long guide",
        });

        let trimmed = serde_json::to_value(read(&exported)).expect("writes");

        assert_eq!(
            trimmed,
            json!({
                "investigator_code": daisy,
                "name": "Daisy",
                "slots": { daisy: 1, glass: 2 },
                "meta": { "alternate_front": daisy },
                "taboo_id": 9,
            })
        );
    }

    #[test]
    fn a_trimmed_deck_reads_back_as_the_same_deck() {
        let roland: &str = &roland_banks::CODE.to_string();
        let placeholder: &str = &RANDOM_BASIC_WEAKNESS.to_string();
        let deck = read(&json!({
            "investigator_code": roland,
            "slots": { roland: 1, placeholder: 1 },
            "meta": format!(r#"{{"alternate_back":"{REVISED_CORE_ROLAND}"}}"#),
            "problem": "too_few_cards",
        }));

        let again = read(&serde_json::to_value(&deck).expect("writes"));

        assert_eq!(again, deck);
        assert_eq!(again.deck().sides, [REVISED_CORE_ROLAND]);
    }

    #[test]
    fn a_field_that_isnt_what_arkham_build_writes_reads_as_unset() {
        let roland: &str = &roland_banks::CODE.to_string();
        let glass: &str = &magnifying_glass::CODE.to_string();
        let placeholder: &str = &RANDOM_BASIC_WEAKNESS.to_string();
        let deck = read(&json!({
            "investigator_code": roland,
            "slots": { roland: 1, glass: 1.5, placeholder: "2" },
            "name": 7,
            "taboo_id": "nine",
            "problem": "",
            "meta": "not json",
        }));

        assert_eq!(deck.name, None);
        let deck = deck.deck();
        assert_eq!(deck.slots, [(roland_banks::CODE, 1)]);
        assert_eq!(deck.taboo, None);
        assert_eq!(deck.problem, None);
        assert!(deck.sides.is_empty());
    }

    #[test]
    fn a_deck_with_no_investigator_or_slots_isnt_read() {
        let roland: &str = &roland_banks::CODE.to_string();
        for json in [
            json!({ "slots": {} }),
            json!({ "investigator_code": roland }),
        ] {
            assert!(serde_json::from_value::<DeckJson>(json).is_err());
        }
    }
}
