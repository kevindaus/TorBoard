<script setup lang="ts">
import { onMounted, useTemplateRef } from "vue";

defineProps<{ title: string }>();
const emit = defineEmits<{ close: [] }>();
const dialog = useTemplateRef("dialog");

// The browser keeps the keyboard inside, and closes it on Escape.
onMounted(() => dialog.value?.showModal?.());
</script>

<template>
  <dialog ref="dialog" class="box" :aria-label="title" @close="emit('close')">
    <header>
      <h2>{{ title }}</h2>
      <button type="button" class="x" aria-label="Close" @click="emit('close')">✕</button>
    </header>
    <slot />
  </dialog>
</template>
