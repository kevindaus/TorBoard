<script setup lang="ts">
import { computed, nextTick, ref, useTemplateRef, watch } from "vue";
import Ago from "./Ago.vue";
import Avatar from "./Avatar.vue";
import { alwaysShow, block, getPerson, introduce, type Community, type Writing } from "./engine";
import { useLatest } from "./latest";
import type { Place } from "./tabs";
import { colorOf } from "./tag";
import { useTask } from "./task";
import { count } from "./text";
import SaveEvidence from "./SaveEvidence.vue";
import WritingCard from "./WritingCard.vue";

const PAGE = 50;

const { place, communities } = defineProps<{
  place: Place;
  communities: Community[];
  /** This is the owner's own account. */
  mine: boolean;
  writing: Writing[];
}>();
const emit = defineEmits<{ go: [place: Place]; ready: []; changed: [] }>();

/** Choices made here, which the page has to show at once. */
const changes = ref(0);
const { data, problem } = useLatest(() => {
  void communities.map((c) => [c.records, c.hidden]);
  void changes.value;
  return getPerson(place.person!.account, place.shown ?? PAGE);
});
watch(data, () => nextTick(() => emit("ready")), { once: true });

const name = computed(() => data.value?.names[0]?.[0] ?? place.person!.nickname);
const older = computed(() => data.value?.names.slice(1).map(([name]) => name) ?? []);
const revealed = ref(false);
const saving = ref(false);
const nameOf = (id: string) => communities.find((c) => c.id === id)?.name ?? "";

const { busy: choosing, problem: notChosen, run: runChoice } = useTask();
const choose = (choice: () => Promise<unknown>) =>
  runChoice(async () => {
    await choice();
    changes.value++;
    emit("changed");
  });

const text = ref<string>();
const box = useTemplateRef("box");
watch(box, (box) => box?.focus());
const { busy, problem: notSaved, run } = useTask();
const save = () =>
  run(async () => {
    await introduce(text.value ?? "");
    text.value = undefined;
    emit("changed");
  });
</script>

<template>
  <div class="column">
    <p v-if="problem" role="alert">{{ problem }}</p>
    <template v-if="data">
      <div class="line">
        <Avatar :tag="data.tag" />
        <span class="grow">
          <h1 :style="{ color: colorOf(data.tag) }">{{ name }}</h1>
          <span class="mono muted">{{ data.tag }}</span>
        </span>
        <button v-if="data.names.length" class="button" @click="saving = true">Save as evidence</button>
        <button v-if="mine" class="button" @click="emit('go', { page: 'settings' })">Change nickname</button>
        <button v-else class="button" :disabled="choosing" @click="choose(() => block(data!.account, !data!.blocked))">
          {{ data.blocked ? "Unblock" : "Block" }}
        </button>
      </div>
      <SaveEvidence v-if="saving" :what="{ kind: 'account', account: data.account }" @close="saving = false" />
      <p v-if="older.length" class="muted">Also posted as {{ older.join(", ") }}</p>
      <p v-if="data.split" class="muted">
        {{
          mine
            ? "You wrote from more than one computer. If you have only one, somebody has copied your key."
            : "This account wrote from more than one computer. That is fine if its owner has two. If not, somebody has copied the key."
        }}
      </p>
      <p v-if="data.hidden" class="muted">
        {{ data.hidden }}
        <button class="link" @click="revealed = !revealed">{{ revealed ? "Hide again" : "Show" }}</button>
        <button v-if="!data.blocked" class="link" @click="choose(() => alwaysShow(data!.account, true))">
          Always show this account
        </button>
      </p>
      <p v-if="data.always_shown && !data.blocked" class="muted">
        You always see this account, even if a block list names it.
        <button class="link" @click="choose(() => alwaysShow(data!.account, false))">Use block lists again</button>
      </p>
      <p v-if="notChosen" role="alert">{{ notChosen.message }}</p>
      <template v-if="!data.hidden || revealed">
        <form v-if="text !== undefined" class="reply" @submit.prevent="save">
          <label for="about">About you</label>
          <textarea id="about" v-model="text" rows="4" ref="box" />
          <p class="muted">
            Shown in every community where you have posted. Earlier versions stay on other computers, so leave out
            anything private.
          </p>
          <p v-if="notSaved" role="alert">{{ notSaved.message }}</p>
          <div class="bar">
            <button class="button go" :disabled="busy">Save</button>
            <button type="button" class="button plain" @click="text = undefined">Cancel</button>
          </div>
        </form>
        <template v-else>
          <p v-if="data.about?.[0]" class="text">{{ data.about[0] }}</p>
          <div v-if="mine" class="bar">
            <button class="button" @click="text = data.about?.[0] ?? ''">
              {{ data.about?.[0] ? "Edit profile" : "Write something about yourself" }}
            </button>
          </div>
        </template>
        <WritingCard v-for="w in writing" :key="w.id" :writing="w" @changed="emit('changed')" />
        <h2>{{ count(data.total, "post or reply", "posts and replies") }} in your communities</h2>
        <button
          v-for="(w, n) in data.written"
          :key="n"
          class="card"
          @click="emit('go', { community: w.community, post: { id: w.post, title: w.title } })"
        >
          <span class="muted">
            {{ w.reply ? "Replied in" : "Posted in" }} {{ nameOf(w.community) }}, <Ago :time="w.time" />
          </span>
          <strong>{{ w.title }}</strong>
          <span v-if="w.withdrawn" class="muted">Taken back by its author.</span>
          <span v-else class="excerpt">{{ w.excerpt }}</span>
        </button>
        <button
          v-if="data.written.length < data.total"
          class="button"
          @click="place.shown = (place.shown ?? PAGE) + PAGE"
        >
          Show more
        </button>
      </template>
    </template>
  </div>
</template>
