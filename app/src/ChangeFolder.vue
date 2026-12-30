<script setup lang="ts">
import { ref } from "vue";
import { changeDataFolder, pickDataFolder, type Choice } from "./engine";
import { useTask } from "./task";

const { missing = false } = defineProps<{
  /** Whether this is the usual folder. */
  usual: boolean;
  /** The folder is not there, so there is nothing to move. */
  missing?: boolean;
}>();
const { busy, problem, run } = useTask();
/** What the owner has to agree to. */
const choice = ref<Choice | null>(null);
/** The app starts again by itself. */
const moved = ref(false);

const pick = (usualOne: boolean) =>
  run(async () => {
    choice.value = await pickDataFolder(usualOne);
  });
const change = (agreed: Choice) =>
  run(async () => {
    await changeDataFolder(agreed);
    moved.value = true;
  });
</script>

<template>
  <p v-if="problem" role="alert">{{ problem.message }}</p>
  <div v-if="!choice" class="bar">
    <button type="button" class="button" :disabled="busy" @click="pick(false)">
      {{ missing ? "Choose another folder" : "Change folder" }}
    </button>
    <button v-if="!usual" type="button" class="button" :disabled="busy" @click="pick(true)">
      Use the usual folder
    </button>
  </div>
  <div v-else class="agree">
    <p>
      <strong>{{ choice.filled ? "Use the data in this folder?" : "Keep TorBoard’s data in this folder?" }}</strong>
    </p>
    <p class="mono path">{{ choice.folder }}</p>
    <p v-if="choice.synced" role="note" class="careful">
      This folder seems to be copied to the internet by {{ choice.synced }}. That can damage TorBoard’s data, and puts a
      copy of it on their servers. Better choose another one.
    </p>
    <p v-if="choice.filled" class="muted">
      It already holds TorBoard data, so TorBoard will use that. Nothing is moved.
      <template v-if="!missing">What you have now stays in the old folder.</template>
    </p>
    <p v-else-if="missing" class="muted">
      TorBoard starts there without your account. To get your data back instead, connect the drive it is on.
    </p>
    <p v-else class="muted">
      TorBoard copies everything there, checks the copy and starts again. Then it deletes the old one. You are offline
      meanwhile.
    </p>
    <div class="bar">
      <button type="button" class="button go" :disabled="busy || moved" @click="change(choice)">
        {{ moved ? "Starting again…" : busy ? "Moving…" : choice.filled || missing ? "Use it" : "Move and restart" }}
      </button>
      <button type="button" class="button" :disabled="busy || moved" @click="choice = null">Cancel</button>
    </div>
  </div>
</template>

<style scoped>
.agree {
  display: grid;
  gap: 8px;
}

.path {
  overflow-wrap: anywhere;
}

.careful {
  padding: 8px 12px;
  border-left: 3px solid #e0b252;
}
</style>
