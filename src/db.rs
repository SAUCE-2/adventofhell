//! SQLite persistence. Snowflakes are stored as i64; times as fixed-width RFC3339 UTC text.

use std::str::FromStr;

use anyhow::Result;
use chrono::{DateTime, Utc};
use sqlx::sqlite::{SqliteConnectOptions, SqlitePool, SqlitePoolOptions};

use crate::punish::{Kind, Punishment};

#[derive(Clone)]
pub struct Db(pub SqlitePool);

#[derive(Clone, Debug, Default, sqlx::FromRow)]
pub struct GuildConfig {
    pub participant_role_id: Option<i64>,
    pub voice_channel_id: Option<i64>,
    pub rules_channel_id: Option<i64>,
    pub naughty_channel_id: Option<i64>,
    pub grotto_channel_id: Option<i64>,
    /// Whoever's left holding the hot potato gets it for a while; their punishments last longer.
    pub shame_role_id: Option<i64>,
    pub last_setup_hash: Option<String>,
}

/// What `/hell setup` changes; `None` leaves a setting as it is.
#[derive(Clone, Copy, Debug, Default)]
pub struct SetupChanges {
    pub participant_role: Option<u64>,
    pub voice_channel: Option<u64>,
    pub rules_channel: Option<u64>,
    pub naughty_channel: Option<u64>,
    pub grotto_channel: Option<u64>,
    pub shame_role: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, sqlx::FromRow)]
pub struct PenaltyRow {
    pub kind: String,
    pub until: String,
    /// The bot changed their voice state for it, and must undo that.
    pub applied: bool,
}

/// One persisted `#grotto` challenge round (daily or weekly).
#[derive(Clone, Debug, PartialEq, Eq, sqlx::FromRow)]
pub struct GrottoRound {
    pub id: i64,
    pub guild_id: i64,
    pub rule_id: String,
    pub period: String,
    pub message_id: i64,
    pub prompt: String,
    pub ends_at: String,
}

impl PenaltyRow {
    /// Still in force at `now`.
    pub fn active(&self, now: DateTime<Utc>) -> bool {
        parse_time(&self.until).is_some_and(|u| u > now)
    }
}

