<script setup lang="ts">
import Ago from "./Ago.vue";
import type { Author } from "./engine";
import { colorOf } from "./tag";

defineProps<{ author: Author; time: string }>();
</script>

<template>
  <strong class="nick" :style="{ color: colorOf(author.tag) }">{{ author.nickname }}</strong>
  <span class="mono muted">{{ author.tag }}</span>
  <Ago class="muted" :time="time" />
  <span
    v-if="author.split"
    class="warning"
    title="Two different histories were signed with this account’s key. It may have been copied or stolen."
    >Key used in two places</span
  >
</template>
