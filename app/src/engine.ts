// What the Rust side offers. See src-tauri/src/engine.rs.

import { invoke } from "@tauri-apps/api/core";

export interface Community {
  id: string;
  name: string;
  description: string;
  topics: number;
  replies: number;
  /** Grows with every change to what there is to read. */
  records: number;
  /** Neither fetching nor sharing, because the reader said so. */
  paused: boolean;
  /** Grows when another computer turns out to hold something written here. */
  receipts: number;
  /** Accounts that the reader does not want to see here. */
  hidden: number;
  allowance: Allowance | null;
}

/** The daily limit that others put on a new account. */
export interface Allowance {
  per_day: number;
  left: number;
  /** When the next post would be passed on. */
  next: string;
  ends: string;
}

export interface MainTopic {
  name: string;
  description: string;
  posts: number;
}

export interface Author {
  account: string;
  nickname: string;
  tag: string;
  /** Two different histories are signed with this account's key. */
  split: boolean;
}

export interface Card {
  id: string;
  author: Author;
  main_topic: string | null;
  title: string;
  excerpt: string;
  time: string;
  latest: string;
  replies: number;
  withdrawn: boolean;
}

export type Sort = "latest_reply" | "newest";

export interface Query {
  main_topic: string | null;
  sort: Sort;
  limit: number;
  show_hidden: boolean;
}

export interface Posts {
  cards: Card[];
  total: number;
  hidden: number;
}

export interface Entry {
  id: string;
  author: Author;
  time: string;
  text: string;
  /** What it said before its author edited it. */
  original: string | null;
  withdrawn: boolean;
  /** Why the reader does not want to see it. */
  hidden: string | null;
  /** What it answers, if not the post itself. Empty if that is hidden or missing. */
  quote: { nickname: string; text: string } | null;
  /** How many other computers are known to hold it. Only for the reader's own. */
  received: number | null;
}

export interface Whole {
  title: string;
  main_topic: string | null;
  /** The post, then its replies by time. */
  entries: Entry[];
}

/** What this computer knows about an account. */
export interface Person {
  account: string;
  tag: string;
  /** Every nickname it used and when it last did, the latest first. */
  names: [name: string, last: string][];
  about: [text: string, time: string] | null;
  split: boolean;
  hidden: string | null;
  /** The reader blocked it, whatever block lists say. */
  blocked: boolean;
  /** Block lists never hide it. */
  always_shown: boolean;
  /** The latest first. */
  written: {
    community: string;
    post: string;
    title: string;
    reply: boolean;
    time: string;
    excerpt: string;
    withdrawn: boolean;
  }[];
  total: number;
}

export interface Found {
  posts: {
    community: string;
    /** The post, or the one this reply is under. */
    post: string;
    message: string;
    title: string;
    reply: boolean;
    nickname: string;
    time: string;
    excerpt: [before: string, found: string, after: string];
  }[];
  people: { account: string; tag: string; nickname: string }[];
  main_topics: { community: string; name: string }[];
}

/** A block list that a member published. */
export interface List {
  community: string;
  publisher: string;
  tag: string;
  nickname: string;
  title: string;
  time: string;
  entries: { account: string; tag: string; nickname: string; reason: string }[];
  followed: boolean;
}

/** Whom the owner hides, and the block lists on this computer. */
export interface Blocks {
  accounts: { account: string; tag: string; nickname: string; communities: string[] }[];
  lists: List[];
}

export interface Me {
  account: string;
  nickname: string;
  tag: string;
  backed_up: boolean;
  in_file: boolean;
}

export interface View {
  state: "starting" | "signing_up" | "running" | "failed";
  problem: string | null;
  folder: string;
  usual_folder: boolean;
  /** Whether the owner can change it in the app. */
  can_move: boolean;
  /** The folder the owner chose is gone, perhaps with the drive it is on. */
  folder_missing: boolean;
  /** The VPN that TorBoard keeps to is off. */
  vpn_off: boolean;
  /** The tutorial was finished or skipped. */
  toured: boolean;
  me: Me | null;
  connected: number;
  communities: Community[];
  founding: { name: string; problem: string | null } | null;
  writing: Writing[];
  /** What the owner follows and has not read, the newest first. */
  news: News[];
  /** Whether the operating system shows them too. */
  notifications: boolean;
  /** Whether TorBoard goes on without its window, if the owner chose. */
  stay: boolean | null;
  /** The window waits for that choice before it closes. */
  closing: boolean;
}

