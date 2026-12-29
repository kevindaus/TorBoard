<script setup lang="ts">
import { computed } from "vue";

// A pattern drawn from the account's tag. Nobody can choose their own.
const { tag } = defineProps<{ tag: string }>();

const COLORS = ["#6fd0c0", "#f0a07c", "#9cc4f5", "#e6cf6b", "#d5a6ef", "#f59db4", "#b9c0c7", "#a3d977"];
const digits = computed(() => [...tag.replaceAll("-", "")].map((digit) => parseInt(digit, 16)));
const color = computed(() => COLORS[digits.value[15]! % COLORS.length]);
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
