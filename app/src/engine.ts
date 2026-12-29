// What the Rust side offers. See src-tauri/src/engine.rs.

import { invoke } from "@tauri-apps/api/core";

export interface Community {
  id: string;
  name: string;
  description: string;
  topics: number;
  replies: number;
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
