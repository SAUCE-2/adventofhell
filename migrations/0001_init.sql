-- Discord snowflakes are stored as INTEGER (i64); times as RFC3339 UTC text, days as YYYY-MM-DD.

CREATE TABLE guild_config (
    guild_id             INTEGER PRIMARY KEY,
    participant_role_id  INTEGER,            -- only members with this role take part
    voice_channel_id     INTEGER,            -- the one VC the bot sits in and listens to
    rules_channel_id     INTEGER,            -- each rule is announced here on its first day
    naughty_channel_id   INTEGER,            -- every rule break and its punishment is posted here
    grotto_channel_id    INTEGER,            -- where rules that need posting things happen
    last_setup_hash      TEXT
);

-- Punishments that last a while (timeout, mute, deafen). One row per kind per person: a second one
-- of the same kind extends it. `applied`: the bot changed their voice state for it and must undo
-- that, so a row outlives `until` while they're out of VC and can't be unmuted yet.
CREATE TABLE penalties (
    guild_id INTEGER NOT NULL,
    user_id  INTEGER NOT NULL,
    kind     TEXT    NOT NULL,               -- 'timeout', 'mute' or 'deafen'
    until    TEXT    NOT NULL,
    applied  INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (guild_id, user_id, kind)
);

-- An admin's choice of punishment for a rule, instead of the one in its code.
CREATE TABLE punishments (
    guild_id INTEGER NOT NULL,
    rule_id  TEXT    NOT NULL,
    kind     TEXT    NOT NULL,               -- 'timeout', 'mute', 'deafen' or 'disconnect'
    secs     INTEGER NOT NULL,               -- ignored for 'disconnect'
    PRIMARY KEY (guild_id, rule_id)
);

-- Rules already posted in the rules channel.
CREATE TABLE announced_rules (
    guild_id INTEGER NOT NULL,
    rule_id  TEXT    NOT NULL,
    PRIMARY KEY (guild_id, rule_id)
);

-- Raw record of everything that happens, for Wrapped and the awards. See src/stats/.
CREATE TABLE activity_log (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    guild_id    INTEGER NOT NULL,
    user_id     INTEGER,             -- who it's about; NULL for server-wide events
    channel_id  INTEGER,
    kind        TEXT    NOT NULL,    -- message, voice, heard, rule_broken, punished, ...
    participant INTEGER,             -- did the user have the participant role (NULL = unknown)
    data        TEXT    NOT NULL,    -- JSON: the Discord payload, or the bot's own details
    day         TEXT    NOT NULL,    -- YYYY-MM-DD in the bot's timezone
    at          TEXT    NOT NULL     -- RFC3339 UTC
);

CREATE INDEX activity_log_kind ON activity_log (guild_id, kind, day);
CREATE INDEX activity_log_user ON activity_log (guild_id, user_id, day);
