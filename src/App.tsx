import { useCallback, useEffect, useRef, useState } from "react";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { api } from "./api";
import { ConfirmDialog } from "./components/ConfirmDialog";
import { ConnectionDialog } from "./components/ConnectionDialog";
import { Icon } from "./components/Icon";
import { Pane as FilePane } from "./components/Pane";
import { TransferPanel } from "./components/TransferPanel";
import { joinPath } from "./path";
import type { Connection, Direction, Entry, TransferDone, TransferJob, TransferProgress } from "./types";
import { errorMessage, usePane } from "./usePane";

const LAST_CONNECTION = "scpex.lastConnection";
const SWAPPED = "scpex.swapped";

type Toast = { text: string; kind: "info" | "error" };

export default function App() {
  const [connections, setConnections] = useState<Connection[]>([]);
  const [selectedId, setSelectedId] = useState(() => localStorage.getItem(LAST_CONNECTION) ?? "");
  const [active, setActive] = useState<Connection | null>(null);
  // Mirrors `active` for the remote pane's loader, which must not change identity when it changes.
  const activeRef = useRef<Connection | null>(null);
  const [home, setHome] = useState("");
  const [swapped, setSwapped] = useState(() => localStorage.getItem(SWAPPED) === "1");
  const [jobs, setJobs] = useState<TransferJob[]>([]);
  const [dialogOpen, setDialogOpen] = useState(false);
  const [toast, setToast] = useState<Toast | null>(null);
  const [confirm, setConfirm] = useState<{ text: string; run: () => void } | null>(null);

  const localPane = usePane((path) => api.listLocal(path));
  const remotePane = usePane((path) =>
    activeRef.current ? api.listRemote(activeRef.current, path) : Promise.reject(new Error("未连接远程主机")),
  );
  const {
    load: loadLocal,
    reload: reloadLocal,
  } = localPane;
  const {
    load: loadRemote,
    reload: reloadRemote,
    reset: resetRemote,
  } = remotePane;

  useEffect(() => {
    api.listConnections().then(
      (next) => {
        setConnections(next);
        // Nothing selected, or the selected one no longer exists: pick the first.
        setSelectedId((current) => (next.some((c) => c.id === current) ? current : (next[0]?.id ?? "")));
      },
      (e) => setToast({ text: errorMessage(e), kind: "error" }),
    );
    api.localHome().then(
      (dir) => {
        setHome(dir);
        void loadLocal(dir);
      },
      (e) => setToast({ text: `无法获取主目录：${errorMessage(e)}`, kind: "error" }),
    );
  }, [loadLocal]);

  useEffect(() => {
    if (!toast) return;
    const timer = setTimeout(() => setToast(null), toast.kind === "error" ? 10000 : 3000);
    return () => clearTimeout(timer);
  }, [toast]);

  useEffect(() => {
    let disposed = false;
    const unlisteners: UnlistenFn[] = [];
    const keep = (unlisten: UnlistenFn) => (disposed ? unlisten() : unlisteners.push(unlisten));

    void listen<TransferProgress>("transfer:progress", (e) => {
      const p = e.payload;
      setJobs((js) =>
        js.map((j) =>
          j.id === p.id
            ? { ...j, index: p.index, total: p.total, name: p.name, percent: p.percent, speed: p.speed, eta: p.eta }
            : j,
        ),
      );
    }).then(keep);

    void listen<TransferDone>("transfer:done", (e) => {
      const d = e.payload;
      setJobs((js) =>
        js.map((j) =>
          j.id === d.id
            ? {
                ...j,
                status: d.ok ? "done" : "error",
                percent: d.ok ? 100 : j.percent,
                speed: "",
                eta: "",
                error: d.error ?? undefined,
              }
            : j,
        ),
      );
      if (d.ok) {
        void (d.direction === "upload" ? reloadRemote() : reloadLocal());
        setToast({ text: "传输完成", kind: "info" });
      } else {
        setToast({ text: d.error ?? "传输失败", kind: "error" });
      }
    }).then(keep);

    return () => {
      disposed = true;
      unlisteners.forEach((unlisten) => unlisten());
    };
  }, [reloadLocal, reloadRemote]);

  const connect = useCallback(
    async (conn: Connection) => {
      activeRef.current = conn;
      setActive(conn);
      setSelectedId(conn.id);
      localStorage.setItem(LAST_CONNECTION, conn.id);
      await loadRemote(".");
    },
    [loadRemote],
  );

  const disconnect = useCallback(() => {
    activeRef.current = null;
    setActive(null);
    resetRemote();
  }, [resetRemote]);

  const saveConnection = useCallback(
    async (draft: Connection) => {
      const { saved, connections } = await api.saveConnection(draft);
      setConnections(connections);
      setSelectedId(saved.id);
      const current = activeRef.current;
      if (current?.id === saved.id) {
        activeRef.current = saved;
        setActive(saved);
        const targetChanged =
          current.host !== saved.host || current.port !== saved.port || current.user !== saved.user;
        if (targetChanged) void reloadRemote();
      }
    },
    [reloadRemote],
  );

  const deleteConnection = useCallback(
    async (id: string) => {
      const next = await api.deleteConnection(id);
      setConnections(next);
      if (activeRef.current?.id === id) disconnect();
      setSelectedId((current) => (current === id ? (next[0]?.id ?? "") : current));
    },
    [disconnect],
  );

  const startTransfer = useCallback(
    async (direction: Direction, names: string[]) => {
      const conn = activeRef.current;
      if (!conn) {
        setToast({ text: "请先连接远程主机", kind: "error" });
        return;
      }
      const source = direction === "upload" ? localPane : remotePane;
      const target = direction === "upload" ? remotePane : localPane;
      if (names.length === 0 || !source.state.path || !target.state.path) return;

      const items = names.map((name) => joinPath(source.state.path, name));
      const remotePath = direction === "upload" ? target.state.path : source.state.path;
      const label =
        direction === "upload"
          ? `${items.length} 项 → ${conn.user}@${conn.host}:${remotePath}`
          : `${items.length} 项 ← ${conn.user}@${conn.host}:${remotePath}`;

      const run = async () => {
        const id = crypto.randomUUID();
        setJobs((js) => [
          {
            id,
            direction,
            label,
            index: 0,
            total: items.length,
            name: names[0],
            percent: 0,
            speed: "",
            eta: "",
            status: "running",
          },
          ...js,
        ]);
        source.clearSelection();
        try {
          await api.startTransfer({ id, connection: conn, items, direction, targetDir: target.state.path });
        } catch (e) {
          setJobs((js) => js.map((j) => (j.id === id ? { ...j, status: "error", error: errorMessage(e) } : j)));
        }
      };

      const conflicts = names.filter((name) => target.state.entries.some((e) => e.name === name));
      if (conflicts.length > 0) {
        setConfirm({
          text: `目标位置已存在同名项，将被覆盖：\n${conflicts.map((name) => `· ${name}`).join("\n")}\n\n继续传输 ${items.length} 项？`,
          run,
        });
      } else {
        await run();
      }
    },
    [localPane, remotePane],
  );

  const cancelJob = useCallback(async (id: string) => {
    try {
      await api.cancelTransfer(id);
      setJobs((js) => js.map((j) => (j.id === id && j.status === "running" ? { ...j, status: "cancelled" } : j)));
    } catch (e) {
      setToast({ text: errorMessage(e), kind: "error" });
    }
  }, []);

  const activateLocal = useCallback(
    (entry: Entry) => {
      if (entry.kind === "dir") void loadLocal(joinPath(localPane.state.path, entry.name));
      else void startTransfer("upload", [entry.name]);
    },
    [loadLocal, localPane.state.path, startTransfer],
  );

  const activateRemote = useCallback(
    (entry: Entry) => {
      if (entry.kind === "dir") void loadRemote(joinPath(remotePane.state.path, entry.name));
      else void startTransfer("download", [entry.name]);
    },
    [loadRemote, remotePane.state.path, startTransfer],
  );

  const toggleSwapped = () =>
    setSwapped((current) => {
      localStorage.setItem(SWAPPED, current ? "0" : "1");
      return !current;
    });

  const selected = connections.find((c) => c.id === selectedId);
  const connecting = active !== null && remotePane.state.loading && remotePane.state.entries.length === 0;

  const localElement = (
    <FilePane
      title="本地"
      home={home || null}
      pane={localPane}
      placeholder="无法读取主目录"
      action={{
        label: "上传到远程",
        icon: "upload",
        hint: active ? `上传到 ${remotePane.state.path}` : "请先连接远程主机",
        disabled: !active || localPane.state.selection.size === 0,
        onClick: () => void startTransfer("upload", [...localPane.state.selection]),
      }}
      onActivateEntry={activateLocal}
    />
  );

  const remoteElement = (
    <FilePane
      title="远程"
      subtitle={
        active && (
          <>
            <span className={`dot ${remotePane.state.error ? "bad" : "ok"}`} />
            {active.name} · {active.user}@{active.host}:{active.port}
          </>
        )
      }
      home={active ? "." : null}
      pane={remotePane}
      placeholder={
        <>
          尚未连接远程主机。
          <br />
          在上方选择连接并点击「连接」，或点击「管理连接」添加。
        </>
      }
      action={{
        label: "下载到本地",
        icon: "download",
        hint: active ? `下载到 ${localPane.state.path}` : "请先连接远程主机",
        disabled: !active || remotePane.state.selection.size === 0,
        onClick: () => void startTransfer("download", [...remotePane.state.selection]),
      }}
      onActivateEntry={activateRemote}
    />
  );

  return (
    <div className="app">
      <header className="topbar">
        <div className="brand">
          <span className="logo">
            <Icon name="swap" />
          </span>
          scpex
        </div>
        <div className="conn-controls">
          <select
            value={selected ? selectedId : ""}
            onChange={(e) => setSelectedId(e.target.value)}
            disabled={connections.length === 0}
            title={connections.length === 0 ? "还没有连接" : undefined}
          >
            {connections.length === 0 && <option value="">还没有连接</option>}
            {connections.map((c) => (
              <option key={c.id} value={c.id}>
                {c.name}（{c.user}@{c.host}:{c.port}）
              </option>
            ))}
          </select>
          <button
            className="btn primary"
            disabled={!selected || connecting}
            title={selected ? `连接 ${selected.user}@${selected.host}` : "请先选择或添加连接"}
            onClick={() => selected && void connect(selected)}
          >
            {connecting ? <span className="spinner" /> : null}
            连接
          </button>
          <button className="btn" disabled={!active} onClick={disconnect}>
            断开
          </button>
          <button className="btn" onClick={() => setDialogOpen(true)}>
            <Icon name="edit" />
            管理连接
          </button>
        </div>
        <button className="btn" title="互换左右两侧" onClick={toggleSwapped}>
          <Icon name="swap" />
          互换左右
        </button>
      </header>

      <main className="panes">
        {swapped ? remoteElement : localElement}
        {swapped ? localElement : remoteElement}
      </main>

      <TransferPanel
        jobs={jobs}
        onCancel={(id) => void cancelJob(id)}
        onClearFinished={() => setJobs((js) => js.filter((j) => j.status === "running"))}
      />

      {dialogOpen && (
        <ConnectionDialog
          connections={connections}
          onSave={saveConnection}
          onDelete={deleteConnection}
          onClose={() => setDialogOpen(false)}
        />
      )}
      {confirm && (
        <ConfirmDialog
          title="覆盖确认"
          message={confirm.text}
          okLabel="覆盖并传输"
          onOk={() => {
            const { run } = confirm;
            setConfirm(null);
            void run();
          }}
          onCancel={() => setConfirm(null)}
        />
      )}
      {toast && (
        <div className={`toast ${toast.kind}`} role="status">
          <span>{toast.text}</span>
          <button className="toast-close" title="关闭" onClick={() => setToast(null)}>
            <Icon name="x" />
          </button>
        </div>
      )}
    </div>
  );
}
