<script setup lang="ts">
import { getMainTopics, type Community } from "./engine";
import { useLatest } from "./latest";
import type { Place } from "./tabs";

const { community, place } = defineProps<{ community: Community; place: Place }>();
const emit = defineEmits<{ go: [place: Place]; add: [place: Place]; create: [] }>();
const { data } = useLatest(() => {
  void community.records;
  return getMainTopics(community.id);
});
const to = (mainTopic?: string): Place => ({ community: community.id, mainTopic });
/** Members may write the same name in different ways. */
const same = (a: string, b?: string) => a.toLowerCase() === b?.toLowerCase();
</script>

<template>
  <nav class="topics" aria-label="Main topics">
    <button
      :class="{ on: !place.mainTopic && !place.post }"
      @click="emit('go', to())"
      @click.middle="emit('add', to())"
    >
      <span>All posts</span>
    </button>
    <template v-if="data?.length">
      <h3>Main topics</h3>
      <button
        v-for="topic in data"
        :key="topic.name"
        :class="{ on: same(topic.name, place.mainTopic) }"
        :title="topic.description || topic.name"
        @click="emit('go', to(topic.name))"
        @click.middle="emit('add', to(topic.name))"
      >
        <span>{{ topic.name }}</span>
        <span class="muted" :aria-label="`${topic.posts} posts`">{{ topic.posts || "" }}</span>
      </button>
    </template>
    <button class="muted" @click="emit('create')"><span>+ Add a main topic</span></button>
  </nav>
</template>
