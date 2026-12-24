//! Reading the keywords and instructions out of a card's printed text.
//!
//! [`PrintedLines::read`] is the one reader. Each keyword or instruction is an
//! [`Entry`] in the `entries!` list, so reading another one means adding its
//! entry.

use card_dsl::card_data::{Prey, PreyDirection, PreyMeasure, SkillKind, UseKind, Uses};

/// What the reader finds for one [`Entry`].
#[derive(Debug)]
pub(crate) enum Reading<T> {
    /// The card doesn't print it.
    Absent,
    Parsed(T),
    /// The card prints it and the corpus has no value for it. Holds the
    /// printed wording.
    Unrepresented(String),
}

/// One keyword or instruction the reader knows.
pub(crate) struct Entry<T> {
    /// What an ingestion note calls it.
    pub(crate) label: &'static str,
    form: Form,
    /// The value of a printed clause, given the clause and the card's whole
    /// text. `None` when the corpus has no value for it.
    value: fn(&str, &str) -> Option<T>,
}

/// How an entry is printed.
enum Form {
    /// The keyword is the whole sentence: `Hunter.`
    Word(&'static str),
    /// The clause is what stands between `before` and `after`.
    Clause {
        before: &'static str,
        after: &'static str,
    },
    /// The clause is the rest of the line after `before`: a period inside it
    /// doesn't end the sentence.
    RestOfLine { before: &'static str },
}

impl Form {
    /// The clause, if `sentence` prints this form.
    fn find<'s>(&self, sentence: &'s str) -> Option<&'s str> {
        match self {
            Form::Word(word) => (sentence == *word).then_some(sentence),
            Form::Clause { before, after } => sentence.strip_prefix(before)?.strip_suffix(after),
            Form::RestOfLine { before } => sentence.strip_prefix(before),
        }
    }

    /// Whether `rest`, what is left of a line, is one sentence of this form
    /// whatever periods it has.
    fn takes_the_line(&self, rest: &str) -> bool {
        matches!(self, Form::RestOfLine { .. }) && self.find(rest).is_some()
    }
}

/// A keyword the corpus carries.
const fn keyword(word: &'static str) -> Entry<()> {
    Entry {
        label: "keyword",
        form: Form::Word(word),
        value: |_, _| Some(()),
    }
}

/// A keyword the corpus doesn't carry on any card.
const fn lost_keyword(word: &'static str) -> Entry<()> {
    Entry {
        label: "keyword",
        form: Form::Word(word),
        value: |_, _| None,
    }
}

