<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";

  type Check = {
    id: string;
    level: "ok" | "warn" | "fail";
    code?: string;
    detail: string;
  };

  let passphrase = $state("");
  let again = $state("");
  let folder = $state("");
  let checks = $state<Check[]>([]);
  let error = $state("");
  let busy = $state(false);

  async function run(command: "backup" | "restore", args: object) {
    busy = true;
    error = "";
    checks = [];
    try {
      checks = await invoke<Check[]>(command, { ...args });
    } catch (e) {
      error = String(e);
    }
    busy = false;
  }

  function backup(event: SubmitEvent) {
    event.preventDefault();
    if (passphrase !== again) {
      error = "The two passphrases differ.";
      return;
    }
    run("backup", { passphrase });
  }

  function restore(event: SubmitEvent) {
    event.preventDefault();
    run("restore", { folder, passphrase });
  }
</script>

<section>
  <h2>Backup</h2>
  <p>
    Saves each app's settings and database, and ArrOne's passwords and setup, encrypted with your
    passphrase. Media files are not included. A lost passphrase cannot be recovered.
  </p>
  <form onsubmit={backup}>
    <fieldset disabled={busy}>
      <legend>Make a backup</legend>
      <label for="pass">Passphrase, at least 12 characters</label>
      <input id="pass" type="password" minlength="12" required bind:value={passphrase} />
      <label for="again">Repeat it</label>
      <input id="again" type="password" required bind:value={again} />
      <button>Back up</button>
    </fieldset>
  </form>
  <form onsubmit={restore}>
    <fieldset disabled={busy}>
      <legend>Restore</legend>
      <label for="folder">Backup folder</label>
      <input id="folder" required bind:value={folder} />
      <label for="rpass">Passphrase</label>
      <input id="rpass" type="password" required bind:value={passphrase} />
      <button>Restore</button>
    </fieldset>
  </form>
  <div aria-live="polite">
    {#if busy}<p>Working…</p>{/if}
    {#if error}<p class="fail">{error}</p>{/if}
    <ul class="checks">
      {#each checks as c (c.id)}
        <li>
          <strong class={c.level}>{c.level.toUpperCase()}</strong>
          {c.id}: {c.detail}
          {#if c.code}<code>{c.code}</code>{/if}
        </li>
      {/each}
    </ul>
  </div>
</section>

<style>
  label,
  input {
    display: block;
    margin-bottom: 0.5rem;
  }
  input {
    width: 100%;
    box-sizing: border-box;
  }
</style>
