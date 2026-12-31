# ArrOne Plan v7 (Windows, modular, remote-ready)

**Source of truth:** this file (`docs/PLAN.md` in the repo). Status goes in `docs/tasks.md`. On conflict, this file wins; change it in the same pull request as the code.

**Target:** Windows 11 x64; Windows 10 22H2 best-effort (consumer ESU ends 2027-10-12).
**Stack:** Rust, Tauri v2, Svelte 5 (Vite SPA), TypeScript, SQLite. Native Windows apps, no Docker/WSL.

## 1. Modules
Cargo workspace. Compile-time modules, no runtime DLL plugins.

| Crate | Owns | Depends on |
|---|---|---|
| `core` | Domain types, traits, app manifests, job states (no I/O) | none |
| `store` | SQLite, migrations, journal, audit | core |
| `vault` | Secrets, export/import, redaction | core |
| `platform` | Services, registry, ACLs, DPAPI, signatures, pipes | core |
| `connectors/<app>` | One crate per app (Sonarr, Radarr and Prowlarr share `servarr`): discover, auth, wire, health | core |
| `monitor` | Scheduler, state cache, events | core |
| `provision` | Discovery, migration, install, reconcile | core, store |
| `update` | Catalog, self-update, app updates | core, store |
| `broker-proto` | Versioned, typed elevated operations | core |
| `app` | Use cases (the typed operations), approvals, audit; all clients call this | core, store |
| `remote` (future) | Status snapshot, pairing, transports | core |
| `assistant` (future) | BYOK providers, tool registry, approvals | core |

Binaries (composition roots, inject implementations): `arrone` (Tauri), `arrone-broker` (elevated, short-lived), `arrone-cli` (doctor, repair).
UI: `ui/features/{today,stack,updates,diagnostics,activity,settings,wizard}`, lazy-loaded.

**Rules:** connectors never import each other; dependencies point to `core`; secrets come only through a `SecretStore` trait.

```rust
#[async_trait] // needed for Box<dyn Connector>
trait Connector {
    async fn discover(&self) -> Result<Option<Instance>>;
    async fn credential(&self, i: &Instance) -> Result<Secret>;
    async fn health(&self, i: &Instance) -> Health; // process, api, auth, integration
    async fn plan_links(&self, stack: &Stack) -> Result<Vec<Change>>;
    async fn apply(&self, c: &Change) -> Result<()>;
}
```

**Manifest per app (data only):** id, kind, default port, service name, config path, key method, needs/provides, update owner, official hosts, supported versions. User overrides live in a separate file and survive updates. Manifests from the signed catalog may change versions and URLs, never add commands or privileged paths.

Modules can be disabled. Optional later: request app (Seerr or Ombi), Recyclarr.

## 2. Connections and API keys

### Get the credential
| App | Fresh install | Adopted install |
|---|---|---|
| Sonarr, Radarr, Prowlarr | Generate 32-hex key; write `config.xml` before first start (P0 verify) | Read `<ApiKey>` from `config.xml` |
| Bazarr | Read generated key from its config | Same |
| qBittorrent | Seed username and password hash before first start, then create an API key | Ask for API key (5.2+) or password |
| Jellyfin | Startup API: create admin, then a dedicated ArrOne key (P0 results below) | Admin signs in once; create dedicated key |
| Cleanuparr | Setup API: create account, then read its API key | Admin signs in once; read the API key |

- Servarr also accepts `<APP>__AUTH__APIKEY`. On Windows prefer `config.xml`: machine-wide variables are visible to other processes and override the file.
- Never rotate an adopted key by default; other tools may use it.
- A fresh Sonarr has no login, and Sonarr and Prowlarr listen on `0.0.0.0` (seen on 4.0.20 and 3.2.1). Provisioning must set login and bind address before the step counts as done.
- Keep authentication enabled, including on the LAN. Set app logins through `/api/v3/config/host` (Prowlarr: `/api/v1/`), then restart (verified on Sonarr).
- Protected config files are read through a typed broker operation.

### P0 results (Windows Sandbox, 2026-12-31)

