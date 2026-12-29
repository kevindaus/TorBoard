<script setup lang="ts">
import { onMounted, ref } from "vue";
import { getInvite } from "./engine";
import { useTask } from "./task";

const { community } = defineProps<{ community: string }>();
const { problem, run } = useTask();
const link = ref("");
const copied = ref(false);

onMounted(() => run(async () => (link.value = await getInvite(community))));
const copy = () =>
  run(async () => {
    await navigator.clipboard.writeText(link.value);
    copied.value = true;
  });
</script>

<template>
  <p class="muted">
    Keep TorBoard open until they have joined. The link contains your IP address, so that their computer can find yours.
  </p>
  <label for="invite">Invite link</label>
  <textarea
    id="invite"
    readonly
    rows="5"
    class="mono"
    :value="link"
    @focus="($event.target as HTMLTextAreaElement).select()"
  />
  <p v-if="problem" role="alert">{{ problem.message }}</p>
  <button type="button" class="button go" :disabled="!link" @click="copy">{{ copied ? "Copied" : "Copy link" }}</button>
</template>
