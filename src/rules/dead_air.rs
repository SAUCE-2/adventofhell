//! [`Check::DeadAir`]: the evil twin of Silent Night. When chosen for a periodic VC interruption,
//! the bot announces dead air, and for `duration` the VC cannot go silent for `max_silence` or
//! longer. Making sound means participants in `crowd` sending at least as much loud audio as
//! starts a speech segment, so a stray click doesn't reset the silence timer. Nobody needs Jev
//! for this.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result};
use poise::serenity_prelude::{self as serenity, ChannelId, GuildId, UserId};
use serde_json::json;

use super::karaoke::play;
use super::{Check, Rule, broken, spawn_round};
use crate::app::Data;
use crate::punish::fmt_secs;
use crate::stats::{self, Log, kind};
use crate::voice::segmenter::Limits;

/// "Ho ho ho! Dead air! Keep talking for thirty seconds, no silence!"
/// Spoken by `scripts/voices.sh`.
const ANNOUNCEMENT: &[u8] = include_bytes!("../../assets/dead-air.mp3");

/// How often the round polls loud-tick counts during the active window.
const POLL_INTERVAL: Duration = Duration::from_millis(250);

/// Start a Dead air round for `crowd` in `channel`, posting in `chat`.
pub(super) async fn start(
    ctx: &serenity::Context,
    data: &Data,
    guild_id: GuildId,
    channel: ChannelId,
    chat: ChannelId,
    crowd: Vec<UserId>,
    rule: &'static Rule,
) {
    let log = Log::new(kind::DEAD_AIR, json!({ "rule": rule.id, "crowd": crowd }));
    stats::record(data, guild_id, log.channel(channel)).await;
    let (c, d) = (ctx.clone(), data.clone());
    let round = async move { watch(&c, &d, guild_id, chat, &crowd, rule).await };
    spawn_round(data, guild_id, channel, rule, round);
}

fn prompt_post(duration: Duration, max_silence: Duration) -> String {
    let dur = fmt_secs(duration.as_secs());
    let gap = fmt_secs(max_silence.as_secs());
    format!(
        "🎙️ **Dead air!** Keep talking in the VC for {dur} — {gap} of silence and everyone's on \
         the naughty list."
    )
}

fn failure_reason(duration: Duration, max_silence: Duration) -> String {
    let dur = fmt_secs(duration.as_secs());
    let gap = fmt_secs(max_silence.as_secs());
    format!("let the VC go silent for {gap} during the {dur} dead air window.")
}

async fn watch(
    ctx: &serenity::Context,
    data: &Data,
    guild_id: GuildId,
    chat: ChannelId,
    crowd: &[UserId],
    rule: &Rule,
) -> Result<()> {
    let Check::DeadAir {
        duration,
        max_silence,
    } = rule.check
    else {
        return Ok(());
    };
    let call = songbird::get(ctx)
        .await
        .and_then(|m| m.get(guild_id))
        .context("not in voice")?;
    let post = serenity::CreateMessage::new().content(prompt_post(duration, max_silence));
    chat.send_message(ctx, post).await?;
    play(&call, ANNOUNCEMENT.into()).await?;

    let went_silent = poll_until_end(data, guild_id, crowd, duration, max_silence).await;
    settle(
        ctx,
        data,
        guild_id,
        crowd,
        rule,
        duration,
        max_silence,
        went_silent,
    )
    .await;
    Ok(())
}

