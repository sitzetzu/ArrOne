# Handoff (2027-01-02)

`docs/PLAN.md` is the source of truth, `docs/tasks.md` the task list. This file is the state they do not hold. Rewrite it, do not append.

## Start prompt for a new chat
```
Repo sitzetzu/ArrOne. Read CLAUDE.md, docs/HANDOFF.md, docs/PLAN.md, docs/tasks.md on `main` (or the open task branch in HANDOFF). Do the `Next:` task. Update docs/tasks.md and docs/HANDOFF.md before stopping.
```

## State
- Merged into `main`: pull requests #1 to #21.
- Open: #22 (`task/p5d-bazarr`, install Bazarr). CI passed (run 53241642228), not merged, not tested through ArrOne. This file is newest on that branch.
- First: owner downloads `arrone-windows-x64` from the newest #22 run into `D:\Downloads`; test Install bazarr in the sandbox (folder ACLs, login, loopback, second install refused), then merge.
- Then: P4c (indexers, subtitles, per-app password, adopt choice). Branch from `main`.
- Setup installs all six apps. qBittorrent, Jellyfin and Bazarr are pinned by SHA-256 in `crates/broker/src/install.rs`; a newer release needs a new ArrOne.
- Bazarr's service runs as `LocalSystem` (its installer); ArrOne protects its folders, not the account.
- Owner, 2027-01-02: ArrOne stays unsigned during tests; sign before it is given to others (SignPath Foundation suggested; apply weeks ahead).
- Waiting on owner: updater signing key for P1c; P3g (broker would take a folder path).

## Sandbox test of PR #8 (2026-12-31, build 7a8619e, passed)
- Clean Windows: CLI runs without the Visual C++ runtime; installer and window work; no app errors.
- Real Sonarr, Radarr, Prowlarr shown. Stopping Radarr appeared as `RADARR_DOWN` with no click and added one log line.
- Setup wizard saves and reloads; the password is not in plaintext under `%LOCALAPPDATA%\ArrOne`.
- Sonarr's installer with `/VERYSILENT` creates no service: run `C:\ProgramData\Sonarr\bin\ServiceInstall.exe`, then `Start-Service Sonarr`.

## Not yet tested
- Installing Bazarr through ArrOne (P5d): unit tests only. Installer, folder ACLs, login, loopback and restart were probed by hand in the sandbox.
- Installing qBittorrent and Jellyfin (P5b, P5c): UAC prompt (sandbox has none). Sandbox passed on 2027-01-02: loopback only, Setup login works, qBittorrent autostart set, no plain password, empty staging, journal rows.
- Installing through the broker (P5a): the UAC prompts (sandbox has none). Sandbox passed on 2027-01-02: all three services as LocalService, login set, loopback only, empty staging, no plain password in the data folder, journal rows, second install refused, no firewall prompt.
- Broker: UAC prompt and unelevated caller (the sandbox has `EnableLUA` 0; needs the VM).
- Broker fixes in 7c25343 (missing-broker message, old error cleared): CI only.
- The "(stale)" label (needs a poll that hangs for over 90 s).

## Sandbox notes
- The agent stops answering after hours idle: stop the sandbox when done. Downloads can fail in the first seconds after boot (DNS).
- P3a and P3b passed with real Sonarr, Radarr and Prowlarr: preview, apply, second run unchanged, journal rows correct, no API keys in the data folder.
- P3c passed with real qBittorrent 5.3.2, Sonarr and Radarr: CLI and Links page (save, preview, apply, second run unchanged), wrong key gives `QBITTORRENT_AUTH_401`, no key in the data folder. Radarr may warn it cannot see the qBittorrent download folder; wiring is not affected.
- P3d passed with real Sonarr and Radarr (CLI and Links page): preview creates nothing, apply creates the folder and adds it, second run unchanged. Tested with folders on C:; another drive and a folder the service account cannot write are not tested.
- P3e passed: Backup page with real Sonarr, Radarr and Prowlarr, no password, API key or data in plain text; restore on a second clean sandbox (wrong passphrase writes nothing, second restore keeps what is there); uploading the decrypted Sonarr zip brought its data back. Restore page in the app, and Radarr/Prowlarr zip upload, not tested.
- P3f passed: restart from CLI and the Health button (running, stopped); a service that is not installed fails with a message. No UAC prompt in the sandbox.
- P4b passed: folder dialog fills the field; a held port 7878 is reported, installed Sonarr is not.
- Passed for build 3299dc5: button, broker reply, saved config used when the file is unreadable, key not in plaintext, junction refused.
- Start long-running programs with `sandbox_launch`, not `Start-Process` inside `sandbox_exec`: the agent hung once that way.

## Owner rules
- Terse replies (`/caveman`), smallest complete change (`/ponytail`).
- Test in the sandbox with fully optimized builds.
- Trim `CHANGELOG.md` to what affects later updates and fixes.

## Test PC
- Windows 11 IoT Enterprise LTSC 24H2, sandbox-mcp 1.2.0.
- MCP `env` needs `SANDBOX_MCP_HOME=D:\Downloads\sandbox-home`.
- `sandbox_provision` hung once; avoid it.
- The sandbox cannot sign in to GitHub. The owner downloads the `arrone-windows-x64` artifact into `D:\Downloads`, then Claude copies it in.

## Cloud workspace
- `static.rust-lang.org` is blocked: set `RUSTUP_TOOLCHAIN` to the installed default.
- Tauri builds need `apt-get install libwebkit2gtk-4.1-dev libgtk-3-dev librsvg2-dev`.
- Run `npm --prefix ui ci && npm --prefix ui run build` before `cargo clippy`.
- Use `gh api` (REST); `gh pr create` does not work.
- Windows-only code is checked by CI alone.
