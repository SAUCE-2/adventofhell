//! Punishments. A timeout, mute or deafen lasts a while and is enforced by the bot itself, the same
//! for everyone (Discord won't let a bot time out the owner or admins): a **timeout** deletes their
//! messages and reactions and server-mutes and deafens them in VC, a **mute** only server-mutes
//! and a **deafen** only server-deafens. A **disconnect** kicks them out of VC once.
//!
//! The ones that last are rows in the `penalties` table. [`sync`] is the only thing that changes
//! anyone's voice state or forgets a row: it makes their server mute and deafen match what's in
//! force, and runs when a penalty starts, every second for ended ones, and when they join VC.
//!
//! Some are **owed** instead (see [`collect_owed`]): rows in the `owed` table that start when
//! they're next in VC, so a punishment for leaving doesn't run out while they're gone.

use std::time::Duration;

use anyhow::Result;
use chrono::{DateTime, Utc};
use poise::serenity_prelude::{self as serenity, EditMember, GuildId, Message, Reaction, UserId};
use serde_json::json;

use crate::app::Data;
use crate::db::{PenaltyRow, fmt_time, parse_time};
use crate::stats::{self, Log, kind};

#[derive(Clone, Copy, Debug, PartialEq, Eq, poise::ChoiceParameter)]
pub enum Kind {
    Timeout,
    Mute,
    Deafen,
    Disconnect,
}

impl Kind {
    /// How it's stored in the database and the activity log.
    pub fn key(self) -> &'static str {
        match self {
            Kind::Timeout => "timeout",
            Kind::Mute => "mute",
            Kind::Deafen => "deafen",
            Kind::Disconnect => "disconnect",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        [Kind::Timeout, Kind::Mute, Kind::Deafen, Kind::Disconnect]
            .into_iter()
            .find(|k| k.key() == key)
    }

