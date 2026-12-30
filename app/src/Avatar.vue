<script setup lang="ts">
import { computed } from "vue";
import { colorOf, digitsOf } from "./tag";

// A pattern drawn from the account's tag. Nobody can choose their own.
const { tag } = defineProps<{ tag: string }>();

const digits = computed(() => digitsOf(tag));
const color = computed(() => colorOf(tag));
const path = computed(() => {
  let path = "";
  for (let y = 0; y < 5; y++) {
    for (let x = 0; x < 3; x++) {
      const filled = digits.value[y * 3 + x]! % 2 === 1 || (x === 2 && y === 2);
      if (!filled) continue;
      for (const column of x === 2 ? [2] : [x, 4 - x]) path += `M${column + 1} ${y + 1}h1.02v1.02h-1.02z`;
    }
  }
  return path;
});
</script>

<template>
  <svg class="avatar" viewBox="0 0 7 7" aria-hidden="true"><path :d="path" :fill="color" /></svg>
</template>
