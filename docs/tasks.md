# Tasks

| ID | State | Branch | Owner |
|---|---|---|---|
| P1.5a Sonarr `doctor` (core, connector, CLI, CI) | in review | `task/p1-sonarr-doctor` | Claude |
| P1a `vault` (DPAPI), `store` (SQLite), logging | open | | Claude |
| P1b Tauri shell and Svelte UI showing Sonarr health | open | | |
| P1c Signed self-updater and installer | open (needs owner: signing key) | | Claude |
| P0 spikes: qBittorrent, Jellyfin, Cleanuparr auth | open | | |

Next: P1b.
Blocked: P1c until the owner adds the updater signing key as an environment secret.

Notes: the `Connector` trait (PLAN section 1) is added with the second connector. `rust-toolchain.toml` pins 1.100.1.
