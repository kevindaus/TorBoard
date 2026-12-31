import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { flushPromises, mount, type VueWrapper } from "@vue/test-utils";
import { afterEach, expect, test, vi } from "vitest";
import App from "./App.vue";
import type { Activity, Card, CommunityMap, Community, Entry, Updates, View, Ways } from "./engine";

const running: View = {
  state: "running",
  problem: null,
  folder: "/data",
  usual_folder: true,
  can_move: true,
  vpn_off: false,
  toured: true,
  me: { account: "k", nickname: "kevin", tag: "7f3a-9c2e-11d0-4b7c", backed_up: true, in_file: false },
  connected: 1,
  communities: [],
  founding: null,
  news: [],
  notifications: true,
  stay: null,
  closing: false,
  writing: [],
  update: null,
};
const linux: Community = {
  id: "ab".repeat(32),
  name: "Linux",
  description: "Penguins",
  topics: 1,
  replies: 3,
  records: 9,
  paused: false,
  receipts: 0,
  hidden: 0,
  allowance: null,
};

let app: VueWrapper | undefined;

type Answers = Record<string, (args: any) => unknown>;

/** Mounts the app on a pretend engine. `answers` can change `view` as they go. */
async function show(change: Partial<View>, answers: (view: View) => Answers = () => ({})) {
  const view = { ...running, ...change };
  const ways: Ways = { vpns: [], only: null };
  const updates: Updates = { version: "0.1.0", possible: true, automatic: true, vpn_only: false };
  const nothing = {
    ways: () => ways,
    updates: () => updates,
    look_for_update: () => null,
    main_topics: () => [],
    posts: () => ({ cards: [], total: 0, hidden: 0 }),
  };
  const known: Answers = { ...nothing, ...answers(view) };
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
  await flushPromises();
  expect(app.get("main").text()).toContain("No posts here yet");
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
  expect(app.get(".page header strong").text()).toBe("Linux");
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

const author = { account: "m", nickname: "mara", tag: "1f3a-9c2e-11d0-4b7c" };
const time = "2026-12-29T10:00:00Z";
const card = (id: string, more: Partial<Card> = {}): Card => ({
  ...{ id, author, main_topic: "Kernel", title: `Post ${id}`, excerpt: "Hello", time, latest: time },
  ...{ replies: 0, withdrawn: false, ...more },
});
const entry = (id: string, more: Partial<Entry> = {}): Entry => ({
  ...{
    id,
    author,
    time,
    text: `Text ${id}`,
    original: null,
    withdrawn: false,
    hidden: null,
    quote: null,
    received: null,
    ...more,
  },
});

test("reads a main topic, then a whole thread, then goes back", async () => {
  const asked: unknown[] = [];
  const app = await show({ communities: [linux] }, () => ({
    main_topics: () => [{ name: "Kernel", description: "", posts: 1 }],
    posts: ({ query }) => {
      asked.push(query.main_topic);
      return { cards: [card("a")], total: 1, hidden: 0 };
    },
    whole: ({ post }) => ({ title: `Post ${post}`, main_topic: "Kernel", entries: [entry("a"), entry("b")] }),
  }));
  await app.get("nav [aria-label=Linux]").trigger("click");
  await flushPromises();
  await app.findAll(".topics button")[1]!.trigger("click");
  await flushPromises();
  expect(asked).toEqual([null, "Kernel"]);
  await app.get(".open").trigger("click");
  await flushPromises();
  expect(app.get("main h1").text()).toBe("Post a");
  expect(app.get(".tab .name").text()).toBe("Post a");
  expect(app.findAll(".message")).toHaveLength(2);
  await app.get("[aria-label=Back]").trigger("click");
  await flushPromises();
  expect(app.get(".page header strong").text()).toBe("Kernel");
});

test("shows hidden, withdrawn and original texts only on request", async () => {
  const entries = [
    entry("a", { original: "<b>First try</b>" }),
    entry("b", { hidden: "You blocked this account." }),
    entry("c", { withdrawn: true }),
  ];
  const app = await show({ communities: [linux] }, () => ({
    posts: () => ({ cards: [card("a")], total: 1, hidden: 0 }),
    whole: () => ({ title: "Post a", main_topic: null, entries }),
  }));
  await app.get("nav [aria-label=Linux]").trigger("click");
  await flushPromises();
  await app.get(".open").trigger("click");
  await flushPromises();
  const text = () => app.get("main").text();
  expect(text()).toContain("You blocked this account.");
  expect(text()).toContain("Taken back by its author.");
  for (const secret of ["Text b", "Text c", "First try"]) expect(text()).not.toContain(secret);
  for (const button of app.findAll(".collapsed button")) await button.trigger("click");
  await press("Edited");
  for (const secret of ["Text b", "Text c", "<b>First try</b>"]) expect(text()).toContain(secret);
});

test("shows newcomers a tutorial once, which they can skip", async () => {
  const app = await show({ toured: false }, (view) => ({ finish_tour: () => void (view.toured = true) }));
  expect(app.get(".tour").text()).toContain("1 of 4");
  for (let step = 1; step < 4; step++) await app.get(".tour .go").trigger("click");
  expect(app.get(".tour .go").text()).toBe("Done");
  expect(app.find(".tour .plain").exists()).toBe(false);
  await app.get(".tour .go").trigger("click");
  await flushPromises();
  expect(app.find(".tour").exists()).toBe(false);

  await app.get("[aria-label=Settings]").trigger("click");
  await flushPromises();
  await app.findAll(".settings button").at(-1)!.trigger("click");
  await app.get(".tour .plain").trigger("click");
  await flushPromises();
  expect(app.find(".tour").exists()).toBe(false);
});

test("writes a post and a reply, and keeps drafts", async () => {
  const written: unknown[] = [];
  const app = await show({ communities: [linux] }, (view) => ({
    main_topics: () => [{ name: "Kernel", description: "", posts: 1 }],
    posts: () => ({ cards: [card("a")], total: 1, hidden: 0 }),
    whole: () => ({
      title: "Post a",
      main_topic: null,
      entries: [entry("a", { received: 0 }), entry("b", { received: 2 }), entry("c")],
    }),
    write: ({ community, draft }) => {
      written.push(draft);
      view.writing = [...view.writing, { id: written.length, community, draft, first: true, problem: null }];
    },
  }));
  await app.get("nav [aria-label=Linux]").trigger("click");
  await flushPromises();
  await app.findAll(".topics button")[1]!.trigger("click");
  await flushPromises();
  await app.get("main .go").trigger("click");
  await flushPromises();
  await app.get("#post-title").setValue("Hello");
  await app.get("[aria-label=Back]").trigger("click");
  await app.get("[aria-label=Forward]").trigger("click");
  await flushPromises();
  expect(app.get<HTMLInputElement>("#post-title").element.value).toBe("Hello");
  await app.get("#post-text").setValue("Hi all");
  await app.get(".compose").trigger("submit");
  await flushPromises();
  expect(written).toEqual([{ kind: "post", main_topic: "Kernel", title: "Hello", text: "Hi all" }]);
  expect(app.get(".pending").text()).toContain("about 5 minutes");

  await app.get(".open").trigger("click");
  await flushPromises();
  expect(app.find(".pending").exists()).toBe(false);
  expect(app.findAll(".under").map((u) => u.text())).toEqual([
    "EditTake back Evidence Not on another computer yet",
    "ReplyEditTake back Evidence On 2 other computers",
    "Reply Evidence",
  ]);
  await app.findAll(".under button").at(-2)!.trigger("click");
  await app.get(".reply textarea").setValue("Me too");
  await app.get(".reply").trigger("submit");
  await flushPromises();
  expect(written[1]).toEqual({ kind: "reply", post: "a", to: "c", text: "Me too" });
  expect(app.get(".pending").text()).toContain("Me too");
  expect(app.get<HTMLTextAreaElement>(".reply textarea").element.value).toBe("");

  const button = (text: string) => app.findAll(".under button, dialog button").filter((b) => b.text() === text);
  expect(button("Edit")).toHaveLength(2);
  await button("Edit")[1]!.trigger("click");
  await app.get("[aria-label='Edit your text']").setValue("Better");
  await app.get(".message .reply").trigger("submit");
  await flushPromises();
  expect(written[2]).toEqual({ kind: "edit", post: "a", to: "b", text: "Better" });
  expect(app.find(".message .reply").exists()).toBe(false);
  await button("Take back")[0]!.trigger("click");
  expect(written).toHaveLength(3);
  await button("Take back").at(-1)!.trigger("click");
  await flushPromises();
  expect(written[3]).toEqual({ kind: "take_back", post: "a", to: "a" });
});

test("shows an account and lets the owner describe themselves", async () => {
  const saved: string[] = [];
  const asked: string[] = [];
  const app = await show({ communities: [linux] }, () => ({
    main_topics: () => [],
    posts: () => ({ cards: [card("a")], total: 1, hidden: 0 }),
    person: ({ account }) => {
      asked.push(account);
      return {
        account,
        tag: author.tag,
        names: [
          ["marie", time],
          ["mara", time],
        ],
        about: ["I fix routers.", time],
        split: false,
        hidden: account === "m" ? "You blocked this account." : null,
        blocked: account === "m",
        always_shown: false,
        written: [
          {
            community: linux.id,
            post: "a",
            title: "Post a",
            reply: true,
            time,
            excerpt: "Try Debian",
            withdrawn: false,
          },
        ],
        total: 1,
      };
    },
    introduce: ({ text }) => void saved.push(text),
  }));
  await app.get("nav [aria-label=Linux]").trigger("click");
  await flushPromises();
  await app.get(".nick").trigger("click");
  await flushPromises();
  expect(app.get("main").text()).toContain("Also posted as mara");
  expect(app.get("main").text()).not.toContain("I fix routers.");
  await app.get("main .link").trigger("click");
  expect(app.get("main").text()).toContain("I fix routers.");
  expect(app.get("main .card").text()).toContain("Try Debian");
  expect(app.get("main").text()).not.toContain("Edit profile");

  await app.get(".self").trigger("click");
  await flushPromises();
  expect(asked).toEqual(["m", "k"]);
  await app
    .findAll("main button")
    .find((b) => b.text() === "Edit profile")!
    .trigger("click");
  await app.get("#about").setValue("I fix printers.");
  await app.get("main form").trigger("submit");
  await flushPromises();
  expect(saved).toEqual(["I fix printers."]);
});

test("blocks accounts, follows lists and publishes one", async () => {
  const spam = { account: "s", tag: "aaaa-bbbb-cccc-dddd", nickname: "spammer" };
  const calls: unknown[] = [];
  const list = { community: linux.id, publisher: "m", tag: author.tag, nickname: "mara", title: "Spam", time };
  let accounts = [{ ...spam, communities: [linux.id] }];
  let followed = false;
  const app = await show({ communities: [linux] }, () => ({
    blocks: () => ({ accounts, lists: [{ ...list, entries: [{ ...spam, reason: "Sells pills" }], followed }] }),
    follow_list: ({ follow, publisher }) => {
      calls.push([publisher, follow]);
      followed = follow;
    },
    block: ({ account, blocked }) => {
      calls.push([account, blocked]);
      accounts = [];
    },
    write: ({ draft }) => void calls.push(draft),
  }));
  const press = async (text: string) => {
    await app
      .findAll("main button")
      .find((b) => b.text() === text)!
      .trigger("click");
    await flushPromises();
  };
  await app.get(".gear").trigger("click");
  await press("Blocked accounts and lists");
  expect(app.get("details").text()).toContain("Sells pills");
  await press("Follow");
  expect(app.get("main").text()).toContain("Stop following");
  await press("Publish your own list");
  await app.get("#list-title").setValue("My spam list");
  await app.get("[aria-label='Why spammer is listed']").setValue("Ads");
  await app.get("main form").trigger("submit");
  await flushPromises();
  await press("Unblock");
  expect(app.get("main").text()).toContain("You block nobody.");
  expect(calls).toEqual([
    ["m", true],
    { kind: "blocklist", title: "My spam list", entries: [{ account: "s", reason: "Ads", example: null }] },
    ["s", false],
  ]);
});

test("tells a new account about its daily limit", async () => {
  const allowance = { per_day: 10, left: 3, next: time, ends: "2027-01-05T10:00:00Z" };
  const app = await show({ communities: [{ ...linux, allowance }] }, () => ({
    main_topics: () => [],
    posts: () => ({ cards: [], total: 0, hidden: 0 }),
  }));
  await app.get("nav [aria-label=Linux]").trigger("click");
  await flushPromises();
  await app.get("main .go").trigger("click");
  await flushPromises();
  expect(app.get(".compose").text()).toContain("3 of 10 posts left today");
});

test("shows news, follows a main topic, and marks what was opened as read", async () => {
  vi.spyOn(document, "hasFocus").mockReturnValue(true);
  const calls: unknown[] = [];
  const news = {
    community: linux.id,
    post: "a",
    title: "Post a",
    main_topic: null,
    replies: 2,
    author,
    excerpt: "Yes",
    time,
  };
  let follows = false;
  const app = await show({ communities: [linux], news: [news] }, (view) => ({
    main_topics: () => [{ name: "Kernel", description: "", posts: 1 }],
    posts: () => ({ cards: [], total: 0, hidden: 0 }),
    whole: () => ({ title: "Post a", main_topic: null, entries: [entry("a"), entry("b")] }),
    follows_post: () => true,
    follows_main_topic: () => follows,
    follow_main_topic: ({ name, follow }) => {
      calls.push([name, follow]);
      follows = follow;
    },
    mark_read: ({ post }) => {
      calls.push(post);
      view.news = [];
    },
  }));
  expect(app.get(".badge").text()).toBe("1");
  expect(app.get("main .card").text()).toContain("2 new replies in Linux");
  await app.get("main .card").trigger("click");
  await flushPromises();
  expect(calls).toEqual(["a"]);
  expect(app.find(".badge").exists()).toBe(false);
  expect(app.get("[aria-pressed]").text()).toBe("Following");

  await app.findAll(".topics button")[1]!.trigger("click");
  await flushPromises();
  await app.get("[aria-pressed]").trigger("click");
  await flushPromises();
  expect(calls[1]).toEqual(["Kernel", true]);
  expect(app.get("[aria-pressed]").text()).toBe("Following");
});

test("searches with the keyboard and opens what was found", async () => {
  const asked: string[] = [];
  const app = await show({ communities: [linux] }, () => ({
    main_topics: () => [],
    whole: () => ({ title: "Post a", main_topic: null, entries: [entry("a"), entry("b")] }),
    follows_post: () => false,
    search: ({ query }) => {
      asked.push(query);
      const hit = {
        community: linux.id,
        post: "a",
        message: "b",
        title: "Post a",
        reply: true,
        nickname: "mara",
        time,
      };
      return {
        posts: [{ ...hit, excerpt: ["Try ", "Debian", " first"] }],
        people: [{ account: "m", tag: author.tag, nickname: "mara" }],
        main_topics: [],
      };
    },
  }));
  window.dispatchEvent(new KeyboardEvent("keydown", { key: "k", ctrlKey: true }));
  await flushPromises();
  expect(app.findAll("[role=option]").map((o) => o.get("strong").text())).toContain("Linux");
  const input = app.get("dialog input");
  await input.setValue("d");
  await input.setValue("debian");
  await vi.waitFor(() => expect(asked).toEqual(["debian"]));
  await flushPromises();
  expect(app.findAll("[role=option]").map((o) => o.get(".kind").text())).toEqual(["Person", "Reply"]);
  expect(app.get("mark").text()).toBe("Debian");
  await input.trigger("keydown", { key: "ArrowDown" });
  await input.trigger("keydown", { key: "Enter" });
  await flushPromises();
  expect(app.find("dialog").exists()).toBe(false);
  expect(app.get(".message.found").text()).toContain("Text b");
});

test("saves a thread or one message as evidence", async () => {
  const saved: unknown[] = [];
  const shown: string[] = [];
  const app = await show({ communities: [linux] }, () => ({
    main_topics: () => [],
    posts: () => ({ cards: [card("a")], total: 1, hidden: 0 }),
    whole: () => ({ title: "Post a", main_topic: null, entries: [entry("a"), entry("b")] }),
    follows_post: () => false,
    save_evidence: ({ what }) => (saved.push(what), "/home/kevin/Downloads/TorBoard evidence/Post a"),
    show_folder: ({ folder }) => void shown.push(folder),
  }));
  await app.get("[aria-label=Linux]").trigger("click");
  await flushPromises();
  await app.get(".open").trigger("click");
  await flushPromises();
  const press = async (label: string, at = 0) => {
    await app
      .findAll("button")
      .filter((b) => b.text() === label)
      [at].trigger("click");
    await flushPromises();
  };
  await press("Save as evidence");
  expect(saved).toEqual([]);
  await press("Save");
  expect(app.get("dialog").text()).toContain("Downloads/TorBoard evidence/Post a");
  await press("Show the folder");
  expect(shown).toHaveLength(1);
  await app.get("dialog .x").trigger("click");
  await press("Evidence", 1);
  await press("Save");
  expect(saved).toEqual([
    { kind: "thread", community: linux.id, post: "a" },
    { kind: "message", community: linux.id, post: "a", message: "b" },
  ]);
});

test("asks whether to go on without its window", async () => {
  const answers: unknown[] = [];
  const app = await show({ closing: true }, () => ({ close: ({ stay }) => void answers.push(stay) }));
  const press = (label: string) =>
    app
      .findAll("dialog button")
      .find((b) => b.text() === label)!
      .trigger("click");
  await press("Keep running");
  await flushPromises();
  await press("Quit");
  await flushPromises();
  await app.get("dialog [aria-label=Close]").trigger("click");
  await flushPromises();
  expect(answers).toEqual([true, false, null]);
});

test("prints a thread, and nothing else", async () => {
  let printed = 0;
  const app = await show({ communities: [linux] }, () => ({
    posts: () => ({ cards: [card("a")], total: 1, hidden: 0 }),
    whole: () => ({ title: "Post a", main_topic: null, entries: [entry("a"), entry("b")] }),
    print: () => void printed++,
  }));
  const ctrlP = () => window.dispatchEvent(new KeyboardEvent("keydown", { key: "p", ctrlKey: true }));
  ctrlP();
  expect(printed).toBe(0);
  await app.get("nav [aria-label=Linux]").trigger("click");
  await flushPromises();
  await app.get(".open").trigger("click");
  await flushPromises();
  ctrlP();
  await app.get(".print").trigger("click");
  expect(printed).toBe(2);
  expect(document.title).toBe("Post a");
});

test("lists new posts as they arrive, and more when asked", async () => {
  let total = 1;
  const limits: number[] = [];
  const app = await show({ communities: [linux] }, () => ({
    posts: ({ query }) => {
      limits.push(query.limit);
      return { cards: [card("a")], total, hidden: 0 };
    },
  }));
  await app.get("nav [aria-label=Linux]").trigger("click");
  await flushPromises();
  expect(app.text()).not.toContain("Show more");
  total = 60;
  (app.vm as any).view.communities = [{ ...linux, records: 10 }];
  await flushPromises();
  await press("Show more");
  expect(limits).toEqual([50, 50, 100]);
});

const games: Community = { ...linux, id: "cd".repeat(32), name: "Games" };

test("explores the map, links communities and joins one", async () => {
  const far = "ef".repeat(32);
  const place = (id: string, name: string, known: "joined" | "found") => ({
    ...{ id, name, description: "", steps: 0, known, link: `torboard:${id}` },
  });
  const asked: unknown[] = [];
  const map = (more: boolean): CommunityMap => ({
    places: [place(linux.id, "Linux", "joined"), place(games.id, "Games", "joined"), place(far, "Chess", "found")],
    links: [[linux.id, far]],
    loops: [],
    more,
  });
  const app = await show({ communities: [linux, games] }, (view) => ({
    explore: ({ steps }) => (asked.push(steps), map(steps < 2)),
    link_communities: ({ from, to }) =>
      void (
        asked.push([from, to]),
        (view.writing = [
          { id: 1, community: from, draft: { kind: "link", to: "g", label: "Games" }, first: true, problem: null },
        ])
      ),
    join_community: ({ link }) => (asked.push(link), (view.communities = [linux, games, { ...linux, id: far }]), far),
  }));
  await app.get("[aria-label='Explore communities']").trigger("click");
  await flushPromises();
  expect(app.findAll(".spot")).toHaveLength(3);
  expect(app.findAll(".link-line")).toHaveLength(1);
  await press("Look further");
  expect(app.text()).toContain("Nothing further");
  await app.get("#target").setValue(games.id);
  await app.get(".details form").trigger("submit");
  await flushPromises();
  expect(app.get(".map [role=status]").text()).toContain("Adding the link to Games to Linux…");
  await app.findAll(".spot")[2]!.trigger("click");
  await press("Join");
  expect(asked.slice(0, 5)).toEqual([0, 1, 2, [linux.id, games.id], `torboard:${far}`]);
  expect(app.find(".map").exists()).toBe(false);
});

test("shows activity, and pauses a community", async () => {
  const activity: Activity = {
    copies: [{ id: linux.id, bytes: 1_250_000, shared_files: 0, syncing: { progress: [5, 20], last: null } }],
    contacts: [{ ip: "203.0.113.9", peer: "abcd1234" }],
    events: [{ time, kind: "written", community: linux.id, records: 1, sent: false }],
  };
  const app = await show({ communities: [linux] }, (view) => ({
    activity: () => activity,
    pause: ({ paused }) => void (view.communities = [{ ...linux, paused }]),
  }));
  await app.get(".net").trigger("click");
  await flushPromises();
  const text = () => app.get("main").text();
  expect(text()).toContain("Downloading 5 of 20 records 9 records, 1.3 MB");
  expect(text()).toContain("203.0.113.9");
  expect(text()).toContain("It goes out once members connect.");
  await press("Pause");
  expect(text()).toContain("Paused. Not downloading or sharing.");
  expect(app.get("main .button").text()).toBe("Resume");
});

test("changes the nickname and keeps to a VPN", async () => {
  const ways: Ways = { vpns: ["wg0"], only: null };
  const app = await show({}, (view) => ({
    ways: () => ({ ...ways }),
    rename: ({ nickname }) => void (view.me = { ...view.me!, nickname }),
    keep_to: ({ vpn }) => void ((ways.only = vpn), (view.vpn_off = true)),
  }));
  await app.get("[aria-label=Settings]").trigger("click");
  await flushPromises();
  await app.get("#rename").setValue("kev");
  await app.get(".settings form").trigger("submit");
  await flushPromises();
  expect(app.get("aside footer").text()).toContain("kev");
  await app.findAll(".choice")[1]!.trigger("click");
  await flushPromises();
  expect(app.findAll(".choice")[1]!.attributes("aria-pressed")).toBe("true");
  expect(app.get("aside [role=status]").text()).toBe("Offline: your VPN is off");
});

test("offers an update and installs it only when told to", async () => {
  const installed: string[] = [];
  const asked: boolean[] = [];
  const app = await show({}, () => ({
    look_for_update: (args) => (asked.push(args.asked), { version: "0.2.0", notes: "Printing" }),
    install_update: ({ version }) => void installed.push(version),
  }));
  expect(asked).toEqual([false]);
  await app.get("aside footer .go").trigger("click");
  await flushPromises();
  expect(app.get(".settings").text()).toContain("Printing");
  expect(installed).toEqual([]);
  await app.get(".settings .go").trigger("click");
  await flushPromises();
  expect(installed).toEqual(["0.2.0"]);
});

test("offers an update that another member told of", async () => {
  let asked = 0;
  let current: View | undefined;
  const app = await show({}, (view) => {
    current = view;
    return {
      updates: () => ({ version: "0.1.0", possible: true, automatic: true, vpn_only: true }),
      look_for_update: () => (asked++, current!.update && { version: current!.update, notes: "" }),
    };
  });
  expect(asked).toBe(1);
  expect(app.find("aside footer .go").exists()).toBe(false);
  current!.update = "0.2.0";
  await vi.waitFor(() => expect(app.find("aside footer .go").exists()).toBe(true), 5000);
  expect(asked).toBe(2);
  await app.get("aside footer .go").trigger("click");
  await flushPromises();
  expect(app.get(".settings").text()).toContain("asks only other members");
  expect(
    app
      .findAll(".settings h2")
      .map((h) => h.text())
      .filter((h) => h === "Updates"),
  ).toHaveLength(1);
  expect(app.get(".settings h2").text()).toBe("Updates");
  expect(app.get(".settings .go").text()).toBe("Install and restart");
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
  expect(app.get(".page header strong").text()).toBe("Linux");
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

test("copies the links to all communities for another computer", async () => {
  const copied: string[] = [];
  const clipboard = { writeText: async (text: string) => void copied.push(text) };
  Object.defineProperty(navigator, "clipboard", { value: clipboard, configurable: true });
  let links = "";
  const app = await show({}, () => ({ starts_with_computer: () => false, invite_myself: () => links }));
  await app.get("[aria-label=Settings]").trigger("click");
  await press("Copy my community links");
  expect(app.get("[role=alert]").text()).toContain("not in a community yet");
  links = "torboard:a\ntorboard:b";
  await press("Copy my community links");
  expect(copied).toEqual([links]);
  expect(app.find("[role=alert]").exists()).toBe(false);
});

test("moves the data to another folder after asking", async () => {
  const moved: unknown[] = [];
  const pick = vi.fn<() => object | null>().mockReturnValueOnce(null);
  pick.mockReturnValue({
    picked: "/home/kim/Dropbox",
    folder: "/home/kim/Dropbox/TorBoard",
    filled: false,
    synced: "Dropbox",
  });
  const app = await show({}, () => ({
    starts_with_computer: () => false,
    pick_data_folder: pick,
    change_data_folder: (what) => void moved.push(what),
  }));
  await app.get("[aria-label=Settings]").trigger("click");
  await press("Change folder");
  expect(app.text()).toContain("Change folder");
  await press("Change folder");
  expect(app.text()).toContain("/home/kim/Dropbox/TorBoard");
  expect(app.get("[role=note]").text()).toContain("copied to the internet by Dropbox");
  expect(moved).toEqual([]);
  await press("Move and restart");
  expect(moved).toEqual([{ picked: "/home/kim/Dropbox", filled: false }]);
  expect(app.text()).toContain("Starting again");
});

test("explains a slow start in a chosen folder", async () => {
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  const app = await show({ state: "starting", folder: "/Users/kim/Documents/TorBoard", usual_folder: false, me: null });
  expect(app.text()).not.toContain("Your computer may be asking");
  vi.advanceTimersByTime(4000);
  vi.useRealTimers();
  await flushPromises();
  expect(app.text()).toContain("Your computer may be asking");
  expect(app.text()).toContain("/Users/kim/Documents/TorBoard");
  expect(app.text()).toContain("Choose another folder");
});

test("says when the data folder is gone, and can use another", async () => {
  const moved: unknown[] = [];
  const problem = "Your data is in /media/usb/TorBoard, and that folder is not there now.";
  const app = await show(
    { state: "failed", problem, folder: "/media/usb/TorBoard", usual_folder: false, me: null },
    () => ({
      pick_data_folder: ({ usual }) => usual && { picked: null, folder: "/data", filled: false, synced: null },
      change_data_folder: (what) => void moved.push(what),
    }),
  );
  expect(app.text()).toContain(problem);
  expect(app.text()).toContain("Choose another folder");
  await press("Use the usual folder");
  expect(app.text()).toContain("without your account");
  await press("Use it");
  expect(moved).toEqual([{ picked: null, filled: false }]);
});
