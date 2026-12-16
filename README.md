<img src="assets/icon.svg" width="64" height="64" alt="">

# AdventOfHell 🎄

A Discord bot with a new stupid Christmas rule every day of December. Rules stack: once one starts,
it stays. Break one and the bot punishes you and puts you on the naughty list.

Only members with the participant role take part. The bot sits in one voice channel, transcribes
what participants say there locally with [Whisper](https://github.com/ggerganov/whisper.cpp), and
asks [Jev](https://typesafe.ai) whether they kept each rule. Everything participants do is logged
for the end-of-month Wrapped and awards.

## Rules

Rules live in code, in [`src/rules/list.rs`](src/rules/list.rs) (see [CLAUDE.md](CLAUDE.md) for how
to add one). Each is posted in the rules channel on its first day. Periodic VC rules share one
timer per server: every 30–90 minutes while participants are in VC, one eligible periodic rule is
picked at random, so adding more rules adds variety without spamming.

| # | From | Rule | Default punishment |
|---|---|---|---|
| 1 | 1 Dec | Every time you join the VC, say "Jingle Bells" within 30 seconds | Disconnected from VC |
| 2 | 2 Dec | Once a day, with 3+ participants in the VC, the bot plays Last Christmas and secretly picks one to sing the first chorus | Server-muted for 1m |
| 3 | 3 Dec | Every so often the bot rings sleigh bells in the VC; after they stop, 5 seconds to finish talking, then everyone there stays silent for 10 seconds | Timed out for 10s |
| 4 | 4 Dec | Every so often Santa asks a Christmas trivia question in the VC; the first to answer it right out loud within 20 seconds has 5 minutes to ping someone in the grotto, who gets the punishment (needs the grotto channel set) | Server-muted for 30s (whoever is picked) |
| 5 | 5 Dec | Every so often Santa gives an order in the VC; if it starts with "Santa says" (half do; the rest are traps, most of which sound close, and a real one may be followed by another without it), everyone there does it out loud within 10 seconds, and if not, nobody may | Server-muted for 30s |
| 6 | 6 Dec | Every so often the bot hangs mistletoe over two people in the VC and pings them in the grotto; each has 30 seconds to say something genuinely nice to the other, out loud | Timed out for 1m |
| 7 | 7 Dec | Every time you leave the VC, say "Merry Christmas" in the 30 seconds before you go | Timed out for 5m |
| 8 | 8 Dec | Once a day, with 3+ participants in the VC, the bot secretly DMs one the hot potato and a phrase; getting someone else to say it passes it on, and whoever holds it after 5–10 minutes gets the Shamed role for a week, making their punishments half as long again | Timed out for 1m |
| 9 | 9 Dec | Every so often the bot puts two people in the VC in a boxing bout and pings them in the grotto; each has 30 seconds to say the meanest thing they can about the other, out loud, and whoever is less mean loses, as does anyone who isn't mean at all (slurs don't count) | Disconnected from VC |
| 10 | 10 Dec | Every so often the bot calls a toast to Santa in the VC; everyone there has 15 seconds to raise a toast out loud, and anyone who misses — plus whoever's last to toast when at least two do — is punished | Server-muted for 30s |
| 11 | 11 Dec | Every so often the bot picks one person in the VC and drops a Christmas word in the grotto; they have 20 seconds to drop a 2-line Christmas rhyme using it, out loud | Server-muted for 1m |
| 12 | 12 Dec | Once a day the bot calls for a photo of something specific in the grotto; everyone has 6 hours to post one there (needs the grotto channel set) | Timed out for 5m |
| 13 | 13 Dec | Once a week, before Sunday night, everyone must post a short Christmas wish, poem or haiku to Santa in the grotto (needs the grotto channel set) | Timed out for 10m |
| 14 | 14 Dec | Once a day the bot drops a 🎄 in the grotto; everyone has 6 hours to react to it with 🎄 (needs the grotto channel set) | Timed out for 2m |
| 15 | 15 Dec | Every so often the bot drops the first line of a classic Christmas song in the grotto; everyone in the VC has 15 seconds to sing or say the next line out loud | Server-muted for 30s |
| 16 | 16 Dec | Every so often the bot picks one person in the VC and drops a Christmas category in the grotto; they have 15 seconds to name 3 things that fit it, out loud | Server-muted for 30s |
| 17 | 17 Dec | Every so often the bot calls dead air in the VC; for 30 seconds, the VC cannot go silent for more than 3 seconds or everyone there is punished | Timed out for 30s |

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
- **Posted publicly:** each rule break in the naughty list, with what was heard.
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
data volume (`2.mp3` the karaoke backing track, `3.mp3` the sleigh bells, `4.mp3` Santa's intro before each question, `5.mp3` his intro before each order), copied in with e.g.
`podman cp 3.mp3 adventofhell:/data/sounds/`. A rule whose sound is missing doesn't play, except
Santa's quiz and Santa says, which fall back to their own spoken intros. Santa's quiz questions
and orders are spoken by [`scripts/voices.sh`](scripts/voices.sh) into `assets/`. Elsewhere, `docker compose up -d` with a filled-in `.env` (see [`.env.example`](.env.example)).

Developing: `./dev.sh cargo test` builds and tests inside a toolchain image; `cargo test` works
directly with cmake, clang and libopus installed.
