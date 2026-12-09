# Kids Storyteller

AI conversational storytelling for children aged 3–6. Give it a classic
story, and it tells the story back as a conversation — one episode at a
time, with choices the child can tap.

First story: **Wu Song Fights the Tiger** （武松打虎）, from *Water Margin*
（《水浒传》）.

## Status

- Architecture **v1.6 frozen 2026-12-09** — see
  `docs/architecture/kids-storyteller-architecture-v1.6.pdf`. Later changes
  go in the change log, not a v1.7 revision.
- MVP slices 1–3 done: Web client + Rust server, Flutter Android client,
  SQLite persistence + device-token auth + parent password.
- Latency target: **within 10s** (relaxed from 2s on 2026-12-09 — thinking
  stays ON, and measured model turns run 2.7–6.1s).
- Real-device APK testing is still open (debug APK only so far).
- `SOURCE_BIBLE` v0.2 is an **approved draft, not yet ingested** — see
  `docs/stories/README.md`.

## Layout

```
mvp/
  server/          Rust (Axum + Tokio + SQLx/SQLite) — one LLM call per turn,
                   rule engine picks the next beat, banned-term interception
  clients/web/     Static Web client (no framework/build step)
  clients/android/ Flutter Android client (Web/macOS/iOS via CI verification)
  content/         world.json (8 beats B01–B08) + Piper xiao_ya narration audio
validation/        20-round golden standard, parameter tuning, rule fixes,
                   STT baselines (synthetic + public real-child data),
                   TTS blind test (xiao_ya pinned as MVP narrator)
docs/
  architecture/    Frozen v1.6 architecture document
  stories/         Wu Song SOURCE_BIBLE v0.1 (superseded) / v0.2 (approved draft)
```

## Run it locally

### Server

```bash
cd mvp/server
# create .env (0600, never committed) with your OpenAI-compatible endpoint:
#   QWEN_BASE_URL=https://your-endpoint/v1
#   QWEN_API_KEY=<redacted>
./start.sh   # listens on 0.0.0.0:8080
```

Model parameters are locked: temperature 0.7, top_p 0.8, top_k 20,
max_tokens 2000, thinking ON.

### Device token (required)

Sessions, turns, resume and audio need a device token
(`Authorization: Bearer <token>`); `/api/health` stays public.

```bash
cd mvp/server
./target/release/wusong-story-server set-parent-password  # interactive, no echo
./target/release/wusong-story-server issue-token --label "living-room-tablet"
./target/release/wusong-story-server list-tokens
./target/release/wusong-story-server revoke-token <id or 8-char prefix>
```

Tokens are stored as SHA-256 hashes only, 90-day expiry. Paste the token
into the client's start-screen "parent settings" field.

### Web client

Open `http://localhost:8080/` once the server is running (it serves the
static client). Paste the device token on the start screen, pick an age
band, and play through B01–B08.

### Android client

```bash
cd mvp/clients/android
flutter test
flutter build apk --debug
```

Default server address is `http://10.0.2.2:8080` (the Android emulator's
view of host localhost) in `lib/config.dart`. Point it at your server for
a real device or VM.

## CI

GitHub Actions (`.github/workflows/ci.yml`) runs on pushes and PRs to
`main`: Rust tests + release build, Flutter analyze/test/debug-APK build,
content validation, and macOS/iOS **unsigned** build verification
(no signing, no Apple Developer account). No secrets are needed in CI
and no live model calls are made — unit tests only.

## License

MIT — see `LICENSE`.
