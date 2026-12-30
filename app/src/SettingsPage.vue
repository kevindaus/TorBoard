<script setup lang="ts">
import { ref } from "vue";
import Avatar from "./Avatar.vue";
import ConnectionChoice from "./ConnectionChoice.vue";
import { notify, rename, type Me, type Release } from "./engine";
import { useTask } from "./task";
import UpdateChoice from "./UpdateChoice.vue";

const { me } = defineProps<{ me: Me; folder: string; notifications: boolean }>();
const release = defineModel<Release | null>("release", { required: true });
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
      <h2>Connection</h2>
      <ConnectionChoice @changed="emit('changed')" />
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
        You get news from posts you wrote in, and from posts and main topics you follow. TorBoard has to be open.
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
    </section>
    <section>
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
