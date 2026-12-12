-- 0004_voice.sql — narration voice selection (2026-12-12).
-- Forward-only; never edit after apply.
--
-- sessions gains:
--   voice: narration voice id chosen at creation — "xiao-ya" (Piper
--     sidecar, default) or a ViiTorVoice clone voice id from the
--     operator's TTS_VOICES_FILE. Unknown ids degrade to Piper at
--     synthesis time, so removing a voice from the config never
--     breaks an existing session.
-- Old rows keep working: xiao-ya is the default.

ALTER TABLE sessions ADD COLUMN voice TEXT NOT NULL DEFAULT 'xiao-ya';
