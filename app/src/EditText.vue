<script setup lang="ts">
import { onMounted, useTemplateRef } from "vue";
import { useDraft } from "./drafts";
import { write, type Entry } from "./engine";
import { useTask } from "./task";

const { community, post, entry } = defineProps<{ community: string; post: string; entry: Entry }>();
const emit = defineEmits<{ done: []; changed: [] }>();
const { busy, problem, run } = useTask();
const { draft, forget } = useDraft(`edit ${entry.id}`, { text: entry.text });
const box = useTemplateRef("box");
onMounted(() => box.value?.focus());

const close = () => {
  forget();
  emit("done");
};
const save = () =>
  run(async () => {
    if (!draft.text.trim()) return;
    if (draft.text.trim() !== entry.text) {
      await write(community, { kind: "edit", post, to: entry.id, text: draft.text });
      emit("changed");
    }
    close();
  });
</script>

<template>
  <form
    class="reply"
    @submit.prevent="save"
    @keydown.ctrl.enter="save"
    @keydown.meta.enter="save"
    @keydown.esc.stop="close"
  >
    <textarea ref="box" v-model="draft.text" rows="4" aria-label="Edit your text" />
    <p class="muted">Everyone can still read the first version.</p>
    <p v-if="problem" role="alert">{{ problem.message }}</p>
    <div class="bar">
      <button class="button go" :disabled="busy || !draft.text.trim()">Save</button>
      <button type="button" class="button plain" @click="close">Cancel</button>
    </div>
  </form>
</template>
