//! Activity log: a raw record of everything participants do, so Wrapped and the awards can be
//! worked out from it afterwards, without deciding up front what to measure.
//!
//! - [`capture`] logs Discord events as they arrive (messages, edits, deletes, reactions, voice,
//!   presence, members, typing, commands, threads), with the full Discord payload as JSON.
//! - The bot logs its own events (transcripts, rule checks, punishments, pardons, the voice
//!   monitor) with [`record`].
//!
//! Export it by copying the SQLite database (`activity_log` table).

pub mod capture;
pub mod sessions;

use anyhow::Result;
use chrono::NaiveDate;
use poise::serenity_prelude::{ChannelId, GuildId, UserId};
use serde::Serialize;
use serde_json::Value;

use crate::app::Data;
use crate::db::{self, Db};

/// Kinds the bot logs itself. Discord events use the names in [`capture`].
pub mod kind {
    /// Whisper transcribed a participant in the monitored VC:
    /// `{text, raw, audio_ms, transcribe_ms}`.
    pub const HEARD: &str = "heard";
    /// Someone kept a rule when it was checked: `{rule, score, heard}`.
    pub const RULE_KEPT: &str = "rule_kept";
    /// Someone broke a rule: `{rule, why, punishment, secs, punish_error}`.
    pub const RULE_BROKEN: &str = "rule_broken";
    /// A rule couldn't be checked (Jev failed): `{rule, error}`.
    pub const RULE_CHECK_FAILED: &str = "rule_check_failed";
    /// A rule was posted in the rules channel (server-wide): `{rule}`.
    pub const RULE_ANNOUNCED: &str = "rule_announced";
    /// Someone was punished: `{kind, secs, reason}` (`reason`: the rule's id, or what they did).
    pub const PUNISHED: &str = "punished";
    /// A timed-out user's message was deleted: `{message_id, content, until}`.
    pub const TIMEOUT_MESSAGE: &str = "timeout_message";
    /// A timed-out user's reaction was removed: `{message_id, emoji}`.
    pub const TIMEOUT_REACTION: &str = "timeout_reaction";
    /// An admin ended someone's punishments early: `{by}`.
    pub const PARDONED: &str = "pardoned";
    /// Time spent in VC, logged on leaving: `{secs}`.
    pub const VC_SESSION: &str = "vc_session";
    /// The bot joined the monitored voice channel (server-wide): `{}`.
    pub const MONITOR_JOINED: &str = "monitor_joined";
    /// The bot left voice: nobody else was in the monitored channel, or it was unset
    /// (server-wide): `{}`.
    pub const MONITOR_LEFT: &str = "monitor_left";
    /// A karaoke round started, about the secretly picked singer: `{rule, crowd}` (`crowd`: the
    /// participants it was picked from).
    pub const KARAOKE: &str = "karaoke";
    /// The sleigh bells rang: `{rule, crowd}` (`crowd`: the participants who had to stay silent).
    pub const BELLS: &str = "bells";
    /// Santa asked a quiz question: `{rule, crowd, asks}` (`crowd`: the participants who could
    /// answer it).
    pub const QUIZ: &str = "quiz";
    /// Someone answered Santa's quiz right first: `{rule, said}`.
    pub const QUIZ_WON: &str = "quiz_won";
    /// A quiz winner picked someone to punish: `{rule, picked, punishment, secs, punish_error}`.
    pub const QUIZ_PICK: &str = "quiz_pick";
    /// Santa gave an order, maybe followed by another: `{rule, crowd, given}` (`crowd`: the
    /// participants judged on them; `given`: each order as Santa said it).
    pub const SANTA_SAYS: &str = "santa_says";
    /// The mistletoe was hung over two participants: `{rule, pair}`.
    pub const MISTLETOE: &str = "mistletoe";
    /// Two participants were put in a Boxing Day bout: `{rule, pair}`.
    pub const BOXING_DAY: &str = "boxing_day";
    /// A toast to Santa was called in VC: `{rule, crowd}`.
    pub const TOAST: &str = "toast";
    /// Someone was picked for Elf's Rhyme: `{rule, word}` (about the picked participant).
    pub const ELFS_RHYME: &str = "elfs_rhyme";
    /// Finish the carol was called in VC: `{rule, crowd, song, prompt}`.
    pub const FINISH_CAROL: &str = "finish_carol";
    /// Someone was picked for Santa's sleigh check: `{rule, category}` (about the picked
    /// participant).
    pub const SLEIGH_CHECK: &str = "sleigh_check";
    /// Dead air was called in VC: `{rule, crowd}`.
    pub const DEAD_AIR: &str = "dead_air";
    /// A `#grotto` challenge round started: `{rule, period, prompt, message_id, ends_at}`.
    pub const GROTTO_ROUND: &str = "grotto_round";
    /// The hot potato was handed out, to the participant it's about: `{rule, crowd}` (`crowd`:
    /// the participants it was handed to one of).
    pub const HOT_POTATO: &str = "hot_potato";
    /// Someone took the hot potato by saying its phrase: `{rule, from, said}`.
    pub const HOT_POTATO_PASSED: &str = "hot_potato_passed";
    /// A server mute or deafen that a punishment wanted was lifted, so it was doubled:
    /// `{mute, deafen, until}` (`mute`/`deafen`: which was lifted; `until`: kind → new end).
    pub const BYPASS: &str = "bypass";
    /// The bot couldn't join the monitored voice channel (server-wide): `{error}`.
    pub const MONITOR_FAILED: &str = "monitor_failed";
}

