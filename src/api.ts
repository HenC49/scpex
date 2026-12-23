import { invoke } from "@tauri-apps/api/core";
import type { Connection, Listing, TransferRequest } from "./types";

export const api = {
  listConnections: () => invoke<Connection[]>("list_connections"),
  // `saved` carries the id the backend assigned to a new connection.
  saveConnection: (conn: Connection) =>
    invoke<{ saved: Connection; connections: Connection[] }>("save_connection", { conn }),
  deleteConnection: (id: string) => invoke<Connection[]>("delete_connection", { id }),

  localHome: () => invoke<string>("local_home"),
  listLocal: (path: string) => invoke<Listing>("list_local", { path }),
  listRemote: (conn: Connection, path: string) => invoke<Listing>("list_remote", { conn, path }),

  startTransfer: (req: TransferRequest) => invoke<string>("start_transfer", { req }),
  cancelTransfer: (id: string) => invoke<void>("cancel_transfer", { id }),
};
