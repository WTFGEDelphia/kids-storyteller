-- 0003_free_mode.sql — free-conversation entry ("自由聊故事", 2026-12-11).
-- Forward-only; never edit after apply.
--
-- sessions gains:
--   mode: "guided" (default, the fixed B01-B08 main line) or "free"
--     (free conversation inside the story framework).
--   free_state: JSON progress for free mode —
--     {"covered": [...], "current": "B0X", "same_beat_streak": n}.
--     '{}' for guided sessions and for free sessions before their first
--     turn; the server self-heals an empty/invalid value to a fresh state.
-- Old rows keep working: guided is the default, free_state '{}' parses
-- to a fresh B01 state.

ALTER TABLE sessions ADD COLUMN mode TEXT NOT NULL DEFAULT 'guided';
ALTER TABLE sessions ADD COLUMN free_state TEXT NOT NULL DEFAULT '{}';