/// One log entry, built up and then passed to [`record`].
#[derive(Clone, Debug)]
pub struct Log {
    pub kind: &'static str,
    pub user: Option<u64>,
    pub channel: Option<u64>,
    pub participant: Option<bool>,
    pub data: Value,
}

impl Log {
    pub fn new(kind: &'static str, data: impl Serialize) -> Self {
        Self {
            kind,
            user: None,
            channel: None,
            participant: None,
            data: serde_json::to_value(data).unwrap_or(Value::Null),
        }
    }
    pub fn user(mut self, u: UserId) -> Self {
        self.user = Some(u.get());
        self
    }
    pub fn channel(mut self, c: ChannelId) -> Self {
        self.channel = Some(c.get());
        self
    }
    pub fn participant(mut self, p: Option<bool>) -> Self {
        self.participant = p;
        self
    }
}

/// Write a log entry. Never fails: logging must not get in the way of the rules (errors are
/// traced).
pub async fn record(data: &Data, guild_id: GuildId, log: Log) {
    if let Err(e) = data
        .db
        .log_activity(guild_id.get(), &log, data.today())
        .await
    {
        tracing::warn!(%guild_id, kind = log.kind, "activity log failed: {e:#}");
    }
}

/// Totals for `/status`, from the log.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, sqlx::FromRow)]
pub struct RuleStats {
    pub heard: i64,
    pub kept: i64,
    pub broken: i64,
    pub broken_last_day: i64,
}

