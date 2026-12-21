# Working in this repository

Instructions for coding agents contributing to ThermalPrint.

## Commits

- Write the subject in the imperative mood, under about 72 characters, and use
  the body to explain why the change was made.
- Add no AI attribution of any kind. No `Co-Authored-By` trailers, no
  "Generated with …" line, and no other signature. A commit message ends after
  its own last line.
- If your tooling appends a footer by default, remove it before committing.

## Before committing

- Enable the shared commit-message hook once per clone:
  `git config core.hooksPath .githooks`. It rejects `Co-Authored-By` and
  "Generated with" lines; `git commit --no-verify` bypasses it for one commit.

- `cargo +stable-x86_64-pc-windows-msvc fmt --check`
- `cargo clippy --locked --all-targets -- -D warnings`
- `cargo test --locked`
- For the manual: `python scripts/build-manual.py` and
  `python -m unittest discover -s scripts -p test_build_manual.py`

## Documentation (from 1.5.4 on)

From version 1.5.4, Alexis updates the user manual and its screenshots
separately from the code, with Freebuff on the Linux computer in
`~/thermalprint`. Feature work and docs work go through GitHub so they never
edit the same branch at once.

1. **Feature PRs end with a "Docs to-do" list** in the PR description: the
   manual pages that need changes (`docs/manual/pages/NN-name.html`), what to
   say, and the screenshot scenes to retake (names from `SCREENS` and
   `MANUAL_SCREENS` in `src/ui/screenshots.rs`). Add any new scene there, and
   its `tr` strings to `src/i18n.rs`, in the feature PR itself. The feature PR
   still bumps the version, updates README, the metainfo release entry and the
   Store release notes.
2. **Docs go on their own branch** (for example `docs/1.5.4`), made from main
   after the feature PR is merged, and merged after it. A push to main that
   touches `docs/manual` republishes the manual site (`apt-page.yml`); no tag
   is needed.
3. **Seven languages, line by line.** English pages are in
   `docs/manual/pages/`; Spanish, German, French, Portuguese (Brazil), Italian
   and Indonesian are in `es/`, `de/`, `fr/`, `pt/`, `it/` and `id/`. Every
   translation has the same lines, headings, ids, links and figures as the
   English page, so make the same edit on the same line in all seven.
4. **Screenshots in each page's own language only.** A figure in a translated
   page names the language: `{{figure:home-es|alt|caption}}`. Images are
   `docs/manual/img/<scene>[-<lang>]-light.webp` and `-dark.webp` (English has
   no language part), 1440x810 unless a scene needs more height.
5. **Taking screenshots headless** (Ubuntu): install `xvfb
   libxkbcommon-x11-0 libgl1-mesa-dri libegl1`, start `Xvfb :99 -screen 0
   1920x1200x24 &`, `cargo build`, then for each scene, style and language:

   ```sh
   DISPLAY=:99 XDG_CONFIG_HOME=/tmp/tp/config XDG_DATA_HOME=/tmp/tp/data \
   THERMALPRINT_SCREENSHOTS=/tmp/shots THERMALPRINT_SCREENSHOTS_ONLY=home \
   THERMALPRINT_SCREENSHOTS_STYLE=light THERMALPRINT_SCREENSHOTS_LANGUAGE=es \
   THERMALPRINT_SCREENSHOTS_SIZE=1440x810 target/debug/thermalprint
   ```

   Take one scene per run, with fresh `XDG_*` folders each time (leave out
   `THERMALPRINT_SCREENSHOTS_LANGUAGE` for English). Convert the PNGs to WebP
   (for example with Pillow, quality 82) under the names above.
   `designer-annotated` is a copy of `designer`. README images are the English
   PNGs in `docs/screenshots/`; Store images are in `docs/store/screenshots/`.
6. **Check before pushing:** `python scripts/build-manual.py` and
   `python -m unittest discover -s scripts -p test_build_manual.py` (it fails
   on unused or missing images).
