<script setup lang="ts">
import { onUnmounted, ref } from "vue";
import Ago from "./Ago.vue";
import { getActivity, pause, type Activity, type Community, type Event } from "./engine";
import { useLatest } from "./latest";
import { useTask } from "./task";
import { count, initials, size, tileColor } from "./text";

const { communities } = defineProps<{ communities: Community[] }>();
const emit = defineEmits<{ changed: [] }>();

const round = ref(0);
const timer = setInterval(() => round.value++, 1000);
onUnmounted(() => clearInterval(timer));
const { data, problem } = useLatest(() => {
  void round.value;
  return getActivity();
});
const { busy, problem: failed, run } = useTask();

const find = (id: string) => communities.find((c) => c.id === id);
const nameOf = (id: string) => find(id)?.name ?? "a community";
const flip = (c: Community) =>
  run(async () => {
    await pause(c.id, !c.paused);
    emit("changed");
  });

function what(event: Event) {
  switch (event.kind) {
    case "connected":
      return "Connected to another member";
    case "synced":
      return `Caught up on ${count(event.records, "record")} in ${nameOf(event.community)}`;
    case "arrived":
      return `${count(event.records, "new record")} arrived in ${nameOf(event.community)}`;
    case "written":
      return event.sent
        ? `Sent ${count(event.records, "record")} from this computer to ${nameOf(event.community)}`
        : `Saved ${count(event.records, "record")} in ${nameOf(event.community)}. It goes out once members connect.`;
    case "sharing":
      return `Started sharing a history file of ${nameOf(event.community)}`;
  }
}

function state(copy: Activity["copies"][number]) {
  if (find(copy.id)?.paused) return "Paused. Not downloading or sharing.";
  const { progress } = copy.syncing;
  if (progress) return `Downloading ${progress[0].toLocaleString()} of ${count(progress[1], "record")}`;
  return copy.syncing.last ? "Up to date with another member." : "Not compared with another member yet.";
}
</script>

<template>
  <div class="column activity">
    <h1>Activity</h1>
    <p v-if="problem || failed" role="alert">{{ failed?.message ?? problem }}</p>
    <template v-if="data">
      <section>
        <h2>Communities on this computer</h2>
        <p class="muted">You keep a full copy of each and share it with other members.</p>
        <p v-if="!data.copies.length">None yet.</p>
        <template v-for="c in communities" :key="c.id">
          <div v-for="copy in data.copies.filter((copy) => copy.id === c.id)" :key="copy.id" class="line">
            <span class="tile small" :style="{ background: tileColor(c.id) }" aria-hidden="true">
              {{ initials(c.name) }}
            </span>
            <div class="grow">
              <strong>{{ c.name }}</strong>
              <p class="muted">
                {{ state(copy) }} {{ count(c.records, "record") }}, {{ size(copy.bytes)
                }}{{ copy.shared_files ? `, sharing ${count(copy.shared_files, "history file")}` : "" }}
              </p>
              <progress
                v-if="copy.syncing.progress && !c.paused"
                :value="copy.syncing.progress[0]"
                :max="copy.syncing.progress[1]"
                :aria-label="`Downloading ${c.name}`"
              />
            </div>
            <button
              class="button"
              :disabled="busy"
              :aria-label="`${c.paused ? 'Resume' : 'Pause'} ${c.name}`"
              @click="flip(c)"
            >
              {{ c.paused ? "Resume" : "Pause" }}
            </button>
          </div>
        </template>
      </section>
      <section>
        <h2>Connected members</h2>
        <p class="muted">
          {{
            data.contacts.length
              ? "They can see your IP address, just as you see theirs. Addresses are not matched to accounts."
              : "Nobody right now. TorBoard keeps looking while it is open."
          }}
        </p>
        <div v-for="contact in data.contacts" :key="contact.peer" class="line">
          <span class="mono grow">{{ contact.ip ?? "Address unknown" }}</span>
          <span class="muted grow">{{ contact.ip ? "Direct connection" : "Through another member" }}</span>
          <span class="mono muted">{{ contact.peer }}</span>
        </div>
      </section>
      <section>
        <h2>What just happened</h2>
        <p v-if="!data.events.length" class="muted">Nothing since TorBoard was opened.</p>
        <p v-for="(event, n) in data.events" :key="data.events.length - n" class="line">
          <span class="grow">{{ what(event) }}</span>
          <Ago class="muted" :time="event.time" />
        </p>
      </section>
    </template>
  </div>
</template>
