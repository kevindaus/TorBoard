<script lang="ts">
import { ref, shallowRef } from "vue";
import type { CommunityMap } from "./engine";
import type { Point } from "./layout";

const MAX_STEPS = 3;

// Kept while the app is open, because looking around takes a while.
const map = shallowRef<CommunityMap>();
const points = shallowRef(new Map<string, Point>());
const steps = ref(0);
const looking = ref(false);
const zoom = ref(1);
</script>

<script setup lang="ts">
import { computed, nextTick, onMounted, useTemplateRef, watch } from "vue";
import {
  asProblem,
  dismissWriting,
  explore,
  joinCommunity,
  linkCommunities,
  type Community,
  type MapPlace,
  type Writing,
} from "./engine";
import { layOut } from "./layout";
import type { Place } from "./tabs";
import { useTask } from "./task";
import { count, initials, tileColor } from "./text";

const EDGE = 90;

const what = (w: Writing) => (w.draft.kind === "link" ? `the link to ${w.draft.label}` : "");
const { communities, writing } = defineProps<{ communities: Community[]; writing: Writing[] }>();
const emit = defineEmits<{ go: [place: Place]; joined: [id: string]; changed: [] }>();

const failed = ref<string>();
const picked = ref<string>();
const target = ref("");
const { busy, problem, run } = useTask();

/** Shows what is known here at once, then asks other members. */
async function look(further: number) {
  if (looking.value) return;
  looking.value = true;
  failed.value = undefined;
  try {
    if (!map.value) show(await explore(0));
    show(await explore(further));
    steps.value = further;
  } catch (error) {
    failed.value = asProblem(error).message;
  } finally {
    looking.value = false;
  }
}

function show(found: CommunityMap) {
  const ids = found.places.map((p) => p.id);
  points.value = layOut(ids, found.links, points.value);
  map.value = found;
  nextTick(fit);
}

/** Shows the whole map, or its middle if that would make it too small to read. */
function fit() {
  if (!area.value) return;
  const { clientWidth, clientHeight } = area.value;
  zoom.value = Math.min(1, Math.max(0.5, Math.min(clientWidth / box.value.width, clientHeight / box.value.height)));
  nextTick(() => {
    if (!area.value) return;
    area.value.scrollLeft = (area.value.scrollWidth - clientWidth) / 2;
    area.value.scrollTop = (area.value.scrollHeight - clientHeight) / 2;
  });
}

// A new community or a finished link changes the map.
const known = computed(() => communities.map((c) => c.id).join());
watch(known, () => look(Math.max(1, steps.value)));
watch(
  () => writing.length,
  (now, before) => now < before && look(Math.max(1, steps.value)),
);

const area = useTemplateRef("area");
onMounted(() => {
  fit();
  if (!steps.value) look(1);
});

const places = computed(() => new Map(map.value?.places.map((p) => [p.id, p])));
const box = computed(() => {
  const all = [...points.value.values()];
  const x = all.map((p) => p.x);
  const y = all.map((p) => p.y);
  const [left, top] = [Math.min(0, ...x) - EDGE, Math.min(0, ...y) - EDGE];
  return { left, top, width: Math.max(0, ...x) + EDGE - left, height: Math.max(0, ...y) + EDGE - top };
});
const at = (id: string): Point => {
  const point = points.value.get(id) ?? { x: 0, y: 0 };
  return { x: point.x - box.value.left, y: point.y - box.value.top };
};

const looped = computed(() => {
  const groups = new Map<string, number>();
  map.value?.loops.forEach((loop, n) => loop.forEach((id) => groups.set(id, n)));
  return groups;
});

/** How far a line stays from the middle of a tile, whose name hangs below. */
const gap = (across: number, down: number) =>
  down > 0 ? Math.max(34, Math.min(70 / down, 62 / Math.abs(across))) : 32 / Math.max(Math.abs(across), -down) + 3;
const lines = computed(() =>
  (map.value?.links ?? [])
    .filter(([from, to]) => from !== to)
    .map(([from, to]) => {
      const [a, b] = [at(from), at(to)];
      const length = Math.hypot(b.x - a.x, b.y - a.y) || 1;
      const [x, y] = [(b.x - a.x) / length, (b.y - a.y) / length];
      const [start, end] = [gap(x, y), gap(-x, -y)];
      const loop = looped.value.has(from) && looped.value.get(from) === looped.value.get(to);
      const path = `M${a.x + x * start} ${a.y + y * start}L${b.x - x * end} ${b.y - y * end}`;
      return { key: `${from} ${to}`, loop, path };
    }),
);

const selected = computed<MapPlace | undefined>(() => places.value.get(picked.value ?? communities[0]?.id ?? ""));
const joinedHere = (id: string) => communities.some((c) => c.id === id);
const nameOf = (id: string) => places.value.get(id)?.name ?? "a community";
const from = computed(() =>
  (map.value?.links ?? []).filter(([a, b]) => b === selected.value?.id && a !== b).map(([a]) => nameOf(a)),
);
/** Communities that the selected one does not link to yet. */
const targets = computed(() => {
  const id = selected.value?.id;
  const linked = new Set((map.value?.links ?? []).filter(([a]) => a === id).map(([, b]) => b));
  return communities.filter((c) => c.id !== id && !linked.has(c.id));
});

