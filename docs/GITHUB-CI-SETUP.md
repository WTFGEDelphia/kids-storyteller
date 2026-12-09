# GitHub + CI setup

- **Repo:** https://github.com/WTFGEDelphia/kids-storyteller
- **Default branch:** `main` (single clean commit; the earlier local-only
  history lives in the local branch `archive/local-history` and was never
  pushed — it contains a 453 MB backup tarball that GitHub would reject)
- **License:** MIT, public repo

## CI — `.github/workflows/ci.yml`

Triggered on pushes and pull requests to `main`. No secrets are configured
and none are needed.

| Job | Runner | What it does |
|---|---|---|
| `rust` | ubuntu-latest | `cargo test --release` + `cargo build --release` in `mvp/server` (unit tests only, no model key, no live endpoint) |
| `flutter` | ubuntu-latest | `flutter analyze`, `flutter test`, `flutter build apk --debug` in `mvp/clients/android` (Flutter 3.50.2, Java 17) |
| `content` | ubuntu-latest | `python3 mvp/content/check_world.py` + syntax check of the validation scripts |
| `macos-verify` | macos-latest | `flutter build macos --no-codesign` and `flutter build ios --no-codesign` — verification only |

## What CI does NOT do

- No signing or notarization (no Apple Developer account) — macOS/iOS
  builds are `--no-codesign` verification only.
- No live Qwen/model calls — the server's tests run in fallback mode.
- No deploy, no release publishing, no Play/App Store upload.
- No secrets in CI: the Qwen key and device tokens never leave the local
  machine (`.env` and `mvp/server/data/` are gitignored).

## First run

The first CI run after the initial push is the baseline. If the iOS
unsigned build proves flaky, keep the macOS job and drop iOS — do not
burn CI minutes debugging it.
