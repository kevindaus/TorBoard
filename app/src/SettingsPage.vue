<script setup lang="ts">
import { onMounted, ref } from "vue";
import Avatar from "./Avatar.vue";
import ChangeFolder from "./ChangeFolder.vue";
import ConnectionChoice from "./ConnectionChoice.vue";
import {
  getAllInvites,
  notify,
  rename,
  startsWithComputer,
  startWithComputer,
  stay as setStay,
  type Me,
  type Release,
} from "./engine";
import { useTask } from "./task";
import UpdateChoice from "./UpdateChoice.vue";

const { me } = defineProps<{
  me: Me;
  folder: string;
  usual: boolean;
  canMove: boolean;
  notifications: boolean;
  stay: boolean;
}>();
const release = defineModel<Release | null>("release", { required: true });
// Whoever comes to install an update should not have to search for it.
const updateFirst = release.value !== null;
const emit = defineEmits<{ changed: []; backup: []; tour: []; blocks: [] }>();
const { busy, problem, run } = useTask();
const nickname = ref(me.nickname);
const saved = ref(false);
const copied = ref(false);

const save = () =>
  run(async () => {
    saved.value = false;
    await rename(nickname.value);
    saved.value = true;
    emit("changed");
  });
const choose = (on: boolean) =>
  run(async () => {
    await notify(on);
    emit("changed");
  });
const chooseStay = (on: boolean) =>
  run(async () => {
    await setStay(on);
    emit("changed");
  });
const starts = ref(false);
const askStarts = async () => (starts.value = await startsWithComputer());
onMounted(() => askStarts().catch(() => {}));
const chooseStart = (on: boolean) =>
  run(async () => {
    await startWithComputer(on).finally(askStarts);
  });
const linksCopied = ref(false);
const copyLinks = () =>
  run(async () => {
    const links = await getAllInvites();
    if (!links) throw new Error("You are not in a community yet.");
    await navigator.clipboard.writeText(links);
    linksCopied.value = true;
  });
const copy = () =>
  run(async () => {
    await navigator.clipboard.writeText(me.tag);
    copied.value = true;
  });
</script>

<template>
  <div class="column settings">
    <h1>Settings</h1>
    <p v-if="problem" role="alert">{{ problem.message }}</p>
    <section v-if="updateFirst">
      <h2>Updates</h2>
      <UpdateChoice v-model="release" />
    </section>
    <section>
      <h2>Account</h2>
      <form @submit.prevent="save">
        <label for="rename">Nickname</label>
        <div class="bar">
          <input id="rename" v-model="nickname" maxlength="40" autocomplete="off" @input="saved = false" />
          <button class="button" :disabled="busy || !nickname.trim() || nickname.trim() === me.nickname">Save</button>
        </div>
        <p class="muted" role="status">
          {{ saved ? "Saved. " : "" }}New posts use the new name. Old posts keep the name they were written under.
        </p>
      </form>
      <div class="line">
        <Avatar :tag="me.tag" />
        <span class="grow">
          <strong>Your permanent tag</strong><br />
          <span class="mono">{{ me.tag }}</span>
        </span>
        <button class="button" @click="copy">{{ copied ? "Copied" : "Copy" }}</button>
      </div>
      <div class="line">
        <span class="grow">
          <strong>Backup</strong>
          <p class="muted">
            {{
              me.backed_up
                ? "You wrote down your 12 words."
                : "You have not written down your 12 words yet. If this computer breaks, your account is gone."
            }}
            {{ me.in_file ? "They are kept in an ordinary file, because this computer had no password store." : "" }}
          </p>
        </span>
        <button class="button" @click="emit('backup')">Show my 12 words</button>
      </div>
    </section>
    <section>
      <h2>Another computer</h2>
      <p>You can use this account on two computers. Posts from either one show up on both.</p>
      <ol>
        <li>On the other computer, choose “I already have an account” and type your 12 words.</li>
        <li>Copy your community links here. On the other computer, select + and paste them all at once.</li>
        <li>Keep TorBoard open here until it has joined them.</li>
      </ol>
      <p class="muted">
        Never send your 12 words in a message, since they are the key to your account. The links contain your IP
        address. Blocks, settings and what you follow are not copied.
      </p>
      <div class="bar">
        <button class="button" :disabled="busy" @click="copyLinks">
          {{ linksCopied ? "Copied" : "Copy my community links" }}
        </button>
      </div>
    </section>
    <section>
      <h2>Connection</h2>
      <ConnectionChoice @changed="emit('changed')" />
    </section>
    <section>
      <h2>In the background</h2>
      <label class="check">
        <input
          type="checkbox"
          :checked="stay"
          :disabled="busy"
          @change="chooseStay(($event.target as HTMLInputElement).checked)"
        />
        Keep running when I close the window
      </label>
      <label class="check">
        <input
          type="checkbox"
          :checked="starts"
          :disabled="busy"
          @change="chooseStart(($event.target as HTMLInputElement).checked)"
        />
        Start TorBoard when I sign in to this computer
      </label>
      <p class="muted">
        TorBoard then goes on receiving and sharing posts. Open or quit it from its icon near the clock, or start it
        again to see its window.
      </p>
    </section>
    <section>
      <h2>Notifications</h2>
      <label class="check">
        <input
          type="checkbox"
          :checked="notifications"
          :disabled="busy"
          @change="choose(($event.target as HTMLInputElement).checked)"
        />
        Notify me about news while I use other programs
      </label>
      <p class="muted">
        You get news from posts you wrote in, and from posts and main topics you follow. TorBoard has to be running.
      </p>
    </section>
    <section>
      <h2>Blocks</h2>
      <p>Hide accounts, or follow a block list that another member keeps.</p>
      <div class="bar">
        <button class="button" @click="emit('blocks')">Blocked accounts and lists</button>
      </div>
    </section>
    <section>
      <h2>Storage</h2>
      <p>Communities are saved as plain text that you can open in any editor.</p>
      <p class="mono">{{ folder }}</p>
      <ChangeFolder v-if="canMove" :usual="usual" />
      <p v-else class="muted">TORBOARD_HOME sets this folder, so it cannot be changed here.</p>
    </section>
    <section v-if="!updateFirst">
      <h2>Updates</h2>
      <UpdateChoice v-model="release" />
    </section>
    <section>
      <h2>Tutorial</h2>
      <div class="bar">
        <button class="button" @click="emit('tour')">Show the tutorial again</button>
      </div>
    </section>
  </div>
</template>
