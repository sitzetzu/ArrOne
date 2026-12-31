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

  async function readElevated(app: string) {
    busy = true;
    error = "";
    try {
      await invoke("read_elevated", { app });
      await load(false);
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
    <ul>
      {#each checks as c, i (i)}
        <li>
          <strong class={c.level}>{c.level.toUpperCase()}</strong>
          {c.id}: {c.detail}
          {#if c.code}<code>{c.code}</code>{/if}
          {#if c.next}<p>{c.next}</p>{/if}
          {#if needsAdmin(c.code)}
            <button onclick={() => readElevated(c.id.split(".")[0])} disabled={busy}>
              Read {c.id.split(".")[0]} config as administrator
            </button>
          {/if}
        </li>
      {/each}
    </ul>
  </div>
</section>

<style>
  ul {
    padding: 0;
    list-style: none;
  }
  li {
    padding: 0.5rem 0;
    border-bottom: 1px solid #8884;
    overflow-wrap: anywhere;
  }
  .ok {
    color: light-dark(#176b2c, #6fd388);
  }
  .warn {
    color: light-dark(#8a5300, #f0b35a);
  }
  .fail {
    color: light-dark(#b00020, #ff8a95);
  }
</style>
