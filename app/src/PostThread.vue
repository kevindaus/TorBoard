<script setup lang="ts">
import { nextTick, onMounted, onUnmounted, reactive, ref, useTemplateRef, watch } from "vue";
import AuthorLine from "./AuthorLine.vue";
import Avatar from "./Avatar.vue";
import Dialog from "./Dialog.vue";
import FollowButton from "./FollowButton.vue";
import EditText from "./EditText.vue";
import {
  followPost,
  followsPost,
  getWhole,
  markRead,
  print,
  write,
  type Community,
  type Entry,
  type What,
  type Writing,
} from "./engine";
import { useLatest } from "./latest";
import Reply from "./Reply.vue";
import type { Place } from "./tabs";
import { useTask } from "./task";
import { count } from "./text";
import SaveEvidence from "./SaveEvidence.vue";
import WritingCard from "./WritingCard.vue";

const { community, post, fresh, at } = defineProps<{
  community: Community;
  post: string;
  writing: Writing[];
  fresh: boolean;
  at?: string;
}>();
const emit = defineEmits<{ go: [place: Place]; ready: []; changed: [] }>();
/** The reply that the reader is answering. */
const to = ref<string>();

const editing = ref<string>();
/** What the reader is about to take back. */
const leaving = ref<Entry>();
const { busy: taking, problem: noTaking, run: take } = useTask();
const takeBack = (to: string) =>
  take(async () => {
    await write(community.id, { kind: "take_back", post, to });
    leaving.value = undefined;
    emit("changed");
  });

const { data, problem } = useLatest(() => {
  void community.records;
  void community.hidden;
  void community.receipts;
  return getWhole(community.id, post);
});
watch(data, () => nextTick(() => emit("ready")), { once: true });
/** Shows the reply that a search found. */
const articles = useTemplateRef("articles");
watch([() => !!data.value, () => at], async () => {
  if (!at || !data.value) return;
  revealed.add(at);
  await nextTick();
  articles.value?.find((a) => a.id === at)?.scrollIntoView?.({ block: "center" });
});

const ask = () => {
  void community.records;
  return followsPost(community.id, post);
};

/** Only what is on a window that the reader looks at counts as read. */
async function seen() {
  if (!fresh || !data.value || !document.hasFocus()) return;
  await markRead(post).catch(() => {});
  emit("changed");
}
watch([() => fresh, data], seen);
onMounted(() => window.addEventListener("focus", seen));
onUnmounted(() => window.removeEventListener("focus", seen));

const evidence = ref<What>();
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
        <FollowButton
          class="end"
          about="Following a post tells you about new replies"
          :ask="ask"
          :choose="(follow) => followPost(post, follow)"
          @changed="emit('changed')"
        />
        <button class="button print" :disabled="busy" title="Print or save as PDF" @click="run(print)">Print</button>
        <button class="button" @click="evidence = { kind: 'thread', community: community.id, post }">
          Save as evidence
        </button>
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
        <article
          v-if="!why(entry) || revealed.has(entry.id)"
          :id="entry.id"
          ref="articles"
          class="message"
          :class="{ found: entry.id === at }"
        >
          <Avatar :tag="entry.author.tag" />
          <div>
            <div class="by">
              <AuthorLine :author="entry.author" :time="entry.time" @go="(place) => emit('go', place)" />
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
            <EditText
              v-if="editing === entry.id"
              :community="community.id"
              :post="post"
              :entry="entry"
              @done="editing = undefined"
              @changed="emit('changed')"
            />
            <p v-else class="text">{{ entry.text }}</p>
            <p v-if="editing !== entry.id" class="under muted">
              <button v-if="entry.id !== post" class="link" @click="to = entry.id">Reply</button>
              <template v-if="entry.received !== null && !entry.withdrawn">
                <button class="link" @click="editing = entry.id">Edit</button>
                <button class="link" @click="leaving = entry">Take back</button>
              </template>
              <button
                class="link"
                @click="evidence = { kind: 'message', community: community.id, post, message: entry.id }"
              >
                Evidence
              </button>
              <span v-if="entry.received !== null" class="screen">{{ arrived(entry.received) }}</span>
            </p>
            <p v-if="originals.has(entry.id)" class="original muted">Before: {{ entry.original }}</p>
          </div>
        </article>
      </template>
      <WritingCard v-for="w in writing" :key="w.id" :writing="w" @changed="emit('changed')" />
      <Reply v-model:to="to" :community="community" :post="post" :entries="data.entries" @changed="emit('changed')" />
      <SaveEvidence v-if="evidence" :what="evidence" @close="evidence = undefined" />
      <Dialog v-if="leaving" title="Take this back?" @close="leaving = undefined">
        <p class="quote muted">{{ leaving.text }}</p>
        <p>
          Other members will see that you took it back. They can still open the text, because their computers already
          have a copy. You cannot undo this.
        </p>
        <p v-if="noTaking" role="alert">{{ noTaking.message }}</p>
        <button class="button go" :disabled="taking" @click="takeBack(leaving.id)">Take back</button>
      </Dialog>
    </template>
  </div>
</template>
