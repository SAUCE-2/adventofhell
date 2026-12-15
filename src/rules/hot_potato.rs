//! [`Check::HotPotato`]: once a day, when karaoke would start (see [`karaoke::due_today`]), the
//! bot secretly hands one participant in the monitored VC the hot potato: it DMs them a phrase.
//! The moment someone else in the VC says it out loud, the potato is theirs, with a new phrase.
//! Whoever holds it when time's up gets the rule's punishment and the shame role, which makes
//! every punishment they get half as long again (see [`crate::punish::against`]) until it ends.
//! The `shamed` table says who's shamed; the role only shows it.

use std::ops::Range;
use std::time::Duration;

use anyhow::{Context as _, Result};
use chrono::Utc;
use poise::serenity_prelude::{self as serenity, ChannelId, GuildId, RoleId, UserId};
use serde_json::json;

use super::karaoke::{due_today, random, started_today};
use super::{Check, Rule, broken, each_guild, judged_today};
use crate::app::Data;
use crate::stats::{self, Log, kind};

/// What the holder has to get someone else to say: short, everyday phrases without contractions
/// so STT matches them reliably and they're easy to steer someone into saying.
const PHRASES: &[&str] = &[
    "no way",
    "shut up",
    "oh no",
    "fair enough",
    "of course",
    "my bad",
    "no worries",
    "excuse me",
    "hang on",
    "hold on",
    "come on",
    "go ahead",
    "calm down",
    "wake up",
    "too late",
    "right now",
    "by the way",
    "there you go",
    "what happened",
    "how much",
    "how long",
    "why not",
    "which one",
    "no idea",
    "not sure",
    "not really",
    "not bad",
    "very nice",
    "pretty good",
    "good job",
    "well done",
    "good luck",
    "good idea",
    "have fun",
    "for real",
    "wait what",
    "what the hell",
    "are you sure",
    "I love you",
    "I hate you",
    "I forgot",
    "I promise",
    "I agree",
    "help me",
    "show me",
    "see you later",
    "be right back",
    "let me know",
    "have a look",
    "next time",
];

/// The hot potato in play in a guild.
#[derive(Clone, Copy, Debug)]
pub struct Potato {
    holder: UserId,
    /// What someone else has to say to take it.
    phrase: &'static str,
    /// The monitored VC, logged on passes.
    channel: ChannelId,
    /// Where passes and closed-DM fallbacks are posted (the grotto, or the VC's chat if unset).
    chat: ChannelId,
    rule: &'static Rule,
}

/// Hand out today's potato in each guild once it's time and enough participants are in the VC.
/// Runs every 30 seconds.
pub async fn tick(ctx: &serenity::Context, data: &Data) -> Result<()> {
    let Some(rule) = judged_today(data, |c| matches!(c, Check::HotPotato { .. })) else {
        return Ok(());
    };
    each_guild(data, "hot potato", |g| maybe_start(ctx, data, g, rule)).await
}

async fn maybe_start(
    ctx: &serenity::Context,
    data: &Data,
    guild_id: GuildId,
    rule: &'static Rule,
) -> Result<()> {
    let Check::HotPotato { ref lasts, .. } = rule.check else {
        return Ok(());
    };
    let Some((channel, crowd)) = due_today(ctx, data, guild_id, rule, kind::HOT_POTATO).await?
    else {
        return Ok(());
    };
    let holder = crowd[random() as usize % crowd.len()];
    let log = Log::new(kind::HOT_POTATO, json!({ "rule": rule.id, "crowd": crowd }));
    started_today(data, guild_id, rule, log.user(holder).channel(channel)).await?;
    data.rules.playing.remove(&guild_id); // it runs for minutes, alongside everything else
    let chat = data
        .db
        .guild(guild_id.get())
        .await?
        .grotto_channel_id
        .map(|c| ChannelId::new(c as u64))
        .unwrap_or(channel);
    let potato = Potato {
        holder,
        phrase: pick_phrase(None, random()),
        channel,
        chat,
        rule,
    };
    // shortcut: kept in memory only, so a restart mid-round drops it and nobody loses today.
    data.rules.potatoes.insert(guild_id, potato);
    let lasts = Duration::from_secs(within(lasts, random()));
    let (ctx, data) = (ctx.clone(), data.clone());
    tokio::spawn(async move {
        if let Err(e) = round(&ctx, &data, guild_id, potato, lasts).await {
            data.rules.potatoes.remove(&guild_id);
            tracing::warn!(%guild_id, "hot potato round failed: {e:#}");
            let log = Log::new(
                kind::RULE_CHECK_FAILED,
                json!({ "rule": rule.id, "error": format!("{e:#}") }),
            );
            stats::record(&data, guild_id, log.channel(channel)).await;
        }
    });
    Ok(())
}

