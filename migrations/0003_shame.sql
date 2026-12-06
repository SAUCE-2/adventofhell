-- The hot potato's shame role, and who has it until when.
ALTER TABLE guild_config ADD COLUMN shame_role_id INTEGER;

CREATE TABLE shamed (
    guild_id INTEGER NOT NULL,
    user_id  INTEGER NOT NULL,
    until    TEXT    NOT NULL,
    PRIMARY KEY (guild_id, user_id)
);
