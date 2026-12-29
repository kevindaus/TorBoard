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
}

export interface MainTopic {
  name: string;
  description: string;
  posts: number;
}

export interface Author {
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
}

export interface Whole {
  title: string;
  main_topic: string | null;
  /** The post, then its replies by time. */
  entries: Entry[];
}

export interface Me {
  nickname: string;
  tag: string;
  backed_up: boolean;
  in_file: boolean;
}

export interface View {
  state: "starting" | "signing_up" | "running" | "failed";
  problem: string | null;
  folder: string;
  me: Me | null;
  connected: number;
  communities: Community[];
  founding: { name: string; problem: string | null } | null;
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
