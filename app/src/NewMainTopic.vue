<script setup lang="ts">
import { write, type Community } from "./engine";
import { useDraft } from "./drafts";
import { useTask } from "./task";

const { community } = defineProps<{ community: Community }>();
const emit = defineEmits<{ done: [] }>();
const { busy, problem, run } = useTask();
const { draft, clear } = useDraft(`main topic ${community.id}`, { name: "", description: "" });

const add = () =>
  run(async () => {
    await write(community.id, { kind: "main_topic", ...draft });
    clear();
    emit("done");
  });
</script>

<template>
  <form @submit.prevent="add">
    <p class="muted">Any member can add one. Everyone in {{ community.name }} will see it.</p>
    <label for="topic-name">Name</label>
    <input id="topic-name" v-model="draft.name" maxlength="40" autocomplete="off" autofocus />
    <label for="topic-about">What belongs in it</label>
    <input id="topic-about" v-model="draft.description" maxlength="200" autocomplete="off" />
    <p v-if="problem" role="alert">{{ problem.message }}</p>
    <button class="button go" :disabled="busy || !draft.name.trim()">Add main topic</button>
  </form>
</template>
