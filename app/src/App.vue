<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from "vue";
import AddCommunity from "./AddCommunity.vue";
import Avatar from "./Avatar.vue";
import BackupWords from "./BackupWords.vue";
import Dialog from "./Dialog.vue";
import { asProblem, cancelCommunity, getView, type View } from "./engine";
import Invite from "./Invite.vue";
import SignUp from "./SignUp.vue";
import { useTabs } from "./tabs";

const REFRESH_MS = 2000;
const COLORS = ["#2f6f9f", "#7a4fa3", "#a8443f", "#94620f", "#3d7a4a", "#8a5136", "#5b5fa8", "#9a3f72"];

const view = ref<View>({
  state: "starting",
  problem: null,
  folder: "",
  me: null,
  connected: 0,
  communities: [],
  founding: null,
});
const communities = computed(() => view.value.communities);
const dialog = ref<"add" | "backup" | "invite">();
const { tabs, at, current, add, close, press } = useTabs();
const find = (id?: string) => communities.value.find((c) => c.id === id);
const open = computed(() => find(current.value.community));

const mac = navigator.platform.startsWith("Mac");
const shortcut = (key: string) => (mac ? `⌘${key}` : `Ctrl+${key}`);

function onKey(event: KeyboardEvent) {
  if (dialog.value || view.value.state === "signing_up") return;
  if (press(event, mac)) event.preventDefault();
}

const network = computed(() => {
  const { state, connected } = view.value;
  if (state === "failed") return "Not running";
  if (state !== "running") return "Starting…";
  return connected ? `Connected to ${count(connected, "computer")}` : "Looking for others";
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
  clearTimeout(timer);
  try {
    view.value = await getView();
  } catch (error) {
    view.value = { ...view.value, state: "failed", problem: asProblem(error).message };
  }
  clearTimeout(timer);
  if (!gone) timer = setTimeout(refresh, REFRESH_MS);
}

async function joined(id: string) {
  dialog.value = undefined;
  await refresh();
  current.value.community = id;
}

function creating() {
  dialog.value = undefined;
  current.value.community = undefined;
  refresh();
}

async function cancel() {
  await cancelCommunity();
  await refresh();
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
  <SignUp v-if="view.state === 'signing_up'" :me="view.me" @changed="refresh" />
  <template v-else>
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
      <button
        v-if="view.state === 'running'"
        class="tile add"
        aria-label="Join or create a community"
        title="Join or create a community"
        @click="dialog = 'add'"
      >
        +
      </button>
    </nav>

    <aside>
      <h2>{{ open?.name ?? "TorBoard" }}</h2>
      <p class="muted about">{{ open?.description || (open ? "No description." : "A forum with no server.") }}</p>
      <footer>
        <p role="status"><span class="dot" :class="view.state" />{{ network }}</p>
        <p v-if="view.me" class="who">
          <Avatar :tag="view.me.tag" />
          <span
            ><strong>{{ view.me.nickname || "Your account" }}</strong
            ><span class="mono">{{ view.me.tag }}</span></span
          >
        </p>
      </footer>
    </aside>

    <div class="page">
      <div class="tabs">
        <div v-for="(tab, n) in tabs" :key="tab.key" class="tab" :class="{ on: n === at }" @click.middle="close(n)">
          <button class="name" :aria-current="n === at ? 'page' : undefined" @click="at = n">
            {{ find(tab.community)?.name ?? "Home" }}
          </button>
          <button
            class="x"
            :aria-label="`Close tab ${n + 1}`"
            :title="`Close tab (${shortcut('W')})`"
            @click="close(n)"
          >
            ✕
          </button>
        </div>
        <button class="new" aria-label="New tab" :title="`New tab (${shortcut('T')})`" @click="add()">+</button>
      </div>
      <p v-if="view.me && !view.me.backed_up" class="notice">
        Your account has no backup. If this computer breaks, it’s gone.
        <button @click="dialog = 'backup'">Back it up now</button>
      </p>
      <main>
        <template v-if="view.state === 'failed'">
          <h1>TorBoard could not start</h1>
          <p role="alert">{{ view.problem }}</p>
          <p class="muted">Close the app and open it again to retry.</p>
        </template>
        <h1 v-else-if="view.state === 'starting'">Starting…</h1>
        <template v-else-if="open">
          <h1>{{ open.name }}</h1>
          <p>
            {{ count(open.topics, "post") }} and {{ open.replies.toLocaleString() }}
            {{ open.replies === 1 ? "reply" : "replies" }} on this computer.
          </p>
          <p class="muted">Reading and writing them here comes in the next version.</p>
          <button class="button go" @click="dialog = 'invite'">Invite people</button>
        </template>
        <template v-else>
          <h1>{{ communities.length ? "Your communities" : "Welcome to TorBoard" }}</h1>
          <div v-if="view.founding" class="card" role="status">
            <template v-if="view.founding.problem">
              <strong>{{ view.founding.name }} could not be made</strong>
              <span>{{ view.founding.problem }}</span>
              <button class="button" @click="cancel">Dismiss</button>
            </template>
            <template v-else>
              <strong>Making {{ view.founding.name }}…</strong>
              <span class="muted">
                This takes about 5 minutes, sometimes 15. The work keeps spammers from making thousands. You can use
                other tabs, but keep TorBoard open.
              </span>
              <button class="button" @click="cancel">Cancel</button>
            </template>
          </div>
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
          <template v-if="!communities.length && !view.founding">
            <p>You’re not in a community yet. Join one with a link from a member, or start your own.</p>
            <button class="button go" @click="dialog = 'add'">Join or create a community</button>
          </template>
          <p class="muted folder">
            Everything is stored in <span class="mono">{{ view.folder }}</span>
          </p>
        </template>
      </main>
    </div>

    <Dialog v-if="dialog === 'add'" title="Join or create a community" @close="dialog = undefined">
      <AddCommunity @joined="joined" @creating="creating" />
    </Dialog>
    <Dialog v-if="dialog === 'backup'" title="Write down your 12 words" @close="dialog = undefined">
      <BackupWords
        @done="
          dialog = undefined;
          refresh();
        "
      />
    </Dialog>
    <Dialog v-if="dialog === 'invite' && open" :title="`Invite people to ${open.name}`" @close="dialog = undefined">
      <Invite :community="open.id" />
    </Dialog>
  </template>
</template>