**qBittorrent 5.3.2**
- The Web UI is off by default. With no credentials it does not start, and no temporary password appears in the log.
- Settings are in `qBittorrent.ini` under `[WebUI]`: `Enabled`, `Address`, `Port`, `Username`, `Password_PBKDF2="@ByteArray(<salt>:<hash>)"` (base64; PBKDF2-HMAC-SHA512, 100000 rounds, 16-byte salt, 64-byte hash). Write them while qBittorrent is stopped.
- `POST /api/v2/auth/login` returns 204.
- `POST /api/v2/app/rotateAPIKey` returns `{"apiKey":"qbt_..."}`; send it as `Authorization: Bearer`. It is stored in plain text in the ini. It replaces any earlier key: never call it on an adopted install.

**Jellyfin 12.4.0**
- Wait for `Startup complete`: `/System/Info/Public` answers before the other routes do.
- `POST /Startup/Configuration`, `GET /Startup/User`, `POST /Startup/User {Name,Password}`, `POST /Startup/Complete`.
- `POST /Users/AuthenticateByName {Username,Pw}` with a `MediaBrowser Client=...` header, then `POST /Auth/Keys?app=ArrOne` and `GET /Auth/Keys`. Send keys as `Authorization: MediaBrowser Token="..."`.
- Listens on `0.0.0.0:8096` by default.

**Cleanuparr 2.10.5**
- The installer creates a `LocalSystem` service, listening on all addresses, port 11011. `/health` needs no login.
- `POST /api/auth/setup/account {username,password}`, `POST /api/auth/setup/complete`.
- `POST /api/auth/login` returns `tokens.accessToken` (two-factor off).
- `GET /api/account/api-key` with the bearer token returns `apiKey`. `X-Api-Key` then works on `/api/account` and `/api/configuration/general`.
- Until setup is complete, anyone who can reach the port can create the account: finish setup right after install.

### Wire (idempotent reconcile)
Order: qBittorrent → Sonarr/Radarr (download client, root folder) → Prowlarr (applications) → Bazarr → Cleanuparr → Jellyfin libraries.
1. Wait for authenticated API readiness (bounded backoff).
2. Read current links; diff against desired.
3. Call the app's test endpoint.
4. Create only what is missing; record ownership in the journal.
5. Read back to verify.

Never overwrite user-made entries without preview and approval. Re-running is safe.

### Key drift
On 401: stop retries → re-read config → confirm it works → update vault → preview re-push to dependent apps. If unreadable, ask.

### Store and show
- DPAPI (current user) for the local vault; DB holds ciphertext only.
- Apps still keep their own keys on disk, so restrict config folder ACLs.
- **DPAPI data does not move to a new PC.** Backups need a passphrase-encrypted export (`age` crate); warn that a lost passphrase is unrecoverable.
- Settings → Credentials: masked; reveal/copy after Windows Hello; handled in Rust where possible.
- One redactor for logs, errors and diagnostics.

## 3. Doctor and recovery
- Each check: `id`, `detect`, optional `fix` with preview; same code in GUI and CLI.
- Checks: service, port conflict, auth, links, permissions, hardlink test, free space, stale paths, optional VPN binding of qBittorrent.
- Auto-fix is opt-in and reversible only.
- Backup: configs, consistent DB snapshots, encrypted vault export, manifest of versions. Media excluded. Test restore on a clean VM.
- Journal: `Pending → Running → Verifying → Committed | Failed | RolledBack`; resumable.

## 4. Updates
**ArrOne**
- `tauri-plugin-updater`, `createUpdaterArtifacts: true`, `installMode: passive`, NSIS `perMachine`, static `latest.json`.
- Download in background; install after user confirms (Windows exits the app). Block during jobs.
- Channels: choose endpoint at runtime from Rust. Stable = beta build after 7 days; security fixes go to both at once.
- Back up before schema migration; health-check on next start; keep previous installer. No automatic binary rollback.
- Keep an offline copy of the signing key.

