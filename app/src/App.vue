<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, useTemplateRef, watch } from "vue";
import ActivityPage from "./ActivityPage.vue";
import AddCommunity from "./AddCommunity.vue";
import Avatar from "./Avatar.vue";
import BackupWords from "./BackupWords.vue";
import BlocksPage from "./BlocksPage.vue";
import Dialog from "./Dialog.vue";
import {
  asProblem,
  cancelCommunity,
  finishTour,
  getView,
  lookForUpdate,
  print,
  type Release,
  type Sort,
  type View,
} from "./engine";
import Invite from "./Invite.vue";
import HomeNews from "./HomeNews.vue";
import MainTopics from "./MainTopics.vue";
import ChangeFolder from "./ChangeFolder.vue";
import CloseChoice from "./CloseChoice.vue";
import MapPage from "./MapPage.vue";
import NewMainTopic from "./NewMainTopic.vue";
import NewPost from "./NewPost.vue";
import PersonPage from "./PersonPage.vue";
import PostList from "./PostList.vue";
import PostThread from "./PostThread.vue";
import SearchBox from "./SearchBox.vue";
import SettingsPage from "./SettingsPage.vue";
import SignUp from "./SignUp.vue";
import { useTabs, type Place } from "./tabs";
import Tour from "./Tour.vue";
import { count, initials, tileColor } from "./text";

const REFRESH_MS = 2000;
const LOOK_FOR_UPDATES_MS = 6 * 60 * 60 * 1000;

const view = ref<View>({
  state: "starting",
  problem: null,
  folder: "",
  usual_folder: true,
  can_move: false,
  vpn_off: false,
  toured: true,
  me: null,
  connected: 0,
  communities: [],
  founding: null,
  writing: [],
  news: [],
  notifications: true,
  stay: null,
  closing: false,
  update: null,
});
const communities = computed(() => view.value.communities);
const dialog = ref<"add" | "backup" | "invite" | "tour" | "main topic" | "search">();
const { tabs, at, current, add, go, back, forward, close, press } = useTabs();
const here = computed(() => current.value.here);
const sort = ref<Sort>("latest_reply");
const find = (id?: string) => communities.value.find((c) => c.id === id);
const mine = computed(() => !!view.value.me && here.value.person?.account === view.value.me.account);
/** Replies to this post that are still being signed, or new things in this list. */
const pending = computed(() =>
  view.value.writing.filter(({ community, draft }) => {
    const { post, mainTopic } = here.value;
    if (community !== here.value.community || draft.kind === "link" || draft.kind === "profile") return false;
    if (draft.kind === "blocklist") return false;
    if ("post" in draft) return draft.post === post?.id;
    return !post && (!mainTopic || draft.kind !== "post" || draft.main_topic === mainTopic);
  }),
);
const open = computed(() => find(here.value.community));

const mac = navigator.platform.startsWith("Mac");
const shortcut = (key: string) => (mac ? `⌘${key}` : `Ctrl+${key}`);

function onKey(event: KeyboardEvent) {
  if (dialog.value || view.value.state === "signing_up") return;
  if (event.key.toLowerCase() === "p" && (mac ? event.metaKey : event.ctrlKey) && !event.shiftKey && !event.altKey) {
    // Other pages have nothing worth printing.
    if (here.value.post) print().catch(() => {});
    event.preventDefault();
  } else if (
    event.key.toLowerCase() === "k" &&
    (mac ? event.metaKey : event.ctrlKey) &&
    !event.shiftKey &&
    !event.altKey
  ) {
    if (view.value.state === "running") dialog.value = "search";
    event.preventDefault();
  } else if (press(event, mac)) event.preventDefault();
}

/** The owner chose where the data is, so opening it can need their help. */
const elsewhere = computed(() => view.value.can_move && !view.value.usual_folder);
const slow = ref(false);
const slowTimer = setTimeout(() => (slow.value = true), 3000);
onUnmounted(() => clearTimeout(slowTimer));

const network = computed(() => {
  const { state, connected } = view.value;
  if (state === "failed") return "Not running";
  if (state !== "running") return "Starting…";
  if (view.value.vpn_off) return "Offline: your VPN is off";
  return connected ? `Connected to ${count(connected, "computer")}` : "Looking for others";
});

const PAGES = {
  map: "Explore communities",
  activity: "Activity",
  settings: "Settings",
  blocks: "Blocked accounts and lists",
};
const name = (place: Place) =>
  place.page
    ? PAGES[place.page]
    : place.compose
      ? "New post"
      : (place.post?.title ?? place.person?.nickname ?? place.mainTopic ?? find(place.community)?.name ?? "Home");

// The name that a saved PDF gets.
watch(
  () => name(here.value),
  (title) => (document.title = title),
  { immediate: true },
);

