<script setup lang="ts">
import { computed, ref } from "vue";
import Avatar from "./Avatar.vue";
import BackupWords from "./BackupWords.vue";
import ChangeFolder from "./ChangeFolder.vue";
import ConnectionChoice from "./ConnectionChoice.vue";
import { createAccount, goOnline, restoreAccount, type Me } from "./engine";
import { useTask } from "./task";

const { me } = defineProps<{ me: Me | null; folder: string; usual: boolean; canMove: boolean }>();
const emit = defineEmits<{ changed: [] }>();

const { busy, problem, run } = useTask();
const restoring = ref(false);
const nickname = ref("");
const words = ref("");
const putOff = ref(false);
const step = computed(() => (!me ? "account" : me.backed_up || putOff.value ? "network" : "words"));

function change(restore: boolean) {
  restoring.value = restore;
  problem.value = undefined;
}

const account = (inFile: boolean) =>
  run(async () => {
    if (restoring.value) await restoreAccount(nickname.value, words.value, inFile);
    else await createAccount(nickname.value, inFile);
    words.value = "";
    emit("changed");
  });

const online = () =>
  run(async () => {
    await goOnline();
    emit("changed");
  });
</script>

<template>
  <div class="signup">
    <main class="box">
      <form v-if="step === 'account'" @submit.prevent="account(false)">
        <h1>{{ restoring ? "Restore your account" : "Create your account" }}</h1>
        <p class="muted">
          {{
            restoring
              ? "Type the 12 words of your account. You can go on using it on your other computer too."
              : "There is no email, password or sign-up server. Your account is a secret key made on this computer."
          }}
        </p>
        <template v-if="restoring">
          <label for="words">Your 12 words</label>
          <textarea id="words" v-model="words" rows="3" spellcheck="false" autocomplete="off" />
        </template>
        <label for="nickname">Nickname</label>
        <input id="nickname" autofocus v-model="nickname" maxlength="40" autocomplete="off" />
        <p class="muted">You can change it later. Other people can use the same one.</p>
        <template v-if="problem">
          <p role="alert">{{ problem.message }}</p>
          <template v-if="problem.no_store">
            <p class="muted">
              TorBoard can keep the key in an ordinary file instead. Any program you run could read that file.
            </p>
            <button type="button" class="button" :disabled="busy" @click="account(true)">Keep it in a file</button>
          </template>
        </template>
        <button class="button go" :disabled="busy || !nickname.trim() || (restoring && !words.trim())">
          {{ busy ? "Waiting for your password store…" : restoring ? "Restore account" : "Create account" }}
        </button>
        <button type="button" class="button plain" :disabled="busy" @click="change(!restoring)">
          {{ restoring ? "Create a new account instead" : "I already have an account" }}
        </button>
        <details v-if="canMove">
          <summary>Where TorBoard keeps its data</summary>
          <p class="muted where">
            Your settings and communities are saved in <span class="mono">{{ folder }}</span>
          </p>
          <ChangeFolder :usual="usual" />
        </details>
      </form>

      <template v-else-if="step === 'words'">
        <h1>Write down your 12 words</h1>
        <BackupWords later @done="emit('changed')" @later="putOff = true" />
      </template>

      <template v-else>
        <h1>Other members can see your IP address</h1>
        <p v-if="me" class="who">
          <Avatar :tag="me.tag" />
          <span
            ><strong>{{ me.nickname || "Your account" }}</strong> <span class="mono">{{ me.tag }}</span></span
          >
        </p>
        <p>
          TorBoard connects members’ computers directly. An IP address shows roughly where you are and which internet
          company you use. A VPN hides it from other members.
        </p>
        <ConnectionChoice />
        <p v-if="problem" role="alert">{{ problem.message }}</p>
        <button type="button" class="button go" :disabled="busy" @click="online">Continue and go online</button>
      </template>
    </main>
  </div>
</template>

<style scoped>
.where {
  margin: 8px 0;
  overflow-wrap: anywhere;
}
</style>
