-- Punishments that start when someone's next in VC, e.g. for not saying goodbye on the way out.
CREATE TABLE owed (
    guild_id INTEGER NOT NULL,
    user_id  INTEGER NOT NULL,
    kind     TEXT    NOT NULL,
    secs     INTEGER NOT NULL,
    reason   TEXT    NOT NULL,
    PRIMARY KEY (guild_id, user_id, kind)
);