function state(place: MapPlace) {
  if (joinedHere(place.id)) return "Joined";
  if (place.known === "found") return "Not joined";
  return looking.value ? "Looking…" : "Nobody answered";
}

function pick(id: string) {
  picked.value = id;
  target.value = "";
  problem.value = undefined;
}

const join = () => run(async () => emit("joined", await joinCommunity(selected.value!.link)));
const link = () =>
  run(async () => {
    await linkCommunities(selected.value!.id, target.value);
    target.value = "";
    emit("changed");
  });
async function dismiss(id: number) {
  await dismissWriting(id);
  emit("changed");
}
</script>

<template>
  <div class="map">
    <div class="bar">
      <span class="muted">
        Members link their community to others. Looking around downloads names only, never posts.
      </span>
      <button class="button" aria-label="Zoom out" :disabled="zoom < 0.5" @click="zoom -= 0.2">−</button>
      <button class="button" aria-label="Zoom in" :disabled="zoom > 1.5" @click="zoom += 0.2">+</button>
      <button
        class="button go"
        :disabled="looking || (steps > 0 && (!map?.more || steps >= MAX_STEPS))"
        @click="look(Math.min(MAX_STEPS, steps + 1))"
      >
        {{
          looking ? "Looking around…" : steps && (!map?.more || steps >= MAX_STEPS) ? "Nothing further" : "Look further"
        }}
      </button>
    </div>
    <p v-if="failed" role="alert">{{ failed }}</p>
    <div v-for="w in writing" :key="w.id" class="card" role="status">
      <template v-if="w.problem">
        <span>Could not add {{ what(w) }} to {{ nameOf(w.community) }}: {{ w.problem }}</span>
        <button class="button" @click="dismiss(w.id)">Dismiss</button>
      </template>
      <span v-else>
        Adding {{ what(w) }} to {{ nameOf(w.community) }}…
        {{ w.first ? "The first time you write in a community takes about 5 minutes. Keep TorBoard open." : "" }}
      </span>
    </div>
    <div class="spread">
      <div ref="area" class="area">
        <div class="canvas" :style="{ width: `${box.width * zoom}px`, height: `${box.height * zoom}px` }">
          <div :style="{ width: `${box.width}px`, height: `${box.height}px`, transform: `scale(${zoom})` }">
            <svg :width="box.width" :height="box.height" aria-hidden="true">
              <defs>
                <marker
                  v-for="kind in ['plain', 'loop']"
                  :id="`arrow-${kind}`"
                  :key="kind"
                  :class="kind"
                  viewBox="0 0 10 10"
                  refX="9"
                  refY="5"
                  markerWidth="10"
                  markerHeight="10"
                  markerUnits="userSpaceOnUse"
                  orient="auto"
                >
                  <path d="M0 0L10 5L0 10z" />
                </marker>
              </defs>
              <path
                v-for="line in lines"
                :key="line.key"
                class="link-line"
                :class="line.loop ? 'loop' : 'plain'"
                :d="line.path"
                :marker-end="`url(#arrow-${line.loop ? 'loop' : 'plain'})`"
              />
            </svg>
            <button
              v-for="place in map?.places"
              :key="place.id"
              class="spot"
              :aria-pressed="place.id === selected?.id"
              :style="{ left: `${at(place.id).x}px`, top: `${at(place.id).y}px` }"
              @click="pick(place.id)"
              @dblclick="joinedHere(place.id) && emit('go', { community: place.id })"
            >
              <span class="tile" :style="{ background: joinedHere(place.id) ? tileColor(place.id) : '#3a3f46' }">
                {{ initials(place.name) }}
              </span>
              <span class="label">{{ place.name }}</span>
              <span class="muted">{{ state(place) }}</span>
            </button>
          </div>
        </div>
      </div>
      <section v-if="selected" class="details" aria-label="Selected community">
        <h2>{{ selected.name }}</h2>
        <p class="muted">{{ selected.description || state(selected) }}</p>
        <p v-if="from.length" class="muted">Linked from {{ from.slice(0, 5).join(", ") }}</p>
        <template v-if="joinedHere(selected.id)">
          <button class="button go" @click="emit('go', { community: selected.id })">Open</button>
          <form v-if="targets.length" @submit.prevent="link">
            <label for="target">Link it to another community</label>
            <select id="target" v-model="target">
              <option value="" disabled>Choose one you’re in</option>
              <option v-for="c in targets" :key="c.id" :value="c.id">{{ c.name }}</option>
            </select>
            <p class="muted">Every member can see the link and the tag of your account.</p>
            <button class="button" :disabled="!target || busy">Add link</button>
          </form>
          <p v-else-if="communities.length < 2" class="muted">
            Join a second community to link the two and let members of one find the other.
          </p>
        </template>
        <template v-else>
          <button class="button go" :disabled="busy" @click="join">{{ busy ? "Joining…" : "Join" }}</button>
          <p class="muted">Joining downloads its posts and shares them with other members.</p>
        </template>
        <p v-if="problem" role="alert">{{ problem.message }}</p>
      </section>
    </div>
    <p v-if="map?.loops.length" class="legend">
      <span class="key" /> Links that lead back to where they started. {{ count(map.loops.length, "loop") }} found. Each
      community is looked up once, so loops do no harm.
    </p>
  </div>
</template>
