Read `docs/PLAN.md` (source of truth) and `docs/tasks.md` first. Do the `Next:` task.
Update `docs/tasks.md` before stopping. Check and trim `CHANGELOG.md` on every pull request (rule in PLAN section 12).
Test each app or CLI change in the sandbox with the fully optimized CI build (PLAN section 13).
Starting a new chat: read `docs/HANDOFF.md` too.
Gates: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`.