**Source check before each app update** (only when an update exists, per app)
1. Probe that app's official version feed and download URL (`HEAD`, or ranged `GET`; 5 s connect, 10 s total).
2. `Up`: valid version data and the file is reachable with the expected size (when the feed gives one). A home page returning 200 is not enough.
3. `Down` or `Unknown` (timeout, 5xx, 429, captive page): skip this app before any backup or stop. Keep the current version, retry with backoff (honor `Retry-After`), show the reason. Other apps continue.
4. Download fully and verify, then back up, stop and update. An outage mid-download changes nothing.
- Apps using a built-in updater: check the same feed, then trigger.
- Updates page shows per source: status and last checked. Cache 5 min.

**Catalog (no restart):** minisign, separate key plus embedded backup key, ETag, expiry, increasing sequence, atomic swap, last-known-good, allowlisted hosts.

**Apps:** one update owner each (prefer built-in Arr updaters). Authenticode where offered, else hash pinned in the signed catalog with a warning. Backup → stop → update → health-check. Major versions need approval; Jellyfin 12.x database changes need a full backup.

## 5. Security
- Install per-machine in Program Files; never elevate user-writable binaries.
- Broker: allowlisted operations, no shell or free paths, restrictive pipe ACL, peer PID and image checks. Same-user malware can imitate the GUI; UAC is not a security boundary.
- Verify installers **after** copying to an admin-only staging folder. Reject junctions/reparse points.
- Over-the-shoulder elevation is a different user: no reliance on the user's DPAPI, AppData or mapped drives.
- Fix ACLs on `D:\Arr` (data drives often let any user write). No ArrOne listener by default (see section 10), no telemetry, no third-party CDN scripts.

## 6. Provisioning
- Sonarr's `ServiceInstall.exe` creates an automatic service as `LocalService` and leaves it stopped: start it, and grant that account access to config and media folders.
- `D:\Arr`: `data\torrents`, `data\media\{movies,tv}`, `config`, `backups`, `logs`. Same volume for hardlinks.
- Flow: pre-flight → discover → choose (Keep & Migrate / Import Lists / Fresh) → preview → verify downloads → backup → install → wire → health → commit.
- Loopback by default on fresh installs; ask before changing adopted ones. Never auto-add indexers or delete media.

### Setup wizard: ask everything first, then install unattended
Pre-flight and discovery run first, so found values are pre-filled. One review screen before anything changes.

| Ask | Default | Used by |
|---|---|---|
| Apps to install; adopt or fresh if found | all core apps | all |
| TV root folder | `D:\Arr\data\media\tv` | Sonarr, Bazarr, Jellyfin |
| Movie root folder | `D:\Arr\data\media\movies` | Radarr, Bazarr, Jellyfin |
| Download folder (same volume as media) | `D:\Arr\data\torrents` | qBittorrent |
| Username and password | user `admin`, no default password; "separate per app" optional | Servarr apps, Bazarr, qBittorrent, Jellyfin |
| Quality preset: 1080p or 4K | 1080p | Radarr, Sonarr |
| Indexers: URL and API key (optional, skippable) | none | Prowlarr |
| Subtitle languages and provider login (optional) | none | Bazarr |
| VPN network interface (optional) | none | qBittorrent |
| Advanced: ports, config folder, LAN access | loopback only | all |

- Never ask for API keys or inter-app URLs: generate and wire them.
- Check while typing: path writable by the service account, not a system folder, hardlink test, free space, port free, password length. Mapped drives do not work for services: require a local or UNC path and test it.
- One shared password means one leak opens every app; say so on the screen.
- Passwords go to the vault only, never to the answers file or logs. Saved answers make a re-run or repair ask nothing twice.

### Automation (from SparkBox, no Docker)
Take the ideas, not the code: SparkBox's installer and wiring are closed source.

| Idea | ArrOne way |
|---|---|
| Generate keys before first boot | Write `config.xml` (key, port, loopback bind) before starting the service (P0 verify) |
| Set logins without the UI | Config API after first start (verified on Sonarr); qBittorrent and Jellyfin per section 2 |
| Known topology | Loopback addresses from the manifests, wired by the section 2 reconcile |
| Standard folders and quality | Wizard defaults; quality profiles through Recyclarr (optional) |
| Re-runnable `arr-bootstrap` | Idempotent reconcile, also `arrone-cli` |
| `doctor` | Section 3 |

