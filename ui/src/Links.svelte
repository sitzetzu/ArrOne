<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";

  type Check = {
    id: string;
    level: "ok" | "warn" | "fail";
    code?: string;
    detail: string;
    next?: string;
  };

  let checks = $state<Check[] | null>(null);
  let error = $state("");
  let busy = $state(false);

  const missing = $derived(checks?.some((c) => c.code === "PROWLARR_NOT_LINKED") ?? false);

  async function wire(apply: boolean) {
    busy = true;
    error = "";
    try {
      checks = await invoke<Check[]>("wire", { apply });
    } catch (e) {
      error = String(e);
    }
    busy = false;
  }
</script>

<section>
  <h2>Links</h2>
  <p>Connects Prowlarr to Sonarr and Radarr. Existing entries are never changed.</p>
  <button onclick={() => wire(false)} disabled={busy}>Preview</button>
  <button onclick={() => wire(true)} disabled={busy || !missing}>Apply</button>
  <div aria-live="polite">
    {#if busy}<p>Working…</p>{/if}
    {#if error}<p class="fail">{error}</p>{/if}
    {#if checks}
      {#if checks.length === 0}<p>No Sonarr or Radarr found on this PC.</p>{/if}
      <ul class="checks">
        {#each checks as c (c.id)}
          <li>
            <strong class={c.level}>{c.level.toUpperCase()}</strong>
            {c.id}: {c.detail}
            {#if c.code}<code>{c.code}</code>{/if}
            {#if c.next}<p>{c.next}</p>{/if}
          </li>
        {/each}
      </ul>
    {/if}
  </div>
</section>
