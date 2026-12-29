<script setup lang="ts">
import { onMounted, onUnmounted, ref } from "vue";
import { getWays, keepTo, type Ways } from "./engine";
import { useTask } from "./task";

const emit = defineEmits<{ changed: [] }>();
const { busy, problem, run } = useTask();
const ways = ref<Ways>();

// Notices a VPN that is switched on meanwhile.
let timer: ReturnType<typeof setInterval>;
const look = async () => (ways.value = await getWays());
onMounted(() => {
  run(look);
  timer = setInterval(() => look().catch(() => {}), 2000);
});
onUnmounted(() => clearInterval(timer));

const choose = (vpn: string | null) =>
  run(async () => {
    await keepTo(vpn);
    await look();
    emit("changed");
  });
</script>

<template>
  <div v-if="ways" class="choices">
    <button type="button" class="choice" :aria-pressed="!ways.only" :disabled="busy" @click="choose(null)">
      <strong>Use my normal connection</strong>
      <span class="muted">Fastest. Other members can see your IP address, or your VPN’s while that is on.</span>
    </button>
    <button
      v-for="vpn in ways.vpns"
      :key="vpn"
      type="button"
      class="choice"
      :aria-pressed="ways.only === vpn"
      :disabled="busy"
      @click="choose(vpn)"
    >
      <strong>Only connect through my VPN ({{ vpn }})</strong>
      <span class="muted">
        If the VPN drops, TorBoard goes offline instead of showing your address. Keep your VPN’s own kill switch on as
        well.
      </span>
    </button>
    <p v-if="!ways.supported" class="muted">
      TorBoard can’t limit itself to a VPN on this system yet. To hide your address, turn on your VPN and its kill
      switch before you open TorBoard.
    </p>
    <p v-else-if="!ways.vpns.length" class="muted">
      To use TorBoard only through a VPN, turn the VPN on. It then shows up here.
    </p>
  </div>
  <p v-if="problem" role="alert">{{ problem.message }}</p>
</template>
