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
