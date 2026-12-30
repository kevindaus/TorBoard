<script setup lang="ts">
import Ago from "./Ago.vue";
import { markRead, type Community, type News } from "./engine";
import type { Place } from "./tabs";
import { useTask } from "./task";
import { count } from "./text";

const SHOWN = 20;

const { communities } = defineProps<{ news: News[]; communities: Community[] }>();
const emit = defineEmits<{ go: [place: Place]; changed: [] }>();
const { busy, problem, run } = useTask();
const nameOf = (id: string) => communities.find((c) => c.id === id)?.name ?? "";
const what = (n: News) => (n.replies ? count(n.replies, "new reply", "new replies") : "New post");
const readAll = () =>
  run(async () => {
    await markRead(null);
    emit("changed");
  });
</script>

<template>
  <div class="bar">
    <h1>New for you</h1>
    <button class="button end" :disabled="busy" @click="readAll">Mark all as read</button>
  </div>
  <p v-if="problem" role="alert">{{ problem.message }}</p>
  <button
    v-for="n in news.slice(0, SHOWN)"
    :key="n.post"
    class="card"
    @click="emit('go', { community: n.community, post: { id: n.post, title: n.title } })"
  >
    <span class="muted">
      {{ what(n) }} in {{ nameOf(n.community) }}<template v-if="n.main_topic">, {{ n.main_topic }}</template
      >, <Ago :time="n.time" />
    </span>
    <strong>{{ n.title }}</strong>
    <span class="excerpt">{{ n.author.nickname }}: {{ n.excerpt }}</span>
  </button>
  <p v-if="news.length > SHOWN" class="muted">And {{ count(news.length - SHOWN, "more post", "more posts") }}</p>
</template>
