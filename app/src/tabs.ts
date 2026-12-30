import { computed, ref } from "vue";

/** What a tab shows: Home, another page, a community, one of its main topics, one post, or an account. */
export interface Place {
  page?: "map" | "activity" | "settings" | "blocks";
  community?: string;
  mainTopic?: string;
  /** With `at`, scrolled to that reply. */
  post?: { id: string; title: string; at?: string };
  person?: { account: string; nickname: string };
  /** Writing a new post here. */
  compose?: boolean;
  /** How much of the list was opened, and how far down the reader was. */
  shown?: number;
  scroll?: number;
}

export interface Tab {
  key: number;
  here: Place;
  past: Place[];
  future: Place[];
}

/** Closed tabs that can be brought back. */
const REMEMBERED = 25;
/** Steps back that each tab keeps. */
const PAST = 100;

const same = (a: Place, b: Place) =>
  a.page === b.page &&
  a.community === b.community &&
  a.mainTopic === b.mainTopic &&
  a.post?.id === b.post?.id &&
  a.post?.at === b.post?.at &&
  a.person?.account === b.person?.account &&
  a.compose === b.compose;

export function useTabs() {
  let next = 0;
  const make = (here: Place = {}): Tab => ({ key: next++, here, past: [], future: [] });
  const tabs = ref([make()]);
  const at = ref(0);
  const current = computed(() => tabs.value[at.value]!);
  const closed: { tab: Tab; at: number }[] = [];

  function add(place?: Place) {
    tabs.value.splice(at.value + 1, 0, make(place));
    at.value++;
  }

  /** Shows something else in this tab. */
  function go(place: Place) {
    const tab = current.value;
    if (same(tab.here, place)) return;
    tab.past.push(tab.here);
    if (tab.past.length > PAST) tab.past.shift();
    tab.future = [];
    tab.here = place;
  }

  function back() {
    const tab = current.value;
    const place = tab.past.pop();
    if (!place) return;
    tab.future.push(tab.here);
    tab.here = place;
  }

  function forward() {
    const tab = current.value;
    const place = tab.future.pop();
    if (!place) return;
    tab.past.push(tab.here);
    tab.here = place;
  }

  /** The window always keeps one tab, so closing the last one shows Home. */
  function close(index = at.value) {
    const [tab] = tabs.value.splice(index, 1);
    if (!tab) return;
    if (tab.here.community || tab.here.page || tab.here.person || tabs.value.length) closed.push({ tab, at: index });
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
    const name = key.key.toLowerCase();
    if (key.altKey) {
      if (mac || key.ctrlKey || key.metaKey || key.shiftKey) return false;
      if (name === "arrowleft") back();
      else if (name === "arrowright") forward();
      else return false;
      return true;
    }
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
    else if (mac && name === "[") back();
    else if (mac && name === "]") forward();
    else if (name === "9") at.value = tabs.value.length - 1;
    else if (/^[1-8]$/.test(name)) {
      if (+name <= tabs.value.length) at.value = +name - 1;
    } else return false;
    return true;
  }

  return { tabs, at, current, add, go, back, forward, close, reopen, press };
}
