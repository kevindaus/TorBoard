<script setup lang="ts">
import { nextTick, ref, watch } from "vue";
import Ago from "./Ago.vue";
import AuthorLine from "./AuthorLine.vue";
import Avatar from "./Avatar.vue";
import {
  followMainTopic,
  followsMainTopic,
  getPosts,
  type Card,
  type Community,
  type Sort,
  type Writing,
} from "./engine";
import FollowButton from "./FollowButton.vue";
import { useLatest } from "./latest";
import type { Place } from "./tabs";
import { count } from "./text";
import WritingCard from "./WritingCard.vue";

const PAGE = 50;

const { community, place } = defineProps<{ community: Community; place: Place; writing: Writing[] }>();
const emit = defineEmits<{ go: [place: Place]; add: [place: Place]; ready: []; changed: [] }>();
const sort = defineModel<Sort>("sort", { required: true });
const showHidden = ref(false);

const { data, problem } = useLatest(() => {
  void community.records;
  void community.hidden;
  return getPosts(community.id, {
    main_topic: place.mainTopic ?? null,
    sort: sort.value,
    limit: place.shown ?? PAGE,
    show_hidden: showHidden.value,
  });
});
watch(data, () => nextTick(() => emit("ready")), { once: true });

const to = (card: Card): Place => ({ community: community.id, post: { id: card.id, title: card.title } });
</script>

<template>
  <div class="column">
    <div class="bar">
      <span class="muted">{{ data ? count(data.total, "post") : "" }}</span>
      <select v-model="sort" aria-label="Sort posts">
        <option value="latest_reply">Latest replies</option>
        <option value="newest">Newest posts</option>
      </select>
      <FollowButton
        v-if="place.mainTopic"
        class="end"
        about="Following a main topic tells you about new posts in it"
        :ask="() => followsMainTopic(community.id, place.mainTopic!)"
        :choose="(follow) => followMainTopic(community.id, place.mainTopic!, follow)"
        @changed="emit('changed')"
      />
      <button
        class="button go"
        :class="{ end: !place.mainTopic }"
        @click="emit('go', { community: community.id, mainTopic: place.mainTopic, compose: true })"
      >
        New post
      </button>
    </div>
    <WritingCard v-for="w in writing" :key="w.id" :writing="w" @changed="emit('changed')" />
    <p v-if="problem" role="alert">{{ problem }}</p>
    <template v-if="data">
      <article v-for="card in data.cards" :key="card.id" class="card post-card" @click.middle="emit('add', to(card))">
        <div class="by">
          <Avatar :tag="card.author.tag" />
          <AuthorLine :author="card.author" :time="card.time" @go="(place) => emit('go', place)" />
          <button
            v-if="card.main_topic && !place.mainTopic"
            class="chip"
            @click="emit('go', { community: community.id, mainTopic: card.main_topic })"
          >
            {{ card.main_topic }}
          </button>
        </div>
        <button class="open" @click="emit('go', to(card))">
          <strong>{{ card.title }}</strong>
          <span v-if="card.withdrawn" class="muted">Taken back by its author.</span>
          <span v-else class="excerpt">{{ card.excerpt }}</span>
        </button>
        <p class="muted">
          {{ count(card.replies, "reply", "replies")
          }}<template v-if="card.replies">, latest <Ago :time="card.latest" /></template>
        </p>
      </article>
      <button v-if="data.cards.length < data.total" class="button" @click="place.shown = (place.shown ?? PAGE) + PAGE">
        Show more
      </button>
      <p v-if="data.hidden" class="muted">
        {{ count(data.hidden, "post") }} from people you hide.
        <button class="link" @click="showHidden = !showHidden">{{ showHidden ? "Hide again" : "Show" }}</button>
      </p>
      <div v-if="!data.total && !data.hidden && !writing.length" class="empty">
        <strong>No posts here yet</strong>
        <p class="muted">
          Posts from other members show up as soon as they reach this computer. You can also write the first one.
        </p>
      </div>
    </template>
  </div>
</template>