/// One of `secs`, chosen by `r`.
fn within(secs: &Range<u64>, r: u64) -> u64 {
    secs.start + r % (secs.end - secs.start)
}

/// A phrase chosen by `r`, never the one just used (`not`).
fn pick_phrase(not: Option<&str>, r: u64) -> &'static str {
    let left: Vec<_> = PHRASES.iter().filter(|p| Some(**p) != not).collect();
    left[r as usize % left.len()]
}

/// Say a potato's out, hand it over, wait `lasts`, and punish and shame whoever has it then.
async fn round(
    ctx: &serenity::Context,
    data: &Data,
    guild_id: GuildId,
    potato: Potato,
    lasts: Duration,
) -> Result<()> {
    let Check::HotPotato { shame_for, .. } = potato.rule.check else {
        return Ok(());
    };
    let start = "🥔 Someone in here has just been handed the **hot potato**. Watch what you say.";
    potato.chat.say(ctx, start).await?;
    hand_over(ctx, potato).await;
    tokio::time::sleep(lasts).await;
    let Some((_, potato)) = data.rules.potatoes.remove(&guild_id) else {
        return Ok(());
    };
    if let Err(e) = shame(ctx, data, guild_id, potato.holder, shame_for).await {
        tracing::warn!(%guild_id, user = %potato.holder, "shaming failed: {e:#}");
    }
    let why = "was left holding the hot potato, so they're shamed for a week.";
    broken(ctx, data, guild_id, potato.holder, potato.rule, why).await
}

/// DM the holder their phrase, or say in `chat` that they're stuck with it if they can't be DMed.
async fn hand_over(ctx: &serenity::Context, potato: Potato) {
    let Potato {
        holder,
        phrase,
        chat,
        ..
    } = potato;
    let dm = format!(
        "🥔 You've got the **hot potato**! Get someone else in the VC to say **\"{phrase}\"** out \
         loud and it's theirs. Don't let them know."
    );
    let msg = serenity::CreateMessage::new().content(dm);
    if holder.direct_message(ctx, msg).await.is_ok() {
        return;
    }
    let stuck = serenity::CreateMessage::new()
        .content(format!(
            "🥔 <@{holder}> has the hot potato, but their DMs are closed, so they're stuck with it."
        ))
        .allowed_mentions(serenity::CreateAllowedMentions::new().users([holder]));
    if let Err(e) = chat.send_message(ctx, stuck).await {
        tracing::warn!(%holder, "couldn't tell them about the hot potato: {e}");
    }
}

/// `user` was heard saying `text` in the monitored VC: if it's the phrase and they don't hold the
/// potato, it's theirs.
pub async fn on_heard(
    ctx: &serenity::Context,
    data: &Data,
    guild_id: GuildId,
    user: UserId,
    text: &str,
) -> Result<()> {
    let Some(was) = data.rules.potatoes.get(&guild_id).map(|p| *p) else {
        return Ok(());
    };
    let Some(now) = passed(was, user, text, random()) else {
        return Ok(());
    };
    {
        let Some(mut p) = data.rules.potatoes.get_mut(&guild_id) else {
            return Ok(()); // time ran out just now
        };
        if (p.holder, p.phrase) != (was.holder, was.phrase) {
            return Ok(()); // someone else took it just now
        }
        *p = now;
    }
    let log = Log::new(
        kind::HOT_POTATO_PASSED,
        json!({ "rule": was.rule.id, "from": was.holder, "said": text }),
    );
    stats::record(data, guild_id, log.user(user).channel(was.channel)).await;
    was.chat
        .say(ctx, "🥔 The hot potato's been passed!")
        .await?;
    hand_over(ctx, now).await;
    Ok(())
}

/// The potato once `user` has said `text`: theirs, with a new phrase chosen by `r`, if that was
/// the phrase and they didn't already hold it.
fn passed(potato: Potato, user: UserId, text: &str, r: u64) -> Option<Potato> {
    (user != potato.holder && says(text, potato.phrase)).then(|| Potato {
        holder: user,
        phrase: pick_phrase(Some(potato.phrase), r),
        ..potato
    })
}

/// Did `text` say `phrase`, as whole words, ignoring case and punctuation?
fn says(text: &str, phrase: &str) -> bool {
    format!(" {} ", words(text)).contains(&format!(" {} ", words(phrase)))
}

