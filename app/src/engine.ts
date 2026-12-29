// What the Rust side answers. See src-tauri/src/engine.rs.

import { invoke } from "@tauri-apps/api/core";

export type Status =
  | { state: "starting" }
  | { state: "running"; connected: number; account: string | null; folder: string }
  | { state: "failed"; problem: string };

export interface Community {
  id: string;
  name: string;
  description: string;
  topics: number;
  replies: number;
}

export const getStatus = () => invoke<Status>("status");
export const getCommunities = () => invoke<Community[]>("communities");
