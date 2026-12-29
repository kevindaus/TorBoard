import { ref } from "vue";
import { asProblem, type Problem } from "./engine";

/** Runs one thing at a time and keeps what went wrong, to show it. */
export function useTask() {
  const busy = ref(false);
  const problem = ref<Problem>();

  async function run(work: () => Promise<unknown>) {
    if (busy.value) return;
    busy.value = true;
    problem.value = undefined;
    try {
      await work();
    } catch (error) {
      problem.value = asProblem(error);
    } finally {
      busy.value = false;
    }
  }

  return { busy, problem, run };
}