// Going back to a list returns the reader to the same spot in it. The list has
// to load first, and until then its position means nothing.
const main = useTemplateRef("main");
let placed = true;
watch(
  () => here.value,
  () => {
    placed = false;
    if (!here.value.community && !here.value.person) nextTick(ready);
  },
);
function ready() {
  if (main.value) main.value.scrollTop = here.value.scroll ?? 0;
  placed = true;
}
function onScroll() {
  if (placed && main.value) here.value.scroll = main.value.scrollTop;
}

let timer: ReturnType<typeof setTimeout> | undefined;
let gone = false;

// A failed look is no news. The settings page says more when asked.
const release = ref<Release | null>(null);
let looking: ReturnType<typeof setInterval> | undefined;
const look = async () => (release.value = (await lookForUpdate(false).catch(() => null)) ?? release.value);
watch(
  () => view.value.state === "running",
  (running) => {
    clearInterval(looking);
    if (!running) return;
    look();
    looking = setInterval(look, LOOK_FOR_UPDATES_MS);
  },
);
// Other members can tell of it at any time.
watch(
  () => view.value.update,
  (version) => version && look(),
);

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
  go({ community: id });
}

function creating() {
  dialog.value = undefined;
  go({});
  refresh();
}

async function cancel() {
  await cancelCommunity();
  await refresh();
}

// Once, for people who have just signed up.
watch(
  () => view.value.state === "running" && !view.value.toured,
  (first) => {
    if (first) dialog.value ??= "tour";
  },
);
async function toured() {
  dialog.value = undefined;
  await finishTour().catch(() => {});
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
  clearInterval(looking);
});
</script>