/** A post with something new in it. */
export interface News {
  community: string;
  post: string;
  title: string;
  main_topic: string | null;
  /** How many replies are new. With none, the post itself is. */
  replies: number;
  /** Of the newest one. */
  author: Author;
  excerpt: string;
  time: string;
}

/** Something being written, which takes some computing first. */
export type Draft =
  | { kind: "main_topic"; name: string; description: string }
  | { kind: "post"; main_topic: string | null; title: string; text: string }
  /** `to` is the reply being answered, or the post itself. */
  | { kind: "reply"; post: string; to: string; text: string }
  /** `to` is the post itself or one of its replies. */
  | { kind: "edit"; post: string; to: string; text: string }
  | { kind: "take_back"; post: string; to: string }
  | { kind: "profile"; text: string }
  /** Replaces the owner's earlier list in this community. */
  | { kind: "blocklist"; title: string; entries: { account: string; reason: string; example: null }[] }
  | { kind: "link"; to: string; label: string };

/** Something being signed. The computer has to solve a puzzle first. */
export interface Writing {
  id: number;
  community: string;
  draft: Draft;
  /** The first one in a community takes minutes. */
  first: boolean;
  problem: string | null;
}

export interface MapPlace {
  id: string;
  name: string;
  description: string;
  /** Links away from a joined community. */
  steps: number;
  known: "joined" | "found" | "unreachable";
  /** For joining it. */
  link: string;
}

export interface CommunityMap {
  places: MapPlace[];
  links: [from: string, to: string][];
  loops: string[][];
  more: boolean;
}

export type Event = { time: string } & (
  | { kind: "synced" | "arrived"; community: string; records: number }
  | { kind: "written"; community: string; records: number; sent: boolean }
  | { kind: "connected" }
  | { kind: "sharing"; community: string }
);

export interface Activity {
  copies: {
    id: string;
    bytes: number;
    shared_files: number;
    syncing: { progress: [done: number, wanted: number] | null; last: string | null };
  }[];
  contacts: { ip: string | null; peer: string }[];
  events: Event[];
}

/** What a refused call throws. */
export interface Problem {
  /** Saving the words in a file would work instead. */
  no_store: boolean;
  message: string;
}

export const asProblem = (error: unknown): Problem =>
  typeof error === "object" && error !== null && "message" in error
    ? { no_store: false, ...(error as object), message: String(error.message) }
    : { no_store: false, message: String(error) };

export const getView = () => invoke<View>("view");
export const createAccount = (nickname: string, inFile: boolean) => invoke("create_account", { nickname, inFile });
export const restoreAccount = (nickname: string, words: string, inFile: boolean) =>
  invoke("restore_account", { nickname, words, inFile });
export const getWords = async () => (await invoke<string>("words")).split(" ");
export const confirmBackup = () => invoke("confirm_backup");
export const goOnline = () => invoke("go_online");
export const createCommunity = (name: string, description: string) => invoke("create_community", { name, description });
export const cancelCommunity = () => invoke("cancel_community");
export const joinCommunity = (link: string) => invoke<string>("join_community", { link });
export const getInvite = (community: string) => invoke<string>("invite", { community });
export const getMainTopics = (community: string) => invoke<MainTopic[]>("main_topics", { community });
export const getPosts = (community: string, query: Query) => invoke<Posts>("posts", { community, query });
export const getWhole = (community: string, post: string) => invoke<Whole>("whole", { community, post });
export const getPerson = (account: string, limit: number) => invoke<Person>("person", { account, limit });
export const followsPost = (community: string, post: string) => invoke<boolean>("follows_post", { community, post });
export const followPost = (post: string, follow: boolean) => invoke("follow_post", { post, follow });
export const followsMainTopic = (community: string, name: string) =>
  invoke<boolean>("follows_main_topic", { community, name });
