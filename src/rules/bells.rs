//! [`Check::SilenceOnBells`]: every [`GAP_MINS`] minutes or so while participants are in the
//! monitored VC, the bot rings sleigh bells, and every participant there has to make no sound until
//! the silence is over. Making a sound means sending at least as much loud audio as starts a speech
//! segment, so a click doesn't count but a cough or a word does. Nobody needs Jev for this.

use std::collections::HashMap;
use std::ops::Range;
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result};
use poise::serenity_prelude::{self as serenity, ChannelId, GuildId, UserId};
use serde_json::json;

use super::karaoke::{free_crowd, play, random};
use super::{Check, Rule, broken, in_channel, in_force};
use crate::app::Data;
use crate::stats::{self, Log, kind};
use crate::voice::segmenter::Limits;

/// Minutes between one ring and the next, picked at random so nobody can see it coming.
const GAP_MINS: Range<u64> = 15..45;

/// The jingle, synthesised by `scripts/sleigh-bells.py`.
const BELLS: &[u8] = include_bytes!("../../assets/sleigh-bells.mp3");

/// Ring the bells in each guild once it's time and participants are in the VC. Runs every 30
/// seconds.
pub async fn tick(ctx: &serenity::Context, data: &Data) -> Result<()> {
    let Some((rule, quiet_for)) = in_force(data.today()).find_map(|r| match r.check {
        Check::SilenceOnBells { quiet_for } => Some((r, quiet_for)),
        _ => None,
    }) else {
        return Ok(());
    };
    for g in data.db.guilds().await? {
        let guild_id = GuildId::new(g as u64);
        if let Err(e) = maybe_ring(ctx, data, guild_id, rule, quiet_for).await {
            tracing::warn!(%guild_id, "sleigh bells failed: {e:#}");
        }
    }
    Ok(())
}

fn next_ring() -> Instant {
    let mins = GAP_MINS.start + random() % (GAP_MINS.end - GAP_MINS.start);
    Instant::now() + Duration::from_secs(mins * 60)
}

async fn maybe_ring(
    ctx: &serenity::Context,
    data: &Data,
    guild_id: GuildId,
    rule: &'static Rule,
    quiet_for: Duration,
) -> Result<()> {
    let config = data.db.guild(guild_id.get()).await?;
    let Some(channel) = config.voice_channel_id.map(|c| ChannelId::new(c as u64)) else {
        return Ok(());
    };
    let due = *data.rules.bells.entry(guild_id).or_insert_with(next_ring);
    if Instant::now() < due || data.monitor.hearing_in(guild_id) != Some(channel) {
        return Ok(()); // not yet, or can't hear anyone break it
    }
    let crowd = free_crowd(ctx, data, guild_id, channel, config.participant_role_id).await?;
    if crowd.is_empty() || !data.rules.playing.insert(guild_id) {
        return Ok(()); // rings once someone's there and karaoke's over
    }
    data.rules.bells.insert(guild_id, next_ring());
    let log = Log::new(kind::BELLS, json!({ "rule": rule.id, "crowd": crowd }));
    stats::record(data, guild_id, log.channel(channel)).await;
    let (ctx, data) = (ctx.clone(), data.clone());
    tokio::spawn(async move {
        let result = ring(&ctx, &data, guild_id, channel, &crowd, rule, quiet_for).await;
        data.rules.playing.remove(&guild_id);
        if let Err(e) = result {
            tracing::warn!(%guild_id, "sleigh bells failed: {e:#}");
            let log = Log::new(
                kind::RULE_CHECK_FAILED,
                json!({ "rule": rule.id, "error": format!("{e:#}") }),
            );
            stats::record(&data, guild_id, log.channel(channel)).await;
        }
    });
    Ok(())
}

/// Ring, wait out the silence and punish whoever in `crowd` made a sound.
async fn ring(
    ctx: &serenity::Context,
    data: &Data,
    guild_id: GuildId,
    channel: ChannelId,
    crowd: &[UserId],
    rule: &Rule,
    quiet_for: Duration,
) -> Result<()> {
    let call = songbird::get(ctx)
        .await
        .and_then(|m| m.get(guild_id))
        .context("not in voice")?;
    play(&call, BELLS.into()).await?;
    let before = data.monitor.loud_ticks(guild_id);
    tokio::time::sleep(quiet_for).await;
    let after = data.monitor.loud_ticks(guild_id);
    let secs = quiet_for.as_secs();
    for &user in crowd {
        if in_channel(ctx, guild_id, user) != Some(channel) {
            continue; // left: nothing to judge
        }
        if !made_a_sound(&before, &after, user) {
            let log = Log::new(kind::RULE_KEPT, json!({ "rule": rule.id }));
            stats::record(data, guild_id, log.user(user)).await;
            continue;
        }
        let why = format!("made a sound within {secs}s of the sleigh bells.");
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

    #[test]
    fn rings_again_within_the_gap() {
        for _ in 0..50 {
            let wait = next_ring() - Instant::now();
            assert!(wait <= Duration::from_secs(GAP_MINS.end * 60));
            assert!(wait >= Duration::from_secs(GAP_MINS.start * 60 - 1));
        }
    }

    #[tokio::test]
    async fn songbird_can_decode_the_bells() {
        use songbird::input::Input;
        use songbird::input::codecs::{get_codec_registry, get_probe};
        let input = Input::from(BELLS)
            .make_playable_async(get_codec_registry(), get_probe())
            .await
            .expect("the bells decode");
        assert!(input.is_playable());
    }
}
