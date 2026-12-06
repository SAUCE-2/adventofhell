-- Rules are posted as embeds now, and edited when their punishment changes, so remember each post.
ALTER TABLE announced_rules ADD COLUMN message_id INTEGER;
-- Post every rule again as an embed; the old plain-text posts can't be edited into one.
DELETE FROM announced_rules;
