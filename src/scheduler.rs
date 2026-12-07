//! Background work: loops ending punishments, watching the voice monitor and announcing rules.

use std::time::Duration;

use anyhow::Result;
use poise::serenity_prelude as serenity;

use crate::app::Data;
use crate::voice::monitor;
use crate::{punish, rules};

pub fn spawn_loops(ctx: serenity::Context, data: Data) {
    let (c, d) = (ctx.clone(), data.clone());
    tokio::spawn(every(Duration::from_secs(1), move || {
        let (c, d) = (c.clone(), d.clone());
        async move { punish::sweep(&c, &d).await }
    }));
    let (c, d) = (ctx.clone(), data.clone());
    tokio::spawn(every(Duration::from_secs(60), move || {
        let (c, d) = (c.clone(), d.clone());
        async move { rules::announce(&c, &d).await }
    }));
    let (c, d) = (ctx.clone(), data.clone());
    tokio::spawn(every(Duration::from_secs(60), move || {
        let (c, d) = (c.clone(), d.clone());
        async move { rules::hot_potato::unshame(&c, &d).await }
    }));
    let (c, d) = (ctx.clone(), data.clone());
    tokio::spawn(every(Duration::from_secs(30), move || {
        let (c, d) = (c.clone(), d.clone());
        async move { rules::hot_potato::tick(&c, &d).await }
    }));
    let (c, d) = (ctx.clone(), data.clone());
    tokio::spawn(every(Duration::from_secs(30), move || {
        let (c, d) = (c.clone(), d.clone());
        async move { rules::karaoke::tick(&c, &d).await }
    }));
    let (c, d) = (ctx.clone(), data.clone());
    tokio::spawn(every(Duration::from_secs(30), move || {
        let (c, d) = (c.clone(), d.clone());
        async move { rules::bells::tick(&c, &d).await }
    }));
    let (c, d) = (ctx.clone(), data.clone());
    tokio::spawn(every(Duration::from_secs(30), move || {
        let (c, d) = (c.clone(), d.clone());
        async move { rules::quiz::tick(&c, &d).await }
    }));
    let (c, d) = (ctx.clone(), data.clone());
    tokio::spawn(every(Duration::from_secs(30), move || {
        let (c, d) = (c.clone(), d.clone());
        async move { rules::santa_says::tick(&c, &d).await }
    }));
    let (c, d) = (ctx.clone(), data.clone());
    tokio::spawn(every(Duration::from_secs(30), move || {
        let (c, d) = (c.clone(), d.clone());
        async move { rules::mistletoe::tick(&c, &d).await }
    }));
    let (c, d) = (ctx.clone(), data.clone());
    tokio::spawn(every(Duration::from_secs(30), move || {
        let (c, d) = (c.clone(), d.clone());
        async move { rules::boxing_day::tick(&c, &d).await }
    }));
    tokio::spawn(every(Duration::from_secs(30), move || {
        let (c, d) = (ctx.clone(), data.clone());
        async move { monitor::ensure_all(&c, &d).await }
    }));
}

async fn every<F, Fut>(period: Duration, mut f: F)
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<()>>,
{
    let mut interval = tokio::time::interval(period);
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        interval.tick().await;
        if let Err(e) = f().await {
            tracing::warn!("background loop error: {e:#}");
        }
    }
}
