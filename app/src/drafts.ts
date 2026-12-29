import { reactive, watch } from "vue";

const KEY = "drafts";

/** Texts that were not sent yet, kept when a tab or the app closes. */
const drafts = reactive<Record<string, Record<string, string>>>(read());

function read() {
  try {
    return JSON.parse(localStorage.getItem(KEY) ?? "{}");
  } catch {
    return {};
  }
}

watch(drafts, () => {
  const used = Object.entries(drafts).filter(([, fields]) => Object.values(fields).some(Boolean));
  localStorage.setItem(KEY, JSON.stringify(Object.fromEntries(used)));
});

export function useDraft<T extends Record<string, string>>(name: string, empty: T) {
  drafts[name] ??= { ...empty };
  const draft = drafts[name] as T;
  return { draft, clear: () => Object.assign(draft, empty), forget: () => delete drafts[name] };
}
