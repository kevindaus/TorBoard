import { ref, shallowRef, watchEffect } from "vue";
import { asProblem } from "./engine";

/**
 * Keeps the answer to a question up to date. `ask` runs again when anything it
 * reads before its first `await` changes, and only the last answer counts.
 */
export function useLatest<T>(ask: () => Promise<T>) {
  const data = shallowRef<T>();
  const problem = ref<string>();
  watchEffect(async (onCleanup) => {
    let current = true;
    onCleanup(() => (current = false));
    try {
      const answer = await ask();
      if (!current) return;
      data.value = answer;
      problem.value = undefined;
    } catch (error) {
      if (current) problem.value = asProblem(error).message;
    }
  });
  return { data, problem };
}
