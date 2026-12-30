<script setup lang="ts">
import { computed, nextTick, useTemplateRef, watch } from "vue";
import { write, type Community, type Entry } from "./engine";
import { useDraft } from "./drafts";
import DailyLimit from "./DailyLimit.vue";
import { useTask } from "./task";

const { community, post, entries } = defineProps<{ community: Community; post: string; entries: Entry[] }>();
const emit = defineEmits<{ changed: [] }>();
/** The reply being answered, or nothing for the post itself. */
const to = defineModel<string>("to");
const { busy, problem, run } = useTask();
const { draft, clear } = useDraft(`reply ${post}`, { text: "" });
const box = useTemplateRef("box");
const answered = computed(() => entries.find((e) => e.id === to.value && e.id !== post));
watch(to, (id) => id && nextTick(() => box.value?.focus()));

const send = () =>
  run(async () => {
    if (!draft.text.trim()) return;
    await write(community.id, { kind: "reply", post, to: answered.value?.id ?? post, text: draft.text });
    clear();
    to.value = undefined;
    emit("changed");
  });
</script>

<template>
  <form class="reply" @submit.prevent="send" @keydown.ctrl.enter="send" @keydown.meta.enter="send">
    <p v-if="answered" class="muted">
      Replying to {{ answered.author.nickname }}
      <button type="button" class="link" @click="to = undefined">Reply to the post instead</button>
    </p>
    <textarea ref="box" v-model="draft.text" rows="3" aria-label="Your reply" placeholder="Write a reply" />
    <DailyLimit
      v-if="community.allowance && (draft.text || !community.allowance.left)"
      :allowance="community.allowance"
    />
    <p v-if="problem" role="alert">{{ problem.message }}</p>
    <button class="button go" :disabled="busy || !draft.text.trim()">Reply</button>
  </form>
</template>
