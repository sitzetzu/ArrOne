<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";

  type Check = {
    id: string;
    level: "ok" | "warn" | "fail";
    code?: string;
    detail: string;
    next?: string;
  };

  let checks = $state<Check[]>([]);
  let error = $state("");
  let busy = $state(false);

  async function refresh() {
    busy = true;
    error = "";
    try {
      checks = await invoke<Check[]>("sonarr_health");
    } catch (e) {
      error = String(e);
    }
    busy = false;
  }

  refresh();
</script>

<section>
  <h2>Sonarr</h2>
  <button onclick={refresh} disabled={busy}>{busy ? "Checking…" : "Check again"}</button>
  <div aria-live="polite">
    {#if error}<p class="fail">{error}</p>{/if}
    <ul>
      {#each checks as c, i (i)}
        <li>
          <strong class={c.level}>{c.level.toUpperCase()}</strong>
          {c.id}: {c.detail}
          {#if c.code}<code>{c.code}</code>{/if}
          {#if c.next}<p>{c.next}</p>{/if}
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
