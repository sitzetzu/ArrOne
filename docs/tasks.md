# Tasks

| ID | State | Branch | Owner |
|---|---|---|---|
| P1.5a Sonarr `doctor` (core, connector, CLI, CI) | done | `task/p1-sonarr-doctor` | Claude |
| P1a `vault` (DPAPI), `store` (SQLite), logging | done | `task/p1a-vault-store-log` (on top of P1b) | Claude |
| P1b Tauri shell and Svelte UI showing Sonarr health | done | `task/p1b-shell` (on top of P1.5a) | Claude |
| P1c Signed self-updater and installer | open (needs owner: signing key) | | Claude |
| P2a Radarr and Prowlarr read-only checks | done | `task/p2a-servarr` (on top of PR #6) | Claude |
| P2b Monitor: scheduler and state cache | done | `task/p2b-monitor` (on top of P2a) | Claude |
| P2c Minimal broker: read-only config access | done | `task/p2c-broker` (on top of PR #8) | Claude |
| P0 spikes: qBittorrent, Jellyfin, Cleanuparr auth | done | `task/p0-spikes` (on top of PR #9) | Claude |
| P3a Wire Prowlarr to Sonarr and Radarr (CLI) | done | `task/p3a-prowlarr-link` (on top of PR #10) | Claude |
| P3b Journal of created entries; preview and apply in the app | done | `task/p3b-journal` (on top of P3a) | Claude |
| P3c qBittorrent connector; download client in Sonarr and Radarr | done | `task/p3c-qbittorrent` (on top of P3b) | Claude |
| P3d Root folders | done | `task/p3d-root-folders` (on top of P3c) | Claude |
| P3e Backup, restore, passphrase export | done | `task/p3e-backup` (on top of P3d). App zips are restored by hand in each app; qBittorrent and Jellyfin files not included | Claude |
| P3f Broker write operations | done | `task/p3f-broker-restart` (on top of P3e): restart an app service only | Claude |
| P3g Grant service accounts access to media folders | open (needs owner: broker would take a folder path) | | Claude |
| P4a Setup wizard: inputs and validation (PLAN section 6) | done | `task/p4a-setup-wizard` (on top of PR #4) | Claude |
| P4b Wizard: folder picker, port check | done | `task/p4b-picker-ports` | Claude |
| P4c Wizard: indexers, subtitles, VPN, per-app password, adopt choice | open (waits for P5, which uses them) | | |
| P5a Install Sonarr, Radarr, Prowlarr | done | `task/p5a-install-servarr` | Claude |
| P5b Install qBittorrent | done | `task/p5b-qbittorrent` | Claude |
| P5c Install Jellyfin | done | `task/p5c-bazarr-jellyfin` | Claude |
| P5d Install Bazarr | in review | `task/p5d-bazarr` | Claude |

Next: P4c (indexers, subtitles, per-app password, adopt choice). All six apps install. P1c waits for the key.
Blocked: P1c until the owner adds the updater signing key as an environment secret.

Notes: The wizard saves to `setup.json` and the vault; nothing installs from them yet. Passphrase export comes with backup (P3). Sonarr started by hand raises a Windows Firewall prompt: provisioning must set loopback bind or a rule.
the `Connector` trait (PLAN section 1) is added with the first non-Servarr connector. `rust-toolchain.toml` pins 1.100.1.
