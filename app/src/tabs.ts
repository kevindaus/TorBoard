import { computed, ref } from "vue";

export interface Tab {
  key: number;
  /** The community on show. Home without one. */
  community?: string;
}

/** Closed tabs that can be brought back. */
const REMEMBERED = 25;

export function useTabs() {
  let next = 0;
  const make = (community?: string): Tab => ({ key: next++, community });
  const tabs = ref([make()]);
  const at = ref(0);
  const current = computed(() => tabs.value[at.value]!);
  const closed: { tab: Tab; at: number }[] = [];

  function add(community?: string) {
    tabs.value.splice(at.value + 1, 0, make(community));
    at.value++;
  }

  /** The window always keeps one tab, so closing the last one shows Home. */
  function close(index = at.value) {
    const [tab] = tabs.value.splice(index, 1);
    if (!tab) return;
    if (tab.community || tabs.value.length) closed.push({ tab, at: index });
    if (closed.length > REMEMBERED) closed.shift();
    if (!tabs.value.length) tabs.value.push(make());
    if (index < at.value || at.value === tabs.value.length) at.value--;
  }

  function reopen() {
    const last = closed.pop();
    if (!last) return;
    at.value = Math.min(last.at, tabs.value.length);
    tabs.value.splice(at.value, 0, last.tab);
  }

  function step(by: 1 | -1) {
    at.value = (at.value + by + tabs.value.length) % tabs.value.length;
  }

  /** Handles the shortcuts of common web browsers. Returns whether it was one. */
  function press(key: KeyboardEvent, mac: boolean): boolean {
    if (key.altKey) return false;
    const name = key.key.toLowerCase();
    if (name === "tab" && key.ctrlKey && !key.metaKey) {
      step(key.shiftKey ? -1 : 1);
      return true;
    }
    if (mac ? !key.metaKey || key.ctrlKey : !key.ctrlKey || key.metaKey) return false;
    if (name === "t") {
      if (key.shiftKey) reopen();
      else add();
    } else if (key.shiftKey) return false;
    else if (name === "w") close();
    else if (name === "9") at.value = tabs.value.length - 1;
    else if (/^[1-8]$/.test(name)) {
      if (+name <= tabs.value.length) at.value = +name - 1;
    } else return false;
    return true;
  }

  return { tabs, at, current, add, close, reopen, press };
}