impl Db {
    pub async fn log_activity(&self, guild_id: u64, log: &Log, day: NaiveDate) -> Result<()> {
        sqlx::query(
            "INSERT INTO activity_log (guild_id, user_id, channel_id, kind, participant, data, day, at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(guild_id as i64)
        .bind(log.user.map(|u| u as i64))
        .bind(log.channel.map(|c| c as i64))
        .bind(log.kind)
        .bind(log.participant)
        .bind(log.data.to_string())
        .bind(day.to_string())
        .bind(db::now())
        .execute(&self.0)
        .await?;
        Ok(())
    }

    /// What `user_id` was heard saying from `since` on, oldest first, as `(text, at)`. Empty
    /// transcripts are left out.
    pub async fn heard_since(
        &self,
        guild_id: u64,
        user_id: u64,
        since: &str,
    ) -> Result<Vec<(String, String)>> {
        Ok(sqlx::query_as(
            "SELECT json_extract(data, '$.text'), at FROM activity_log
             WHERE guild_id = ? AND user_id = ? AND kind = 'heard' AND at >= ?
                AND json_extract(data, '$.text') != ''
             ORDER BY id",
        )
        .bind(guild_id as i64)
        .bind(user_id as i64)
        .bind(since)
        .fetch_all(&self.0)
        .await?)
    }

    /// Was anything of `kind` logged in the guild on `day`?
    pub async fn logged_on(&self, guild_id: u64, kind: &str, day: NaiveDate) -> Result<bool> {
        let (n,): (i64,) = sqlx::query_as(
            "SELECT count(*) FROM activity_log WHERE guild_id = ? AND kind = ? AND day = ?",
        )
        .bind(guild_id as i64)
        .bind(kind)
        .bind(day.to_string())
        .fetch_one(&self.0)
        .await?;
        Ok(n > 0)
    }

    /// When `kind` was last logged in `guild_id`, if ever.
    pub async fn last_logged_at(
        &self,
        guild_id: u64,
        kind: &str,
    ) -> Result<Option<chrono::DateTime<chrono::Utc>>> {
        let at: Option<Option<String>> =
            sqlx::query_scalar("SELECT max(at) FROM activity_log WHERE guild_id = ? AND kind = ?")
                .bind(guild_id as i64)
                .bind(kind)
                .fetch_optional(&self.0)
                .await?;
        Ok(at.flatten().and_then(|s| db::parse_time(&s)))
    }

    /// Participants' finished sessions in voice channel `channel_id` that ended from `since` on,
    /// as `(ended at, secs)`.
    pub async fn vc_sessions(
        &self,
        guild_id: u64,
        channel_id: u64,
        since: &str,
    ) -> Result<Vec<(String, i64)>> {
        Ok(sqlx::query_as(
            "SELECT at, json_extract(data, '$.secs') FROM activity_log
             WHERE guild_id = ? AND channel_id = ? AND kind = 'vc_session' AND participant = 1
                AND at >= ?",
        )
        .bind(guild_id as i64)
        .bind(channel_id as i64)
        .bind(since)
        .fetch_all(&self.0)
        .await?)
    }

    /// Rule counts for `/status`, in one guild. Stats never cross guilds.
    pub async fn rule_stats(&self, guild_id: u64) -> Result<RuleStats> {
        let day_ago = db::fmt_time(chrono::Utc::now() - chrono::Duration::days(1));
        Ok(sqlx::query_as(
            "SELECT
                COALESCE(SUM(kind = 'heard'), 0) AS heard,
                COALESCE(SUM(kind = 'rule_kept'), 0) AS kept,
                COALESCE(SUM(kind = 'rule_broken'), 0) AS broken,
                COALESCE(SUM(kind = 'rule_broken' AND at > ?2), 0) AS broken_last_day
             FROM activity_log WHERE guild_id = ?1",
        )
        .bind(guild_id as i64)
        .bind(day_ago)
        .fetch_one(&self.0)
        .await?)
    }

    /// Who wrote a message we logged (to attribute deletes).
    pub async fn logged_message_author(
        &self,
        guild_id: u64,
        message_id: u64,
    ) -> Result<Option<i64>> {
        let row: Option<(Option<i64>,)> = sqlx::query_as(
            "SELECT user_id FROM activity_log
             WHERE guild_id = ? AND kind = 'message' AND json_extract(data, '$.id') = ?
             ORDER BY id DESC LIMIT 1",
        )
        .bind(guild_id as i64)
        .bind(message_id.to_string())
        .fetch_optional(&self.0)
        .await?;
        Ok(row.and_then(|(u,)| u))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn d(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    #[tokio::test]
    async fn heard_and_message_authors() {
        let db = Db::connect("sqlite::memory:").await.unwrap();
        let heard = |text: &str, u: u64| {
            Log::new(kind::HEARD, json!({ "text": text })).user(UserId::new(u))
        };
        for (g, log) in [
            (1, heard("jingle bells", 7)),
            (1, heard("", 7)),
            (1, heard("hi", 8)),
            (2, heard("other server", 7)),
        ] {
            db.log_activity(g, &log, d("2026-12-01")).await.unwrap();
        }
        let said: Vec<_> = db
            .heard_since(1, 7, "2000-01-01")
            .await
            .unwrap()
            .into_iter()
            .map(|(t, _)| t)
            .collect();
        assert_eq!(said, ["jingle bells"]);
        assert!(db.heard_since(1, 7, "2999-01-01").await.unwrap().is_empty());

        let msg = Log::new("message", json!({"id": "555", "content": "hi"})).user(UserId::new(8));
        db.log_activity(1, &msg, d("2026-12-04")).await.unwrap();
        assert_eq!(db.logged_message_author(1, 555).await.unwrap(), Some(8));
        assert_eq!(db.logged_message_author(1, 556).await.unwrap(), None);
    }

    #[tokio::test]
    async fn karaoke_days_and_vc_sessions() {
        let db = Db::connect("sqlite::memory:").await.unwrap();
        let karaoke = Log::new(kind::KARAOKE, json!({}));
        db.log_activity(1, &karaoke, d("2026-12-02")).await.unwrap();
        assert!(
            db.logged_on(1, kind::KARAOKE, d("2026-12-02"))
                .await
                .unwrap()
        );
        assert!(
            !db.logged_on(1, kind::KARAOKE, d("2026-12-03"))
                .await
                .unwrap()
        );
        assert!(
            !db.logged_on(2, kind::KARAOKE, d("2026-12-02"))
                .await
                .unwrap()
        );
        assert!(db.last_logged_at(1, kind::KARAOKE).await.unwrap().is_some());
        assert!(db.last_logged_at(2, kind::KARAOKE).await.unwrap().is_none());

        let session = |ch: u64, p: bool| {
            Log::new(kind::VC_SESSION, json!({ "secs": 90 }))
                .user(UserId::new(7))
                .channel(ChannelId::new(ch))
                .participant(Some(p))
        };
        for log in [session(5, true), session(6, true), session(5, false)] {
            db.log_activity(1, &log, d("2026-12-02")).await.unwrap();
        }
        let got = db.vc_sessions(1, 5, "2000-01-01").await.unwrap();
        assert_eq!(got.len(), 1, "only participants, in that channel");
        assert_eq!(got[0].1, 90);
        assert!(db.vc_sessions(1, 5, "2999-01-01").await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn rule_stats_count_one_guild() {
        let db = Db::connect("sqlite::memory:").await.unwrap();
        assert_eq!(db.rule_stats(1).await.unwrap(), RuleStats::default());
        let entries = [
            (1, Log::new(kind::HEARD, json!({"text": "hi"}))),
            (1, Log::new(kind::RULE_KEPT, json!({}))),
            (1, Log::new(kind::RULE_BROKEN, json!({"why": "old"}))),
            (1, Log::new(kind::RULE_BROKEN, json!({"why": "new"}))),
            (2, Log::new(kind::RULE_BROKEN, json!({}))),
        ];
        for (g, log) in &entries {
            db.log_activity(*g, log, d("2026-12-01")).await.unwrap();
        }
        sqlx::query(
            "UPDATE activity_log SET at = '2000-01-01T00:00:00.000Z' WHERE data LIKE '%old%'",
        )
        .execute(&db.0)
        .await
        .unwrap();
        assert_eq!(
            db.rule_stats(1).await.unwrap(),
            RuleStats {
                heard: 1,
                kept: 1,
                broken: 2,
                broken_last_day: 1,
            }
        );
        assert_eq!(db.rule_stats(2).await.unwrap().broken, 1);
    }
}
