<script setup lang="ts">
import Ago from "./Ago.vue";
import type { Author } from "./engine";
import type { Place } from "./tabs";
import { colorOf } from "./tag";

defineProps<{ author: Author; time: string }>();
const emit = defineEmits<{ go: [place: Place] }>();
</script>

<template>
  <button
    class="nick"
    title="Show this account"
    :style="{ color: colorOf(author.tag) }"
    @click="emit('go', { person: { account: author.account, nickname: author.nickname } })"
  >
    {{ author.nickname || "No name" }}
  </button>
  <span class="mono muted">{{ author.tag }}</span>
  <Ago class="muted" :time="time" />
  <span
    v-if="author.split"
    class="warning"
    title="Two different histories were signed with this account’s key. It may have been copied or stolen."
    >Key used in two places</span
  >
</template>
