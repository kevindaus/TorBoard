<script setup lang="ts">
import { ref } from "vue";
import Dialog from "./Dialog.vue";
import { saveEvidence, showFolder, type What } from "./engine";
import { useTask } from "./task";

const { what } = defineProps<{ what: What }>();
const emit = defineEmits<{ close: [] }>();

const folder = ref<string>();
const { busy, problem, run } = useTask();
const save = () => run(async () => (folder.value = await saveEvidence(what)));
const show = () => run(() => showFolder(folder.value!));

const contents = {
  thread: "this post and all its replies",
  message: "this message, and the post it belongs to",
  account: "everything this account signed in your communities",
};
</script>

<template>
  <Dialog title="Save as evidence" @close="emit('close')">
    <template v-if="folder">
      <p role="status">
        Saved in <span class="mono path">{{ folder }}</span>
      </p>
      <p>To check it, follow how-to-verify.txt in that folder.</p>
      <p v-if="problem" role="alert">{{ problem.message }}</p>
      <button class="button go" :disabled="busy" @click="show">Show the folder</button>
    </template>
    <template v-else>
      <p>
        Makes a folder on this computer with {{ contents[what.kind] }}. It includes earlier versions, and what you hide
        or its author took back.
      </p>
      <p>
        Anyone can check, without TorBoard, which key signed each message and that no word was changed. It cannot prove
        who holds a key, or that the times are true.
      </p>
      <p v-if="problem" role="alert">{{ problem.message }}</p>
      <button class="button go" :disabled="busy" @click="save">Save</button>
    </template>
  </Dialog>
</template>
