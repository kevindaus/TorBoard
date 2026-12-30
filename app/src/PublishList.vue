<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { write, type Blocks, type Community, type Me } from "./engine";
import { useTask } from "./task";

const { communities, blocks, me } = defineProps<{ communities: Community[]; blocks: Blocks; me: Me }>();
const emit = defineEmits<{ done: []; changed: [] }>();
const { busy, problem, run } = useTask();

const community = ref(blocks.accounts[0]?.communities[0] ?? communities[0]!.id);
const title = ref("");
const entries = ref<{ account: string; tag: string; nickname: string; reason: string; on: boolean }[]>([]);
const earlier = computed(() => blocks.lists.find((l) => l.publisher === me.account && l.community === community.value));

// Starts from the list as it is now. Blocked accounts that wrote here can be added.
watch(
  community,
  () => {
    const listed = earlier.value?.entries ?? [];
    const others = blocks.accounts.filter(
      (a) => a.communities.includes(community.value) && !listed.some((e) => e.account === a.account),
    );
    title.value = earlier.value?.title ?? "";
    entries.value = [
      ...listed.map((e) => ({ ...e, on: true })),
      ...others.map(({ account, tag, nickname }) => ({ account, tag, nickname, reason: "", on: !listed.length })),
    ];
  },
  { immediate: true },
);
const chosen = computed(() => entries.value.filter((e) => e.on));

const publish = () =>
  run(async () => {
    await write(community.value, {
      kind: "blocklist",
      title: title.value,
      entries: chosen.value.map(({ account, reason }) => ({ account, reason, example: null })),
    });
    emit("changed");
    emit("done");
  });
</script>

<template>
  <form class="compose column" @submit.prevent="publish">
    <h2>Publish your own list</h2>
    <label for="list-community">Community</label>
    <select id="list-community" v-model="community">
      <option v-for="c in communities" :key="c.id" :value="c.id">{{ c.name }}</option>
    </select>
    <label for="list-title">Name of the list</label>
    <input id="list-title" v-model="title" maxlength="80" autocomplete="off" placeholder="Such as: Spam" />
    <div v-for="e in entries" :key="e.account" class="listed">
      <label class="check">
        <input v-model="e.on" type="checkbox" />
        <strong>{{ e.nickname || "No name yet" }}</strong> <span class="mono muted">{{ e.tag }}</span>
      </label>
      <input v-if="e.on" v-model="e.reason" :aria-label="`Why ${e.nickname || e.tag} is listed`" placeholder="Reason" />
    </div>
    <p v-if="!entries.length">Nobody you block has written in this community, so there is nobody to list.</p>
    <p class="muted">
      Everyone in the community can read the list, the reasons, and that it is yours. Members decide for themselves
      whether to follow it. Earlier versions stay on other computers.
    </p>
    <p v-if="problem" role="alert">{{ problem.message }}</p>
    <div class="bar">
      <button class="button go" :disabled="busy || !title.trim() || !(chosen.length || earlier)">
        {{ earlier && !chosen.length ? "Empty the list" : "Publish" }}
      </button>
      <button type="button" class="button plain" @click="emit('done')">Cancel</button>
    </div>
  </form>
</template>