export const followMainTopic = (community: string, name: string, follow: boolean) =>
  invoke("follow_main_topic", { community, name, follow });
/** Without a post, everything. */
export const markRead = (post: string | null) => invoke("mark_read", { post });
export const notify = (on: boolean) => invoke("notify", { on });
export const search = (query: string, limit: number) => invoke<Found>("search", { query, limit });
export type What =
  | { kind: "thread"; community: string; post: string }
  | { kind: "message"; community: string; post: string; message: string }
  | { kind: "account"; account: string };
/** Gives the path of the new folder. */
export const saveEvidence = (what: What) => invoke<string>("save_evidence", { what });
export const showFolder = (folder: string) => invoke("show_folder", { folder });
/** A folder the owner could keep the data in. */
export interface Choice {
  /** What they picked. Empty for the usual folder. */
  picked: string | null;
  /** The folder itself, or one inside it if it holds other things. */
  folder: string;
  /** It already holds TorBoard's data. */
  filled: boolean;
  /** The service that seems to copy it to the internet. */
  synced: string | null;
}
/** Asks for a folder, or looks at the usual one. Gives nothing if the owner picked none. */
export const pickDataFolder = (usual: boolean) => invoke<Choice | null>("pick_data_folder", { usual });
/** The app then starts again. */
export const changeDataFolder = ({ picked, filled }: Choice) => invoke("change_data_folder", { picked, filled });
/** Without an answer, the window stays open. */
export const close = (stay: boolean | null) => invoke("close", { stay });
export const stay = (on: boolean) => invoke("stay", { on });
export const startsWithComputer = () => invoke<boolean>("starts_with_computer");
export const startWithComputer = (on: boolean) => invoke("start_with_computer", { on });
export const getBlocks = () => invoke<Blocks>("blocks");
/** Hides an account from the owner only, in every community. */
export const block = (account: string, blocked: boolean) => invoke("block", { account, blocked });
/** Keeps block lists from hiding an account. */
export const alwaysShow = (account: string, always: boolean) => invoke("always_show", { account, always });
export const followList = (community: string, publisher: string, follow: boolean) =>
  invoke("follow_list", { community, publisher, follow });
/** Shown wherever the owner has posted before. */
export const introduce = (text: string) => invoke("introduce", { text });
/** With 0 steps, only what this computer knows already. */
export const explore = (steps: number) => invoke<CommunityMap>("explore", { steps });
export const linkCommunities = (from: string, to: string) => invoke("link_communities", { from, to });
export const dismissWriting = (id: number) => invoke("dismiss_writing", { id });
export const getActivity = () => invoke<Activity>("activity");
export const pause = (community: string, paused: boolean) => invoke("pause", { community, paused });

/** How TorBoard connects, and how it could. */
export interface Ways {
  /** Whether this operating system can keep TorBoard to a VPN. */
  supported: boolean;
  /** VPNs that are on, and the chosen one. */
  vpns: string[];
  only: string | null;
}

export const rename = (nickname: string) => invoke("rename", { nickname });
export const getWays = () => invoke<Ways>("ways");
export const keepTo = (vpn: string | null) => invoke("keep_to", { vpn });

export interface Updates {
  version: string;
  /** Whether this copy can check an update's signature. */
  possible: boolean;
  automatic: boolean;
  vpn_only: boolean;
}

export interface Release {
  version: string;
  notes: string;
}

export const getUpdates = () => invoke<Updates>("updates");
export const lookForUpdatesAutomatically = (on: boolean) => invoke("look_for_updates_automatically", { on });
/** `asked` is false when nobody pressed anything. */
export const lookForUpdate = (asked: boolean) => invoke<Release | null>("look_for_update", { asked });
export const installUpdate = (version: string) => invoke("install_update", { version });

/** Opens the print window of the operating system. */
export const print = () => invoke("print");

export const finishTour = () => invoke("finish_tour");

/** Goes on in the background, also after a restart. */
export const write = (community: string, draft: Draft) => invoke("write", { community, draft });
export const tryWritingAgain = (id: number) => invoke("try_writing_again", { id });
