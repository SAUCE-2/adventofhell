//! Guild config health check: tells admins what's missing and how to fix it.

use anyhow::Result;
use poise::serenity_prelude::{
    self as serenity, ChannelId, ChannelType, CreateEmbed, CreateMessage, GuildId, RoleId,
};

use crate::app::Data;

/// Whether a configured thing still exists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Setting<T> {
    Unset,
    Deleted,
    Present(T),
}

impl<T> Setting<T> {
    fn of(id: Option<i64>, find: impl FnOnce(i64) -> Option<T>) -> Self {
        match id {
            None => Setting::Unset,
            Some(id) => find(id).map_or(Setting::Deleted, Setting::Present),
        }
    }
}

/// What the checklist looks at, gathered from the cache and the bot's config.
#[derive(Clone, Copy, Debug)]
pub struct Facts {
    pub role: Setting<()>,
    pub voice: Setting<ChannelType>,
    pub rules: Setting<()>,
    pub naughty: Setting<()>,
    pub grotto: Setting<()>,
    pub shame: Setting<()>,
    /// `None` if the bot's own member couldn't be looked up.
    pub bot_is_admin: Option<bool>,
    pub jev: bool,
    pub whisper: bool,
}

/// Everything wrong, each with the fix.
pub fn checklist(f: &Facts) -> Vec<String> {
    let mut out = Vec::new();
    for (setting, what, option) in [
        (f.rules, "rules channel", "rules_channel"),
        (f.naughty, "naughty list channel", "naughty_channel"),
        (f.grotto, "grotto channel", "grotto_channel"),
    ] {
        match setting {
            Setting::Unset => out.push(format!(
                "No {what} → `/hell setup` makes one, or `/hell setup {option}:#channel`"
            )),
            Setting::Deleted => out.push(format!(
                "The {what} was deleted → `/hell setup` makes a new one"
            )),
            Setting::Present(()) => {}
        }
    }
    match f.shame {
        Setting::Unset => out.push("No shame role → `/hell setup` makes one".into()),
        Setting::Deleted => {
            out.push("The shame role was deleted → `/hell setup` makes a new one".into())
        }
        Setting::Present(()) => {}
    }
    let fix_role = "`/hell setup role:@Role`";
    match f.role {
        Setting::Unset => out.push(format!(
            "No participant role, so nobody takes part → {fix_role}"
        )),
        Setting::Deleted => out.push(format!("The participant role was deleted → {fix_role}")),
        Setting::Present(()) => {}
    }
    let fix_voice = "`/hell setup voice_channel:🔊channel`";
    match f.voice {
        Setting::Unset => out.push(format!(
            "No voice channel, so nothing said out loud counts → {fix_voice}"
        )),
        Setting::Deleted => out.push(format!("The voice channel was deleted → {fix_voice}")),
        Setting::Present(ChannelType::Voice | ChannelType::Stage) => {}
        Setting::Present(_) => out.push(format!(
            "The voice channel isn't a voice channel → {fix_voice}"
        )),
    }
    if f.bot_is_admin == Some(false) {
        out.push("I need **Administrator** → give my role it in Server Settings → Roles".into());
    }
    if !f.jev {
        out.push("`JEV_API_KEY` isn't set on the bot, so no rule can be checked".into());
    }
    if !f.whisper && f.voice != Setting::Unset {
        out.push(
            "The Whisper model isn't loaded (check `WHISPER_MODEL`), so voice can't be transcribed"
                .into(),
        );
    }
    out
}

/// Everything wrong with this guild's setup, each with the fix.
pub async fn problems(
    ctx: &serenity::Context,
    data: &Data,
    guild_id: GuildId,
) -> Result<Vec<String>> {
    let gcfg = data.db.guild(guild_id.get()).await?;
    let bot_id = ctx.cache.current_user().id;
    let bot_member = guild_id.member(ctx, bot_id).await.ok();
    let facts = {
        let Some(g) = ctx.cache.guild(guild_id) else {
            return Ok(vec![
                "Server isn't cached yet; try again in a moment.".into(),
            ]);
        };
        let channel = |id: i64| g.channels.get(&ChannelId::new(id as u64)).map(|c| c.kind);
        let exists = |id: Option<i64>| Setting::of(id, |c| channel(c).map(|_| ()));
        let role = |id: Option<i64>| {
            Setting::of(id, |r| {
                g.roles.contains_key(&RoleId::new(r as u64)).then_some(())
            })
        };
        Facts {
            role: role(gcfg.participant_role_id),
            voice: Setting::of(gcfg.voice_channel_id, channel),
            rules: exists(gcfg.rules_channel_id),
            naughty: exists(gcfg.naughty_channel_id),
            grotto: exists(gcfg.grotto_channel_id),
            shame: role(gcfg.shame_role_id),
            bot_is_admin: bot_member.map(|m| g.member_permissions(&m).administrator()),
            jev: data.jev.is_some(),
            whisper: data.stt.is_some(),
        }
    };
    Ok(checklist(&facts))
}

pub fn embed(problems: &[String]) -> CreateEmbed {
    if problems.is_empty() {
        return CreateEmbed::new()
            .title("✅ AdventOfHell is fully set up")
            .description("Each rule is posted in the rules channel on its first day. Good luck.")
            .colour(0x2ecc71);
    }
    let body: String = problems.iter().map(|p| format!("• {p}\n")).collect();
    CreateEmbed::new()
        .title("🎄 AdventOfHell needs some setup")
        .description(format!(
            "{body}\nAdmins: run `/hell setup` any time to see this checklist."
        ))
        .colour(0xe74c3c)
}