/// Fixed-width UTC timestamp, so stored times compare correctly as strings.
pub fn fmt_time(t: DateTime<Utc>) -> String {
    t.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

pub fn now() -> String {
    fmt_time(Utc::now())
}

pub fn parse_time(s: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(s)
        .ok()
        .map(|t| t.with_timezone(&Utc))
}

impl Db {
    pub async fn connect(url: &str) -> Result<Self> {
        if let Some(path) = url.strip_prefix("sqlite://")
            && let Some(dir) = std::path::Path::new(path).parent()
            && !dir.as_os_str().is_empty()
        {
            std::fs::create_dir_all(dir)?;
        }
        let opts = SqliteConnectOptions::from_str(url)?.create_if_missing(true);
        // Each in-memory connection is its own database, so keep just one.
        let max = if url.contains(":memory:") { 1 } else { 5 };
        let pool = SqlitePoolOptions::new()
            .max_connections(max)
            .connect_with(opts)
            .await?;
        sqlx::migrate!("./migrations").run(&pool).await?;
        Ok(Self(pool))
    }

    // ---- guild config ----

    pub async fn guild(&self, guild_id: u64) -> Result<GuildConfig> {
        let row = sqlx::query_as::<_, GuildConfig>(
            "SELECT participant_role_id, voice_channel_id, rules_channel_id, naughty_channel_id,
                    grotto_channel_id, shame_role_id, last_setup_hash
             FROM guild_config WHERE guild_id = ?",
        )
        .bind(guild_id as i64)
        .fetch_optional(&self.0)
        .await?;
        Ok(row.unwrap_or_default())
    }

    /// Every guild that has run `/hell setup`.
    pub async fn guilds(&self) -> Result<Vec<i64>> {
        let rows: Vec<(i64,)> = sqlx::query_as("SELECT guild_id FROM guild_config")
            .fetch_all(&self.0)
            .await?;
        Ok(rows.into_iter().map(|(g,)| g).collect())
    }

    /// Guilds with a monitored voice channel set: `(guild_id, channel_id)`.
    pub async fn voice_channels(&self) -> Result<Vec<(i64, i64)>> {
        Ok(sqlx::query_as(
            "SELECT guild_id, voice_channel_id FROM guild_config WHERE voice_channel_id IS NOT NULL",
        )
        .fetch_all(&self.0)
        .await?)
    }

    /// Set what was given, leave the rest.
    pub async fn apply_setup(&self, guild_id: u64, c: &SetupChanges) -> Result<()> {
        let id = |v: Option<u64>| v.map(|v| v as i64);
        sqlx::query(
            "INSERT INTO guild_config (guild_id, participant_role_id, voice_channel_id,
                 rules_channel_id, naughty_channel_id, grotto_channel_id, shame_role_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT (guild_id) DO UPDATE SET
                 participant_role_id = COALESCE(excluded.participant_role_id, participant_role_id),
                 voice_channel_id = COALESCE(excluded.voice_channel_id, voice_channel_id),
                 rules_channel_id = COALESCE(excluded.rules_channel_id, rules_channel_id),
                 naughty_channel_id = COALESCE(excluded.naughty_channel_id, naughty_channel_id),
                 grotto_channel_id = COALESCE(excluded.grotto_channel_id, grotto_channel_id),
                 shame_role_id = COALESCE(excluded.shame_role_id, shame_role_id)",
        )
        .bind(guild_id as i64)
        .bind(id(c.participant_role))
        .bind(id(c.voice_channel))
        .bind(id(c.rules_channel))
        .bind(id(c.naughty_channel))
        .bind(id(c.grotto_channel))
        .bind(id(c.shame_role))
        .execute(&self.0)
        .await?;
        Ok(())
    }

    pub async fn set_setup_hash(&self, guild_id: u64, hash: Option<&str>) -> Result<()> {
        sqlx::query(
            "INSERT INTO guild_config (guild_id, last_setup_hash) VALUES (?1, ?2)
             ON CONFLICT (guild_id) DO UPDATE SET last_setup_hash = excluded.last_setup_hash",
        )
        .bind(guild_id as i64)
        .bind(hash)
        .execute(&self.0)
        .await?;
        Ok(())
    }

    // ---- shame ----

    /// Shame `user_id` until `until`, or longer if they already are.
    pub async fn shame(&self, guild_id: u64, user_id: u64, until: DateTime<Utc>) -> Result<()> {
        sqlx::query(
            "INSERT INTO shamed (guild_id, user_id, until) VALUES (?1, ?2, ?3)
             ON CONFLICT (guild_id, user_id) DO UPDATE SET until = max(until, excluded.until)",
        )
        .bind(guild_id as i64)
        .bind(user_id as i64)
        .bind(fmt_time(until))
        .execute(&self.0)
        .await?;
        Ok(())
    }

    /// Is `user_id` shamed at `now`?
    pub async fn shamed(&self, guild_id: u64, user_id: u64, now: DateTime<Utc>) -> Result<bool> {
        let (n,): (i64,) = sqlx::query_as(
            "SELECT count(*) FROM shamed WHERE guild_id = ? AND user_id = ? AND until > ?",
        )
        .bind(guild_id as i64)
        .bind(user_id as i64)
        .bind(fmt_time(now))
        .fetch_one(&self.0)
        .await?;
        Ok(n > 0)
    }

    /// `(guild, user)` whose shame has ended by `now`.
    pub async fn ended_shames(&self, now: DateTime<Utc>) -> Result<Vec<(i64, i64)>> {
        Ok(
            sqlx::query_as("SELECT guild_id, user_id FROM shamed WHERE until <= ?")
                .bind(fmt_time(now))
                .fetch_all(&self.0)
                .await?,
        )
    }

    pub async fn unshame(&self, guild_id: u64, user_id: u64) -> Result<()> {
        sqlx::query("DELETE FROM shamed WHERE guild_id = ? AND user_id = ?")
            .bind(guild_id as i64)
            .bind(user_id as i64)
            .execute(&self.0)
            .await?;
        Ok(())
    }

    // ---- penalties ----

    /// Start a penalty of `kind` until `until`, unless they already have one of that kind lasting
    /// longer. Keeps an owed undo owed.
    pub async fn start_penalty(
        &self,
        guild_id: u64,
        user_id: u64,
        kind: Kind,
        until: DateTime<Utc>,
    ) -> Result<()> {
        sqlx::query(
            "INSERT INTO penalties (guild_id, user_id, kind, until) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (guild_id, user_id, kind) DO UPDATE SET until = max(until, excluded.until)",
        )
        .bind(guild_id as i64)
        .bind(user_id as i64)
        .bind(kind.key())
        .bind(fmt_time(until))
        .execute(&self.0)
        .await?;
        Ok(())
    }

    /// All of someone's penalty rows: in force, or ended but still owed an undo.
    pub async fn penalties(&self, guild_id: u64, user_id: u64) -> Result<Vec<PenaltyRow>> {
        Ok(sqlx::query_as(
            "SELECT kind, until, applied FROM penalties WHERE guild_id = ? AND user_id = ?",
        )
        .bind(guild_id as i64)
        .bind(user_id as i64)
        .fetch_all(&self.0)
        .await?)
    }

    /// When `user_id`'s timeout ends, or `None` if they aren't timed out.
    pub async fn timed_out(&self, guild_id: u64, user_id: u64) -> Result<Option<DateTime<Utc>>> {
        let now = Utc::now();
        Ok(self
            .penalties(guild_id, user_id)
            .await?
            .into_iter()
            .filter(|p| p.kind == Kind::Timeout.key() && p.active(now))
            .find_map(|p| parse_time(&p.until)))
    }

    /// Mark someone's rows as applied (or not) to their voice state.
    pub async fn set_applied(
        &self,
        guild_id: u64,
        user_id: u64,
        kinds: &[&str],
        applied: bool,
    ) -> Result<()> {
        for kind in kinds {
            sqlx::query(
                "UPDATE penalties SET applied = ? WHERE guild_id = ? AND user_id = ? AND kind = ?",
            )
            .bind(applied)
            .bind(guild_id as i64)
            .bind(user_id as i64)
            .bind(kind)
            .execute(&self.0)
            .await?;
        }
        Ok(())
    }

    /// Forget someone's ended penalties that aren't owed an undo.
    pub async fn drop_ended(&self, guild_id: u64, user_id: u64) -> Result<()> {
        sqlx::query(
            "DELETE FROM penalties WHERE guild_id = ? AND user_id = ? AND until <= ? AND NOT applied",
        )
        .bind(guild_id as i64)
        .bind(user_id as i64)
        .bind(now())
        .execute(&self.0)
        .await?;
        Ok(())
    }

    /// `(guild, user)` with a penalty that has ended and still needs dealing with.
    pub async fn ended_penalties(&self, now: DateTime<Utc>) -> Result<Vec<(i64, i64)>> {
        Ok(
            sqlx::query_as("SELECT DISTINCT guild_id, user_id FROM penalties WHERE until <= ?")
                .bind(fmt_time(now))
                .fetch_all(&self.0)
                .await?,
        )
    }

    /// End all of someone's penalties now, leaving the undo to [`crate::punish::sync`]. Returns
    /// whether any were in force.
    pub async fn end_penalties(&self, guild_id: u64, user_id: u64) -> Result<bool> {
        let n = sqlx::query(
            "UPDATE penalties SET until = ?1 WHERE guild_id = ?2 AND user_id = ?3 AND until > ?1",
        )
        .bind(now())
        .bind(guild_id as i64)
        .bind(user_id as i64)
        .execute(&self.0)
        .await?
        .rows_affected();
        Ok(n > 0)
    }

    // ---- owed ----

    /// Owe `user_id` punishment `p` for `reason`, to start when they're next in VC, unless they
    /// already owe a longer one of that kind.
    pub async fn owe(
        &self,
        guild_id: u64,
        user_id: u64,
        p: Punishment,
        reason: &str,
    ) -> Result<()> {
        sqlx::query(
            "INSERT INTO owed (guild_id, user_id, kind, secs, reason) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (guild_id, user_id, kind) DO UPDATE SET
                 reason = CASE WHEN excluded.secs > secs THEN excluded.reason ELSE reason END,
                 secs = max(secs, excluded.secs)",
        )
        .bind(guild_id as i64)
        .bind(user_id as i64)
        .bind(p.kind.key())
        .bind(p.secs as i64)
        .bind(reason)
        .execute(&self.0)
        .await?;
        Ok(())
    }

    /// Take everything `user_id` owes, with why, so it's only ever started once.
    pub async fn take_owed(
        &self,
        guild_id: u64,
        user_id: u64,
    ) -> Result<Vec<(Punishment, String)>> {
        let rows: Vec<(String, i64, String)> = sqlx::query_as(
            "DELETE FROM owed WHERE guild_id = ? AND user_id = ? RETURNING kind, secs, reason",
        )
        .bind(guild_id as i64)
        .bind(user_id as i64)
        .fetch_all(&self.0)
        .await?;
        Ok(rows
            .into_iter()
            .filter_map(|(kind, secs, reason)| {
                let kind = Kind::from_key(&kind)?;
                Some((
                    Punishment {
                        kind,
                        secs: secs as u64,
                    },
                    reason,
                ))
            })
            .collect())
    }

    /// Forget everything `user_id` owes. Returns whether they owed anything.
    pub async fn forgive_owed(&self, guild_id: u64, user_id: u64) -> Result<bool> {
        let n = sqlx::query("DELETE FROM owed WHERE guild_id = ? AND user_id = ?")
            .bind(guild_id as i64)
            .bind(user_id as i64)
            .execute(&self.0)
            .await?
            .rows_affected();
        Ok(n > 0)
    }

    /// Penalties in force right now, in one guild.
    pub async fn active_penalties(&self, guild_id: u64) -> Result<i64> {
        let (n,): (i64,) =
            sqlx::query_as("SELECT count(*) FROM penalties WHERE guild_id = ?1 AND until > ?2")
                .bind(guild_id as i64)
                .bind(now())
                .fetch_one(&self.0)
                .await?;
        Ok(n)
    }

    // ---- punishments chosen by admins ----

    pub async fn punishment(&self, guild_id: u64, rule_id: &str) -> Result<Option<Punishment>> {
        let row: Option<(String, i64)> =
            sqlx::query_as("SELECT kind, secs FROM punishments WHERE guild_id = ? AND rule_id = ?")
                .bind(guild_id as i64)
                .bind(rule_id)
                .fetch_optional(&self.0)
                .await?;
        Ok(row.and_then(|(kind, secs)| {
            Some(Punishment {
                kind: Kind::from_key(&kind)?,
                secs: secs.max(0) as u64,
            })
        }))
    }

    /// Choose a rule's punishment; `None` goes back to the one in its code.
    pub async fn set_punishment(
        &self,
        guild_id: u64,
        rule_id: &str,
        p: Option<Punishment>,
    ) -> Result<()> {
        match p {
            Some(p) => sqlx::query(
                "INSERT INTO punishments (guild_id, rule_id, kind, secs) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT (guild_id, rule_id) DO UPDATE SET kind = excluded.kind, secs = excluded.secs",
            )
            .bind(guild_id as i64)
            .bind(rule_id)
            .bind(p.kind.key())
            .bind(p.secs as i64),
            None => sqlx::query("DELETE FROM punishments WHERE guild_id = ? AND rule_id = ?")
                .bind(guild_id as i64)
                .bind(rule_id),
        }
        .execute(&self.0)
        .await?;
        Ok(())
    }

    // ---- rule announcements ----

    /// Record that a rule was announced. Returns false if it already was.
    pub async fn mark_announced(&self, guild_id: u64, rule_id: &str) -> Result<bool> {
        let n =
            sqlx::query("INSERT OR IGNORE INTO announced_rules (guild_id, rule_id) VALUES (?, ?)")
                .bind(guild_id as i64)
                .bind(rule_id)
                .execute(&self.0)
                .await?
                .rows_affected();
        Ok(n > 0)
    }

    /// Forget which rules were announced, e.g. for a new rules channel.
    pub async fn clear_announced(&self, guild_id: u64) -> Result<()> {
        sqlx::query("DELETE FROM announced_rules WHERE guild_id = ?")
            .bind(guild_id as i64)
            .execute(&self.0)
            .await?;
        Ok(())
    }

    /// Remember the message a rule was posted in, so it can be edited later.
    pub async fn set_rule_message(
        &self,
        guild_id: u64,
        rule_id: &str,
        message_id: u64,
    ) -> Result<()> {
        sqlx::query("UPDATE announced_rules SET message_id = ? WHERE guild_id = ? AND rule_id = ?")
            .bind(message_id as i64)
            .bind(guild_id as i64)
            .bind(rule_id)
            .execute(&self.0)
            .await?;
        Ok(())
    }

    /// The message a rule was posted in, if it was and we know which.
    pub async fn rule_message(&self, guild_id: u64, rule_id: &str) -> Result<Option<u64>> {
        let id: Option<Option<i64>> = sqlx::query_scalar(
            "SELECT message_id FROM announced_rules WHERE guild_id = ? AND rule_id = ?",
        )
        .bind(guild_id as i64)
        .bind(rule_id)
        .fetch_optional(&self.0)
        .await?;
        Ok(id.flatten().map(|i| i as u64))
    }

    pub async fn unmark_announced(&self, guild_id: u64, rule_id: &str) -> Result<()> {
        sqlx::query("DELETE FROM announced_rules WHERE guild_id = ? AND rule_id = ?")
            .bind(guild_id as i64)
            .bind(rule_id)
            .execute(&self.0)
            .await?;
        Ok(())
    }

    /// Hand an announced rule's message slot from `old_id` to `new_id` so a replaced rule edits
    /// the original `#rules` post in place instead of posting a new one. If `new_id` had already
    /// posted a separate message, returns that duplicate message's ID so the caller can delete it.
    pub async fn handoff_rule_message(
        &self,
        guild_id: u64,
        old_id: &str,
        new_id: &str,
    ) -> Result<Option<u64>> {
        let mut tx = self.0.begin().await?;
        let old_row: Option<(Option<i64>,)> = sqlx::query_as(
            "SELECT message_id FROM announced_rules WHERE guild_id = ? AND rule_id = ?",
        )
        .bind(guild_id as i64)
        .bind(old_id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some((old_msg,)) = old_row else {
            return Ok(None);
        };
        let dup_msg: Option<Option<i64>> = sqlx::query_scalar(
            "SELECT message_id FROM announced_rules WHERE guild_id = ? AND rule_id = ?",
        )
        .bind(guild_id as i64)
        .bind(new_id)
        .fetch_optional(&mut *tx)
        .await?;
        sqlx::query("DELETE FROM announced_rules WHERE guild_id = ? AND rule_id = ?")
            .bind(guild_id as i64)
            .bind(old_id)
            .execute(&mut *tx)
            .await?;
        let kept_msg = old_msg.or_else(|| dup_msg.flatten());
        sqlx::query(
            "INSERT INTO announced_rules (guild_id, rule_id, message_id) VALUES (?, ?, ?)
             ON CONFLICT(guild_id, rule_id) DO UPDATE SET message_id = excluded.message_id",
        )
        .bind(guild_id as i64)
        .bind(new_id)
        .bind(kept_msg)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        let dup = dup_msg
            .flatten()
            .filter(|&m| old_msg.is_some() && Some(m) != old_msg)
            .map(|m| m as u64);
        Ok(dup)
    }

    // ---- grotto rounds ----

    /// Has a `#grotto` round for `(guild_id, rule_id, period)` already been started?
    pub async fn has_grotto_round(
        &self,
        guild_id: u64,
        rule_id: &str,
        period: &str,
    ) -> Result<bool> {
        let (n,): (i64,) = sqlx::query_as(
            "SELECT count(*) FROM grotto_rounds WHERE guild_id = ? AND rule_id = ? AND period = ?",
        )
        .bind(guild_id as i64)
        .bind(rule_id)
        .bind(period)
        .fetch_one(&self.0)
        .await?;
        Ok(n > 0)
    }

    /// Record a newly posted `#grotto` round. Returns its row id, or `None` if that period already
    /// exists.
    pub async fn start_grotto_round(
        &self,
        guild_id: u64,
        rule_id: &str,
        period: &str,
        message_id: u64,
        prompt: &str,
        ends_at: DateTime<Utc>,
    ) -> Result<Option<i64>> {
        let res = sqlx::query(
            "INSERT OR IGNORE INTO grotto_rounds
                 (guild_id, rule_id, period, message_id, prompt, ends_at)
             VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(guild_id as i64)
        .bind(rule_id)
        .bind(period)
        .bind(message_id as i64)
        .bind(prompt)
        .bind(fmt_time(ends_at))
        .execute(&self.0)
        .await?;
        Ok((res.rows_affected() > 0).then(|| res.last_insert_rowid()))
    }

    /// Unsettled `#grotto` rounds in `guild_id` whose deadline hasn't passed at `now`.
    pub async fn active_grotto_rounds(
        &self,
        guild_id: u64,
        now: DateTime<Utc>,
    ) -> Result<Vec<GrottoRound>> {
        Ok(sqlx::query_as(
            "SELECT id, guild_id, rule_id, period, message_id, prompt, ends_at
             FROM grotto_rounds
             WHERE guild_id = ? AND settled = 0 AND ends_at > ?
             ORDER BY id",
        )
        .bind(guild_id as i64)
        .bind(fmt_time(now))
        .fetch_all(&self.0)
        .await?)
    }

    /// Unsettled `#grotto` rounds across all guilds whose deadline has passed by `now`.
    pub async fn due_grotto_rounds(&self, now: DateTime<Utc>) -> Result<Vec<GrottoRound>> {
        Ok(sqlx::query_as(
            "SELECT id, guild_id, rule_id, period, message_id, prompt, ends_at
             FROM grotto_rounds
             WHERE settled = 0 AND ends_at <= ?
             ORDER BY id",
        )
        .bind(fmt_time(now))
        .fetch_all(&self.0)
        .await?)
    }

    /// Mark `user_id` as having completed `round_id`. Returns `true` the first time.
    pub async fn mark_grotto_done(&self, round_id: i64, user_id: u64) -> Result<bool> {
        let n = sqlx::query("INSERT OR IGNORE INTO grotto_done (round_id, user_id) VALUES (?, ?)")
            .bind(round_id)
            .bind(user_id as i64)
            .execute(&self.0)
            .await?
            .rows_affected();
        Ok(n > 0)
    }

    /// Has `user_id` already completed `round_id`?
    pub async fn is_grotto_done(&self, round_id: i64, user_id: u64) -> Result<bool> {
        let (n,): (i64,) =
            sqlx::query_as("SELECT count(*) FROM grotto_done WHERE round_id = ? AND user_id = ?")
                .bind(round_id)
                .bind(user_id as i64)
                .fetch_one(&self.0)
                .await?;
        Ok(n > 0)
    }

    /// All users who completed `round_id`.
    pub async fn grotto_done_users(&self, round_id: i64) -> Result<Vec<u64>> {
        let rows: Vec<(i64,)> =
            sqlx::query_as("SELECT user_id FROM grotto_done WHERE round_id = ?")
                .bind(round_id)
                .fetch_all(&self.0)
                .await?;
        Ok(rows.into_iter().map(|(u,)| u as u64).collect())
    }

    /// Mark `round_id` as settled so it won't be judged again. Returns `true` the first time.
    pub async fn settle_grotto_round(&self, round_id: i64) -> Result<bool> {
        let n = sqlx::query("UPDATE grotto_rounds SET settled = 1 WHERE id = ? AND settled = 0")
            .bind(round_id)
            .execute(&self.0)
            .await?
            .rows_affected();
        Ok(n > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;

    pub async fn db() -> Db {
        Db::connect("sqlite::memory:").await.unwrap()
    }

    #[tokio::test]
    async fn setup_changes_only_what_was_given() {
        let db = db().await;
        assert!(db.guild(1).await.unwrap().participant_role_id.is_none());
        let all = SetupChanges {
            participant_role: Some(1),
            voice_channel: Some(2),
            rules_channel: Some(3),
            naughty_channel: Some(4),
            grotto_channel: Some(5),
            shame_role: Some(6),
        };
        db.apply_setup(1, &all).await.unwrap();
        let only_voice = SetupChanges {
            voice_channel: Some(9),
            ..Default::default()
        };
        db.apply_setup(1, &only_voice).await.unwrap();
        db.set_setup_hash(1, Some("x")).await.unwrap();
        let g = db.guild(1).await.unwrap();
        assert_eq!(
            (
                g.participant_role_id,
                g.voice_channel_id,
                g.rules_channel_id,
                g.naughty_channel_id,
                g.grotto_channel_id,
                g.shame_role_id,
                g.last_setup_hash.as_deref()
            ),
            (
                Some(1),
                Some(9),
                Some(3),
                Some(4),
                Some(5),
                Some(6),
                Some("x")
            )
        );
        assert_eq!(db.guilds().await.unwrap(), vec![1]);
    }

    #[tokio::test]
    async fn penalties_extend_end_and_drop() {
        let db = db().await;
        let soon = Utc::now() + Duration::seconds(10);
        assert!(db.timed_out(1, 7).await.unwrap().is_none());

        db.start_penalty(1, 7, Kind::Timeout, soon).await.unwrap();
        db.start_penalty(1, 7, Kind::Mute, soon).await.unwrap();
        assert!(db.timed_out(1, 7).await.unwrap().is_some());
        assert_eq!(db.active_penalties(1).await.unwrap(), 2);
        assert_eq!(db.active_penalties(2).await.unwrap(), 0);

        // A shorter one doesn't cut it short.
        db.start_penalty(1, 7, Kind::Timeout, Utc::now())
            .await
            .unwrap();
        assert!(db.timed_out(1, 7).await.unwrap().is_some());

        db.set_applied(1, 7, &["mute"], true).await.unwrap();
        assert!(db.ended_penalties(Utc::now()).await.unwrap().is_empty());
        assert!(db.end_penalties(1, 7).await.unwrap());
        assert!(!db.end_penalties(1, 7).await.unwrap(), "already ended");
        assert!(db.timed_out(1, 7).await.unwrap().is_none());
        assert_eq!(
            db.ended_penalties(Utc::now() + Duration::seconds(1))
                .await
                .unwrap(),
            vec![(1, 7)]
        );

        db.drop_ended(1, 7).await.unwrap();
        let left = db.penalties(1, 7).await.unwrap();
        assert_eq!(left.len(), 1, "the applied mute is still owed an undo");
        assert_eq!(left[0].kind, "mute");
    }

    #[tokio::test]
    async fn owed_punishments_are_taken_once() {
        let db = db().await;
        let p = |kind, secs| Punishment { kind, secs };
        db.owe(1, 7, p(Kind::Timeout, 300), "merry-christmas-goodbye")
            .await
            .unwrap();
        db.owe(1, 7, p(Kind::Timeout, 60), "other").await.unwrap(); // doesn't cut it short
        db.owe(1, 7, p(Kind::Mute, 30), "other").await.unwrap();
        db.owe(1, 8, p(Kind::Mute, 30), "other").await.unwrap();

        let mut owed = db.take_owed(1, 7).await.unwrap();
        owed.sort_by_key(|(p, _)| p.secs);
        assert_eq!(
            owed,
            vec![
                (p(Kind::Mute, 30), "other".to_owned()),
                (p(Kind::Timeout, 300), "merry-christmas-goodbye".to_owned()),
            ]
        );
        assert!(db.take_owed(1, 7).await.unwrap().is_empty(), "taken once");

        assert!(db.forgive_owed(1, 8).await.unwrap());
        assert!(!db.forgive_owed(1, 8).await.unwrap(), "nothing left");
        assert!(db.take_owed(1, 8).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn shame_extends_and_ends() {
        let db = db().await;
        let now = Utc::now();
        db.shame(1, 7, now + Duration::days(7)).await.unwrap();
        db.shame(1, 7, now).await.unwrap(); // doesn't cut it short
        db.shame(1, 8, now).await.unwrap();
        assert!(db.shamed(1, 7, now).await.unwrap());
        assert!(!db.shamed(1, 8, now).await.unwrap(), "ended");
        assert!(!db.shamed(2, 7, now).await.unwrap(), "per guild");
        assert_eq!(db.ended_shames(now).await.unwrap(), vec![(1, 8)]);
        let later = now + Duration::days(8);
        assert_eq!(db.ended_shames(later).await.unwrap().len(), 2);
        db.unshame(1, 8).await.unwrap();
        assert_eq!(db.ended_shames(later).await.unwrap(), vec![(1, 7)]);
    }

    #[tokio::test]
    async fn punishments_are_chosen_and_reset() {
        let db = db().await;
        assert_eq!(db.punishment(1, "r").await.unwrap(), None);
        let p = Punishment {
            kind: Kind::Mute,
            secs: 60,
        };
        db.set_punishment(1, "r", Some(p)).await.unwrap();
        assert_eq!(db.punishment(1, "r").await.unwrap(), Some(p));
        assert_eq!(db.punishment(2, "r").await.unwrap(), None);
        db.set_punishment(1, "r", None).await.unwrap();
        assert_eq!(db.punishment(1, "r").await.unwrap(), None);
    }

    #[tokio::test]
    async fn rules_are_announced_once() {
        let db = db().await;
        assert!(db.mark_announced(1, "r").await.unwrap());
        assert!(!db.mark_announced(1, "r").await.unwrap());
        assert!(db.mark_announced(2, "r").await.unwrap());
        db.unmark_announced(1, "r").await.unwrap();
        assert!(db.mark_announced(1, "r").await.unwrap());
        assert_eq!(db.rule_message(1, "r").await.unwrap(), None);
        db.set_rule_message(1, "r", 42).await.unwrap();
        assert_eq!(db.rule_message(1, "r").await.unwrap(), Some(42));
        assert_eq!(db.rule_message(2, "r").await.unwrap(), None, "per guild");
        db.clear_announced(1).await.unwrap();
        assert!(db.mark_announced(1, "r").await.unwrap(), "cleared");
        assert!(
            !db.mark_announced(2, "r").await.unwrap(),
            "other guilds keep theirs"
        );
    }

    #[tokio::test]
    async fn handoff_rule_message_reuses_old_slot_and_reports_duplicate() {
        let db = db().await;

        // Fresh guild: nothing to hand off.
        assert_eq!(
            db.handoff_rule_message(1, "old", "new").await.unwrap(),
            None
        );

        // Normal replacement before new rule was posted: moves old message_id to new_id.
        assert!(db.mark_announced(1, "old").await.unwrap());
        db.set_rule_message(1, "old", 100).await.unwrap();
        assert_eq!(
            db.handoff_rule_message(1, "old", "new").await.unwrap(),
            None
        );
        assert_eq!(db.rule_message(1, "old").await.unwrap(), None);
        assert_eq!(db.rule_message(1, "new").await.unwrap(), Some(100));
        // Idempotent on repeat runs.
        assert_eq!(
            db.handoff_rule_message(1, "old", "new").await.unwrap(),
            None
        );
        assert_eq!(db.rule_message(1, "new").await.unwrap(), Some(100));

        // Replacement after new rule already posted a duplicate: keeps old slot and returns dup.
        assert!(db.mark_announced(2, "old").await.unwrap());
        db.set_rule_message(2, "old", 200).await.unwrap();
        assert!(db.mark_announced(2, "new").await.unwrap());
        db.set_rule_message(2, "new", 299).await.unwrap();
        assert_eq!(
            db.handoff_rule_message(2, "old", "new").await.unwrap(),
            Some(299)
        );
        assert_eq!(db.rule_message(2, "old").await.unwrap(), None);
        assert_eq!(db.rule_message(2, "new").await.unwrap(), Some(200));
        assert_eq!(
            db.handoff_rule_message(2, "old", "new").await.unwrap(),
            None
        );
    }

    #[tokio::test]
    async fn grotto_rounds_lifecycle() {
        let db = db().await;
        let now = Utc::now();
        let later = now + Duration::hours(6);
        assert!(!db.has_grotto_round(1, "photo", "2026-12-15").await.unwrap());
        let id = db
            .start_grotto_round(1, "photo", "2026-12-15", 99, "something red", later)
            .await
            .unwrap()
            .expect("inserted");
        assert!(db.has_grotto_round(1, "photo", "2026-12-15").await.unwrap());
        assert_eq!(
            db.start_grotto_round(1, "photo", "2026-12-15", 100, "dup", later)
                .await
                .unwrap(),
            None,
            "unique per guild, rule and period"
        );

        let active = db.active_grotto_rounds(1, now).await.unwrap();
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].id, id);
        assert_eq!(active[0].prompt, "something red");
        assert!(db.active_grotto_rounds(2, now).await.unwrap().is_empty());
        assert!(db.due_grotto_rounds(now).await.unwrap().is_empty());

        assert!(!db.is_grotto_done(id, 7).await.unwrap());
        assert!(db.mark_grotto_done(id, 7).await.unwrap());
        assert!(!db.mark_grotto_done(id, 7).await.unwrap(), "marked once");
        assert!(db.is_grotto_done(id, 7).await.unwrap());
        assert_eq!(db.grotto_done_users(id).await.unwrap(), vec![7]);

        let due = db.due_grotto_rounds(later).await.unwrap();
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].id, id);
        assert!(db.settle_grotto_round(id).await.unwrap());
        assert!(!db.settle_grotto_round(id).await.unwrap(), "settled once");
        assert!(db.due_grotto_rounds(later).await.unwrap().is_empty());
        assert!(db.active_grotto_rounds(1, now).await.unwrap().is_empty());
    }
}
