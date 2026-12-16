//! Every rule, in the order they start. **To add one:** append a [`Rule`] with a new `id`, the day
//! it starts and its default punishment, and a [`Check`] saying how it's judged. If no `Check`
//! fits, add a variant to it in `mod.rs` and handle it there. Rules stack: once one starts, it
//! stays in force until its `until` day (inclusive), or to the end if that's `None`. A rule is
//! posted in the rules channel on its first day, with its punishment shown apart from the
//! description, so never say the punishment in the description: admins can change it. Never change a rule's `id`: admins' chosen
//! punishments and the activity log refer to it.

use std::time::Duration;

use super::{Check, Rule, day};
use crate::punish::{Kind, Punishment};

/// Rules replaced by a newer rule that should reuse the old rule's `#rules` message in place:
/// `(old_id, new_id)`.
pub const REPLACED_RULES: &[(&str, &str)] = &[("festive-check-in", "unmute-ho-ho-ho")];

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
        id: "santas-quiz",
        name: "Santa's quiz",
        description: "Santa's watching. Every so often he'll pop into the VC with a **Christmas \
                  trivia question**. The first of you to shout the right answer within **20 \
                  seconds** gets **5 minutes** to ping someone in the grotto, and they get the punishment. \
                  Choose wisely.",
        from: day(4),
        until: None,
        punishment: Punishment {
            kind: Kind::Mute,
            secs: 30,
        },
        check: Check::Quiz {
            answer_within: Duration::from_secs(20),
            pick_within: Duration::from_secs(5 * 60),
        },
    },
    Rule {
        id: "santa-says",
        name: "Santa says",
        description: "Every so often Santa will pop into the VC and give an **order**. If it \
                  starts with **\"Santa says\"**, everyone in the VC does it out loud within \
                  **10 seconds**, and saying nothing counts as not doing it. If it doesn't start \
                  with \"Santa says\", don't you dare. Santa is a trickster, so listen \
                  carefully: only those exact words, first, count.",
        from: day(5),
        until: None,
        punishment: Punishment {
            kind: Kind::Mute,
            secs: 30,
        },
        check: Check::SantaSays {
            within: Duration::from_secs(10),
        },
    },
    Rule {
        id: "mistletoe",
        name: "Under the mistletoe",
        description: "Every so often I'll hang **mistletoe** over two of you in the VC and ping \
                  you both in the grotto. You each have **30 seconds** to say something \
                  **genuinely nice** to the other, out loud. Sarcasm doesn't count.",
        from: day(6),
        until: None,
        punishment: Punishment {
            kind: Kind::Timeout,
            secs: 60,
        },
        check: Check::Mistletoe {
            within: Duration::from_secs(30),
        },
    },
    Rule {
        id: "merry-christmas-goodbye",
        name: "Merry Christmas, goodbye",
        description: "Every time you leave the VC, say **\"Merry Christmas\"** in the 30 seconds \
                  before you go.",
        from: day(7),
        until: None,
        punishment: Punishment {
            kind: Kind::Timeout,
            secs: 5 * 60,
        },
        check: Check::SayOnLeave {
            within: Duration::from_secs(30),
            last: 3,
            lookback: Duration::from_secs(5 * 60),
            what: "\"Merry Christmas\"",
        },
    },
    Rule {
        id: "hot-potato",
        name: "Hot potato",
        description: "Once a day, when at least 3 of you are in the VC, I'll secretly DM one of \
                  you the **hot potato** and a phrase. Get someone else in the VC to say it out \
                  loud and the potato's theirs, with a new phrase. Whoever's holding it when time \
                  runs out, **5 to 10 minutes** later, gets the **Shamed** role for a week, and \
                  every punishment they get while shamed lasts **half as long again**. Keep your \
                  DMs open.",
        from: day(8),
        until: None,
        punishment: Punishment {
            kind: Kind::Timeout,
            secs: 60,
        },
        check: Check::HotPotato {
            lasts: 5 * 60..10 * 60,
            shame_for: Duration::from_secs(7 * 24 * 60 * 60),
        },
    },
    Rule {
        id: "boxing-day",
        name: "Boxing day",
        description: "Every so often I'll put two of you in the **ring** and ping you both in the \
                  grotto. You each have **30 seconds** to say the **meanest thing you can** \
                  about the other, out loud. Whoever's less mean loses, and so does anyone who \
                  isn't mean at all. Roast them, don't be a bigot: slurs don't count.",
        from: day(9),
        until: None,
        punishment: Punishment {
            kind: Kind::Disconnect,
            secs: 0,
        },
        check: Check::BoxingDay {
            within: Duration::from_secs(30),
        },
    },
    Rule {
        id: "toast-to-santa",
        name: "Toast to Santa",
        description: "Every so often I'll call a **toast to Santa** in the VC. Everyone there has \
                  **15 seconds** to raise a toast out loud (e.g. \"Cheers, Santa!\"). Anyone who \
                  misses — and whoever's **last** to toast when at least two of you do — goes on \
                  the naughty list.",
        from: day(10),
        until: None,
        punishment: Punishment {
            kind: Kind::Mute,
            secs: 30,
        },
        check: Check::Toast {
            within: Duration::from_secs(15),
        },
    },
    Rule {
        id: "elfs-rhyme",
        name: "Elf's rhyme",
        description: "Every so often I'll pick one of you in the VC and drop a Christmas **word** \
                  in the grotto. You have **20 seconds** to come up with a **2-line Christmas \
                  rhyme** using that word, out loud.",
        from: day(11),
        until: None,
        punishment: Punishment {
            kind: Kind::Mute,
            secs: 60,
        },
        check: Check::ElfsRhyme {
            within: Duration::from_secs(20),
        },
    },
    Rule {
        id: "unmute-ho-ho-ho",
        name: "Ho ho ho",
        description: "Every time you unmute yourself in the VC, say **\"Ho ho ho\"** within 15 \
                  seconds.",
        from: day(12),
        until: None,
        punishment: Punishment {
            kind: Kind::Mute,
            secs: 30,
        },
        check: Check::SayOnUnmute {
            within: Duration::from_secs(15),
            what: "\"Ho ho ho\"",
        },
    },
    Rule {
        id: "dear-santa",
        name: "Dear Santa",
        description: "Once a week, before Sunday night, everyone must post a short **Christmas \
                  wish, poem or haiku** to Santa in the grotto.",
        from: day(13),
        until: None,
        punishment: Punishment {
            kind: Kind::Timeout,
            secs: 10 * 60,
        },
        check: Check::DearSanta,
    },
    Rule {
        id: "grinchs-tax",
        name: "The Grinch's tax",
        description: "Once a day I'll drop a **🎄** in the grotto. Everyone has **6 hours** to \
                  react to it with **🎄**.",
        from: day(14),
        until: None,
        punishment: Punishment {
            kind: Kind::Timeout,
            secs: 2 * 60,
        },
        check: Check::GrinchTax {
            within: Duration::from_secs(6 * 60 * 60),
        },
    },
    Rule {
        id: "finish-the-carol",
        name: "Finish the carol",
        description: "Every so often I'll speak the first line of a classic Christmas song in the \
                  VC (and drop it in the grotto). Everyone in the VC has **15 seconds** to sing \
                  or say the next line out loud.",
        from: day(15),
        until: None,
        punishment: Punishment {
            kind: Kind::Mute,
            secs: 30,
        },
        check: Check::FinishCarol {
            within: Duration::from_secs(15),
        },
    },
    Rule {
        id: "santas-sleigh-check",
        name: "Santa's sleigh check",
        description: "Every so often I'll pick one of you in the VC and drop a Christmas \
                  **category** in the grotto. You have **15 seconds** to name **3 things** that \
                  fit it, out loud.",
        from: day(16),
        until: None,
        punishment: Punishment {
            kind: Kind::Mute,
            secs: 30,
        },
        check: Check::NameThree {
            within: Duration::from_secs(15),
        },
    },
    Rule {
        id: "dead-air",
        name: "Dead air",
        description: "Every so often I'll call **dead air** in the VC. For the next **30 \
                  seconds**, the VC can't go silent for more than **3 seconds** — if it does, \
                  everyone there goes on the naughty list.",
        from: day(17),
        until: None,
        punishment: Punishment {
            kind: Kind::Timeout,
            secs: 30,
        },
        check: Check::DeadAir {
            duration: Duration::from_secs(30),
            max_silence: Duration::from_secs(3),
        },
    },
];
