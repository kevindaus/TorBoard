<script setup lang="ts">
import { nextTick, reactive, ref, watch } from "vue";
import AuthorLine from "./AuthorLine.vue";
import Avatar from "./Avatar.vue";
import { getWhole, print, type Community, type Entry, type Writing } from "./engine";
import { useLatest } from "./latest";
import Reply from "./Reply.vue";
import type { Place } from "./tabs";
import { useTask } from "./task";
import { count } from "./text";
import WritingCard from "./WritingCard.vue";

const { community, post } = defineProps<{ community: Community; post: string; writing: Writing[] }>();
const emit = defineEmits<{ go: [place: Place]; ready: []; changed: [] }>();
/** The reply that the reader is answering. */
const to = ref<string>();

const { data, problem } = useLatest(() => {
  void community.records;
  void community.receipts;
  return getWhole(community.id, post);
});
watch(data, () => nextTick(() => emit("ready")), { once: true });

const { busy, problem: noPrint, run } = useTask();
const today = () => new Date().toLocaleDateString();

/** What the reader opened: hidden messages, and texts from before an edit. */
const revealed = reactive(new Set<string>());
const originals = reactive(new Set<string>());
const toggle = (set: Set<string>, id: string) => (set.has(id) ? set.delete(id) : set.add(id));

const MOST = 100;
const arrived = (computers: number) =>
  computers >= MOST
    ? `On ${MOST} or more other computers`
    : computers
      ? `On ${count(computers, "other computer")}`
      : "Not on another computer yet";

const why = (entry: Entry) => entry.hidden ?? (entry.withdrawn ? "Taken back by its author." : undefined);
</script>

<template>
  <div class="column">
    <p v-if="problem" role="alert">{{ problem }}</p>
    <template v-if="data">
      <div class="bar">
        <button
          v-if="data.main_topic"
          class="chip"
          @click="emit('go', { community: community.id, mainTopic: data.main_topic })"
        >
          {{ data.main_topic }}
        </button>
        <span class="muted">{{ count(data.entries.length - 1, "reply", "replies") }}</span>
        <button class="button print" :disabled="busy" title="Print or save as PDF" @click="run(print)">Print</button>
      </div>
      <p v-if="noPrint" role="alert">{{ noPrint.message }}</p>
      <h1>{{ data.title }}</h1>
      <p class="paper">
        {{ community.name }}<template v-if="data.main_topic">, {{ data.main_topic }}</template
        >. {{ count(data.entries.length - 1, "reply", "replies") }}. Printed from TorBoard on {{ today() }}.
      </p>
      <template v-for="entry in data.entries" :key="entry.id">
        <p v-if="why(entry)" class="collapsed muted">
          {{ why(entry) }}
          <button class="link" @click="toggle(revealed, entry.id)">
            {{ revealed.has(entry.id) ? "Hide again" : "Show" }}
          </button>
        </p>
        <article v-if="!why(entry) || revealed.has(entry.id)" class="message">
          <Avatar :tag="entry.author.tag" />
          <div>
            <div class="by">
              <AuthorLine :author="entry.author" :time="entry.time" />
              <button v-if="entry.original !== null" class="link" @click="toggle(originals, entry.id)">
                {{ originals.has(entry.id) ? "Hide the original" : "Edited" }}
              </button>
              <span v-if="entry.original !== null" class="paper">Edited</span>
            </div>
            <p v-if="entry.quote" class="quote muted">
              <template v-if="entry.quote.nickname">
                Replying to {{ entry.quote.nickname }}: {{ entry.quote.text }}
              </template>
              <template v-else>Replying to a message that is not shown</template>
            </p>
            <p class="text">{{ entry.text }}</p>
            <p class="under muted">
              <button v-if="entry.id !== post" class="link" @click="to = entry.id">Reply</button>
              <span v-if="entry.received !== null" class="screen">{{ arrived(entry.received) }}</span>
            </p>
            <p v-if="originals.has(entry.id)" class="original muted">Before: {{ entry.original }}</p>
          </div>
        </article>
      </template>
      <WritingCard v-for="w in writing" :key="w.id" :writing="w" @changed="emit('changed')" />
      <Reply
        v-model:to="to"
        :community="community.id"
        :post="post"
        :entries="data.entries"
        @changed="emit('changed')"
      />
    </template>
  </div>
</template>
