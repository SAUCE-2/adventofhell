use std::fmt::Write as _;

use anyhow::{Context as _, Result, bail};
use poise::CreateReply;
use poise::serenity_prelude::{AutocompleteChoice, CreateAutocompleteResponse, CreateEmbed};

use crate::app::Ctx;
use crate::punish::{Kind, Punishment};
use crate::rules::{self, list::RULES};

/// Choose what breaking each rule does (admin only).
#[poise::command(
    slash_command,
    guild_only,
    required_permissions = "ADMINISTRATOR",
    subcommands("set", "list", "reset"),
    subcommand_required
)]
pub async fn punishment(_ctx: Ctx<'_>) -> Result<()> {
    Ok(())
}

/// Every rule, by number and name, matching what's typed.
async fn rule_choices(_ctx: Ctx<'_>, typed: &str) -> CreateAutocompleteResponse {
    let typed = typed.to_lowercase();
    let choices = RULES
        .iter()
        .map(|r| (format!("{}. {}", r.number(), r.name), r.id))
        .filter(|(label, _)| label.to_lowercase().contains(&typed))
        .take(25)
        .map(|(label, id)| AutocompleteChoice::new(label, id))
        .collect();
    CreateAutocompleteResponse::new().set_choices(choices)
}

fn rule(id: &str) -> Result<&'static rules::Rule> {
    rules::find(id).context("there's no such rule")
}

/// Parse a duration like `30s`, `15m`, `2h` or `1h30m`.
pub fn parse_duration(text: &str) -> Option<u64> {
    let (mut total, mut digits) = (0u64, String::new());
    for c in text
        .trim()
        .to_lowercase()
        .chars()
        .filter(|c| !c.is_whitespace())
    {
        if c.is_ascii_digit() {
            digits.push(c);
            continue;
        }
        let unit = match c {
            's' => 1,
            'm' => 60,
            'h' => 3600,
            'd' => 86_400,
            _ => return None,
        };
        total = total.checked_add(digits.parse::<u64>().ok()?.checked_mul(unit)?)?;
        digits.clear();
    }
    (digits.is_empty() && total > 0).then_some(total)
}

/// Discord's own timeout tops out at 28 days; nothing here needs longer.
const MAX_SECS: u64 = 28 * 86_400;

/// The punishment an admin asked for: a disconnect needs no duration, everything else does.
pub fn punishment_from(kind: Kind, duration: Option<&str>) -> Result<Punishment> {
    let secs = match (kind, duration) {
        (Kind::Disconnect, _) => 0,
        (_, None) => bail!("say how long, e.g. `15m`"),
        (_, Some(d)) => parse_duration(d)
            .filter(|s| *s <= MAX_SECS)
            .context("durations look like 30s, 15m, 2h or 1h30m, up to 28 days")?,
    };
    Ok(Punishment { kind, secs })
}

/// Set a rule's punishment.
#[poise::command(slash_command, required_permissions = "ADMINISTRATOR")]
async fn set(
    ctx: Ctx<'_>,
    #[description = "Which rule"]
    #[autocomplete = "rule_choices"]
    rule_id: String,
    #[description = "What breaking it does"] kind: Kind,
    #[description = "How long, e.g. 30s, 15m, 2h (not needed for a disconnect)"] duration: Option<
        String,
    >,
) -> Result<()> {
    let guild_id = ctx.guild_id().context("use this in a server")?;
    let r = rule(&rule_id)?;
    let p = punishment_from(kind, duration.as_deref())?;
    ctx.data()
        .db
        .set_punishment(guild_id.get(), r.id, Some(p))
        .await?;
    let text = format!(
        "Break rule {} ({}) and you're {p}.{}",
        r.number(),
        r.name,
        post_note(ctx, r).await?
    );
    ctx.send(CreateReply::default().content(text).ephemeral(true))
        .await?;
    Ok(())
}

/// Update the rule's post in the rules channel, and say if it couldn't be.
async fn post_note(ctx: Ctx<'_>, r: &rules::Rule) -> Result<&'static str> {
    let guild_id = ctx.guild_id().context("use this in a server")?;
    let updated = rules::update_post(ctx.serenity_context(), ctx.data(), guild_id, r).await?;
    let posted = r.in_force(ctx.data().today());
    Ok(if updated || !posted {
        ""
    } else {
        " (Couldn't update its post in the rules channel.)"
    })
}

/// Put a rule's punishment back to its default.
#[poise::command(slash_command, required_permissions = "ADMINISTRATOR")]
async fn reset(
    ctx: Ctx<'_>,
    #[description = "Which rule"]
    #[autocomplete = "rule_choices"]
    rule_id: String,
) -> Result<()> {
    let guild_id = ctx.guild_id().context("use this in a server")?;
    let r = rule(&rule_id)?;
    ctx.data()
        .db
        .set_punishment(guild_id.get(), r.id, None)
        .await?;
    let text = format!(
        "Back to the default: break rule {} ({}) and you're {}.{}",
        r.number(),
        r.name,
        r.punishment,
        post_note(ctx, r).await?
    );
    ctx.send(CreateReply::default().content(text).ephemeral(true))
        .await?;
    Ok(())
}

/// What breaking each rule does.
#[poise::command(slash_command, required_permissions = "ADMINISTRATOR")]
async fn list(ctx: Ctx<'_>) -> Result<()> {
    let guild_id = ctx.guild_id().context("use this in a server")?;
    let data = ctx.data();
    let today = data.today();
    let mut text = String::new();
    for r in RULES {
        let p = rules::punishment_for(data, guild_id, r).await;
        let chosen = if p == r.punishment { "" } else { " (chosen)" };
        let when = if r.in_force(today) {
            String::new()
        } else {
            format!(" · from {}", r.from.format("%-d %b"))
        };
        let _ = writeln!(text, "**{}. {}**: {p}{chosen}{when}", r.number(), r.name);
    }
    let embed = CreateEmbed::new()
        .title("⚖️ Punishments")
        .description(text)
        .colour(0xc0392b);
    ctx.send(CreateReply::default().embed(embed).ephemeral(true))
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn punishments_need_a_duration_unless_disconnecting() {
        let p = |kind, d| punishment_from(kind, d).ok();
        assert_eq!(
            p(Kind::Disconnect, None),
            Some(Punishment {
                kind: Kind::Disconnect,
                secs: 0
            })
        );
        assert_eq!(p(Kind::Disconnect, Some("5m")).map(|p| p.secs), Some(0));
        assert_eq!(
            p(Kind::Mute, Some("10s")),
            Some(Punishment {
                kind: Kind::Mute,
                secs: 10
            })
        );
        assert_eq!(p(Kind::Timeout, None), None);
        assert_eq!(p(Kind::Deafen, Some("nope")), None);
        assert_eq!(
            p(Kind::Timeout, Some("28d")).map(|p| p.secs),
            Some(MAX_SECS)
        );
        assert_eq!(p(Kind::Timeout, Some("29d")), None, "longer than 28 days");
    }

    #[test]
    fn durations() {
        assert_eq!(parse_duration("30s"), Some(30));
        assert_eq!(parse_duration("15m"), Some(900));
        assert_eq!(parse_duration(" 1h 30m "), Some(5400));
        assert_eq!(parse_duration("2H"), Some(7200));
        assert_eq!(parse_duration("1d"), Some(86_400));
        assert_eq!(parse_duration("15"), None, "needs a unit");
        assert_eq!(parse_duration("0m"), None);
        assert_eq!(parse_duration("m"), None);
        assert_eq!(parse_duration("5 minutes"), None);
        assert_eq!(parse_duration("99999999999999999999h"), None);
    }
}
