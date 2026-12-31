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

  const missing = $derived(checks?.some((c) => c.code === "NOT_LINKED") ?? false);

  let key = $state("");
  let port = $state(8080);
  let saved = $state<Check | null>(null);

  async function save(event: SubmitEvent) {
    event.preventDefault();
    busy = true;
    error = "";
    try {
      saved = await invoke<Check>("qbittorrent_save", { key, port });
      if (saved.level === "ok") key = "";
      checks = null;
    } catch (e) {
      error = String(e);
    }
    busy = false;
  }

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
  <p>Connects Prowlarr and qBittorrent to Sonarr and Radarr. Also adds the root folders saved in Setup. Existing entries are never changed.</p>
  <form onsubmit={save}>
    <fieldset disabled={busy}>
      <legend>qBittorrent (5.2 or newer)</legend>
      <label for="qkey">API key, from Options &gt; WebUI. Leave empty to keep the saved one.</label>
      <input id="qkey" type="password" autocomplete="off" bind:value={key} />
      <label for="qport">Web UI port</label>
      <input id="qport" type="number" min="1" max="65535" required bind:value={port} />
      <button>Check and save</button>
    </fieldset>
  </form>
  <p role="status">
    {#if saved}
      <strong class={saved.level}>{saved.level.toUpperCase()}</strong>
      {saved.level === "ok" ? `Saved: ${saved.detail}` : saved.detail}
      {#if saved.next}{saved.next}{/if}
    {/if}
  </p>
  <button onclick={() => wire(false)} disabled={busy}>Preview</button>
  <button onclick={() => wire(true)} disabled={busy || !missing}>Apply</button>
  <div aria-live="polite">
    {#if busy}<p>Working…</p>{/if}
    {#if error}<p class="fail">{error}</p>{/if}
    {#if checks}
      {#if checks.length === 0}<p>Nothing to link: no Sonarr or Radarr, or neither Prowlarr nor qBittorrent is set up.</p>{/if}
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

<style>
  label,
  input {
    display: block;
    margin-bottom: 0.5rem;
  }
  input[type="password"] {
    width: 100%;
    box-sizing: border-box;
  }
</style>
