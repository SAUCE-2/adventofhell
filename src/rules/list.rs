//! Every rule, in the order they start. **To add one:** append a [`Rule`] with a new `id`, the day
//! it starts and its default punishment, and a [`Check`] saying how it's judged. If no `Check`
//! fits, add a variant to it in `mod.rs` and handle it there. Rules stack: once one starts, it
//! stays in force until its `until` day (inclusive), or to the end if that's `None`. A rule is
//! posted in the rules channel on its first day. Never change a rule's `id`: admins' chosen
//! punishments and the activity log refer to it.

use std::time::Duration;

use super::{Check, Rule, day};
use crate::punish::{Kind, Punishment};

pub const RULES: &[Rule] = &[
    Rule {
        id: "jingle-bells",
        name: "Jingle all the way",
        description: "Every time you join the VC, say **\"Jingle Bells\"** within 30 seconds.",
        from: day(1),
        until: None,
        punishment: Punishment {
            kind: Kind::Disconnect,
            secs: 0,
        },
        check: Check::SayOnJoin {
            within: Duration::from_secs(30),
            what: "\"Jingle Bells\"",
        },
    },
    Rule {
        id: "last-christmas-karaoke",
        name: "Last Christmas karaoke",
        description: "Once a day, when at least 3 of you are in the VC, I'll play **Last Christmas** \
                  and secretly pick one of you to sing it. Nobody knows who, so everybody sing \
                  the first chorus:\n> Last Christmas, I gave you my heart\n> But the very next \
                  day, you gave it away\n> This year, to save me from tears\n> I'll give it to \
                  someone special",
        from: day(2),
        until: None,
        punishment: Punishment {
            kind: Kind::Mute,
            secs: 60,
        },
        check: Check::Karaoke {
            lyrics: "\"Last Christmas, I gave you my heart, but the very next day you gave it away. \
                 This year, to save me from tears, I'll give it to someone special.\"",
        },
    },
    Rule {
        id: "silent-night",
        name: "Silent night",
        description: "Every so often I'll ring **sleigh bells** in the VC. When they stop, you \
                  have **5 seconds** to finish what you're saying, then everyone in the VC stays \
                  completely silent for **10 seconds**. Not a word, not a cough.",
        from: day(3),
        until: None,
        punishment: Punishment {
            kind: Kind::Timeout,
            secs: 10,
        },
        check: Check::SilenceOnBells {
            grace: Duration::from_secs(5),
            quiet_for: Duration::from_secs(10),
        },
    },
    Rule {
        id: "all-caps",
        name: "Santa's a bit deaf",
        description: "EVERY MESSAGE YOU POST IS IN **ALL CAPS**. Not one lowercase letter.",
        from: day(4),
        until: None,
        punishment: Punishment {
            kind: Kind::Timeout,
            secs: 60,
        },
        check: Check::EveryMessage {
            keeps: all_caps,
            breaks: "wasn't in ALL CAPS",
        },
    },
    Rule {
        id: "yes-no-game",
        name: "The yes/no game",
        description: "Never say or type **\"yes\"** or **\"no\"**. In the VC or in chat.",
        from: day(5),
        until: None,
        punishment: Punishment {
            kind: Kind::Timeout,
            secs: 30,
        },
        check: Check::Never {
            words: &["yes", "no"],
        },
    },
    Rule {
        id: "deck-the-halls",
        name: "Deck the halls",
        description: "Every message you post has a festive emoji in it: \
                  🎄 🎅 🤶 🎁 ❄️ ☃️ ⛄ 🔔 🦌 ⭐ 🌟 🍪 🥛 🕯️ 🧦 🎀 ✨",
        from: day(6),
        until: None,
        punishment: Punishment {
            kind: Kind::Timeout,
            secs: 60,
        },
        check: Check::EveryMessage {
            keeps: festive,
            breaks: "had no festive emoji",
        },
    },
    Rule {
        id: "ho-ho-ho",
        name: "Ho ho ho",
        description: "Every time you join the VC, also say **\"Ho ho ho\"** within 30 seconds.",
        from: day(7),
        until: None,
        punishment: Punishment {
            kind: Kind::Disconnect,
            secs: 0,
        },
        check: Check::SayOnJoin {
            within: Duration::from_secs(30),
            what: "\"Ho ho ho\"",
        },
    },
    Rule {
        id: "no-like",
        name: "Unlikeable",
        description: "Never say or type **\"like\"**. Not even once. Like, at all.",
        from: day(8),
        until: None,
        punishment: Punishment {
            kind: Kind::Timeout,
            secs: 30,
        },
        check: Check::Never { words: &["like"] },
    },
    Rule {
        id: "twelve-words",
        name: "The twelve words of Christmas",
        description: "No message you post is longer than **12 words**.",
        from: day(9),
        until: None,
        punishment: Punishment {
            kind: Kind::Timeout,
            secs: 60,
        },
        check: Check::EveryMessage {
            keeps: twelve_words,
            breaks: "was over 12 words",
        },
    },
    Rule {
        id: "naughty-words",
        name: "Language!",
        description: "No swearing, out loud or in chat. Santa's watching.",
        from: day(10),
        until: None,
        punishment: Punishment {
            kind: Kind::Timeout,
            secs: 60,
        },
        check: Check::Never {
            words: &[
                "fuck", "fucking", "fucked", "fucker", "shit", "shitting", "shitty", "bitch",
                "bastard", "bollocks", "wanker", "twat", "cunt", "arse", "arsehole", "ass",
                "asshole", "dick", "prick", "damn", "crap", "piss", "pissed",
            ],
        },
    },
    Rule {
        id: "no-full-stops",
        name: "Christmas never ends",
        description: "No message you post has a **full stop** in it",
        from: day(11),
        until: None,
        punishment: Punishment {
            kind: Kind::Timeout,
            secs: 60,
        },
        check: Check::EveryMessage {
            keeps: no_full_stops,
            breaks: "had a full stop",
        },
    },
    Rule {
        id: "not-ok",
        name: "Not OK",
        description: "Never say or type **\"OK\"** or **\"okay\"**. Find another word.",
        from: day(12),
        until: None,
        punishment: Punishment {
            kind: Kind::Timeout,
            secs: 30,
        },
        check: Check::Never {
            words: &["ok", "okay"],
        },
    },
    Rule {
        id: "pardon",
        name: "Christmas manners",
        description: "Never say or type **\"what\"**. It's **\"pardon\"** at Christmas.",
        from: day(13),
        until: None,
        punishment: Punishment {
            kind: Kind::Timeout,
            secs: 30,
        },
        check: Check::Never { words: &["what"] },
    },
];

