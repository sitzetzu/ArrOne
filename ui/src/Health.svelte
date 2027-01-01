<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";

  type Check = {
    id: string;
    level: "ok" | "warn" | "fail";
    code?: string;
    detail: string;
    next?: string;
  };

  type Snapshot = { checks: Check[]; age_secs: number | null };

  let checks = $state<Check[]>([]);
  let age = $state<number | null>(null);
  let error = $state("");
  let busy = $state(false);

  async function load(refresh: boolean) {
    try {
      const snapshot = await invoke<Snapshot>("health", { refresh });
      checks = snapshot.checks;
      age = snapshot.age_secs;
      if (refresh) error = "";
    } catch (e) {
      error = String(e);
    }
  }

  const needsAdmin = (code?: string) => /_(CONFIG_UNREADABLE|AUTH_401)$/.test(code ?? "");

  const down = (code?: string) => /^(SONARR|RADARR|PROWLARR)_DOWN$/.test(code ?? "");

  async function elevated(command: "read_elevated" | "restart", app: string) {
    busy = true;
    error = "";
    try {
      await invoke(command, { app });
      await load(command === "restart");
    } catch (e) {
      error = String(e);
    }
    busy = false;
  }

  async function refresh() {
    busy = true;
    await load(true);
    busy = false;
  }

  // Reads the cache only; the monitor does the polling.
  $effect(() => {
    load(false);
    const timer = setInterval(() => load(false), 5000);
    return () => clearInterval(timer);
  });
</script>

<section>
  <h2>Health</h2>
  <button onclick={refresh} disabled={busy}>{busy ? "Checking…" : "Check again"}</button>
  <p>
    {#if age === null}
      Checking…
    {:else}
      Checked {age} s ago{#if age > 90}<strong class="warn"> (stale)</strong>{/if}
    {/if}
  </p>
  <div aria-live="polite">
    {#if error}<p class="fail">{error}</p>{/if}
    <ul class="checks">
      {#each checks as c, i (i)}
        <li>
          <strong class={c.level}>{c.level.toUpperCase()}</strong>
          {c.id}: {c.detail}
          {#if c.code}<code>{c.code}</code>{/if}
          {#if c.next}<p>{c.next}</p>{/if}
          {#if needsAdmin(c.code)}
            <button onclick={() => elevated("read_elevated", c.id.split(".")[0])} disabled={busy}>
              Read {c.id.split(".")[0]} config as administrator
            </button>
          {/if}
          {#if down(c.code)}
            <button onclick={() => elevated("restart", c.id.split(".")[0])} disabled={busy}>
              Restart {c.id.split(".")[0]} service as administrator
            </button>
          {/if}
        </li>
      {/each}
    </ul>
  </div>
</section>
