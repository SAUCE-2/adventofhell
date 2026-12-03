use anyhow::{Context, Result};
use chrono_tz::Tz;

/// Process-wide settings from the environment.
#[derive(Clone, Debug)]
pub struct Config {
    pub discord_token: String,
    /// Register slash commands in this guild only (instant updates while developing).
    pub dev_guild_id: Option<u64>,
    pub database_url: String,
    pub whisper_model: String,
    pub jev_api_key: Option<String>,
    /// The rules' sounds, kept out of the public repo and image: `<rule number>.mp3` each, e.g.
    /// `3.mp3` for rule 3.
    pub sounds_dir: String,
    /// Timezone that defines "today": which rules are in force, and the activity log's `day`.
    pub tz: Tz,
}

impl Config {
    pub fn from_env() -> Result<Self> {
        Self::from_vars(|k| std::env::var(k).ok())
    }

    /// Parse from any variable source (the environment, or a map in tests). Blank = unset.
    pub fn from_vars(get: impl Fn(&str) -> Option<String>) -> Result<Self> {
        let var = |k: &str| get(k).filter(|v| !v.trim().is_empty());
        Ok(Self {
            discord_token: var("DISCORD_TOKEN").context("DISCORD_TOKEN is not set")?,
            dev_guild_id: var("DEV_GUILD_ID")
                .map(|v| v.trim().parse())
                .transpose()
                .context("DEV_GUILD_ID must be a number")?,
            database_url: var("DATABASE_URL")
                .unwrap_or_else(|| "sqlite://data/adventofhell.db".into()),
            whisper_model: var("WHISPER_MODEL")
                .unwrap_or_else(|| "models/ggml-large-v3-turbo-q5_0.bin".into()),
            jev_api_key: var("JEV_API_KEY"),
            sounds_dir: var("SOUNDS_DIR").unwrap_or_else(|| "data/sounds".into()),
            tz: var("BOT_TZ")
                .unwrap_or_else(|| "Europe/London".into())
                .parse()
                .map_err(|e| anyhow::anyhow!("BOT_TZ is not a valid timezone: {e}"))?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn parse(vars: &[(&str, &str)]) -> Result<Config> {
        let m: HashMap<String, String> = vars
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        Config::from_vars(|k| m.get(k).cloned())
    }

    #[test]
    fn defaults_and_errors() {
        let c = parse(&[("DISCORD_TOKEN", "t"), ("JEV_API_KEY", " ")]).unwrap();
        assert_eq!(c.discord_token, "t");
        assert_eq!(c.dev_guild_id, None);
        assert_eq!(c.jev_api_key, None, "blank is unset");
        assert_eq!(c.database_url, "sqlite://data/adventofhell.db");
        assert_eq!(c.tz, chrono_tz::Europe::London);
        assert_eq!(c.sounds_dir, "data/sounds");

        let c = parse(&[
            ("DISCORD_TOKEN", "t"),
            ("DEV_GUILD_ID", "12"),
            ("BOT_TZ", "UTC"),
        ])
        .unwrap();
        assert_eq!(c.dev_guild_id, Some(12));
        assert_eq!(c.tz, chrono_tz::UTC);

        assert!(parse(&[]).is_err());
        assert!(parse(&[("DISCORD_TOKEN", "t"), ("DEV_GUILD_ID", "x")]).is_err());
        assert!(parse(&[("DISCORD_TOKEN", "t"), ("BOT_TZ", "Mars/Base")]).is_err());
    }
}