    /// What it does while in force: `(server mute, server deafen, delete their chat)`.
    fn effects(self) -> (bool, bool, bool) {
        match self {
            Kind::Timeout => (true, true, true),
            Kind::Mute => (true, false, false),
            Kind::Deafen => (false, true, false),
            Kind::Disconnect => (false, false, false),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Punishment {
    pub kind: Kind,
    /// How long it lasts; ignored for a disconnect.
    pub secs: u64,
}

impl std::fmt::Display for Punishment {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let what = match self.kind {
            Kind::Timeout => "timed out",
            Kind::Mute => "server-muted",
            Kind::Deafen => "server-deafened",
            Kind::Disconnect => return f.write_str("disconnected from VC"),
        };
        write!(f, "{what} for {}", fmt_secs(self.secs))
    }
}

/// `90` → `1m 30s`, `3600` → `1h`.
pub fn fmt_secs(secs: u64) -> String {
    let (h, m, s) = (secs / 3600, secs % 3600 / 60, secs % 60);
    let parts: Vec<String> = [(h, "h"), (m, "m"), (s, "s")]
        .into_iter()
        .filter(|(n, _)| *n > 0)
        .map(|(n, u)| format!("{n}{u}"))
        .collect();
    if parts.is_empty() {
        "0s".into()
    } else {
        parts.join(" ")
    }
}

/// `p`, half as long again if they're `shamed` (see [`crate::rules::hot_potato`]).
pub fn stretched(p: Punishment, shamed: bool) -> Punishment {
    if !shamed {
        return p;
    }
    Punishment {
        secs: p.secs * 3 / 2,
        ..p
    }
}

/// `p` as `user` gets it: [`stretched`] while they're shamed.
pub async fn against(data: &Data, guild_id: GuildId, user: UserId, p: Punishment) -> Punishment {
    let shamed = data.db.shamed(guild_id.get(), user.get(), Utc::now()).await;
    let shamed = shamed.unwrap_or_else(|e| {
        tracing::warn!(%guild_id, %user, "couldn't tell if they're shamed: {e:#}");
        false
    });
    stretched(p, shamed)
}

/// Punish `user`. `reason` goes in the activity log.
pub async fn punish(
    ctx: &serenity::Context,
    data: &Data,
    guild_id: GuildId,
    user: UserId,
    p: Punishment,
    reason: &str,
) -> Result<()> {
    let log = Log::new(
        kind::PUNISHED,
        json!({ "kind": p.kind.key(), "secs": p.secs, "reason": reason }),
    )
    .user(user);
    stats::record(data, guild_id, log).await;
    if p.kind == Kind::Disconnect {
        data.rules.kicked.insert((guild_id, user)); // so leaving isn't judged
        let kicked = guild_id.disconnect_member(ctx, user).await;
        if kicked.is_err() {
            data.rules.kicked.remove(&(guild_id, user));
        }
        kicked?;
        return Ok(());
    }
    let until = Utc::now() + Duration::from_secs(p.secs);
    data.db
        .start_penalty(guild_id.get(), user.get(), p.kind, until)
        .await?;
    sync(ctx, data, guild_id, user).await
}

/// `(server-muted, server-deafened)` if the user is in VC, from the cache.
fn voice_state(ctx: &serenity::Context, guild_id: GuildId, user: UserId) -> Option<(bool, bool)> {
    let g = ctx.cache.guild(guild_id)?;
    let vs = g.voice_states.get(&user)?;
    vs.channel_id?;
    Some((vs.mute, vs.deaf))
}

/// Whether `user` is in a voice channel, from the cache.
pub fn in_voice(ctx: &serenity::Context, guild_id: GuildId, user: UserId) -> bool {
    voice_state(ctx, guild_id, user).is_some()
}

/// Start everything `user` owes (see [`crate::db::Db::owe`]). Runs whenever they're in VC.
pub async fn collect_owed(
    ctx: &serenity::Context,
    data: &Data,
    guild_id: GuildId,
    user: UserId,
) -> Result<()> {
    for (p, reason) in data.db.take_owed(guild_id.get(), user.get()).await? {
        punish(ctx, data, guild_id, user, p, &reason).await?;
    }
    Ok(())
}

/// What to do to someone's voice state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VoiceStep {
    /// Leave it: nothing of ours to apply or undo, or it's already right.
    Leave,
    /// Set server mute and deafen to these.
    Set { mute: bool, deafen: bool },
    /// They're out of VC, where Discord can't change it: wait until they're back.
    Wait,
}

/// From what's in force (`want`), whether any row was applied before (`owed`), and their voice
/// state (`None` = not in VC).
pub fn voice_step(want: (bool, bool), owed: bool, now: Option<(bool, bool)>) -> VoiceStep {
    let ours = want != (false, false) || owed;
    match now {
        _ if !ours => VoiceStep::Leave,
        None => VoiceStep::Wait,
        Some(state) if state == want => VoiceStep::Leave,
        Some(_) => VoiceStep::Set {
            mute: want.0,
            deafen: want.1,
        },
    }
}

/// `(server mute, server deafen)` that the penalties in force at `now` add up to.
pub fn wanted_voice(rows: &[PenaltyRow], now: chrono::DateTime<Utc>) -> (bool, bool) {
    rows.iter()
        .filter(|r| r.active(now))
        .filter_map(|r| Kind::from_key(&r.kind))
        .map(Kind::effects)
        .fold((false, false), |(m, d), (rm, rd, _)| (m || rm, d || rd))
}

/// Make someone's server mute and deafen match the penalties in force, and forget ended ones that
/// are fully undone.
// shortcut: a moderator's own server mute is lifted with ours when ours ends; track whose mute it
// was if that ever matters.
pub async fn sync(
    ctx: &serenity::Context,
    data: &Data,
    guild_id: GuildId,
    user: UserId,
) -> Result<()> {
    let (g, u) = (guild_id.get(), user.get());
    let rows = data.db.penalties(g, u).await?;
    let now = Utc::now();
    let want = wanted_voice(&rows, now);
    let owed = rows.iter().any(|r| r.applied);
    match voice_step(want, owed, voice_state(ctx, guild_id, user)) {
        VoiceStep::Wait => return data.db.drop_ended(g, u).await,
        VoiceStep::Leave => {}
        VoiceStep::Set { mute, deafen } => {
            let edit = EditMember::new()
                .mute(mute)
                .deafen(deafen)
                .audit_log_reason("AdventOfHell: punishment");
            guild_id.edit_member(ctx, user, edit).await?;
        }
    }
    // In VC (or nothing to undo): every row is now as it should be.
    let kinds: Vec<&str> = rows.iter().map(|r| r.kind.as_str()).collect();
    data.db.set_applied(g, u, &kinds, false).await?;
    let in_force: Vec<&str> = rows
        .iter()
        .filter(|r| r.active(now))
        .map(|r| r.kind.as_str())
        .collect();
    if voice_state(ctx, guild_id, user).is_some() {
        data.db.set_applied(g, u, &in_force, true).await?;
    }
    data.db.drop_ended(g, u).await
}

/// Which of `(server mute, server deafen)` someone just lost (on in `old`, off in `new`) that the
/// penalties in force still want (`want`). Nobody can lift their own server mute or deafen without
/// moderator rights, so that's a moderator letting them off: a bypass.
pub fn lifted(want: (bool, bool), old: (bool, bool), new: (bool, bool)) -> (bool, bool) {
    (want.0 && old.0 && !new.0, want.1 && old.1 && !new.1)
}

/// A bypassed penalty's new end: what was left, twice over.
pub fn doubled(until: DateTime<Utc>, now: DateTime<Utc>) -> DateTime<Utc> {
    until + (until - now).max(chrono::Duration::zero())
}

/// Someone in VC went from `old` to `new` `(server mute, server deafen)`. If that lifted what a
/// penalty in force wants, double every such penalty's time left and post it in the naughty list.
/// [`sync`] puts the mute or deafen back.
pub async fn on_lift(
    ctx: &serenity::Context,
    data: &Data,
    guild_id: GuildId,
    user: UserId,
    old: (bool, bool),
    new: (bool, bool),
) -> Result<()> {
    let (g, u) = (guild_id.get(), user.get());
    let rows = data.db.penalties(g, u).await?;
    let now = Utc::now();
    let (mute, deafen) = lifted(wanted_voice(&rows, now), old, new);
    if !(mute || deafen) {
        return Ok(());
    }
    let mut until = serde_json::Map::new();
    let mut back = now;
    for r in rows.iter().filter(|r| r.active(now)) {
        let (Some(k), Some(end)) = (Kind::from_key(&r.kind), parse_time(&r.until)) else {
            continue;
        };
        let (m, d, _) = k.effects();
        if !(mute && m || deafen && d) {
            continue;
        }
        let end = doubled(end, now);
        data.db.start_penalty(g, u, k, end).await?;
        until.insert(k.key().into(), json!(fmt_time(end)));
        back = back.max(end);
    }
    let log = Log::new(
        kind::BYPASS,
        json!({ "mute": mute, "deafen": deafen, "until": until }),
    );
    stats::record(data, guild_id, log.user(user)).await;
    let what = match (mute, deafen) {
        (true, true) => "server mute and deafen were",
        (true, false) => "server mute was",
        _ => "server deafen was",
    };
    let post = format!(
        "🚨 <@{user}>'s {what} lifted mid-punishment, so it's doubled. Back <t:{}:R>.",
        back.timestamp()
    );
    crate::rules::post_naughty(ctx, data, guild_id, user, post).await
}

/// Undo every ended penalty. Runs every second.
pub async fn sweep(ctx: &serenity::Context, data: &Data) -> Result<()> {
    for (g, u) in data.db.ended_penalties(Utc::now()).await? {
        let (guild_id, user) = (GuildId::new(g as u64), UserId::new(u as u64));
        if let Err(e) = sync(ctx, data, guild_id, user).await {
            tracing::warn!(%guild_id, %user, "ending a penalty failed: {e:#}");
        }
    }
    Ok(())
}

/// End all of someone's penalties early and forget what they owe. Returns whether there was any.
pub async fn pardon(
    ctx: &serenity::Context,
    data: &Data,
    guild_id: GuildId,
    user: UserId,
    by: UserId,
) -> Result<bool> {
    let ended = data.db.end_penalties(guild_id.get(), user.get()).await?;
    let forgiven = data.db.forgive_owed(guild_id.get(), user.get()).await?;
    if !(ended || forgiven) {
        return Ok(false);
    }
    let log = Log::new(kind::PARDONED, json!({ "by": by.to_string() })).user(user);
    stats::record(data, guild_id, log).await;
    sync(ctx, data, guild_id, user).await?;
    Ok(true)
}

/// A timed-out user posted: delete it, with a short-lived notice. Returns whether they were
/// timed out.
pub async fn on_message(ctx: &serenity::Context, data: &Data, msg: &Message) -> Result<bool> {
    let Some(guild_id) = msg.guild_id else {
        return Ok(false);
    };
    let Some(until) = data
        .db
        .timed_out(guild_id.get(), msg.author.id.get())
        .await?
    else {
        return Ok(false);
    };
    msg.delete(ctx).await.ok();
    let log = Log::new(
        kind::TIMEOUT_MESSAGE,
        json!({ "message_id": msg.id, "content": msg.content, "until": until }),
    )
    .user(msg.author.id)
    .channel(msg.channel_id);
    stats::record(data, guild_id, log).await;
    let notice = format!(
        "⛔ <@{}> you're timed out. Back <t:{}:R>.",
        msg.author.id,
        until.timestamp()
    );
    if let Ok(notice) = msg.channel_id.say(ctx, notice).await {
        let ctx = ctx.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(10)).await;
            notice.delete(&ctx).await.ok();
        });
    }
    Ok(true)
}

