-- Persisted #grotto challenges (daily photo check-in, weekly Dear Santa, daily Grinch's tax).
CREATE TABLE grotto_rounds (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    guild_id   INTEGER NOT NULL,
    rule_id    TEXT    NOT NULL,
    period     TEXT    NOT NULL, -- YYYY-MM-DD (daily) or YYYY-Www (weekly)
    message_id INTEGER NOT NULL,
    prompt     TEXT    NOT NULL, -- photo subject, emoji, or empty
    ends_at    TEXT    NOT NULL, -- RFC3339 UTC
    settled    INTEGER NOT NULL DEFAULT 0,
    UNIQUE (guild_id, rule_id, period)
);

CREATE TABLE grotto_done (
    round_id INTEGER NOT NULL,
    user_id  INTEGER NOT NULL,
    PRIMARY KEY (round_id, user_id)
);
