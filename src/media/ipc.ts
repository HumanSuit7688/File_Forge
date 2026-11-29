import { invoke } from "@tauri-apps/api/core";
import type { EngineSource, Problem, SelectionUpdate } from "../types";

export type Container =
  | "mp4"
  | "mkv"
  | "mov"
  | "avi"
  | "webm"
  | "mp3"
  | "wav"
  | "flac"
  | "ogg"
  | "aac";
export type Codec = "h264" | "hevc" | "vp9" | "mpeg4";
export type Mode = "video" | "audio" | "remux";
export type MediaAction =
  | {
      kind: "video";
      container: Container;
      codec: Codec;
      height: number | null;
      fps: number | null;
      videoKbps: number;
      audioKbps: number;
    }
  | { kind: "audio"; container: Container; audioKbps: number }
  | { kind: "remux"; container: Container };
export interface MediaRequest {
  input: number;
  action: MediaAction;
  audioTrack: number | null;
  startMs: number;
  endMs: number | null;
  useSavedDirectory: boolean;
}
export interface EngineStatus {
  version: string | null;
  license: string | null;
  path: string | null;
  source: EngineSource | null;
  capabilities: {
    video: { container: Container; codec: Codec; audio: boolean }[];
    audio: Container[];
    remux: Container[];
  };
  problem: Problem | null;
}
export interface MediaMetadata {
  video: {
    index: number;
    codec: string;
    width: number;
    height: number;
    fps: number | null;
  } | null;
  audio: {
    index: number;
    codec: string;
    language: string | null;
    channels: number | null;
    durationMs: number | null;
  }[];
  remux: { container: Container; audioTracks: number[] }[];
  durationMs: number | null;
}

export const mediaIpc = {
  pick: () => invoke<SelectionUpdate | null>("pick_media"),
  engine: () => invoke<EngineStatus>("media_engine"),
  pickEngine: () => invoke<EngineStatus | null>("pick_media_engine"),
  resetEngine: () => invoke<EngineStatus>("reset_media_engine"),
  website: () => invoke<void>("open_media_engine_site"),
  metadata: (id: number) => invoke<MediaMetadata>("media_metadata", { id }),
  submit: (request: MediaRequest) =>
    invoke<number>("submit_media", { request }),
};
