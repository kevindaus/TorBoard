import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { flushPromises, mount, type VueWrapper } from "@vue/test-utils";
import { afterEach, expect, test } from "vitest";
import App from "./App.vue";
import type { Community, View } from "./engine";

const running: View = {
  state: "running",
  problem: null,
  folder: "/data",
  me: { nickname: "kevin", tag: "7f3a-9c2e-11d0-4b7c", backed_up: true, in_file: false },
  connected: 1,
  communities: [],
  founding: null,
};
const linux: Community = { id: "ab".repeat(32), name: "Linux", description: "Penguins", topics: 1, replies: 3 };

let app: VueWrapper | undefined;

type Answers = Record<string, (args: any) => unknown>;

/** Mounts the app on a pretend engine. `answers` can change `view` as they go. */
async function show(change: Partial<View>, answers: (view: View) => Answers = () => ({})) {
  const view = { ...running, ...change };
  const known = answers(view);
  mockIPC((command, args) => (command === "view" ? { ...view } : known[command]!(args)));
  app = mount(App);
  await flushPromises();
  return app;
}

async function press(text: string) {
  await app!
    .findAll("button")
    .find((button) => button.text() === text)!
    .trigger("click");
  await flushPromises();
}

afterEach(() => {
  app?.unmount();
  clearMocks();
});

test("says so when there is nothing yet", async () => {
  const app = await show({});
  expect(app.text()).toContain("not in a community yet");
  expect(app.get("[role=status]").text()).toBe("Connected to 1 computer");
});

test("opens a community from the list on the left", async () => {
  const app = await show({ communities: [linux] });
  await app.get("nav [aria-label=Linux]").trigger("click");
  expect(app.get("main").text()).toContain("1 post and 3 replies");
});

test("opens and brings back tabs with browser shortcuts", async () => {
  const app = await show({ communities: [linux] });
  const names = () => app.findAll(".tab .name").map((tab) => tab.text());
  const keys = async (key: string, shiftKey = false) => {
    window.dispatchEvent(new KeyboardEvent("keydown", { key, ctrlKey: true, shiftKey }));
    await flushPromises();
  };
  await keys("t");
  await app.get("nav [aria-label=Linux]").trigger("click");
  expect(names()).toEqual(["Home", "Linux"]);
  await keys("w");
  expect(names()).toEqual(["Home"]);
  await keys("T", true);
  expect(names()).toEqual(["Home", "Linux"]);
  expect(app.get("main h1").text()).toBe("Linux");
});

test("explains why the engine did not start", async () => {
  const app = await show({ state: "failed", problem: "TorBoard is already open in another window." });
  expect(app.get("[role=alert]").text()).toContain("already open");
});

test("shows names from other people as plain text", async () => {
  const app = await show({ communities: [{ ...linux, name: "<img src=x>" }] });
  expect(app.find("img").exists()).toBe(false);
  expect(app.text()).toContain("<img src=x>");
});

const words = "one two three four five six seven eight nine ten eleven twelve".split(" ");

test("signs up: an account, its 12 words, then going online", async () => {
  const app = await show({ state: "signing_up", me: null }, (view) => ({
    create_account: ({ nickname }) => void (view.me = { ...running.me!, nickname, backed_up: false }),
    words: () => words.join(" "),
    confirm_backup: () => void (view.me = { ...view.me!, backed_up: true }),
    go_online: () => void (view.state = "running"),
  }));
  await app.get("#nickname").setValue("mara");
  await app.get("form").trigger("submit");
  await flushPromises();
  expect(app.findAll(".words li")).toHaveLength(12);

  const answer = words[+app.get("legend").text().match(/\d+/)![0] - 1]!;
  const go = () => app.get(".button.go");
  await press(
    app
      .findAll(".quiz button")
      .map((b) => b.text())
      .find((word) => word !== answer)!,
  );
  expect(go().attributes("disabled")).toBeDefined();
  await press(answer);
  await go().trigger("click");
  await flushPromises();
  expect(app.text()).toContain("Other members can see your IP address");
  await press("Continue and go online");
  expect(app.get("aside footer").text()).toContain("mara");
  expect(app.find(".notice").exists()).toBe(false);
});

test("keeps the key in a file only after asking", async () => {
  const asked: boolean[] = [];
  const app = await show({ state: "signing_up", me: null }, () => ({
    create_account: ({ inFile }) => {
      asked.push(inFile);
      if (!inFile) throw { no_store: true, message: "This computer’s password store is not available." };
    },
  }));
  await app.get("#nickname").setValue("mara");
  await app.get("form").trigger("submit");
  await flushPromises();
  expect(app.get("[role=alert]").text()).toContain("password store");
  await press("Keep it in a file");
  expect(asked).toEqual([false, true]);
});

test("keeps reminding someone who put the backup off", async () => {
  const app = await show({ me: { ...running.me!, backed_up: false } }, () => ({ words: () => words.join(" ") }));
  await press("Back it up now");
  expect(app.findAll("dialog .words li")).toHaveLength(12);
});

test("joins from a link and shows the community", async () => {
  const app = await show({}, (view) => ({
    join_community: ({ link }) => {
      if (link !== "torboard:abab") throw { no_store: false, message: "That is not a community link." };
      view.communities = [linux];
      return linux.id;
    },
  }));
  await press("Join or create a community");
  await app.get("#link").setValue("nonsense");
  await app.get("dialog form").trigger("submit");
  await flushPromises();
  expect(app.get("dialog [role=alert]").text()).toContain("not a community link");
  await app.get("#link").setValue("torboard:abab");
  await app.get("dialog form").trigger("submit");
  await flushPromises();
  expect(app.find("dialog").exists()).toBe(false);
  expect(app.get("main h1").text()).toBe("Linux");
});

test("shows a community being made, and can stop it", async () => {
  const app = await show({}, (view) => ({
    create_community: ({ name }) => void (view.founding = { name, problem: null }),
    cancel_community: () => void (view.founding = null),
  }));
  await press("Join or create a community");
  await press("Create");
  await app.get("#name").setValue("Cebu Coffee");
  await app.get("dialog form").trigger("submit");
  await flushPromises();
  expect(app.get("main").text()).toContain("Making Cebu Coffee…");
  await press("Cancel");
  expect(app.get("main").text()).not.toContain("Making");
});
