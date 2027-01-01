# Changelog

Only entries that affect later updates or fixes (rule: `docs/PLAN.md` section 12).

## Unreleased
- `arrone-cli doctor` checks Sonarr 4 (read-only). Reads `C:\ProgramData\Sonarr\config.xml` by default.
- Error codes are stable: `SONARR_CONFIG_UNREADABLE`, `SONARR_DOWN`, `SONARR_AUTH_401`, `SONARR_API_ERROR`, `SONARR_NO_LOGIN`, `SONARR_OPEN_BIND`, `SONARR_HEALTH`.
- Desktop app shows the Sonarr checks. Installer is per-machine (`C:\Program Files\ArrOne`), unsigned, no self-update yet.
