# AGENTS.md

## Branches and pull requests

- **Never push directly to `main`.** Always create a branch and open a pull request, even for small
  fixes or docs changes. `main` is protected by a GitHub ruleset: CI runs on PRs, and every push to
  `main` publishes the container image the bot auto-updates from.
- Enable the local pre-push hook to guard against accidental pushes to `main`:
  `git config core.hooksPath .githooks`.

## Commit messages

Use [Conventional Commits](https://www.conventionalcommits.org/en/v1.0.0/) for every commit:

```
<type>(<optional scope>): <short imperative summary>

<optional body>

<optional footer(s)>
```

- Types: `feat`, `fix`, `docs`, `style`, `refactor`, `perf`, `test`, `build`, `ci`, `chore`, `revert`.
- Keep the summary lowercase, imperative, and under ~72 characters, with no trailing period.
- Mark breaking changes with `!` after the type/scope (e.g. `feat(api)!: ...`) and/or a `BREAKING CHANGE:` footer.

## How to make changes

Follow the `ub-mode` skill (`.claude/skills/ub-mode/SKILL.md`, vendored from
[unclebob/ub-mode](https://github.com/unclebob/ub-mode) at `3da62bf`) for every code change, not
only when `/ub-mode` is invoked. Its quality gates ([crapper](https://github.com/unclebob/crapper),
[dryer](https://github.com/unclebob/dryer), [mutator](https://github.com/unclebob/mutator)) all
support Rust.

One exception to the skill: never push directly to `main`; always push to a branch and open a pull
request.

## The repo is public

Tests, examples, docs and commit messages use made-up characters (e.g. Tinsel McGee, Holly
Sprocket, Dasher Bloggs), never real server members, usernames, Discord IDs, hostnames or
anything from the server itself. Rules are public too, so anyone can read ahead.

## Adding a rule

Rules live in code, one entry each in [`src/rules/list.rs`](src/rules/list.rs); its header says how
to add one. A rule needs a [`Check`](src/rules/mod.rs) saying how it's judged. If none fits, add a
variant and handle it in `src/rules/mod.rs`, with a test. Admins only choose punishments
(`/punishment`), never rules.

## Glossary

- **Participant**: a member holding the guild's participant role. Only participants are checked,
  punished and logged.
- **Rule**: one of the stupid Christmas rules in `src/rules/list.rs`. Each starts on its day and
  stays in force (they stack) until its `until` day, or to the end.
- **Check**: how a rule is judged, e.g. `SayOnJoin`: on joining the monitored VC, say something
  within a time limit, judged by Jev from the transcripts.
- **Punishment**: what breaking a rule does: a **timeout** (the bot deletes their messages and
  reactions and server-mutes and deafens them in VC), a **mute** or a **deafen**, each for a while,
  or a **disconnect** from VC. Each rule has a default; admins can choose another with
  `/punishment set`. The bot enforces them itself, the same for everyone, owner and admins
  included. The ones that last are **penalties** in the code.
- **Monitored channel**: the one voice channel the bot sits in and listens to while anyone else
  is in it. Whoever joins it empty brings the bot in; their time to speak starts once it can hear.
- **Rules channel**: where each rule is posted on its first day.
- **Naughty list**: the channel where every rule break and its punishment is posted.
- **Grotto**: the channel for rules that need people to post things, e.g. where the winner of
  Santa's quiz pings who to punish.
- **Activity log**: the raw record of everything participants do, for Wrapped and the awards at
  the end. Nothing about anyone else is logged.
