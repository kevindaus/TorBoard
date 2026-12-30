<script setup lang="ts">
import { ref } from "vue";
import { useLatest } from "./latest";
import { useTask } from "./task";

/** `ask` reads what it depends on before it waits, as for `useLatest`. */
const { ask, choose } = defineProps<{
  ask: () => Promise<boolean>;
  choose: (follow: boolean) => Promise<unknown>;
  about: string;
}>();
const emit = defineEmits<{ changed: [] }>();
const changes = ref(0);
const { data: follows } = useLatest(() => {
  void changes.value;
  return ask();
});
const { busy, problem, run } = useTask();
const press = () =>
  run(async () => {
    await choose(!follows.value);
    changes.value++;
    emit("changed");
  });
</script>

<template>
  <button
    class="button"
    :aria-pressed="!!follows"
    :title="problem?.message ?? about"
    :disabled="busy || follows === undefined"
    @click="press"
  >
    {{ follows ? "Following" : "Follow" }}
  </button>
</template>