/// A timed-out user reacted: take it back off. Returns whether it did.
pub async fn on_reaction(ctx: &serenity::Context, data: &Data, r: &Reaction) -> Result<bool> {
    let (Some(guild_id), Some(user)) = (r.guild_id, r.user_id) else {
        return Ok(false);
    };
    if data
        .db
        .timed_out(guild_id.get(), user.get())
        .await?
        .is_none()
    {
        return Ok(false);
    }
    r.delete(ctx).await.ok();
    let log = Log::new(
        kind::TIMEOUT_REACTION,
        json!({ "message_id": r.message_id, "emoji": r.emoji }),
    )
    .user(user)
    .channel(r.channel_id);
    stats::record(data, guild_id, log).await;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_round_trip() {
        for k in [Kind::Timeout, Kind::Mute, Kind::Deafen, Kind::Disconnect] {
            assert_eq!(Kind::from_key(k.key()), Some(k));
        }
        assert_eq!(Kind::from_key("kick"), None);
    }

    #[test]
    fn punishments_read_well() {
        let p = |kind, secs| Punishment { kind, secs }.to_string();
        assert_eq!(p(Kind::Timeout, 900), "timed out for 15m");
        assert_eq!(p(Kind::Mute, 10), "server-muted for 10s");
        assert_eq!(p(Kind::Deafen, 3690), "server-deafened for 1h 1m 30s");
        assert_eq!(p(Kind::Disconnect, 99), "disconnected from VC");
        assert_eq!(fmt_secs(0), "0s");
    }

    #[test]
    fn shame_makes_it_half_as_long_again() {
        let p = |kind, secs| Punishment { kind, secs };
        assert_eq!(stretched(p(Kind::Timeout, 60), true), p(Kind::Timeout, 90));
        assert_eq!(stretched(p(Kind::Mute, 30), true), p(Kind::Mute, 45));
        assert_eq!(stretched(p(Kind::Mute, 30), false), p(Kind::Mute, 30));
        assert_eq!(
            stretched(p(Kind::Disconnect, 0), true),
            p(Kind::Disconnect, 0)
        );
    }

    #[test]
    fn penalties_in_force_add_up() {
        let now = Utc::now();
        let row = |kind: &str, secs: i64| PenaltyRow {
            kind: kind.into(),
            until: crate::db::fmt_time(now + chrono::Duration::seconds(secs)),
            applied: false,
        };
        assert_eq!(wanted_voice(&[], now), (false, false));
        assert_eq!(wanted_voice(&[row("mute", 10)], now), (true, false));
        assert_eq!(wanted_voice(&[row("deafen", 10)], now), (false, true));
        assert_eq!(wanted_voice(&[row("timeout", 10)], now), (true, true));
        assert_eq!(
            wanted_voice(&[row("mute", 10), row("deafen", -1)], now),
            (true, false),
            "an ended one doesn't count"
        );
        assert_eq!(
            wanted_voice(&[row("mute", 10), row("deafen", 10)], now),
            (true, true)
        );
        assert_eq!(wanted_voice(&[row("kick", 10)], now), (false, false));
        assert_eq!(Kind::Disconnect.effects(), (false, false, false));
        assert_eq!(Kind::Timeout.effects(), (true, true, true));
    }

    #[test]
    fn lifting_a_wanted_mute_or_deafen_is_a_bypass() {
        let (none, mute, deaf, both) = ((false, false), (true, false), (false, true), (true, true));
        assert_eq!(lifted(both, both, mute), (false, true), "undeafened");
        assert_eq!(lifted(both, both, none), (true, true));
        assert_eq!(lifted(mute, both, mute), none, "the deafen wasn't ours");
        assert_eq!(
            lifted(none, mute, none),
            none,
            "ours ended: the bot lifting it"
        );
        assert_eq!(lifted(deaf, none, deaf), none, "the bot applying it");
        assert_eq!(lifted(mute, mute, mute), none, "no change");

        let now = Utc::now();
        let s = chrono::Duration::seconds;
        assert_eq!(doubled(now + s(60), now), now + s(120));
        assert_eq!(doubled(now - s(5), now), now - s(5), "already over");
    }

    #[test]
    fn voice_is_only_touched_for_our_penalties() {
        use VoiceStep::*;
        let (none, mute, both) = ((false, false), (true, false), (true, true));
        assert_eq!(voice_step(none, false, Some(both)), Leave, "a moderator's");
        assert_eq!(voice_step(mute, false, None), Wait, "applied on joining");
        assert_eq!(voice_step(mute, false, Some(mute)), Leave, "already right");
        assert_eq!(
            voice_step(both, false, Some(none)),
            Set {
                mute: true,
                deafen: true
            }
        );
        assert_eq!(
            voice_step(none, true, Some(both)),
            Set {
                mute: false,
                deafen: false
            },
            "ours ended"
        );
        assert_eq!(voice_step(none, true, None), Wait, "undone on joining");
        assert_eq!(
            voice_step(mute, true, Some(both)),
            Set {
                mute: true,
                deafen: false
            },
            "a deafen ended, a mute goes on"
        );
    }
}
