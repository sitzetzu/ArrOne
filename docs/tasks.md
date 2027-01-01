# Tasks

| ID | State | Branch | Owner |
|---|---|---|---|
| P1.5a Sonarr `doctor` (core, connector, CLI, CI) | in review | `task/p1-sonarr-doctor` | Claude |
| P1a `vault` (DPAPI), `store` (SQLite), logging | in review | `task/p1a-vault-store-log` (on top of P1b) | Claude |
| P1b Tauri shell and Svelte UI showing Sonarr health | in review | `task/p1b-shell` (on top of P1.5a) | Claude |
| P1c Signed self-updater and installer | open (needs owner: signing key) | | Claude |
| P2a Radarr and Prowlarr read-only checks | in review | `task/p2a-servarr` (on top of PR #6) | Claude |
| P2b Monitor: scheduler and state cache | in review | `task/p2b-monitor` (on top of P2a) | Claude |
| P2c Minimal broker: read-only config access | in review | `task/p2c-broker` (on top of PR #8) | Claude |
| P0 spikes: qBittorrent, Jellyfin, Cleanuparr auth | in review | `task/p0-spikes` (on top of PR #9) | Claude |
| P3a Wire Prowlarr to Sonarr and Radarr (CLI) | in review | `task/p3a-prowlarr-link` (on top of PR #10) | Claude |
| P3b Journal of created entries; preview and apply in the app | in review | `task/p3b-journal` (on top of P3a) | Claude |
| P3c qBittorrent connector; download client in Sonarr and Radarr | in review | `task/p3c-qbittorrent` (on top of P3b) | Claude |
| P3d Root folders | in review | `task/p3d-root-folders` (on top of P3c) | Claude |
| P3e Backup, restore, passphrase export | in review | `task/p3e-backup` (on top of P3d). App zips are restored by hand in each app; qBittorrent and Jellyfin files not included | Claude |
| P3f Broker write operations | in review | `task/p3f-broker-restart` (on top of P3e): restart an app service only | Claude |
| P3g Grant service accounts access to media folders | open (needs owner: broker would take a folder path) | | Claude |
| P4a Setup wizard: inputs and validation (PLAN section 6) | in review | `task/p4a-setup-wizard` (on top of PR #4) | Claude |
| P4b Wizard: indexers, subtitles, VPN, per-app password, adopt choice, folder picker, port check | open | | |

Next: P4b (wizard: indexers, subtitles, VPN, per-app password, adopt choice, folder picker, port check). P1c waits for the key.
Blocked: P1c until the owner adds the updater signing key as an environment secret.

Notes: The wizard saves to `setup.json` and the vault; nothing installs from them yet. Passphrase export comes with backup (P3). Sonarr started by hand raises a Windows Firewall prompt: provisioning must set loopback bind or a rule.
the `Connector` trait (PLAN section 1) is added with the first non-Servarr connector. `rust-toolchain.toml` pins 1.100.1.
