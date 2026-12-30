# Changelog

Only entries that affect later updates or fixes (rule: `docs/PLAN.md` section 12).

## Unreleased
- `arrone-cli doctor` checks Sonarr 4 (read-only). Reads `C:\ProgramData\Sonarr\config.xml` by default.
- Error codes are stable: `SONARR_CONFIG_UNREADABLE`, `SONARR_DOWN`, `SONARR_AUTH_401`, `SONARR_API_ERROR`, `SONARR_NO_LOGIN`, `SONARR_OPEN_BIND`, `SONARR_HEALTH`.
- Desktop app shows the Sonarr checks. Installer is per-machine (`C:\Program Files\ArrOne`), unsigned, no self-update yet.
- Logs: `%LOCALAPPDATA%\ArrOne\logs\{app,cli}.<date>.jsonl`, 7 days, secrets masked, level from `ARRONE_LOG`.
- Database schema 1 (secrets table). A database from a newer version is refused.
- Setup wizard saves answers to `%LOCALAPPDATA%\ArrOne\setup.json` and the password, DPAPI-encrypted, to `arrone.db`. It installs nothing yet.
