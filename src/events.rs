//! Routes Discord events: everything is logged, punishments are enforced, the voice monitor is
//! kept in its channel, joining it starts the rules about joining, and whoever deafens the bot is
//! timed out.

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
            }
        }
        FullEvent::ReactionAdd { add_reaction } => {
            punish::on_reaction(ctx, data, add_reaction).await?;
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
        // Also on mute/deafen toggles: an admin can't lift their own punishment.
        punish::sync(ctx, data, guild_id, new.user_id).await?;
    }
    if old_ch == new.channel_id {
        return Ok(()); // mute/deafen/stream toggles
    }
    if let Some(ch) = old_ch {
        data.monitor.user_left(guild_id, new.user_id, ch);
    }
    // Someone came or went: make sure the bot's still in the monitored channel.
    let (c, d) = (ctx.clone(), data.clone());
    tokio::spawn(async move { monitor::ensure(&c, &d, guild_id).await });
    let Some(joined) = new.channel_id else {
        return Ok(());
    };
    let monitored = data
        .db
        .guild(guild_id.get())
        .await?
        .voice_channel_id
        .map(|c| ChannelId::new(c as u64));
    let roles = new.member.as_ref().map(|m| m.roles.as_slice());
    if monitored == Some(joined) && is_participant(ctx, data, guild_id, new.user_id, roles).await? {
        rules::on_join(ctx, data, guild_id, new.user_id, joined);
    }
    Ok(())
}
