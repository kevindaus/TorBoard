<script setup lang="ts">
import { onMounted, ref } from "vue";
import {
  getUpdates,
  installUpdate,
  lookForUpdate,
  lookForUpdatesAutomatically,
  type Release,
  type Updates,
} from "./engine";
import { useTask } from "./task";

const release = defineModel<Release | null>({ required: true });
const { busy, problem, run } = useTask();
const updates = ref<Updates>();
const looked = ref(false);
const installing = ref(false);

const load = async () => (updates.value = await getUpdates());
onMounted(() => run(load));

const look = () =>
  run(async () => {
    looked.value = false;
    release.value = await lookForUpdate(true);
    looked.value = true;
  });
const choose = (on: boolean) =>
  run(async () => {
    await lookForUpdatesAutomatically(on);
    await load();
  });
const install = (version: string) =>
  run(async () => {
    installing.value = true;
    try {
      await installUpdate(version);
    } finally {
      installing.value = false;
    }
  });
</script>

<template>
  <template v-if="updates">
    <p>You have version {{ updates.version }}.</p>
    <p v-if="!updates.possible" class="muted">
      This copy can’t update itself yet. New versions appear on github.com/kevindaus/TorBoard/releases.
    </p>
    <template v-else>
      <div v-if="release" class="choice">
        <strong>Version {{ release.version }} is available</strong>
        <p v-if="release.notes" class="notes">{{ release.notes }}</p>
        <p class="muted">TorBoard checks that it really comes from the project before installing it.</p>
        <button class="button go" :disabled="busy" @click="install(release.version)">
          {{ installing ? "Downloading…" : "Install and restart" }}
        </button>
      </div>
      <div v-else class="bar">
        <button class="button" :disabled="busy" @click="look">{{ busy ? "Looking…" : "Look for updates" }}</button>
        <span class="muted" role="status">{{ looked ? "There is no newer version." : "" }}</span>
      </div>
      <label class="check">
        <input
          type="checkbox"
          :checked="updates.automatic"
          :disabled="busy"
          @change="choose(($event.target as HTMLInputElement).checked)"
        />
        Look for updates by itself
      </label>
      <p class="muted">
        Nothing is installed until you say so.
        {{
          updates.vpn_only
            ? "TorBoard asks only other members, because GitHub could see your normal address."
            : "TorBoard asks GitHub, which can see your IP address, and other members."
        }}
        It passes the newest version on to members who ask.
      </p>
    </template>
  </template>
  <p v-if="problem" role="alert">{{ problem.message }}</p>
</template>
