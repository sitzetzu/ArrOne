<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";

  type Answers = {
    apps: string[];
    tv_root: string;
    movie_root: string;
    downloads: string;
    username: string;
    quality: string;
  };
  type Problem = { field: string; message: string };

  const apps = [
    ["sonarr", "Sonarr (TV)"],
    ["radarr", "Radarr (movies)"],
    ["prowlarr", "Prowlarr (indexers)"],
    ["bazarr", "Bazarr (subtitles)"],
    ["qbittorrent", "qBittorrent (downloads)"],
    ["jellyfin", "Jellyfin (player server)"],
  ];
  const folders = [
    ["tv_root", "TV root folder"],
    ["movie_root", "Movie root folder"],
    ["downloads", "Download folder"],
  ] as const;

  let answers = $state<Answers>();
  let password = $state("");
  let hasPassword = $state(false);
  let problems = $state<Problem[]>([]);
  let step = $state<"edit" | "review" | "saved">("edit");
  let error = $state("");
  let busy = $state(false);

  const problem = (field: string) => problems.find((p) => p.field === field)?.message;

  async function run(task: () => Promise<void>) {
    busy = true;
    error = "";
    try {
      await task();
    } catch (e) {
      error = String(e);
    }
    busy = false;
  }

  run(async () => {
    const saved = await invoke<{ answers: Answers; has_password: boolean }>("setup_load");
    answers = saved.answers;
    hasPassword = saved.has_password;
  });

  function review(event: SubmitEvent) {
    event.preventDefault();
    run(async () => {
      problems = await invoke<Problem[]>("setup_check", { answers, password });
      if (!problems.length) step = "review";
    });
  }

  function browse(field: (typeof folders)[number][0]) {
    run(async () => {
      const picked = await invoke<string | null>("pick_folder");
      if (picked && answers) answers[field] = picked;
    });
  }

  // Only these can be installed so far.
  const installable = ["qbittorrent", "sonarr", "radarr", "prowlarr", "bazarr", "jellyfin"];
  let installed = $state<string[]>([]);

  function install(app: string) {
    run(async () => {
      await invoke("install", { app });
      installed.push(app);
    });
  }

  function save() {
    run(async () => {
      problems = await invoke<Problem[]>("setup_save", { answers, password });
      if (problems.length) {
        step = "edit";
        return;
      }
      password = "";
      hasPassword = true;
      step = "saved";
    });
  }
</script>

<h2>Setup</h2>
<div role="alert">
  {#if error}<p class="bad">{error}</p>{/if}
  {#if problems.length}<p class="bad">Fix {problems.length} item(s) below.</p>{/if}
</div>

{#if answers && step === "edit"}
  <form onsubmit={review} novalidate>
    <fieldset aria-describedby="apps-problem">
      <legend>Apps to install</legend>
      {#each apps as [id, label] (id)}
        <label><input type="checkbox" value={id} bind:group={answers.apps} /> {label}</label>
      {/each}
      <p class="bad" id="apps-problem">{problem("apps")}</p>
    </fieldset>

    {#each folders as [field, label] (field)}
      <label for={field}>{label}</label>
      <input
        id={field}
        type="text"
        spellcheck="false"
        bind:value={answers[field]}
        aria-invalid={!!problem(field)}
        aria-describedby="{field}-problem"
      />
      <button type="button" onclick={() => browse(field)} disabled={busy}>
        Browse for {label.toLowerCase()}
      </button>
      <p class="bad" id="{field}-problem">{problem(field)}</p>
    {/each}

    <label for="username">Username</label>
    <input
      id="username"
      type="text"
      autocomplete="off"
      bind:value={answers.username}
      aria-invalid={!!problem("username")}
      aria-describedby="username-problem"
    />
    <p class="bad" id="username-problem">{problem("username")}</p>

    <label for="password">Password</label>
    <input
      id="password"
      type="password"
      autocomplete="new-password"
      bind:value={password}
      aria-invalid={!!problem("password")}
      aria-describedby="password-note password-problem"
    />
    <p id="password-note">
      One password for every app, so a leak opens all of them.
      {#if hasPassword}Leave empty to keep the saved one.{/if}
    </p>
    <p class="bad" id="password-problem">{problem("password")}</p>

    <label for="quality">Quality</label>
    <select id="quality" bind:value={answers.quality}>
      <option value="1080p">1080p</option>
      <option value="4k">4K</option>
    </select>

    <p><button disabled={busy}>Review</button></p>
  </form>
{:else if answers && step === "review"}
  <dl>
    <dt>Apps</dt>
    <dd>{answers.apps.join(", ")}</dd>
    {#each folders as [field, label] (field)}
      <dt>{label}</dt>
      <dd>{answers[field]}</dd>
    {/each}
    <dt>Username</dt>
    <dd>{answers.username}</dd>
    <dt>Quality</dt>
    <dd>{answers.quality}</dd>
  </dl>
  <button onclick={() => (step = "edit")} disabled={busy}>Back</button>
  <button onclick={save} disabled={busy}>Save answers</button>
{:else if step === "saved"}
  <p role="status">
    Answers saved.
    {#if busy}Installing, this takes a few minutes…{/if}
    {#if installed.length}Installed: {installed.join(", ")}. Apply the links on the Links page.{/if}
  </p>
  <p>Downloads each app, installs it and sets your login, for this PC only.</p>
  {#each answers?.apps.filter((a) => installable.includes(a)) ?? [] as app (app)}
    <button onclick={() => install(app)} disabled={busy || installed.includes(app)}>
      Install {app}
    </button>
  {/each}
  <button onclick={() => (step = "edit")}>Edit</button>
{/if}

<style>
  fieldset label {
    display: block;
  }
  label[for],
  input[type="text"],
  input[type="password"] {
    display: block;
  }
  input[type="text"],
  input[type="password"] {
    width: 100%;
    box-sizing: border-box;
    margin: 0.25rem 0;
    padding: 0.4rem;
  }
  p:empty {
    display: none;
  }
  dd {
    margin: 0 0 0.5rem;
    overflow-wrap: anywhere;
  }
  .bad {
    color: light-dark(#b00020, #ff8a95);
  }
</style>