No direct writes to app SQLite databases: schemas change between versions. Use each app's API.

## 7. Performance
- Tray keeps Rust core only; destroy WebView on close (prevent exit).
- Poll fast only when active; 30-60 s idle. qBittorrent `sync/maindata` deltas.
- Show cached state marked stale; virtualize lists.
- Targets (unmeasured): tray <30 MB, window <200 MB with WebView2, usable <1.5 s, IPC p95 <15 ms.

## 8. Phases
1. **P0:** VM spikes: key seeding, qBittorrent/Jellyfin/Cleanuparr auth, installer flags, updater, broker.
2. **P1:** core, store, vault, shell, signed self-updater, CI.
3. **P1.5:** Sonarr thin slice end to end with logs, `doctor` and CI installer; test on a real PC before adding apps (section 13).
4. **P2:** read-only connectors, monitor, doctor, minimal broker with read-only config access (usable MVP).
5. **P3:** broker write operations, backup/restore, adopt and wire.
6. **P4:** fresh provisioning, catalog, app updates.
7. **P5:** hardening, a11y (WCAG 2.2 AA), signing, SBOM.

## 9. Gates
`fmt`, `clippy -D warnings`, tests, `cargo audit`, Svelte check; connector contract tests against pinned app versions; reconcile run twice = no changes; key drift; restore on another PC; broker/path/redaction tests; N-1 → N update. Destructive tests in VMs only.

## 10. Future: remote monitoring (off by default)

One versioned API, one UI, swappable transport. `remote` publishes a `Snapshot` (health, queue, disk, jobs, alerts) with no keys, passwords or local paths. The Svelte dashboard is reused.

| Mode | How | Needs | Trade-off |
|---|---|---|---|
| **A. Edge relay (default choice)** | PC connects out (WSS) to a Cloudflare Worker + Durable Object; the same Worker serves the dashboard as static assets | Free Cloudflare account; `workers.dev` address | No open port, works behind CGNAT; relay code to maintain |
| **B. Cloudflare Tunnel** | `cloudflared` to a loopback gateway, behind Cloudflare Access | Own domain on Cloudflare | Little code; adds a listener and a second service |
| **C. Private network** | Tailscale to a gateway bound to the Tailscale interface only | Tailscale on PC and phone | Most private; VPN app needed on phone |

Static hosting elsewhere (Cloudflare Pages, GitHub Pages) can serve the UI only. It still needs A or B for data, with a strict CORS allowlist.

**Security**
- Pair by QR: per-device key, expiry, revoke list, "disconnect all".
- A: encrypt snapshots end to end; the relay stores ciphertext and last-seen time. A browser dashboard still trusts whoever serves its code; an installed app does not.
- B: require Access and validate its JWT in the gateway. No quick tunnels. The gateway still checks the device key.
- Publish only the ArrOne gateway, never Arr or qBittorrent UIs. Do not send Jellyfin video through a public Tunnel hostname (Cloudflare terms restrict it); use mode C.
- Tokens go in `vault`.

**Actions (later, separate permission)**
Allowlist only: pause/resume downloads, retry, trigger search, restart one app. Signed command with nonce and expiry, confirmed on the phone, audited. Never remote: delete media, install/update, show credentials, arbitrary broker operations.

**Android**
1. Installable PWA of the dashboard.
2. Tauri v2 Android app reusing the Svelte UI; keys in Android Keystore, biometric lock.
3. Push alerts (FCM or ntfy) with generic text only. In mode A the relay can also alert when the PC stops reporting.

**Free-tier limits (recheck before release):** Workers 100,000 requests/day and 10 ms CPU per request; static asset requests free; Durable Objects need the SQLite backend; Access free up to 50 users. Send changes only; heartbeat every 60 s.

**Phases:** R1 read-only snapshot with mode A or C, then R2 alerts and Android, then R3 safe actions. Start after P2.

**Tests:** revoked or expired device rejected, replay rejected, snapshot leaks no secrets, relay or tunnel outage does not affect local use.

## 11. Future: AI assistant, bring your own key (off by default)

