<script lang="ts">
import { ref } from "vue";

const now = ref(Date.now());
setInterval(() => (now.value = Date.now()), 30_000);
</script>

<script setup lang="ts">
import { computed } from "vue";
import { ago } from "./text";

const { time } = defineProps<{ time: string }>();
const full = computed(() => new Date(time).toLocaleString());
</script>

<template>
  <time :datetime="time" :title="full"
    ><span class="screen">{{ ago(time, now) }}</span
    ><span class="paper">{{ full }}</span></time
  >
</template>
