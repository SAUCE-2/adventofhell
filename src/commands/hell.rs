use anyhow::{Context as _, Result};
use poise::CreateReply;
use poise::serenity_prelude::{
    self as serenity, Channel, ChannelId, ChannelType, CreateAllowedMentions, CreateChannel,
    EditRole, GuildId, PermissionOverwrite, PermissionOverwriteType, Permissions, Role, RoleId,
};

use crate::app::Ctx;
use crate::db::SetupChanges;
use crate::voice::monitor;
use crate::{punish, rules, setup};

fn guild(ctx: Ctx<'_>) -> Result<GuildId> {
    ctx.guild_id().context("use this in a server")
}

/// Advent of Hell: a new stupid Christmas rule every day.
#[poise::command(
    slash_command,
    guild_only,
    subcommands("setup", "pardon"),
    subcommand_required
)]
pub async fn hell(_ctx: Ctx<'_>) -> Result<()> {
    Ok(())
}

/// Show the setup checklist, set things, and make the text channels and shame role that are
/// missing.
#[poise::command(slash_command, required_permissions = "ADMINISTRATOR")]
async fn setup(
    ctx: Ctx<'_>,
    #[description = "Members with this role take part"] role: Option<Role>,
    #[description = "The voice channel I sit in and listen to"]
    #[channel_types("Voice", "Stage")]
    voice_channel: Option<Channel>,
    #[description = "Where each rule is posted on its first day (made for you if unset)"]
    #[channel_types("Text")]
    rules_channel: Option<Channel>,
    #[description = "Where rule breaks and punishments are posted (made for you if unset)"]
    #[channel_types("Text")]
    naughty_channel: Option<Channel>,
    #[description = "Where rules that need posting things happen (made for you if unset)"]
    #[channel_types("Text")]
    grotto_channel: Option<Channel>,
) -> Result<()> {
    let guild_id = guild(ctx)?;
    let data = ctx.data();
    let sctx = ctx.serenity_context();
    ctx.defer_ephemeral().await.ok();
    let id = |c: Option<Channel>| c.map(|c| c.id().get());
    let mut changes = SetupChanges {
        participant_role: role.map(|r| r.id.get()),
        voice_channel: id(voice_channel),
        rules_channel: id(rules_channel),
        naughty_channel: id(naughty_channel),
        grotto_channel: id(grotto_channel),
        shame_role: None,
    };
    let gcfg = data.db.guild(guild_id.get()).await?;
    let exists = |c: Option<i64>| {
        c.is_some_and(|c| {
            sctx.cache
                .guild(guild_id)
                .is_some_and(|g| g.channels.contains_key(&ChannelId::new(c as u64)))
        })
    };
    // Only the bot posts in the rules and naughty list channels; anyone can react.
    for (slot, current, name, read_only) in [
        (
            &mut changes.rules_channel,
            gcfg.rules_channel_id,
            "rules",
            true,
        ),
        (
            &mut changes.naughty_channel,
            gcfg.naughty_channel_id,
            "naughty-list",
            true,
        ),
        (
            &mut changes.grotto_channel,
            gcfg.grotto_channel_id,
            "grotto",
            false,
        ),
    ] {
        if slot.is_none() && !exists(current) {
            *slot = Some(make_channel(sctx, guild_id, name, read_only).await?.get());
        }
    }
    let shame_exists = gcfg.shame_role_id.is_some_and(|r| {
        sctx.cache
            .guild(guild_id)
            .is_some_and(|g| g.roles.contains_key(&RoleId::new(r as u64)))
    });
    if !shame_exists {
        let role = EditRole::new()
            .name("Shamed")
            .colour(0x8b5a2b)
            .audit_log_reason("AdventOfHell setup");
        let made = guild_id.create_role(sctx, role).await;
        changes.shame_role = Some(made.context("couldn't make the Shamed role")?.id.get());
    }
    if changes
        .rules_channel
        .is_some_and(|c| Some(c as i64) != gcfg.rules_channel_id)
    {
        data.db.clear_announced(guild_id.get()).await?; // post every rule again in the new one
    }
    data.db.apply_setup(guild_id.get(), &changes).await?;
    monitor::ensure(sctx, data, guild_id).await?;
    rules::announce(sctx, data).await?;
    let problems = setup::problems(sctx, data, guild_id).await?;
    // Keep the "changed since last report" fingerprint in sync with what the admin just saw.
    data.db
        .set_setup_hash(guild_id.get(), Some(&problems.join("\n")))
        .await?;
    ctx.send(
        CreateReply::default()
            .embed(setup::embed(&problems))
            .ephemeral(true),
    )
    .await?;
    Ok(())
}

async fn make_channel(
    ctx: &serenity::Context,
    guild_id: GuildId,
    name: &str,
    read_only: bool,
) -> Result<ChannelId> {
    let mut create = CreateChannel::new(name).kind(ChannelType::Text);
    if read_only {
        create = create.permissions([PermissionOverwrite {
            allow: Permissions::empty(),
            deny: Permissions::SEND_MESSAGES
                | Permissions::SEND_MESSAGES_IN_THREADS
                | Permissions::CREATE_PUBLIC_THREADS,
            kind: PermissionOverwriteType::Role(guild_id.everyone_role()),
        }]);
    }
    let channel = guild_id
        .create_channel(ctx, create.audit_log_reason("AdventOfHell setup"))
        .await
        .with_context(|| format!("couldn't make #{name}"))?;
    Ok(channel.id)
}

/// End all of someone's punishments early.
#[poise::command(slash_command, required_permissions = "ADMINISTRATOR")]
async fn pardon(ctx: Ctx<'_>, user: serenity::User) -> Result<()> {
    let guild_id = guild(ctx)?;
    let done = punish::pardon(
        ctx.serenity_context(),
        ctx.data(),
        guild_id,
        user.id,
        ctx.author().id,
    )
    .await?;
    let text = if done {
        format!("<@{}> is free to go. 🎁", user.id)
    } else {
        format!("<@{}> isn't being punished.", user.id)
    };
    ctx.send(
        CreateReply::default()
            .content(text)
            .ephemeral(true)
            .allowed_mentions(CreateAllowedMentions::new()),
    )
    .await?;
    Ok(())
}
