import { expect, test } from "vitest";
import { useTabs } from "./tabs";

const key = (key: string, more: KeyboardEventInit = {}) =>
  new KeyboardEvent("keydown", { key, ctrlKey: true, ...more });
const shown = ({ tabs, at }: ReturnType<typeof useTabs>) => [
  tabs.value.map((t) => t.here.community ?? "home"),
  at.value,
];

function three() {
  const t = useTabs();
  t.add({ community: "a" });
  t.add({ community: "b" });
  return t;
}

test("closing a tab keeps the one on show, or shows its neighbour", () => {
  const t = three();
  t.close(0);
  expect(shown(t)).toEqual([["a", "b"], 1]);
  t.close();
  expect(shown(t)).toEqual([["a"], 0]);
  t.close();
  expect(shown(t)).toEqual([["home"], 0]);
  t.close();
  expect(shown(t)).toEqual([["home"], 0]);
});

test("closed tabs come back in place, latest first", () => {
  const t = three();
  t.close(1);
  t.close(0);
  t.reopen();
  expect(shown(t)).toEqual([["home", "b"], 0]);
  t.reopen();
  expect(shown(t)).toEqual([["home", "a", "b"], 1]);
  t.reopen();
  expect(shown(t)).toEqual([["home", "a", "b"], 1]);
});

test("tabs are switched by order and by number", () => {
  const t = three();
  t.press(key("Tab"), false);
  expect(t.at.value).toBe(0);
  t.press(key("Tab", { shiftKey: true }), false);
  expect(t.at.value).toBe(2);
  t.press(key("2"), false);
  expect(t.at.value).toBe(1);
  t.press(key("7"), false);
  expect(t.at.value).toBe(1);
  t.press(key("9"), false);
  expect(t.at.value).toBe(2);
});

test("a Mac uses the Command key, and other keys are left alone", () => {
  const t = useTabs();
  expect(t.press(key("t"), true)).toBe(false);
  expect(t.press(key("t", { ctrlKey: false, metaKey: true }), true)).toBe(true);
  expect(t.tabs.value).toHaveLength(2);
  expect(t.press(key("c"), false)).toBe(false);
  expect(t.press(key("t", { altKey: true }), false)).toBe(false);
});

test("each tab goes back and forward on its own", () => {
  const t = useTabs();
  const at = () => t.current.value.here.mainTopic ?? t.current.value.here.community;
  t.go({ community: "a" });
  t.go({ community: "a", mainTopic: "tea" });
  t.go({ community: "a", mainTopic: "tea" });
  t.press(key("ArrowLeft", { ctrlKey: false, altKey: true }), false);
  expect(at()).toBe("a");
  t.add({ community: "b" });
  t.back();
  expect(at()).toBe("b");
  t.close();
  t.press(key("]", { ctrlKey: false, metaKey: true }), true);
  expect(at()).toBe("tea");
  t.back();
  t.back();
  expect(at()).toBeUndefined();
  t.go({ community: "c" });
  t.forward();
  expect(at()).toBe("c");
});