<template>
  <SignUp
    v-if="view.state === 'signing_up'"
    :me="view.me"
    :folder="view.folder"
    :usual="view.usual_folder"
    :can-move="view.can_move"
    @changed="refresh"
  />
  <template v-else>
    <nav class="rail" aria-label="Communities">
      <button
        class="tile home"
        :class="{ on: !open && !here.page && !here.person }"
        :aria-label="view.news.length ? `Home, ${count(view.news.length, 'post')} with news` : 'Home'"
        title="Home"
        @click="go({})"
      >
        <svg width="26" height="26" viewBox="0 0 28 28" aria-hidden="true">
          <path d="M3 5h22v13H14l-6 6v-6H3z" fill="currentColor" />
          <path class="lines" d="M8 10h12M8 14h7" stroke-width="2" />
        </svg>
        <span v-if="view.news.length" class="badge">{{ view.news.length > 99 ? "99+" : view.news.length }}</span>
      </button>
      <hr />
      <button
        v-for="c in communities"
        :key="c.id"
        class="tile"
        :class="{ on: c.id === here.community }"
        :style="{ background: tileColor(c.id) }"
        :aria-label="c.name"
        :title="c.name"
        @click="go({ community: c.id })"
        @click.middle="add({ community: c.id })"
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
      <button
        v-if="communities.length"
        class="tile add"
        :class="{ on: here.page === 'map' }"
        aria-label="Explore communities"
        title="Explore communities"
        @click="go({ page: 'map' })"
        @click.middle="add({ page: 'map' })"
      >
        <svg
          width="24"
          height="24"
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          stroke-width="2"
          aria-hidden="true"
        >
          <path d="M7 7l10 3M7 8l4 9M16 11l-4 6" />
          <circle cx="6" cy="6" r="3" />
          <circle cx="18" cy="10" r="3" />
          <circle cx="11" cy="18" r="3" />
        </svg>
      </button>
    </nav>

    <aside>
      <h2>{{ open?.name ?? "TorBoard" }}</h2>
      <button v-if="view.state === 'running'" class="search-button" @click="dialog = 'search'">
        <span>Search</span><kbd>{{ shortcut("K") }}</kbd>
      </button>
      <div class="about">
        <p class="muted">{{ open ? open.description : "A forum with no server." }}</p>
        <MainTopics
          v-if="open"
          :key="open.id"
          :community="open"
          :place="here"
          @go="go"
          @add="add"
          @create="dialog = 'main topic'"
        />
      </div>
      <footer>
        <button class="net" title="See what TorBoard is doing" @click="go({ page: 'activity' })">
          <span role="status"><span class="dot" :class="view.vpn_off ? 'starting' : view.state" />{{ network }}</span>
        </button>
        <button v-if="release" class="button go" @click="go({ page: 'settings' })">
          Version {{ release.version }} is available
        </button>
        <p v-if="view.me" class="who">
          <button
            class="self"
            title="Your profile"
            @click="go({ person: { account: view.me.account, nickname: view.me.nickname } })"
          >
            <Avatar :tag="view.me.tag" />
            <span
              ><strong>{{ view.me.nickname || "Your account" }}</strong
              ><span class="mono">{{ view.me.tag }}</span></span
            >
          </button>
          <button class="gear" aria-label="Settings" title="Settings" @click="go({ page: 'settings' })">
            <svg
              width="19"
              height="19"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              stroke-width="2"
              aria-hidden="true"
            >
              <path d="M3 7h9M18 7h3M3 17h3M12 17h9" />
              <circle cx="15" cy="7" r="3" />
              <circle cx="9" cy="17" r="3" />
            </svg>
          </button>
        </p>
      </footer>
    </aside>

    <div class="page">
      <div class="tabs">
        <div v-for="(tab, n) in tabs" :key="tab.key" class="tab" :class="{ on: n === at }" @click.middle="close(n)">
          <button class="name" :aria-current="n === at ? 'page' : undefined" @click="at = n">
            {{ name(tab.here) }}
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
      <header>
        <button
          aria-label="Back"
          :title="`Back (${mac ? '⌘[' : 'Alt+←'})`"
          :disabled="!current.past.length"
          @click="back"
        >
          ←
        </button>
        <button
          aria-label="Forward"
          :title="`Forward (${mac ? '⌘]' : 'Alt+→'})`"
          :disabled="!current.future.length"
          @click="forward"
        >
          →
        </button>
        <strong>{{ here.post ? (open?.name ?? "") : name(here) }}</strong>
        <button v-if="open" class="button" @click="dialog = 'invite'">Invite people</button>
      </header>
      <main ref="main" @scroll.passive="onScroll">
        <template v-if="view.state === 'failed'">
          <h1>TorBoard could not start</h1>
          <p role="alert">{{ view.problem }}</p>
          <ChangeFolder v-if="elsewhere" :usual="view.usual_folder" missing />
          <p v-else class="muted">Close the app and open it again to retry.</p>
        </template>
        <template v-else-if="view.state === 'starting'">
          <h1>Starting…</h1>
          <template v-if="slow && elsewhere">
            <p>
              TorBoard is opening <span class="mono">{{ view.folder }}</span>
            </p>
            <p>Your computer may be asking whether TorBoard may use that folder. If so, allow it.</p>
            <ChangeFolder :usual="view.usual_folder" missing />
          </template>
        </template>
        <MapPage
          v-else-if="here.page === 'map'"
          :communities="communities"
          :writing="view.writing.filter((w) => w.draft.kind === 'link')"
          @go="go"
          @joined="joined"
          @changed="refresh"
        />
        <ActivityPage v-else-if="here.page === 'activity'" :communities="communities" @changed="refresh" />
        <SettingsPage
          v-else-if="here.page === 'settings' && view.me"
          v-model:release="release"
          :me="view.me"
          :folder="view.folder"
          :usual="view.usual_folder"
          :can-move="view.can_move"
          :notifications="view.notifications"
          :stay="view.stay === true"
          @changed="refresh"
          @backup="dialog = 'backup'"
          @tour="dialog = 'tour'"
          @blocks="go({ page: 'blocks' })"
        />
        <BlocksPage
          v-else-if="here.page === 'blocks' && view.me"
          :communities="communities"
          :me="view.me"
          :writing="view.writing.filter((w) => w.draft.kind === 'blocklist')"
          @go="go"
          @changed="refresh"
        />
        <PersonPage
          v-else-if="here.person"
          :key="`${current.key} ${here.person.account}`"
          :place="here"
          :communities="communities"
          :mine="mine"
          :writing="mine ? view.writing.filter((w) => w.draft.kind === 'profile') : []"
          @go="go"
          @changed="refresh"
          @ready="ready"
        />
        <NewPost
          v-else-if="open && here.compose"
          :key="`${current.key} ${open.id} new`"
          :community="open"
          :place="here"
          @go="go"
          @changed="refresh"
        />
        <PostThread
          v-else-if="open && here.post"
          :key="`${current.key} ${here.post.id}`"
          :community="open"
          :post="here.post.id"
          :at="here.post.at"
          :fresh="view.news.some((n) => n.post === here.post?.id)"
          :writing="pending"
          @changed="refresh"
          @go="go"
          @ready="ready"
        />
        <PostList
          v-else-if="open"
          :key="`${current.key} ${open.id} ${here.mainTopic}`"
          v-model:sort="sort"
          :community="open"
          :place="here"
          :writing="pending"
          @changed="refresh"
          @go="go"
          @add="add"
          @ready="ready"
        />
        <template v-else>
          <HomeNews v-if="view.news.length" :news="view.news" :communities="communities" @go="go" @changed="refresh" />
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
            @click="go({ community: c.id })"
            @click.middle="add({ community: c.id })"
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

    <Tour v-if="dialog === 'tour'" :shortcut="shortcut" @done="toured" />
    <CloseChoice v-if="view.closing" @done="refresh" />
    <SearchBox
      v-if="dialog === 'search'"
      :communities="communities"
      :community="open"
      @close="dialog = undefined"
      @go="go"
      @add="add"
    />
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
    <Dialog v-if="dialog === 'main topic' && open" title="Add a main topic" @close="dialog = undefined">
      <NewMainTopic
        :community="open"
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
