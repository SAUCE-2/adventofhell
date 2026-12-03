<img src="assets/icon.svg" width="64" height="64" alt="">

# AdventOfHell 🎄

A Discord bot with a new stupid Christmas rule every day of December. Rules stack: once one starts,
it stays. Break one and the bot punishes you and puts you on the naughty list.

Only members with the participant role take part. The bot sits in one voice channel, transcribes
what participants say there locally with [Whisper](https://github.com/ggerganov/whisper.cpp), and
asks [Jev](https://typesafe.ai) about the rules that need judging. Messages are checked too.
Everything participants do is logged for the end-of-month Wrapped and awards.

## Rules

Rules live in code, in [`src/rules/list.rs`](src/rules/list.rs) (see [CLAUDE.md](CLAUDE.md) for how
to add one). Each is posted in the rules channel on its first day.

| # | From | Rule | Default punishment |
|---|---|---|---|
| 1 | 1 Dec | Every time you join the VC, say "Jingle Bells" within 30 seconds | Disconnected from VC |
| 2 | 2 Dec | Once a day, with 3+ participants in the VC, the bot plays Last Christmas and secretly picks one to sing the first chorus | Server-muted for 1m |
| 3 | 3 Dec | Every 15–60 minutes the bot rings sleigh bells in the VC; after they stop, 5 seconds to finish talking, then everyone there stays silent for 10 seconds | Timed out for 10s |
| 4 | 4 Dec | Every message in ALL CAPS | Timed out for 1m |
| 5 | 5 Dec | Never say or type "yes" or "no" | Timed out for 30s |
| 6 | 6 Dec | Every message has a festive emoji | Timed out for 1m |
| 7 | 7 Dec | Every time you join the VC, also say "Ho ho ho" within 30 seconds | Disconnected from VC |
| 8 | 8 Dec | Never say or type "like" | Timed out for 30s |
| 9 | 9 Dec | No message over 12 words | Timed out for 1m |
| 10 | 10 Dec | No swearing, out loud or in chat | Timed out for 1m |
| 11 | 11 Dec | No full stops in messages | Timed out for 1m |
| 12 | 12 Dec | Never say or type "OK" or "okay" | Timed out for 30s |
| 13 | 13 Dec | Never say or type "what" | Timed out for 30s |

Words are matched in what Whisper hears and in messages, whole words only. Mentions, custom emoji
and links don't count towards ALL CAPS or full stops. One message or sentence breaks at most one
rule: the first in the list.

## Punishments

Every rule has a default punishment, and admins can choose another with `/punishment set`:

- **Timeout**: until it ends, the bot deletes your messages and reactions and server-mutes and
  deafens you in VC.
- **Mute** or **deafen**: server-muted or server-deafened in VC until it ends.
- **Disconnect**: kicked out of VC.

The bot enforces them itself rather than using Discord's timeout, so they work on everyone, the
owner and admins included. Server-deafening the bot times you out for a minute. Lifting someone's
punishment server mute or deafen doesn't work: the bot puts it back and doubles their time left.

## Channels

`/hell setup` makes any of these that aren't set:

- **#rules**: each rule, posted on its first day. Only the bot posts here.
- **#naughty-list**: every rule break, who did it, why and the punishment. Only the bot posts here.
- **#grotto**: for rules that need people to post things.

## Commands

All of these need **Administrator** apart from `/status`.

| Command | What it does |
|---|---|
| `/hell setup [role] [voice_channel] [rules_channel] [naughty_channel] [grotto_channel]` | Setup checklist; sets what's given and makes the text channels that are missing |
| `/hell pardon <user>` | End all of someone's punishments early |
| `/punishment set <rule> <kind> [duration]` | Choose what breaking a rule does, e.g. `timeout 15m` |
| `/punishment list` | Every rule's punishment |
| `/punishment reset <rule>` | Back to the rule's default |
| `/status` | Uptime, whether it's listening, and how many rules were kept and broken |

## Privacy

Only participants are checked, punished and logged. Audio from everyone else in the channel is
dropped without being transcribed.

- **Sent to Jev:** transcripts of what a participant said while a rule checks it, with their
  display name. Audio never leaves your server.
- **Posted publicly:** each rule break in the naughty list, with what was heard, or a link to the message.
- **Stored in the bot's database:** the activity log: participants' messages, reactions, voice
  joins, presence, transcripts, rule checks and punishments. Treat it as private.

## Running it

Needs a Discord bot with the **Server Members**, **Presence** and **Message Content** intents, invited
with Administrator, and a Jev API key.

On the Steam Machine (or any Linux box with rootless Podman):

```sh
curl -fsSL https://raw.githubusercontent.com/SAUCE-2/adventofhell/main/deploy/steam-machine/install.sh | bash
# fill in ~/adventofhell/.env, then run it again
```

It runs the image from GHCR as a Podman Quadlet service, updated within 2 minutes of each merge to
`main`. The rules' sounds aren't in the repo or image: each is `sounds/<rule number>.mp3` in the
data volume (`2.mp3` the karaoke backing track, `3.mp3` the sleigh bells), copied in with e.g.
`podman cp 3.mp3 adventofhell:/data/sounds/`. A rule whose sound is missing doesn't play. Elsewhere, `docker compose up -d` with a filled-in `.env` (see [`.env.example`](.env.example)).

Developing: `./dev.sh cargo test` builds and tests inside a toolchain image; `cargo test` works
directly with cmake, clang and libopus installed.
