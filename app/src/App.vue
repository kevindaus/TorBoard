<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from "vue";
import { getCommunities, getStatus, type Community, type Status } from "./engine";
import { useTabs } from "./tabs";

const REFRESH_MS = 2000;
const COLORS = ["#2f6f9f", "#7a4fa3", "#a8443f", "#94620f", "#3d7a4a", "#8a5136", "#5b5fa8", "#9a3f72"];

const status = ref<Status>({ state: "starting" });
const communities = ref<Community[]>([]);
const { tabs, at, current, add, close, press } = useTabs();
const find = (id?: string) => communities.value.find((c) => c.id === id);
const open = computed(() => find(current.value.community));

const mac = navigator.platform.startsWith("Mac");
const shortcut = (key: string) => (mac ? `⌘${key}` : `Ctrl+${key}`);

function onKey(event: KeyboardEvent) {
  if (press(event, mac)) event.preventDefault();
}

const network = computed(() => {
  const now = status.value;
  if (now.state === "starting") return "Starting…";
  if (now.state === "failed") return "Not running";
  if (now.connected === 0) return "Looking for others";
  return `Connected to ${count(now.connected, "computer")}`;
});

function count(n: number, thing: string) {
  return `${n.toLocaleString()} ${thing}${n === 1 ? "" : "s"}`;
}

function initials(name: string) {
  const words = name.trim().split(/\s+/);
  const letters = words.length > 1 ? words.slice(0, 2).map((w) => [...w][0]) : [...(words[0] ?? "")].slice(0, 2);
  return letters.join("");
}

const color = (id: string) => COLORS[parseInt(id.slice(0, 2), 16) % COLORS.length];

let timer: ReturnType<typeof setTimeout> | undefined;
let gone = false;

async function refresh() {
  try {
    [status.value, communities.value] = await Promise.all([getStatus(), getCommunities()]);
  } catch (error) {
    status.value = { state: "failed", problem: String(error) };
  }
  if (!gone) timer = setTimeout(refresh, REFRESH_MS);
}

onMounted(() => {
  window.addEventListener("keydown", onKey);
  refresh();
});
onUnmounted(() => {
  window.removeEventListener("keydown", onKey);
  gone = true;
  clearTimeout(timer);
});
</script>

<template>
  <nav class="rail" aria-label="Communities">
    <button
      class="tile home"
      :class="{ on: !open }"
      aria-label="Home"
      title="Home"
      @click="current.community = undefined"
    >
      <svg width="26" height="26" viewBox="0 0 28 28" aria-hidden="true">
        <path d="M3 5h22v13H14l-6 6v-6H3z" fill="currentColor" />
        <path class="lines" d="M8 10h12M8 14h7" stroke-width="2" />
      </svg>
    </button>
    <hr />
    <button
      v-for="c in communities"
      :key="c.id"
      class="tile"
      :class="{ on: c.id === current.community }"
      :style="{ background: color(c.id) }"
      :aria-label="c.name"
      :title="c.name"
      @click="current.community = c.id"
      @click.middle="add(c.id)"
    >
      {{ initials(c.name) }}
    </button>
  </nav>

  <aside>
    <h2>{{ open?.name ?? "TorBoard" }}</h2>
    <p class="muted about">{{ open?.description || (open ? "No description." : "A forum with no server.") }}</p>
    <footer>
      <p role="status"><span class="dot" :class="status.state" />{{ network }}</p>
      <template v-if="status.state === 'running'">
        <p class="muted">Computers you connect to can see your IP address.</p>
        <p v-if="status.account" class="mono">{{ status.account }}</p>
      </template>
    </footer>
  </aside>

  <div class="page">
    <div class="tabs">
      <div v-for="(tab, n) in tabs" :key="tab.key" class="tab" :class="{ on: n === at }" @click.middle="close(n)">
        <button class="name" :aria-current="n === at ? 'page' : undefined" @click="at = n">
          {{ find(tab.community)?.name ?? "Home" }}
        </button>
        <button class="x" :aria-label="`Close tab ${n + 1}`" :title="`Close tab (${shortcut('W')})`" @click="close(n)">
          ✕
        </button>
      </div>
      <button class="new" aria-label="New tab" :title="`New tab (${shortcut('T')})`" @click="add()">+</button>
    </div>
    <main>
      <template v-if="status.state === 'failed'">
        <h1>TorBoard could not start</h1>
        <p role="alert">{{ status.problem }}</p>
        <p class="muted">Close the app and open it again to retry.</p>
      </template>
      <h1 v-else-if="status.state === 'starting'">Starting…</h1>
      <template v-else-if="open">
        <h1>{{ open.name }}</h1>
        <p>
          {{ count(open.topics, "post") }} and {{ open.replies.toLocaleString() }}
          {{ open.replies === 1 ? "reply" : "replies" }} on this computer.
        </p>
        <p class="muted">Reading them here comes in a later version.</p>
      </template>
      <template v-else>
        <h1>{{ communities.length ? "Your communities" : "No communities yet" }}</h1>
        <p v-if="!communities.length" class="muted">
          The engine is running. Creating an account and joining communities come in the next versions.
        </p>
        <button
          v-for="c in communities"
          :key="c.id"
          class="card"
          @click="current.community = c.id"
          @click.middle="add(c.id)"
        >
          <strong>{{ c.name }}</strong>
          <span v-if="c.description">{{ c.description }}</span>
          <span class="muted">{{ count(c.topics, "post") }}</span>
        </button>
        <p class="muted folder">
          Everything is stored in <span class="mono">{{ status.folder }}</span>
        </p>
      </template>
    </main>
  </div>
</template>
