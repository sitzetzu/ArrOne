<script lang="ts">
  import Health from "./Health.svelte";
  import Setup from "./Setup.svelte";

  const pages = { health: "Health", setup: "Setup" } as const;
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
  {#if page === "health"}<Health />{:else}<Setup />{/if}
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
</style>
