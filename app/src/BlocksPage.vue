<script setup lang="ts">
import { ref } from "vue";
import Avatar from "./Avatar.vue";
import { block, followList, getBlocks, type Community, type List, type Me, type Writing } from "./engine";
import { useLatest } from "./latest";
import PublishList from "./PublishList.vue";
import type { Place } from "./tabs";
import { useTask } from "./task";
import { count } from "./text";
import WritingCard from "./WritingCard.vue";

const { communities } = defineProps<{ communities: Community[]; me: Me; writing: Writing[] }>();
const emit = defineEmits<{ go: [place: Place]; changed: [] }>();

/** Choices made here, which the page has to show at once. */
const changes = ref(0);
const { data, problem } = useLatest(() => {
  void communities.map((c) => [c.records, c.hidden]);
  void changes.value;
  return getBlocks();
});
const { busy, problem: failed, run } = useTask();
const choose = (choice: () => Promise<unknown>) =>
  run(async () => {
    await choice();
    changes.value++;
    emit("changed");
  });

const publishing = ref(false);
const nameOf = (id: string) => communities.find((c) => c.id === id)?.name ?? "";
const show = (account: string, nickname: string) => emit("go", { person: { account, nickname } });
const follow = (list: List) => choose(() => followList(list.community, list.publisher, !list.followed));
</script>

<template>
  <div class="column">
    <h1>Blocked accounts and lists</h1>
    <p v-if="problem || failed" role="alert">{{ problem ?? failed?.message }}</p>
    <template v-if="data">
      <h2>Accounts you block</h2>
      <p class="muted">Only you stop seeing them. Nobody is told, and others can still read their posts.</p>
      <div v-for="a in data.accounts" :key="a.account" class="line">
        <Avatar :tag="a.tag" />
        <span class="grow">
          <button class="link" @click="show(a.account, a.nickname || a.tag)">{{ a.nickname || "No name yet" }}</button>
          <br /><span class="mono muted">{{ a.tag }}</span>
        </span>
        <button class="button" :disabled="busy" @click="choose(() => block(a.account, false))">Unblock</button>
      </div>
      <p v-if="!data.accounts.length">You block nobody. To block an account, select its name on any post.</p>

      <h2>Block lists</h2>
      <p class="muted">
        If you follow a list, TorBoard hides the accounts on it. It also stops storing their new posts and passing them
        on to others.
      </p>
      <WritingCard v-for="w in writing" :key="w.id" :writing="w" @changed="emit('changed')" />
      <article v-for="list in data.lists" :key="`${list.community} ${list.publisher}`" class="card block-list">
        <div class="line">
          <span class="grow">
            <strong>{{ list.title }}</strong><br />
            <span class="muted">
              {{ count(list.entries.length, "account") }} in {{ nameOf(list.community) }}, by
              <template v-if="list.publisher === me.account">you</template>
              <button v-else class="link" @click="show(list.publisher, list.nickname || list.tag)">
                {{ list.nickname || list.tag }}
              </button>
            </span>
          </span>
          <button v-if="list.publisher !== me.account" class="button" :disabled="busy" @click="follow(list)">
            {{ list.followed ? "Stop following" : "Follow" }}
          </button>
        </div>
        <details v-if="list.entries.length">
          <summary>Who is on it and why</summary>
          <p v-for="e in list.entries" :key="e.account">
            <button class="link" @click="show(e.account, e.nickname || e.tag)">{{ e.nickname || e.tag }}</button>
            <span class="mono muted">{{ e.tag }}</span>
            <br />{{ e.reason || "No reason given" }}
          </p>
        </details>
      </article>
      <p v-if="!data.lists.length">Nobody in your communities has published a list yet.</p>

      <PublishList
        v-if="publishing"
        :communities="communities"
        :blocks="data"
        :me="me"
        @done="publishing = false"
        @changed="emit('changed')"
      />
      <div v-else-if="communities.length" class="bar">
        <button class="button" @click="publishing = true">Publish your own list</button>
      </div>
    </template>
  </div>
</template>