async fn poll_until_end(
    data: &Data,
    guild_id: GuildId,
    crowd: &[UserId],
    duration: Duration,
    max_silence: Duration,
) -> bool {
    let mut tracker = SilenceWatch::new(
        data.monitor.loud_ticks(guild_id),
        Limits::default().min_loud,
        max_silence,
    );
    let started = Instant::now();
    let mut last = started;
    loop {
        let elapsed_total = started.elapsed();
        if elapsed_total >= duration {
            return false;
        }
        let step = POLL_INTERVAL.min(duration - elapsed_total);
        tokio::time::sleep(step).await;
        let now = Instant::now();
        let dt = now.saturating_duration_since(last);
        last = now;
        if tracker.observe(data.monitor.loud_ticks(guild_id), dt, crowd) {
            return true;
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn settle(
    ctx: &serenity::Context,
    data: &Data,
    guild_id: GuildId,
    crowd: &[UserId],
    rule: &Rule,
    duration: Duration,
    max_silence: Duration,
    went_silent: bool,
) {
    if !went_silent {
        for &user in crowd {
            let log = Log::new(kind::RULE_KEPT, json!({ "rule": rule.id }));
            stats::record(data, guild_id, log.user(user)).await;
        }
        return;
    }
    let why = failure_reason(duration, max_silence);
    for &user in crowd {
        if let Err(e) = broken(ctx, data, guild_id, user, rule, &why).await {
            tracing::warn!(%guild_id, %user, "punishing failed: {e:#}");
        }
    }
}

/// Pure silence tracker fed successive `loud_ticks` snapshots from the voice monitor.
///
/// A short stray click doesn't reset the silence timer: loud audio from participants in `crowd`
/// must accumulate to at least `min_loud` ticks in an unbroken burst before the silence streak
/// resets.
struct SilenceWatch {
    prev: HashMap<UserId, u32>,
    min_loud: u32,
    max_silence: Duration,
    silent_for: Duration,
    burst: u32,
}

impl SilenceWatch {
    fn new(initial: HashMap<UserId, u32>, min_loud: u32, max_silence: Duration) -> Self {
        Self {
            prev: initial,
            min_loud,
            max_silence,
            silent_for: Duration::ZERO,
            burst: 0,
        }
    }

    /// Record a new `loud_ticks` snapshot after `elapsed` time. Returns `true` once the silence
    /// streak reaches `max_silence`.
    fn observe(
        &mut self,
        current: HashMap<UserId, u32>,
        elapsed: Duration,
        crowd: &[UserId],
    ) -> bool {
        let delta = crowd_loud_delta(&self.prev, &current, crowd);
        self.prev = current;
        if delta > 0 {
            self.burst = self.burst.saturating_add(delta);
            if self.burst >= self.min_loud {
                self.silent_for = Duration::ZERO;
                self.burst = 0;
                return false;
            }
        } else {
            self.burst = 0;
        }
        self.silent_for += elapsed;
        self.silent_for >= self.max_silence
    }
}

fn crowd_loud_delta(
    before: &HashMap<UserId, u32>,
    after: &HashMap<UserId, u32>,
    crowd: &[UserId],
) -> u32 {
    crowd
        .iter()
        .map(|u| {
            let b = before.get(u).copied().unwrap_or(0);
            let a = after.get(u).copied().unwrap_or(0);
            a.saturating_sub(b)
        })
        .fold(0u32, u32::saturating_add)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn continuous_speech_prevents_dead_air() {
        let holly = UserId::new(1);
        let crowd = [holly];
        let min = Limits::default().min_loud;
        let mut w = SilenceWatch::new(HashMap::new(), min, Duration::from_secs(3));

        let mut ticks = 0;
        for _ in 0..20 {
            ticks += min;
            let snap = HashMap::from([(holly, ticks)]);
            assert!(!w.observe(snap, Duration::from_millis(500), &crowd));
        }
    }

    #[test]
    fn silence_for_max_silence_triggers_dead_air() {
        let holly = UserId::new(1);
        let crowd = [holly];
        let mut w = SilenceWatch::new(HashMap::from([(holly, 5)]), 10, Duration::from_secs(3));

        for _ in 0..5 {
            assert!(!w.observe(
                HashMap::from([(holly, 5)]),
                Duration::from_millis(500),
                &crowd
            ));
        }
        assert!(w.observe(
            HashMap::from([(holly, 5)]),
            Duration::from_millis(500),
            &crowd
        ));
    }

    #[test]
    fn speech_straddling_two_polls_resets_silence() {
        let (holly, tinsel) = (UserId::new(1), UserId::new(2));
        let crowd = [holly, tinsel];
        let mut w = SilenceWatch::new(HashMap::new(), 10, Duration::from_secs(3));

        // 2.5s of silence first.
        assert!(!w.observe(HashMap::new(), Duration::from_millis(2500), &crowd));
        // 6 loud ticks from Holly, then 4 from Tinsel on the next poll = 10 ticks -> reset!
        assert!(!w.observe(
            HashMap::from([(holly, 6)]),
            Duration::from_millis(250),
            &crowd
        ));
        assert!(!w.observe(
            HashMap::from([(holly, 6), (tinsel, 4)]),
            Duration::from_millis(250),
            &crowd
        ));
        // Another 2.5s of silence should still be safe because the timer reset.
        assert!(!w.observe(
            HashMap::from([(holly, 6), (tinsel, 4)]),
            Duration::from_millis(2500),
            &crowd
        ));
    }

    #[test]
    fn stray_clicks_do_not_reset_silence() {
        let holly = UserId::new(1);
        let crowd = [holly];
        let mut w = SilenceWatch::new(HashMap::new(), 10, Duration::from_secs(3));

        // Alternating 2-tick click and quiet polls never reach min_loud (10).
        let mut ticks = 0;
        let mut triggered = false;
        for i in 0..6 {
            if i % 2 == 0 {
                ticks += 2;
            }
            triggered = w.observe(
                HashMap::from([(holly, ticks)]),
                Duration::from_millis(500),
                &crowd,
            );
        }
        assert!(triggered, "isolated clicks must not keep the air alive");
    }

    #[test]
    fn non_crowd_speakers_and_reconnects_are_handled() {
        let (holly, outsider) = (UserId::new(1), UserId::new(99));
        let crowd = [holly];
        let mut w = SilenceWatch::new(HashMap::from([(holly, 50)]), 10, Duration::from_secs(2));

        // Outsider talking doesn't count; reconnect drops Holly's counter to 0 safely.
        assert!(!w.observe(
            HashMap::from([(holly, 0), (outsider, 100)]),
            Duration::from_secs(1),
            &crowd
        ));
        assert!(w.observe(
            HashMap::from([(holly, 0), (outsider, 200)]),
            Duration::from_secs(1),
            &crowd
        ));
    }

    #[test]
    fn prompt_and_reason_name_duration_and_gap() {
        let post = prompt_post(Duration::from_secs(30), Duration::from_secs(3));
        assert!(post.contains("30s"), "{post}");
        assert!(post.contains("3s"), "{post}");
        let why = failure_reason(Duration::from_secs(30), Duration::from_secs(3));
        assert!(why.contains("30s"), "{why}");
        assert!(why.contains("3s"), "{why}");
    }

    #[tokio::test]
    async fn announcement_mp3_decodes() {
        use songbird::input::Input;
        use songbird::input::codecs::{get_codec_registry, get_probe};

        let input = Input::from(ANNOUNCEMENT)
            .make_playable_async(get_codec_registry(), get_probe())
            .await
            .expect("the announcement decodes");
        assert!(input.is_playable());
    }
}