/// `s` in lower case without punctuation, its words separated by single spaces.
fn words(s: &str) -> String {
    let kept: String = s
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric() || c.is_whitespace())
        .collect();
    kept.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Give `user` the shame role for `how_long`.
async fn shame(
    ctx: &serenity::Context,
    data: &Data,
    guild_id: GuildId,
    user: UserId,
    how_long: Duration,
) -> Result<()> {
    let until = Utc::now() + how_long;
    data.db.shame(guild_id.get(), user.get(), until).await?;
    let role = data.db.guild(guild_id.get()).await?.shame_role_id;
    let role = RoleId::new(role.context("no shame role; `/hell setup` makes one")? as u64);
    ctx.http
        .add_member_role(guild_id, user, role, Some("AdventOfHell: hot potato"))
        .await?;
    Ok(())
}

/// Take the shame role off everyone whose shame has ended. Runs every minute.
pub async fn unshame(ctx: &serenity::Context, data: &Data) -> Result<()> {
    for (g, u) in data.db.ended_shames(Utc::now()).await? {
        let (guild_id, user) = (GuildId::new(g as u64), UserId::new(u as u64));
        if let Err(e) = unshame_one(ctx, data, guild_id, user).await {
            tracing::warn!(%guild_id, %user, "ending their shame failed: {e:#}");
        }
    }
    Ok(())
}

async fn unshame_one(
    ctx: &serenity::Context,
    data: &Data,
    guild_id: GuildId,
    user: UserId,
) -> Result<()> {
    let role = data.db.guild(guild_id.get()).await?.shame_role_id;
    // Someone who left the server has no role to take off.
    if let (Some(role), Ok(_)) = (role, guild_id.member(ctx, user).await) {
        let role = RoleId::new(role as u64);
        ctx.http
            .remove_member_role(guild_id, user, role, Some("AdventOfHell: shame over"))
            .await?;
    }
    data.db.unshame(guild_id.get(), user.get()).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_phrase_counts_however_it_is_written() {
        assert!(says("Oh, pass the SALT!", "pass the salt"));
        assert!(says("whats the password", "what's the password"));
        assert!(says("I'm  so hungry.", "I'm so hungry"));
        assert!(!says("pass the salty fries", "pass the salt"));
        assert!(!says("bypass the salt", "pass the salt"));
        assert!(!says("pass salt", "pass the salt"));
    }

    #[test]
    fn saying_the_phrase_takes_the_potato() {
        let potato = Potato {
            holder: UserId::new(1),
            phrase: "pass the salt",
            channel: ChannelId::new(9),
            chat: ChannelId::new(10),
            rule: super::super::find("hot-potato").unwrap(),
        };
        let took = passed(potato, UserId::new(2), "Could you pass the salt?", 0).unwrap();
        assert_eq!(took.holder, UserId::new(2));
        assert_ne!(took.phrase, "pass the salt", "with a new phrase");
        assert_eq!(took.channel, potato.channel);
        assert!(
            passed(potato, UserId::new(1), "pass the salt", 0).is_none(),
            "the holder"
        );
        assert!(passed(potato, UserId::new(2), "pass the pepper", 0).is_none());
    }

    #[test]
    fn a_new_phrase_is_never_the_last_one() {
        for r in 0..PHRASES.len() as u64 * 2 {
            assert_ne!(pick_phrase(Some(PHRASES[0]), r), PHRASES[0]);
        }
        let all: std::collections::HashSet<_> = (0..PHRASES.len() as u64)
            .map(|r| pick_phrase(None, r))
            .collect();
        assert_eq!(all.len(), PHRASES.len(), "every phrase comes up");
    }

    #[test]
    fn phrases_are_unique_and_can_be_said() {
        let unique: std::collections::HashSet<_> = PHRASES.iter().map(|p| words(p)).collect();
        assert_eq!(unique.len(), PHRASES.len());
        for &p in PHRASES {
            let n = words(p).split_whitespace().count();
            assert!((2..=3).contains(&n), "{p} should be 2-3 words");
            assert!(!p.contains('\''), "{p} shouldn't use contractions");
        }
    }

    #[test]
    fn the_length_lands_in_range() {
        let secs = 300..600;
        assert_eq!(within(&secs, 0), 300);
        assert_eq!(within(&secs, 299), 599);
        assert_eq!(within(&secs, 300), 300);
        assert!((0..50).all(|_| secs.contains(&within(&secs, random()))));
    }
}
