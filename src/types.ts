export interface Connection {
  id: string;
  name: string;
  host: string;
  port: number;
  user: string;
}

export type EntryKind = "dir" | "file" | "symlink" | "other";

export interface Entry {
  name: string;
  kind: EntryKind;
  /** Bytes for regular files, `null` otherwise. */
  size: number | null;
  /** Modification time, seconds since the Unix epoch. */
  mtime: number | null;
}

export interface Listing {
  path: string;
  entries: Entry[];
}

export type Direction = "upload" | "download";

export interface TransferRequest {
  id: string;
  connection: Connection;
  /** Absolute source paths. */
  items: string[];
  direction: Direction;
  /** Existing directory on the other side; items are copied into it. */
  targetDir: string;
}

export interface TransferProgress {
  id: string;
  index: number;
  total: number;
  name: string;
  percent: number;
  speed: string;
  eta: string;
}

export interface TransferDone {
  id: string;
  direction: Direction;
  ok: boolean;
  error: string | null;
}

export type JobStatus = "running" | "done" | "error" | "cancelled";

export interface TransferJob {
  id: string;
  direction: Direction;
  /** Human-readable summary shown as a tooltip. */
  label: string;
  index: number;
  total: number;
  name: string;
  percent: number;
  speed: string;
  eta: string;
  status: JobStatus;
  error?: string;
}