**Providers** (two adapters; verify tool calling per provider and model)
| Adapter | Providers |
|---|---|
| Anthropic Messages | Claude |
| OpenAI-compatible, per-provider base URL | OpenAI, Gemini (compatibility endpoint), Grok (xAI), Groq, NVIDIA NIM, OpenRouter |

- Keys live in `vault`; never in logs, prompts or the frontend. Base URLs are fixed per provider.
- List models from the provider; no hardcoded names. Hide models without tool calling.
- Per-task token and step limits, daily spend cap, cancel button.

**Access:** every ArrOne feature, only through the same typed operations the UI uses. No shell, raw files, raw HTTP, SQL or credential reads.

| Tier | Examples | Approval |
|---|---|---|
| Read | status, health, redacted logs, doctor, update check | none |
| Reversible | restart app, retry queue item, re-run wiring | per action; user may auto-allow per tool |
| Change | update app, edit settings or connections, apply fix, restore | preview diff, confirm every time |
| Never | delete media, show keys, edit its own limits or approvals, disable backup or audit | blocked |

**Fix loop:** detect, diagnose, propose plan, approve, backup, apply, verify with `doctor`, report. Stop after 2 failed attempts. Updates keep the source check in section 4.

**Safety**
- Logs, release names, indexer text and web content are untrusted data: they can carry prompt injection. They never grant permission.
- Rust enforces tiers and validates arguments; the model cannot approve itself. Approval is bound to the exact operation and arguments.
- Before first use, show what is sent to which provider. Redact keys, passwords, user paths; media titles opt-in. OpenRouter adds a second company in the data path.
- Audit every tool call. Monitoring and manual repair work without AI.
- Remote clients (section 10) cannot approve Change actions.

**Phases:** AI1 read and explain, AI2 reversible actions, AI3 changes with approval. Start after P5.

**Tests:** injected log text triggers no action, Never operations unreachable, secrets absent from outbound requests, spend cap stops the loop.


## 12. Build workflow and repository

Repo: `https://github.com/sitzetzu/ArrOne`. Only Claude (orchestrator, validator, hard bugs) writes to it. Helper models get no access; the owner copies handoffs by hand.

**Loop**
1. Claude writes a handoff: task ID, goal, base commit, only the needed files and interfaces, allowed paths, acceptance tests, output as a unified diff.
2. Owner pastes it into one helper model and pastes the reply back.
3. Claude treats the reply as untrusted: check allowed paths, new dependencies, `unsafe`, network calls, secret handling, workflow changes.
4. Apply on branch `task/<id>`, open a pull request, CI runs, owner approves the merge.
5. On failure, Claude sends one corrected handoff; after a second failure Claude fixes it.

Claude alone owns: `core` traits, `vault`, broker, updater, `.github/`, signing and release. Handoffs never contain tokens, keys or real config files. `CLAUDE.md` in the repo says: read `docs/PLAN.md` and `docs/tasks.md` first.

**`docs/tasks.md`:** one row per open task (id, state, branch, owner model), then `Next:` and `Blocked:`. Delete finished rows after merge; Git keeps the history.

**New chat prompt**
```
Repo sitzetzu/ArrOne. Read CLAUDE.md, docs/PLAN.md, docs/tasks.md. Do the `Next:` task. Update docs/tasks.md before stopping.
```

**Helper model handoff** (paste to Gemini, ChatGPT, Grok, DeepSeek, Opencode)
```
Task <id>: <goal>
Base commit: <sha>
Edit only: <paths>
Interfaces and files: <paste only what is needed>
Must pass: <tests>
No new dependencies, `unsafe`, network calls or workflow edits.
Reply with one unified diff and nothing else.
```

**Changelog (`CHANGELOG.md`)**
- Check it on every pull request and release.
- Keep only entries that can affect a later update or fix: breaking changes, database or config migrations, changed defaults or paths, security fixes, known issues, fixed bugs with error code, pinned app versions.
- Delete typo, formatting, refactor and CI-only entries, and known issues once resolved and released. Git keeps the history.
- Never delete migration notes for a version that users can still update from.

