<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, useTemplateRef, watch } from "vue";

const { shortcut } = defineProps<{ shortcut: (key: string) => string }>();
const emit = defineEmits<{ done: [] }>();

/** Each step points at one part of the window. */
const steps = [
  {
    at: ".rail",
    title: "Your communities",
    text: "Each square here is a community. Press + to join one with a link from a member, or to start your own. There is no server: every member keeps a copy.",
  },
  {
    at: "aside",
    title: "Main topics",
    text: "Open a community and its main topics are listed here. Each holds posts with replies. You can read everything you have a copy of without internet.",
  },
  {
    at: ".tabs",
    title: "Tabs, like in a web browser",
    text: `${shortcut("T")} opens a tab and ${shortcut("W")} closes it. ${shortcut("Shift+T")} brings back the last one you closed. In a post, ${shortcut("P")} prints the whole thread.`,
  },
  {
    at: "aside footer",
    title: "You",
    text: "This shows whether you are connected, your nickname, and the tag that proves a post is yours. Settings are next to it. Keep your 12 words safe, because nobody can reset them for you.",
  },
];

const dialog = useTemplateRef("dialog");
const at = ref(0);
const step = computed(() => steps[at.value]!);
const last = computed(() => at.value === steps.length - 1);
const next = () => (last.value ? emit("done") : at.value++);

const CARD = { width: 340, height: 270, gap: 16 };
const spot = ref({ left: 0, top: 0, width: 0, height: 0 });
function point() {
  const box = document.querySelector(step.value.at)?.getBoundingClientRect();
  if (box) spot.value = { left: box.left, top: box.top, width: box.width, height: box.height };
}
/** Beside the part it explains, or below it if that part is wide. */
const card = computed(() => {
  const { left, top, width, height } = spot.value;
  const beside = left + width + CARD.gap + CARD.width <= window.innerWidth;
  const x = beside ? left + width + CARD.gap : left + CARD.gap;
  const y = beside ? top + CARD.gap : top + height + CARD.gap;
  return { left: x, top: Math.max(CARD.gap, Math.min(y, window.innerHeight - CARD.height - CARD.gap)) };
});
const px = (box: Record<string, number>) =>
  Object.fromEntries(Object.entries(box).map(([side, size]) => [side, `${size}px`]));

watch(step, point);
onMounted(() => {
  // The browser keeps the keyboard inside, and closes it on Escape.
  dialog.value?.showModal?.();
  point();
  window.addEventListener("resize", point);
});
onUnmounted(() => window.removeEventListener("resize", point));
</script>

<template>
  <dialog ref="dialog" class="tour" aria-label="Tutorial" @close="emit('done')">
    <div class="lit" :style="px(spot)" />
    <div class="tip" :style="{ ...px(card), width: `${CARD.width}px` }" aria-live="polite">
      <span class="muted">{{ at + 1 }} of {{ steps.length }}</span>
      <h2>{{ step.title }}</h2>
      <p>{{ step.text }}</p>
      <div class="bar">
        <button type="button" class="button go" autofocus @click="next">{{ last ? "Done" : "Next" }}</button>
        <button v-if="!last" type="button" class="button plain" @click="emit('done')">Skip</button>
      </div>
    </div>
  </dialog>
</template>
