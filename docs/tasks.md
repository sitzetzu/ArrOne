# Tasks

| ID | State | Branch | Owner |
|---|---|---|---|
| P1.5a Sonarr `doctor` (core, connector, CLI, CI) | in review | `task/p1-sonarr-doctor` | Claude |
| P1a `vault` (DPAPI), `store` (SQLite), logging | in review | `task/p1a-vault-store-log` (on top of P1b) | Claude |
| P1b Tauri shell and Svelte UI showing Sonarr health | in review | `task/p1b-shell` (on top of P1.5a) | Claude |
| P1c Signed self-updater and installer | open (needs owner: signing key) | | Claude |
| P0 spikes: qBittorrent, Jellyfin, Cleanuparr auth | open | | |
| P4a Setup wizard: inputs and validation (PLAN section 6) | open | | |

Next: P2 (read-only connectors, monitor, broker). P1c waits for the key.
Blocked: P1c until the owner adds the updater signing key as an environment secret.

Notes: `vault` and `store` have no caller yet; adopted keys are still read from `config.xml`. Passphrase export comes with backup (P3). Sonarr started by hand raises a Windows Firewall prompt: provisioning must set loopback bind or a rule.
the `Connector` trait (PLAN section 1) is added with the second connector. `rust-toolchain.toml` pins 1.100.1.