**Token `arronetoken`**
- Fine-grained, this repo only, with an expiry. Permissions: Contents read/write, Actions read/write.
- Add Workflows read/write only if Claude must edit `.github/workflows/` (GitHub rejects such pushes without it). Add Pull requests read/write if Claude opens PRs.
- Never paste it into a chat, file or commit. Supply it through the GitHub connection or a secret store. Revoke if exposed.

**Repo protection**
- Protect `main`: pull request and passing checks required, no force push. Actions default permission read-only; pin third-party actions by commit SHA.
- Updater signing key is an environment secret; the release job needs owner approval.
- Releases must be publicly downloadable for the updater. If the repo is private, publish releases to a separate public repo; never embed a token in the app.

## 13. Debugging and delivery

**Build a thin slice first:** Sonarr only: discover, read key, health, show in UI, `doctor`, logs, CI installer. Add other apps after it works on a real PC.

**Logging**
- `tracing`, JSON lines, rotated, size-capped; one file each for app and broker.
- Every operation carries `job_id` across UI, core and broker.
- Stable error codes (`SONARR_AUTH_401`) with cause and next step.
- Panic hook writes a crash report. Log level changes at runtime.
- Redaction applies before write.

**Reproduce**
- `arrone-cli doctor --json` and `arrone-cli bundle` (logs, versions, journal, check results; redacted, previewed before sharing).
- `--dry-run` for wiring, migration and updates: prints the planned changes.
- Fake app servers with sanitized recorded responses: success, 401, 429, 5xx, timeout, bad JSON.
- `platform` behind traits, so logic tests run without Windows services.
- Devtools only in debug builds.

**CI and testing**
- Owner rule: every build that changes the app or CLI is tested in the sandbox, built with the full release profile (`lto`, `codegen-units = 1`), never a lighter one. CI uses that profile. A pull request is not ready to merge until this is done or its description says why not.
- Claude works in Linux: the Windows CI runner is the build gate. Upload test logs and installer as artifacts.
- CI runners cannot prove UAC, broker, DPAPI, services or the updater: test in the sandbox, and in the VM for reboot and standard-user cases (section 14).
- Small pull requests; commit `Cargo.lock`; pin toolchain in `rust-toolchain.toml`.
- Bug report template: version, error code, steps, bundle. Every fixed bug gets a test.

**Scope:** v1 = sections 1-9. Remote (10) and AI (11) wait until v1 is stable.

## 14. Test environment (free)

| Layer | Tool | Covers | Does not cover |
|---|---|---|---|
| Build | GitHub Actions Windows runner | compile, unit and contract tests, installer artifact | UAC, reboot, real upgrade flow |
| Smoke | Windows Sandbox + `shanselman/sandbox-mcp` (MIT) | clean install, services, UI automation, screenshots, install diff | state across boots, standard-user UAC |
| Full | Windows 11 Enterprise 90-day evaluation VM | standard user, UAC, services, DPAPI, reboot, N-1 to N update | license expires after 90 days |

- Sandbox needs Windows 11 24H2+ Pro, Enterprise or Education, virtualization on, admin to enable. Not on Home.
- Owner PC: Windows 11 IoT Enterprise LTSC 24H2, build 26100.10251. `wsb` and sandbox-mcp 1.2.0 verified 2026-12-30: all network modes, screenshots, clicks, web UI, recording, snapshot diff, install test.
- Claude Desktop needs `SANDBOX_MCP_HOME=D:\Downloads\sandbox-home` in the MCP `env`; with the default folder, sharing fails (`0x80070002`).
- Not proven: `sandbox_provision` (no reply after 4 min), uninstall test, a Tauri build.
- One sandbox at a time; it starts clean on every boot; no `winget`.
- Home edition: use the evaluation VM in VirtualBox.
- The MCP runs on the owner's PC with a local MCP client. Read its code and pin a release first. Use network mode `off` or `firewall` where possible.
- Optional inside the full VM only: `CursorTouch/Windows-MCP` for UI control. Never on the daily PC: it gives an AI full desktop control.
- Snapshot the VM before each destructive test. No real API keys or media in test machines.

