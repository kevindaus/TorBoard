<script setup lang="ts">
import Dialog from "./Dialog.vue";
import { close } from "./engine";
import { useTask } from "./task";

const emit = defineEmits<{ done: [] }>();
const { busy, problem, run } = useTask();
const answer = (stay: boolean | null) =>
  run(async () => {
    await close(stay);
    emit("done");
  });
</script>

<template>
  <Dialog title="Keep TorBoard running?" @close="answer(null)">
    <p>
      Without its window, TorBoard can go on receiving posts and sharing them with other members. Quitting stops that
      until you open it again.
    </p>
    <p class="muted">
      Open or quit it from its icon near the clock, or start it again to see its window. You can change this in
      Settings.
    </p>
    <p v-if="problem" role="alert">{{ problem.message }}</p>
    <div class="bar">
      <button class="button go" :disabled="busy" @click="answer(true)">Keep running</button>
      <button class="button" :disabled="busy" @click="answer(false)">Quit</button>
    </div>
  </Dialog>
</template>
