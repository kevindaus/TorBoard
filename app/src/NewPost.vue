<script setup lang="ts">
import { getMainTopics, write, type Community } from "./engine";
import { useDraft } from "./drafts";
import DailyLimit from "./DailyLimit.vue";
import { useLatest } from "./latest";
import type { Place } from "./tabs";
import { useTask } from "./task";

const { community, place } = defineProps<{ community: Community; place: Place }>();
const emit = defineEmits<{ go: [place: Place]; changed: [] }>();
const { busy, problem, run } = useTask();
const { draft, clear } = useDraft(`post ${community.id}`, { title: "", mainTopic: "", text: "" });
if (place.mainTopic) draft.mainTopic = place.mainTopic;

const { data: mainTopics } = useLatest(() => {
  void community.records;
  return getMainTopics(community.id);
});

const post = () =>
  run(async () => {
    const main_topic = draft.mainTopic || null;
    await write(community.id, { kind: "post", main_topic, title: draft.title, text: draft.text });
    clear();
    emit("changed");
    emit("go", { community: community.id, mainTopic: main_topic ?? undefined });
  });
</script>

<template>
  <form class="column compose" @submit.prevent="post" @keydown.ctrl.enter="post" @keydown.meta.enter="post">
    <h1>New post</h1>
    <label for="post-title">Title</label>
    <input id="post-title" v-model="draft.title" maxlength="200" autocomplete="off" autofocus />
    <label for="post-topic">Main topic</label>
    <select id="post-topic" v-model="draft.mainTopic">
      <option value="">None</option>
      <option v-if="draft.mainTopic && !mainTopics?.some((t) => t.name === draft.mainTopic)" :value="draft.mainTopic">
        {{ draft.mainTopic }}
      </option>
      <option v-for="topic in mainTopics" :key="topic.name" :value="topic.name">{{ topic.name }}</option>
    </select>
    <label for="post-text">Text</label>
    <textarea id="post-text" v-model="draft.text" rows="10" />
    <p class="muted">Every member gets a copy, signed by you. Copies on other computers cannot be erased.</p>
    <DailyLimit v-if="community.allowance" :allowance="community.allowance" />
    <p v-if="problem" role="alert">{{ problem.message }}</p>
    <button class="button go" :disabled="busy || !draft.title.trim() || !draft.text.trim()">Post</button>
  </form>
</template>
