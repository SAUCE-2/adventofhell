//! Routes Discord events: everything is logged, punishments are enforced, the voice monitor is
//! kept in its channel, joining or leaving it starts the rules about that, and whoever deafens the
//! bot is timed out.

use anyhow::Result;
use poise::serenity_prelude::{self as serenity, ChannelId, FullEvent, GuildId, VoiceState};

use crate::app::Data;
use crate::participant::is_participant;
use crate::voice::monitor;
use crate::{deafen, punish, rules, setup, stats};

pub async fn handle(ctx: &serenity::Context, event: &FullEvent, data: &Data) -> Result<()> {
    // Log everything first, whatever happens next.
    stats::capture::capture(ctx, event, data).await;
    match event {
        FullEvent::GuildCreate { guild, .. } => {
            spawn_report(ctx, data, guild.id);
            let (ctx, data, guild_id) = (ctx.clone(), data.clone(), guild.id);
            tokio::spawn(async move { monitor::ensure(&ctx, &data, guild_id).await });
        }
        FullEvent::GuildRoleDelete { guild_id, .. } => spawn_report(ctx, data, *guild_id),
        FullEvent::ChannelDelete { channel, .. } => spawn_report(ctx, data, channel.guild_id),
        FullEvent::Message { new_message } if !new_message.author.bot => {
            // A timed-out winner's message is deleted, so it picks nobody.
            if !punish::on_message(ctx, data, new_message).await? {
                rules::quiz::on_message(ctx, data, new_message).await?;
                rules::grotto::on_message(ctx, data, new_message).await?;
            }
        }
        FullEvent::ReactionAdd { add_reaction } => {
            punish::on_reaction(ctx, data, add_reaction).await?;
            rules::grotto::on_reaction(ctx, data, add_reaction).await?;
        }
        FullEvent::VoiceStateUpdate { old, new } => on_voice(ctx, data, old.as_ref(), new).await?,
        _ => {}
    }
    Ok(())
}

fn spawn_report(ctx: &serenity::Context, data: &Data, guild_id: GuildId) {
    let (ctx, data) = (ctx.clone(), data.clone());
    tokio::spawn(async move {
        if let Err(e) = setup::report(&ctx, &data, guild_id).await {
            tracing::warn!(%guild_id, "setup report failed: {e:#}");
        }
    });
}

async fn on_voice(
    ctx: &serenity::Context,
    data: &Data,
    old: Option<&VoiceState>,
    new: &VoiceState,
) -> Result<()> {
    let Some(guild_id) = new.guild_id else {
        return Ok(());
    };
    let old_ch = old.and_then(|o| o.channel_id);
    if new.user_id == ctx.cache.current_user().id {
        deafen::check(ctx, data, guild_id, old, new);
        // Moved or kicked out of the monitored channel: go back.
        if new.channel_id != data.monitor.listening_in(guild_id) {
            let (ctx, data) = (ctx.clone(), data.clone());
            tokio::spawn(async move { monitor::ensure(&ctx, &data, guild_id).await });
        }
        return Ok(());
    }
    if new.member.as_ref().is_some_and(|m| m.user.bot) {
        return Ok(());
    }
    if let Some(old) = old.filter(|o| o.channel_id.is_some() && new.channel_id.is_some()) {
        let (was, now) = ((old.mute, old.deaf), (new.mute, new.deaf));
        // Logged, not returned: the sync below must still put it back.
        if let Err(e) = punish::on_lift(ctx, data, guild_id, new.user_id, was, now).await {
            tracing::warn!(%guild_id, user = %new.user_id, "bypass handling failed: {e:#}");
        }
    }
    if new.channel_id.is_some() {
        // Back in VC: what they owe starts now.
        punish::collect_owed(ctx, data, guild_id, new.user_id).await?;
        // Also on mute/deafen toggles: an admin can't lift their own punishment.
        punish::sync(ctx, data, guild_id, new.user_id).await?;
    }
    if old_ch == new.channel_id {
        if let Some(ch) = new.channel_id
            && is_self_unmute(old.map(|o| o.self_mute), new.self_mute, new.mute)
        {
            on_unmuted(ctx, data, guild_id, new, ch).await?;
        }
        return Ok(()); // mute/deafen/stream toggles
    }
    if let Some(ch) = old_ch {
        data.monitor.user_left(guild_id, new.user_id, ch);
    }
    // Before the bot might leave an empty VC below, while it can still say it heard them.
    let left = on_left(ctx, data, guild_id, new, old_ch).await;
    // Someone came or went: make sure the bot's still in the monitored channel.
    let (c, d) = (ctx.clone(), data.clone());
    tokio::spawn(async move { monitor::ensure(&c, &d, guild_id).await });
    let monitored_participant = left?;
    if let Some(joined) = new.channel_id.filter(|&c| monitored_participant == Some(c)) {
        rules::on_join(ctx, data, guild_id, new.user_id, joined);
    }
    Ok(())
}

/// Whether a voice update in the same channel is the member unmuting themselves while able to
/// speak (not server-muted).
fn is_self_unmute(old_self_mute: Option<bool>, new_self_mute: bool, new_server_mute: bool) -> bool {
    old_self_mute == Some(true) && !new_self_mute && !new_server_mute
}

async fn on_unmuted(
    ctx: &serenity::Context,
    data: &Data,
    guild_id: GuildId,
    new: &VoiceState,
    channel: ChannelId,
) -> Result<()> {
    let Some(monitored) = data.db.guild(guild_id.get()).await?.voice_channel_id else {
        return Ok(());
    };
    if channel.get() as i64 != monitored {
        return Ok(());
    }
    let roles = new.member.as_ref().map(|m| m.roles.as_slice());
    if is_participant(ctx, data, guild_id, new.user_id, roles).await? {
        rules::on_unmute(ctx, data, guild_id, new.user_id, channel);
    }
    Ok(())
}

/// Check the rules about leaving if a participant left the monitored channel (`old_ch`).
/// Returns the monitored channel if they're a participant, for the rules about joining it.
async fn on_left(
    ctx: &serenity::Context,
    data: &Data,
    guild_id: GuildId,
    new: &VoiceState,
    old_ch: Option<ChannelId>,
) -> Result<Option<ChannelId>> {
    let Some(monitored) = data.db.guild(guild_id.get()).await?.voice_channel_id else {
        return Ok(None);
    };
    let monitored = ChannelId::new(monitored as u64);
    let roles = new.member.as_ref().map(|m| m.roles.as_slice());
    if !is_participant(ctx, data, guild_id, new.user_id, roles).await? {
        return Ok(None);
    }
    if old_ch == Some(monitored) {
        rules::on_leave(ctx, data, guild_id, new.user_id, monitored).await?;
    }
    Ok(Some(monitored))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_self_unmute_without_server_mute_counts() {
        assert!(is_self_unmute(Some(true), false, false));
        assert!(!is_self_unmute(None, false, false));
        assert!(!is_self_unmute(Some(false), false, false));
        assert!(!is_self_unmute(Some(false), true, false));
        assert!(!is_self_unmute(Some(true), true, false));
        assert!(!is_self_unmute(Some(true), false, true));
    }
}
