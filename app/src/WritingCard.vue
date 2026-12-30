<script setup lang="ts">
import { computed } from "vue";
import { dismissWriting, tryWritingAgain, type Writing } from "./engine";
import { useTask } from "./task";

const { writing } = defineProps<{ writing: Writing }>();
const emit = defineEmits<{ changed: [] }>();
const { busy, run } = useTask();

const title = computed(() => {
  const { draft } = writing;
  return draft.kind === "post" ? draft.title : draft.kind === "main_topic" ? draft.name : undefined;
});
const DOING: Partial<Record<Writing["draft"]["kind"], string>> = {
  edit: "Saving your edit…",
  take_back: "Taking it back…",
  blocklist: "Publishing your block list…",
  profile: "Saving your profile…",
};
const doing = computed(() => DOING[writing.draft.kind] ?? "Posting…");
const text = computed(() => ("text" in writing.draft ? writing.draft.text : ""));
const act = (what: (id: number) => Promise<unknown>) =>
  run(async () => {
    await what(writing.id);
    emit("changed");
  });
</script>

<template>
  <div class="card pending" role="status">
    <strong v-if="title">{{ title }}</strong>
    <span v-if="text" class="excerpt">{{ text }}</span>
    <template v-if="writing.problem">
      <span role="alert">This did not work: {{ writing.problem }}</span>
      <div class="bar">
        <button class="button" :disabled="busy" @click="act(tryWritingAgain)">Try again</button>
        <button class="button plain" :disabled="busy" @click="act(dismissWriting)">Discard</button>
      </div>
    </template>
    <span v-else-if="writing.first" class="muted">
      Posting… Your first post in a community takes about 5 minutes, sometimes 15, to keep spammers out. Later ones take
      seconds. If you close TorBoard, it goes on next time.
    </span>
    <span v-else class="muted">{{ doing }}</span>
  </div>
</template>
