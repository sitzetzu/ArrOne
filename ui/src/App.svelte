<script lang="ts">
  import Backup from "./Backup.svelte";
  import Health from "./Health.svelte";
  import Links from "./Links.svelte";
  import Setup from "./Setup.svelte";

  const pages = { health: "Health", links: "Links", setup: "Setup", backup: "Backup" } as const;
  let page = $state<keyof typeof pages>("health");
</script>

<nav aria-label="Pages">
  {#each Object.entries(pages) as [id, label] (id)}
    <button
      aria-current={page === id ? "page" : undefined}
      onclick={() => (page = id as keyof typeof pages)}>{label}</button
    >
  {/each}
</nav>
<main>
  {#if page === "health"}<Health />{:else if page === "links"}<Links />{:else if page === "setup"}<Setup />{:else}<Backup />{/if}
</main>

<style>
  :global(:root) {
    color-scheme: light dark;
    font-family: "Segoe UI", system-ui, sans-serif;
  }
  nav,
  main {
    max-width: 44rem;
    margin: 0 auto;
    padding: 0.5rem 1rem;
  }
  [aria-current] {
    font-weight: 700;
    text-decoration: underline;
  }
  :global(.checks) {
    padding: 0;
    list-style: none;
  }
  :global(.checks li) {
    padding: 0.5rem 0;
    border-bottom: 1px solid #8884;
    overflow-wrap: anywhere;
  }
  :global(.ok) {
    color: light-dark(#176b2c, #6fd388);
  }
  :global(.warn) {
    color: light-dark(#8a5300, #f0b35a);
  }
  :global(.fail) {
    color: light-dark(#b00020, #ff8a95);
  }
</style>
