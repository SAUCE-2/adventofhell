//! [`Check::SilenceOnBells`]: every [`GAP_MINS`] minutes or so while participants are in the
//! monitored VC, the bot rings sleigh bells, and every participant there has to make no sound until
//! the silence is over. Making a sound means sending at least as much loud audio as starts a speech
//! segment, so a click doesn't count but a cough or a word does. Nobody needs Jev for this.

use std::collections::HashMap;
use std::ops::Range;

use anyhow::{Context as _, Result};
use poise::serenity_prelude::{self as serenity, GuildId, UserId};
use serde_json::json;
use songbird::input::File;

use super::karaoke::play;
use super::{Check, Rule, broken, due_crowd, in_force, spawn_round};
use crate::app::Data;
use crate::stats::{self, Log, kind};
use crate::voice::segmenter::Limits;

/// Minutes between one ring and the next, picked at random so nobody can see it coming.
const GAP_MINS: Range<u64> = 15..61;

/// Ring the bells in each guild once it's time and participants are in the VC. Runs every 30
/// seconds.
pub async fn tick(ctx: &serenity::Context, data: &Data) -> Result<()> {
    let Some(rule) =
        in_force(data.today()).find(|r| matches!(r.check, Check::SilenceOnBells { .. }))
    else {
        return Ok(());
    };
    for g in data.db.guilds().await? {
        let guild_id = GuildId::new(g as u64);
        if let Err(e) = maybe_ring(ctx, data, guild_id, rule).await {
            tracing::warn!(%guild_id, "sleigh bells failed: {e:#}");
        }
    }
    Ok(())
}

async fn maybe_ring(
    ctx: &serenity::Context,
    data: &Data,
    guild_id: GuildId,
    rule: &'static Rule,
) -> Result<()> {
    let Some((channel, crowd)) = due_crowd(ctx, data, guild_id, rule, GAP_MINS).await? else {
        return Ok(());
    };
    let log = Log::new(kind::BELLS, json!({ "rule": rule.id, "crowd": crowd }));
    stats::record(data, guild_id, log.channel(channel)).await;
    let (c, d) = (ctx.clone(), data.clone());
    let round = async move { ring(&c, &d, guild_id, &crowd, rule).await };
    spawn_round(data, guild_id, channel, rule, round);
    Ok(())
}

/// Ring, wait out the grace and the silence, and punish whoever in `crowd` made a sound in the
/// silence, even if they've left since (a timeout catches up with them when they're back).
async fn ring(
    ctx: &serenity::Context,
    data: &Data,
    guild_id: GuildId,
    crowd: &[UserId],
    rule: &Rule,
) -> Result<()> {
    let Check::SilenceOnBells { grace, quiet_for } = rule.check else {
        return Ok(());
    };
    let call = songbird::get(ctx)
        .await
        .and_then(|m| m.get(guild_id))
        .context("not in voice")?;
    let sound = rule.sound(&data.cfg.sounds_dir);
    anyhow::ensure!(sound.is_file(), "no sleigh bells at {}", sound.display());
    play(&call, File::new(sound).into()).await?;
    tokio::time::sleep(grace).await;
    let before = data.monitor.loud_ticks(guild_id);
    tokio::time::sleep(quiet_for).await;
    let after = data.monitor.loud_ticks(guild_id);
    let secs = quiet_for.as_secs();
    for &user in crowd {
        if !made_a_sound(&before, &after, user) {
            let log = Log::new(kind::RULE_KEPT, json!({ "rule": rule.id }));
            stats::record(data, guild_id, log.user(user)).await;
            continue;
        }
        let why = format!("made a sound during the {secs}s of silence after the sleigh bells.");
        if let Err(e) = broken(ctx, data, guild_id, user, rule, &why).await {
            tracing::warn!(%guild_id, %user, "punishing failed: {e:#}");
        }
    }
    Ok(())
}

/// Whether `user` sent at least a speech segment's worth of loud audio between the two counts.
fn made_a_sound(before: &HashMap<UserId, u32>, after: &HashMap<UserId, u32>, user: UserId) -> bool {
    let count = |m: &HashMap<UserId, u32>| m.get(&user).copied().unwrap_or(0);
    // A reconnect resets the counts, so a drop means nothing's known from before.
    count(after).saturating_sub(count(before)) >= Limits::default().min_loud
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sound_is_a_segments_worth_of_loud_audio() {
        let (holly, tinsel, dasher) = (UserId::new(1), UserId::new(2), UserId::new(3));
        let min = Limits::default().min_loud;
        let before = HashMap::from([(holly, 5), (tinsel, 5)]);
        let after = HashMap::from([(holly, 5 + min), (tinsel, 5 + min - 1), (dasher, min)]);
        assert!(made_a_sound(&before, &after, holly));
        assert!(!made_a_sound(&before, &after, tinsel), "a click");
        assert!(
            made_a_sound(&before, &after, dasher),
            "first sound since joining"
        );
        assert!(
            !made_a_sound(&after, &before, holly),
            "counts reset by a reconnect"
        );
        assert!(
            !made_a_sound(&before, &before, UserId::new(4)),
            "never heard"
        );
    }
}
