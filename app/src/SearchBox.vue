<script setup lang="ts">
import { computed, nextTick, onMounted, ref, useTemplateRef, watch } from "vue";
import Ago from "./Ago.vue";
import Avatar from "./Avatar.vue";
import { asProblem, search, type Community, type Found } from "./engine";
import type { Place } from "./tabs";

const LIMIT = 8;
/** Long enough to not search for every letter. */
const PAUSE_MS = 120;

const { communities, community } = defineProps<{ communities: Community[]; community?: Community }>();
const emit = defineEmits<{ close: []; go: [place: Place]; add: [place: Place] }>();

interface Row {
  key: string;
  kind: string;
  title: string;
  to: Place;
  tag?: string;
  excerpt?: [string, string, string];
  about?: string;
  time?: string;
}

const query = ref("");
const found = ref<Found>();
const problem = ref<string>();
const at = ref(0);
const dialog = useTemplateRef("dialog");
const list = useTemplateRef("list");
onMounted(() => dialog.value?.showModal?.());

let timer: ReturnType<typeof setTimeout> | undefined;
watch(query, (asked, _, onCleanup) => {
  at.value = 0;
  clearTimeout(timer);
  if (!asked.trim()) return void (found.value = undefined);
  let current = true;
  onCleanup(() => (current = false));
  timer = setTimeout(async () => {
    try {
      const answer = await search(asked, LIMIT);
      if (current) [found.value, problem.value] = [answer, undefined];
    } catch (error) {
      if (current) problem.value = asProblem(error).message;
    }
  }, PAUSE_MS);
});

const nameOf = (id: string) => communities.find((c) => c.id === id)?.name ?? "";
const pages = computed<Row[]>(() => {
  const page = (title: string, to: Place): Row => ({ key: title, kind: "Go to", title, to });
  return [
    ...(community ? [page(`New post in ${community.name}`, { community: community.id, compose: true })] : []),
    page("Home", {}),
    page("Explore communities", { page: "map" }),
    page("Activity", { page: "activity" }),
    page("Settings", { page: "settings" }),
    page("Blocked accounts and lists", { page: "blocks" }),
  ];
});
const has = (title: string) => {
  const plain = title.toLowerCase();
  return query.value
    .toLowerCase()
    .split(/\s+/)
    .every((word) => plain.includes(word));
};

const rows = computed<Row[]>(() => [
  ...communities
    .filter((c) => has(c.name))
    .map((c) => ({ key: c.id, kind: "Community", title: c.name, to: { community: c.id } })),
  ...(found.value?.main_topics ?? []).map((t) => ({
    key: `${t.community} ${t.name}`,
    kind: "Main topic",
    title: t.name,
    about: nameOf(t.community),
    to: { community: t.community, mainTopic: t.name },
  })),
  ...(found.value?.people ?? []).map((p) => ({
    key: p.account,
    kind: "Person",
    title: p.nickname,
    tag: p.tag,
    to: { person: { account: p.account, nickname: p.nickname } },
  })),
  ...(found.value?.posts ?? []).map((h) => ({
    key: h.message,
    kind: h.reply ? "Reply" : "Post",
    title: h.title,
    about: `${h.nickname} in ${nameOf(h.community)}`,
    time: h.time,
    excerpt: h.excerpt,
    to: { community: h.community, post: { id: h.post, title: h.title, at: h.reply ? h.message : undefined } },
  })),
  ...pages.value.filter((p) => has(p.title)),
]);

function open(row: Row | undefined, inNewTab: boolean) {
  if (!row) return;
  emit("close");
  if (inNewTab) emit("add", row.to);
  else emit("go", row.to);
}

function onKey(event: KeyboardEvent) {
  const by = { ArrowDown: 1, ArrowUp: -1 }[event.key];
  if (by && rows.value.length) {
    at.value = (at.value + by + rows.value.length) % rows.value.length;
    nextTick(() => list.value?.children[at.value]?.scrollIntoView?.({ block: "nearest" }));
  } else if (event.key === "Enter") open(rows.value[at.value], event.ctrlKey || event.metaKey);
  else return;
  event.preventDefault();
}
</script>

<template>
  <dialog ref="dialog" class="box search" aria-label="Search" @close="emit('close')" @click.self="emit('close')">
    <input
      v-model="query"
      type="text"
      role="combobox"
      aria-label="Search"
      aria-expanded="true"
      aria-controls="found"
      :aria-activedescendant="rows.length ? `found-${at}` : undefined"
      placeholder="Search posts, people, main topics and communities"
      autocomplete="off"
      spellcheck="false"
      autofocus
      @keydown="onKey"
    />
    <p v-if="problem" role="alert">{{ problem }}</p>
    <div id="found" ref="list" role="listbox" aria-label="Found">
      <button
        v-for="(row, n) in rows"
        :id="`found-${n}`"
        :key="row.key"
        role="option"
        tabindex="-1"
        :aria-selected="n === at"
        @mousemove="at = n"
        @click="open(row, $event.ctrlKey || $event.metaKey)"
        @click.middle="open(row, true)"
      >
        <span class="kind muted">{{ row.kind }}</span>
        <span class="grow">
          <Avatar v-if="row.tag" :tag="row.tag" />
          <strong>{{ row.title }}</strong> <span v-if="row.tag" class="mono muted">{{ row.tag }}</span>
          <span v-if="row.about" class="muted">
            {{ row.about }}<template v-if="row.time">, <Ago :time="row.time" /></template>
          </span>
          <span v-if="row.excerpt" class="excerpt"
            >{{ row.excerpt[0] }}<mark>{{ row.excerpt[1] }}</mark
            >{{ row.excerpt[2] }}</span
          >
        </span>
      </button>
    </div>
    <p v-if="query.trim() && found && !rows.length">Nothing found on this computer.</p>
  </dialog>
</template>
