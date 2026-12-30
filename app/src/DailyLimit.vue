<script setup lang="ts">
import type { Allowance } from "./engine";

defineProps<{ allowance: Allowance }>();
const day = (time: string) => new Date(time).toLocaleDateString(undefined, { month: "long", day: "numeric" });
const moment = (time: string) =>
  new Date(time).toLocaleString(undefined, { weekday: "long", hour: "numeric", minute: "2-digit" });
</script>

<template>
  <p v-if="allowance.left" class="muted">
    Your account is new here. {{ allowance.left }} of {{ allowance.per_day }} posts left today, counting replies and
    edits. The limit ends on {{ day(allowance.ends) }}.
  </p>
  <p v-else role="status">
    You have used today’s {{ allowance.per_day }} posts for a new account. You can keep writing, but other computers
    pass it on from {{ moment(allowance.next) }}. The limit ends on {{ day(allowance.ends) }}.
  </p>
</template>
