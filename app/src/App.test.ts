import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { flushPromises, mount, type VueWrapper } from "@vue/test-utils";
import { afterEach, expect, test } from "vitest";
import App from "./App.vue";
import type { Community, Status } from "./engine";

const running: Status = { state: "running", connected: 1, account: null, folder: "/data" };
const linux: Community = { id: "ab".repeat(32), name: "Linux", description: "Penguins", topics: 1, replies: 3 };

let app: VueWrapper | undefined;

async function show(status: Status, communities: Community[] = []) {
  mockIPC((command) => (command === "status" ? status : communities));
  app = mount(App);
  await flushPromises();
  return app;
}

afterEach(() => {
  app?.unmount();
  clearMocks();
});

test("says so when there is nothing yet", async () => {
  const app = await show(running);
  expect(app.text()).toContain("No communities yet");
  expect(app.get("[role=status]").text()).toBe("Connected to 1 computer");
});

test("opens a community from the list on the left", async () => {
  const app = await show(running, [linux]);
  await app.get("nav [aria-label=Linux]").trigger("click");
  expect(app.get("main").text()).toContain("1 post and 3 replies");
});

test("opens and brings back tabs with browser shortcuts", async () => {
  const app = await show(running, [linux]);
  const names = () => app.findAll(".tab .name").map((tab) => tab.text());
  const press = async (key: string, shiftKey = false) => {
    window.dispatchEvent(new KeyboardEvent("keydown", { key, ctrlKey: true, shiftKey }));
    await flushPromises();
  };
  await press("t");
  await app.get("nav [aria-label=Linux]").trigger("click");
  expect(names()).toEqual(["Home", "Linux"]);
  await press("w");
  expect(names()).toEqual(["Home"]);
  await press("T", true);
  expect(names()).toEqual(["Home", "Linux"]);
  expect(app.get("main h1").text()).toBe("Linux");
});

test("explains why the engine did not start", async () => {
  const app = await show({ state: "failed", problem: "TorBoard is already open in another window." });
  expect(app.get("[role=alert]").text()).toContain("already open");
});

test("shows names from other people as plain text", async () => {
  const app = await show(running, [{ ...linux, name: "<img src=x>" }]);
  expect(app.find("img").exists()).toBe(false);
  expect(app.text()).toContain("<img src=x>");
});