/// Declares the entries, and [`FORMS`] from the same list, so that an entry is
/// also one the reader looks past for the next keyword on its line.
macro_rules! entries {
    ($(
        $(#[$attr:meta])*
        pub(crate) const $name:ident: Entry<$value:ty> = $entry:expr;
    )+) => {
        $(
            $(#[$attr])*
            pub(crate) const $name: Entry<$value> = $entry;
        )+

        /// How each entry is printed.
        const FORMS: &[Form] = &[$($name.form),+];
    };
}

entries! {
    // The gameplay keywords of `glossary/Keywords.md`, less Uses, which has a value
    // of its own below. The two deckbuilding keywords, exceptional and permanent,
    // are fields of the snapshot entry rather than text to parse.

    // TODO(#653): model the aloof keyword.
    pub(crate) const ALOOF: Entry<()> = lost_keyword("Aloof");
    pub(crate) const FAST: Entry<()> = keyword("Fast");
    pub(crate) const HUNTER: Entry<()> = keyword("Hunter");
    // TODO(#652): model the massive keyword.
    pub(crate) const MASSIVE: Entry<()> = lost_keyword("Massive");
    // TODO(#138): ingest the peril and surge keywords.
    pub(crate) const PERIL: Entry<()> = lost_keyword("Peril");
    pub(crate) const SURGE: Entry<()> = lost_keyword("Surge");
    pub(crate) const RETALIATE: Entry<()> = keyword("Retaliate");

    /// `Uses (N <kind>)`.
    pub(crate) const USES: Entry<Uses> = Entry {
        label: "uses",
        form: Form::Clause {
            before: "Uses ",
            after: "",
        },
        value: parse_uses,
    };

    /// An enemy's `Prey - <clause>` line.
    pub(crate) const PREY: Entry<Prey> = Entry {
        label: "prey",
        form: Form::Clause {
            before: "Prey - ",
            after: "",
        },
        value: parse_prey,
    };

    /// An enemy's `Spawn - <clause>` line. The value is the clause: what it names
    /// is for the caller to resolve, since that takes the whole corpus. It runs to
    /// the end of the line because a location's name can have a period in it (St.
    /// Mary's Hospital 01128).
    pub(crate) const SPAWN: Entry<String> = Entry {
        label: "spawn",
        form: Form::RestOfLine { before: "Spawn - " },
        value: |clause, _| Some(clause.to_owned()),
    };

    /// `Max N committed per skill test`.
    pub(crate) const COMMIT_LIMIT: Entry<u8> = Entry {
        label: "commit limit",
        form: Form::Clause {
            before: "Max ",
            after: " committed per skill test",
        },
        value: |clause, _| clause.parse().ok(),
    };

    /// *"Commit only to a skill test you are performing."* (Opportunist 01053).
    pub(crate) const COMMIT_ONLY: Entry<()> = Entry {
        label: "commit only",
        form: Form::Clause {
            before: "Commit only ",
            after: "",
        },
        value: |clause, _| (clause == TO_OWN_TEST).then_some(()),
    };
}

/// The one restriction of a [`COMMIT_ONLY`] clause that the corpus carries.
pub(crate) const TO_OWN_TEST: &str = "to a skill test you are performing";

/// A card's text, less its bold markup, and the sentences of it where a keyword
/// or an instruction can be printed.
///
/// That is the start of a line, or after other keywords on the line. A keyword
/// named anywhere else is free text, such as False Lead 01136's *"False Lead
/// gains surge"*, and belongs to the card's module.
pub(crate) struct PrintedLines {
    text: String,
    sentences: Vec<String>,
}

impl PrintedLines {
    pub(crate) fn new(text: &str) -> Self {
        let text = text.replace("<b>", "").replace("</b>", "");
        let mut sentences = Vec::new();
        for line in text.lines() {
            let mut rest = line.trim();
            loop {
                let (sentence, after) = first_sentence(rest);
                sentences.push(sentence.to_owned());
                if !keywords_may_follow(sentence) {
                    break;
                }
                rest = after;
            }
        }
        Self { text, sentences }
    }

    /// The printed clause of `entry`, if the card prints one.
    pub(crate) fn clause<T>(&self, entry: &Entry<T>) -> Option<&str> {
        self.sentences.iter().find_map(|s| entry.form.find(s))
    }

    /// Read `entry`. With no `field` for it on the card's type, a printed one is
    /// [`Reading::Unrepresented`] whatever it says.
    pub(crate) fn read<T>(&self, entry: &Entry<T>, field: bool) -> Reading<T> {
        let Some(clause) = self.clause(entry) else {
            return Reading::Absent;
        };
        match (entry.value)(clause, &self.text) {
            Some(value) if field => Reading::Parsed(value),
            _ => Reading::Unrepresented(clause.to_owned()),
        }
    }
}

/// The first sentence of `rest`, what is left of a line, and what follows it.
/// It ends at the first period, or at the line's final one when it prints a
/// [`Form::RestOfLine`].
fn first_sentence(rest: &str) -> (&str, &str) {
    let (sentence, after) = if FORMS.iter().any(|form| form.takes_the_line(rest)) {
        (rest.strip_suffix('.').unwrap_or(rest), "")
    } else {
        rest.split_once('.').unwrap_or((rest, ""))
    };
    (sentence.trim(), after.trim())
}

/// Whether the sentence after this one on its line can still be a keyword.
///
/// True after a one-word sentence, which is a keyword whether or not it has an
/// entry here (Strange Solution 02262, *"Researched. Uses (4 supplies)."*),
/// after a deck restriction (Jenny's Twin .45s 02010, *"Jenny Barnes deck only.
/// Uses (X ammo)."*), and after anything that has an entry.
fn keywords_may_follow(sentence: &str) -> bool {
    let one_word = !sentence.is_empty() && !sentence.contains(char::is_whitespace);
    one_word
        || sentence.ends_with(" deck only")
        || FORMS.iter().any(|form| form.find(sentence).is_some())
}

/// Read the `(N <kind>)` of a Uses keyword.
// TODO(#577): "Uses (X ammo)" has no count to carry.
fn parse_uses(clause: &str, text: &str) -> Option<Uses> {
    let (count, kind_word) = clause
        .strip_prefix('(')?
        .strip_suffix(')')?
        .split_once(' ')?;
    let kind = match kind_word {
        "ammo" => UseKind::Ammo,
        "charges" => UseKind::Charges,
        "secrets" => UseKind::Secrets,
        "supplies" => UseKind::Supplies,
        _ => return None,
    };
    // "If <name> has no <kind>, discard it." is tied to this card's own kind so
    // that an unrelated "discard it" elsewhere doesn't trip it. A card without
    // the clause stays: `glossary/Uses.md`, "If the card contains no such
    // text, it remains in play even if out of uses."
    let lower = text.to_ascii_lowercase();
    let discard_when_empty =
        lower.contains(&format!("has no {kind_word}")) && lower.contains("discard");
    Some(Uses {
        kind,
        count: count.parse().ok()?,
        discard_when_empty,
    })
}

fn parse_prey(clause: &str, _text: &str) -> Option<Prey> {
    let ranked = |direction, measure| Some(Prey::Ranked { direction, measure });
    let highest = |skill| ranked(PreyDirection::Highest, PreyMeasure::Skill(skill));
    match clause {
        "Highest [willpower]" => highest(SkillKind::Willpower),
        "Highest [intellect]" => highest(SkillKind::Intellect),
        "Highest [combat]" => highest(SkillKind::Combat),
        "Highest [agility]" => highest(SkillKind::Agility),
        "Lowest remaining health" => ranked(PreyDirection::Lowest, PreyMeasure::RemainingHealth),
        "Most clues" => ranked(PreyDirection::Highest, PreyMeasure::Clues),
        "Bearer only" => Some(Prey::BearerOnly),
        // TODO(#1131): the engine should refuse these rather than read
        // `Prey::Default`.
        _ => None,
    }
}