/// The words of a message that are text, not a mention, custom emoji or link.
fn plain_words(message: &str) -> impl Iterator<Item = &str> {
    message.split_whitespace().filter(|w| {
        !(w.starts_with('<') && w.ends_with('>'))
            && !w.starts_with("http://")
            && !w.starts_with("https://")
    })
}

fn all_caps(message: &str) -> bool {
    !plain_words(message).any(|w| w.chars().any(char::is_lowercase))
}

fn festive(message: &str) -> bool {
    const EMOJI: &[char] = &[
        '🎄', '🎅', '🤶', '🎁', '❄', '☃', '⛄', '🔔', '🦌', '⭐', '🌟', '🍪', '🥛', '🕯', '🧦',
        '🎀', '✨',
    ];
    message.contains(EMOJI)
}

fn twelve_words(message: &str) -> bool {
    message.split_whitespace().count() <= 12
}

fn no_full_stops(message: &str) -> bool {
    !plain_words(message).any(|w| w.contains('.'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn message_tests() {
        assert!(all_caps("HELLO <@7> <:elf:12> https://example.com/x 123 !"));
        assert!(!all_caps("HELLo"));
        assert!(festive("hi 🎄") && festive("❄️") && festive("🧑‍🎄 bells 🔔"));
        assert!(!festive("hi 😀"));
        assert!(twelve_words(&"w ".repeat(12)));
        assert!(!twelve_words(&"w ".repeat(13)));
        assert!(no_full_stops("no stops! see https://example.com"));
        assert!(!no_full_stops("one stop.") && !no_full_stops("trailing..."));
    }
}
