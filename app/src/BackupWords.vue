<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { confirmBackup, getWords } from "./engine";
import { useTask } from "./task";

defineProps<{ later?: boolean }>();
const emit = defineEmits<{ done: []; later: [] }>();

const { busy, problem, run } = useTask();
const words = ref<string[]>([]);
const asked = ref(0);
const choices = ref<string[]>([]);
const picked = ref<string>();
const right = computed(() => picked.value !== undefined && picked.value === words.value[asked.value]);

function shuffled<T>(items: T[]) {
  return items
    .map((item) => ({ item, at: Math.random() }))
    .sort((a, b) => a.at - b.at)
    .map(({ item }) => item);
}

onMounted(() =>
  run(async () => {
    words.value = await getWords();
    asked.value = Math.floor(Math.random() * words.value.length);
    const answer = words.value[asked.value]!;
    const others = shuffled([...new Set(words.value)].filter((word) => word !== answer)).slice(0, 2);
    choices.value = shuffled([answer, ...others]);
  }),
);

const finish = () =>
  run(async () => {
    await confirmBackup();
    emit("done");
  });
</script>

<template>
  <p class="muted">
    Write these words on paper, in order. If you lose this computer, they are the only way back into your account.
    Anyone who has them can post as you.
  </p>
  <ol class="words">
    <li v-for="(word, n) in words" :key="n">
      <span class="mono">{{ n + 1 }}</span>{{ word }}
    </li>
  </ol>
  <fieldset v-if="words.length" class="quiz">
    <legend>Quick check: which is word {{ asked + 1 }}?</legend>
    <button
      v-for="word in choices"
      :key="word"
      type="button"
      class="button"
      :aria-pressed="picked === word"
      @click="picked = word"
    >
      {{ word }}
    </button>
  </fieldset>
  <p v-if="picked && !right" role="alert">That is a different one. Check what you wrote down.</p>
  <p v-if="problem" role="alert">{{ problem.message }}</p>
  <button type="button" class="button go" :disabled="!right || busy" @click="finish">I wrote them down</button>
  <button v-if="later" type="button" class="button plain" @click="emit('later')">Do this later</button>
</template>
