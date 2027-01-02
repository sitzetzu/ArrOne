# Changelog

Only entries that affect later updates or fixes (rule: `docs/PLAN.md` section 12).

## Unreleased
- `arrone-cli doctor` checks Sonarr, Radarr and Prowlarr (read-only). Reads `C:\ProgramData\<app>\config.xml`; `--config` needs `--app`.
- Error codes are stable, per app prefix (`SONARR_`, `RADARR_`, `PROWLARR_`): `NOT_FOUND`, `CONFIG_UNREADABLE`, `DOWN`, `AUTH_401`, `API_ERROR`, `NO_LOGIN`, `OPEN_BIND`, `HEALTH`.
- Desktop app shows the Sonarr checks. Installer is per-machine (`C:\Program Files\ArrOne`), unsigned, no self-update yet.
- Logs: `%LOCALAPPDATA%\ArrOne\logs\{app,cli}.<date>.jsonl`, 7 days, secrets masked, level from `ARRONE_LOG`.
- Database schema 1 (secrets table). A database from a newer version is refused.
- Setup wizard saves answers to `%LOCALAPPDATA%\ArrOne\setup.json` and the password, DPAPI-encrypted, to `arrone.db`. It installs nothing yet.
- The desktop app re-checks every 30 s and logs a check only when it changes.
- Fixed: `arrone-cli` did not start on Windows without the Visual C++ runtime (exit `0xC0000135`).
- New `arrone-broker.exe` (installed beside the app) reads a protected `config.xml` after a UAC prompt. The fields are saved DPAPI-encrypted in `arrone.db` as `config.<app>`.
- `arrone-cli doctor --elevate` reads through the broker; the broker must be in the same folder.
- `arrone-cli wire` links Prowlarr to Sonarr and Radarr: a dry run unless `--apply`. Existing entries are never changed.
- Database schema 2 adds `journal` (links ArrOne created). Older versions refuse an upgraded `arrone.db`.
- The app has a Links page: preview, then apply.
- Sonarr and Radarr can get qBittorrent 5.2+ as download client; its API key is saved DPAPI-encrypted as `qbittorrent`.
- Link codes are `NOT_LINKED` and `LINK_FAILED` (no app prefix).
- `wire` adds the Setup TV/movie folder as root folder to an app that has none, creating the folder.
- Backup folder format 1: `manifest.json`, `arrone.age`, `<app>.age` (age, passphrase). Codes `BACKUP_FAILED`, `RESTORE_FAILED`. App backups are not restored automatically.
- Broker protocol 2: requests carry `op` (`read`, `restart`); app and broker must be the same version.
- Setup: folder dialog, and a check that the ports of not-yet-installed Sonarr, Radarr and Prowlarr are free.
- Setup installs Sonarr, Radarr and Prowlarr (latest GitHub release, checked against its SHA-256, service as LocalService, which gets Modify on that app's `ProgramData` folder), then sets the login and loopback only. Broker protocol 3.
- Setup installs qBittorrent 5.3.2 (pinned SHA-256), with a loopback Web UI login, autostart for the signed-in user and a saved API key. Broker protocol 4.
- Setup installs Jellyfin 12.4 (pinned SHA-256), finishes its first setup with the Setup login, saves an API key as `jellyfin` and makes it loopback only. Broker protocol 5.
- Setup installs Bazarr from the 1.17 zip winget uses (pinned SHA-256) into `C:\Program Files\Bazarr`, not its default `C:\Bazarr` that any user can change. `ProgramData\Bazarr` is limited to administrators; Setup login, loopback only, API key saved as `bazarr`. Broker protocol 6.
