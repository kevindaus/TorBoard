<script setup lang="ts">
import { ref } from "vue";
import { createCommunity, joinCommunity } from "./engine";
import { useTask } from "./task";

const emit = defineEmits<{ joined: [id: string]; creating: [] }>();

const { busy, problem, run } = useTask();
const making = ref(false);
const link = ref("");
const name = ref("");
const description = ref("");

function show(create: boolean) {
  making.value = create;
  problem.value = undefined;
}

const join = () => run(async () => emit("joined", await joinCommunity(link.value)));
const create = () =>
  run(async () => {
    await createCommunity(name.value, description.value);
    emit("creating");
  });
</script>

<template>
  <div class="switch">
    <button type="button" class="button" :aria-pressed="!making" :disabled="busy" @click="show(false)">Join</button>
    <button type="button" class="button" :aria-pressed="making" :disabled="busy" @click="show(true)">Create</button>
  </div>
  <form v-if="making" @submit.prevent="create">
    <label for="name">Name</label>
    <input id="name" v-model="name" maxlength="80" />
    <label for="description">What is it about?</label>
    <input id="description" v-model="description" maxlength="500" />
    <p class="muted">
      The name and description can never be changed, and you won’t own the community. Anyone can read and post. Making
      it takes this computer about 5 minutes in the background, sometimes 15.
    </p>
    <p v-if="problem" role="alert">{{ problem.message }}</p>
    <button class="button go" :disabled="!name.trim() || busy">Create community</button>
  </form>
  <form v-else @submit.prevent="join">
    <label for="link">Community link</label>
    <input id="link" autofocus v-model="link" placeholder="torboard:…" spellcheck="false" autocomplete="off" />
    <p class="muted">
      Ask a member for one, or copy all your links from your other computer. TorBoard needs to be open there while you
      join.
    </p>
    <p v-if="problem" role="alert">{{ problem.message }}</p>
    <button class="button go" :disabled="!link.trim() || busy">
      {{ busy ? "Looking for members…" : "Join community" }}
    </button>
  </form>
</template>