/// Run the check and post it if the set of problems changed since the last report.
pub async fn report(ctx: &serenity::Context, data: &Data, guild_id: GuildId) -> Result<()> {
    let problems = problems(ctx, data, guild_id).await?;
    let fingerprint = problems.join("\n");
    let last = data.db.guild(guild_id.get()).await?.last_setup_hash;
    if !should_report(last.as_deref(), &fingerprint) {
        return Ok(());
    }
    data.db
        .set_setup_hash(guild_id.get(), Some(&fingerprint))
        .await?;
    send(
        ctx,
        data,
        guild_id,
        CreateMessage::new().embed(embed(&problems)),
    )
    .await;
    Ok(())
}

/// Post when the problems changed, except "all fine" when nothing was ever reported.
pub fn should_report(last: Option<&str>, fingerprint: &str) -> bool {
    let last_was_ok = last.is_none_or(str::is_empty);
    last != Some(fingerprint) && !(fingerprint.is_empty() && last_was_ok)
}

/// Naughty list channel → system channel → first writable channel → DM the owner.
async fn send(ctx: &serenity::Context, data: &Data, guild_id: GuildId, msg: CreateMessage) {
    let preferred = data
        .db
        .guild(guild_id.get())
        .await
        .ok()
        .and_then(|g| g.naughty_channel_id);
    let (candidates, owner) = {
        let Some(g) = ctx.cache.guild(guild_id) else {
            return;
        };
        let me = g.members.get(&ctx.cache.current_user().id);
        let mut text: Vec<_> = g
            .channels
            .values()
            .filter(|c| c.kind == ChannelType::Text)
            .collect();
        text.sort_by_key(|c| c.position);
        let writable = text
            .into_iter()
            .filter(|c| me.is_some_and(|m| g.user_permissions_in(c, m).send_messages()))
            .map(|c| c.id);
        let candidates: Vec<ChannelId> = preferred
            .map(|c| ChannelId::new(c as u64))
            .into_iter()
            .chain(g.system_channel_id)
            .chain(writable)
            .collect();
        (candidates, g.owner_id)
    };
    for ch in candidates {
        if ch.send_message(ctx, msg.clone()).await.is_ok() {
            return;
        }
    }
    if let Err(e) = owner.direct_message(ctx, msg).await {
        tracing::warn!(%guild_id, "couldn't deliver setup notice anywhere: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fine() -> Facts {
        Facts {
            role: Setting::Present(()),
            voice: Setting::Present(ChannelType::Voice),
            rules: Setting::Present(()),
            naughty: Setting::Present(()),
            grotto: Setting::Present(()),
            shame: Setting::Present(()),
            bot_is_admin: Some(true),
            jev: true,
            whisper: true,
        }
    }

    fn check(f: impl FnOnce(&mut Facts)) -> Vec<String> {
        let mut facts = fine();
        f(&mut facts);
        checklist(&facts)
    }

    #[test]
    fn all_set_up_is_empty() {
        assert!(checklist(&fine()).is_empty());
        assert!(check(|f| f.voice = Setting::Present(ChannelType::Stage)).is_empty());
        assert!(
            check(|f| f.bot_is_admin = None).is_empty(),
            "unknown isn't a problem"
        );
        assert!(
            check(|f| (f.voice, f.whisper) = (Setting::Unset, false)).len() == 1,
            "no Whisper only matters with a voice channel"
        );
    }

    #[test]
    fn each_problem_has_its_fix() {
        let one = |f: fn(&mut Facts)| {
            let p = check(f);
            assert_eq!(p.len(), 1, "{p:?}");
            p[0].clone()
        };
        assert!(one(|f| f.role = Setting::Unset).starts_with("No participant role"));
        assert!(
            one(|f| f.role = Setting::Deleted).contains("role was deleted → `/hell setup role")
        );
        assert!(one(|f| f.rules = Setting::Unset).starts_with("No rules channel → `/hell setup`"));
        assert!(
            one(|f| f.naughty = Setting::Deleted)
                .starts_with("The naughty list channel was deleted")
        );
        assert!(one(|f| f.grotto = Setting::Unset).contains("grotto_channel:#channel"));
        assert!(one(|f| f.shame = Setting::Unset).starts_with("No shame role → `/hell setup`"));
        assert!(one(|f| f.shame = Setting::Deleted).starts_with("The shame role was deleted"));
        assert!(one(|f| f.voice = Setting::Unset).starts_with("No voice channel"));
        assert!(one(|f| f.voice = Setting::Deleted).starts_with("The voice channel was deleted"));
        assert!(
            one(|f| f.voice = Setting::Present(ChannelType::Text))
                .contains("isn't a voice channel")
        );
        assert!(one(|f| f.bot_is_admin = Some(false)).contains("Administrator"));
        assert!(one(|f| f.jev = false).contains("JEV_API_KEY"));
        assert!(one(|f| f.whisper = false).contains("WHISPER_MODEL"));
    }

    #[test]
    fn settings_resolve() {
        assert_eq!(Setting::of(None, |_| Some(1)), Setting::Unset);
        assert_eq!(Setting::of(Some(5), |_| None::<u8>), Setting::Deleted);
        assert_eq!(
            Setting::of(Some(5), |id| Some(id * 2)),
            Setting::Present(10)
        );
    }

    #[test]
    fn reports_only_changes() {
        assert!(should_report(None, "a"));
        assert!(!should_report(Some("a"), "a"));
        assert!(should_report(Some("a"), "b"));
        assert!(should_report(Some("a"), ""), "fixed: say so");
        assert!(!should_report(None, ""), "fine from the start: stay quiet");
        assert!(!should_report(Some(""), ""));
    }
}
