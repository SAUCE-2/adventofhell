//! Every rule, in the order they start. **To add one:** append a [`Rule`] with a new `id`, the day
//! it starts and its default punishment, and a [`Check`] saying how it's judged. If no `Check`
//! fits, add a variant to it in `mod.rs` and handle it there. Rules stack: once one starts, it
//! stays in force until its `until` day (inclusive), or to the end if that's `None`. A rule is
//! posted in the rules channel on its first day. Never change a rule's `id`: admins' chosen
//! punishments and the activity log refer to it.

use std::time::Duration;

use super::{Check, Rule, day};
use crate::punish::{Kind, Punishment};

pub const RULES: &[Rule] = &[Rule {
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
}];
