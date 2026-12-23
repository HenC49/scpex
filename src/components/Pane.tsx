import { useEffect, useState, type KeyboardEvent, type MouseEvent, type ReactNode } from "react";
import { formatSize, formatTime } from "../format";
import { parentPath } from "../path";
import type { Entry } from "../types";
import type { Pane } from "../usePane";
import { Icon, type IconName } from "./Icon";

export interface PaneAction {
  label: string;
  icon: IconName;
  hint: string;
  disabled: boolean;
  onClick: () => void;
}

interface PaneProps {
  title: string;
  subtitle?: ReactNode;
  /** Where the home button goes; `null` when the pane is not connected. */
  home: string | null;
  pane: Pane;
  action: PaneAction;
  /** Double-click or Enter on a row. */
  onActivateEntry: (entry: Entry) => void;
  placeholder: ReactNode;
}

const KIND_ICON: Record<string, IconName> = { dir: "folder", file: "file", symlink: "link" };
const TRANSFERABLE = new Set(["dir", "file", "symlink"]);

const toggle = (set: Set<string>, name: string) => {
  const next = new Set(set);
  if (!next.delete(name)) next.add(name);
  return next;
};

export function Pane({ title, subtitle, home, pane, action, onActivateEntry, placeholder }: PaneProps) {
  const { entries, selection, loading, error } = pane.state;
  const connected = home !== null;
  const [address, setAddress] = useState(pane.state.path);
  const [anchor, setAnchor] = useState<number | null>(null);
  useEffect(() => setAddress(pane.state.path), [pane.state.path]);

  const selectable = entries.filter((e) => TRANSFERABLE.has(e.kind)).map((e) => e.name);
  const allSelected = selectable.length > 0 && selectable.length === selection.size;
  const selectedBytes = entries.reduce(
    (sum, e) => sum + (selection.has(e.name) ? (e.size ?? 0) : 0),
    0,
  );

  const clickRow = (e: MouseEvent, index: number, name: string) => {
    if (e.shiftKey && anchor !== null) {
      const [from, to] = [Math.min(anchor, index), Math.max(anchor, index)];
      pane.setSelection(() => new Set(entries.slice(from, to + 1).map((x) => x.name)));
    } else if (e.metaKey || e.ctrlKey) {
      pane.setSelection((prev) => toggle(prev, name));
    } else {
      pane.setSelection(() => new Set([name]));
    }
    setAnchor(index);
  };

  const onKeyDown = (e: KeyboardEvent) => {
    if (!connected) return;
    if (e.key === "Backspace") {
      e.preventDefault();
      if (pane.state.path !== "/") pane.load(parentPath(pane.state.path));
    } else if (e.key === "Enter" && selection.size === 1) {
      const entry = entries.find((x) => x.name === [...selection][0]);
      if (entry && TRANSFERABLE.has(entry.kind)) onActivateEntry(entry);
    } else if (e.key.toLowerCase() === "a" && (e.metaKey || e.ctrlKey)) {
      e.preventDefault();
      pane.setSelection(() => new Set(allSelected ? [] : selectable));
    }
  };

  return (
    <section className="pane">
      <div className="pane-toolbar">
        <div className="pane-title">
          {title}
          {subtitle && <span className="sub">{subtitle}</span>}
        </div>
        <button
          className="btn icon"
          title="上级目录 (⌫)"
          disabled={!connected || loading || pane.state.path === "/"}
          onClick={() => pane.load(parentPath(pane.state.path))}
        >
          <Icon name="up" />
        </button>
        <button
          className="btn icon"
          title="主目录"
          disabled={!connected || loading}
          onClick={() => pane.load(home ?? ".")}
        >
          <Icon name="home" />
        </button>
        <button
          className="btn icon"
          title="刷新"
          disabled={!connected || loading}
          onClick={() => void pane.reload()}
        >
          {loading ? <span className="spinner" /> : <Icon name="refresh" />}
        </button>
      </div>
      <div className="address">
        <input
          className="addr"
          type="text"
          spellCheck={false}
          value={address}
          disabled={!connected}
          placeholder={connected ? "输入路径后回车跳转" : "未连接"}
          onChange={(e) => setAddress(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter" && address.trim()) pane.load(address.trim());
          }}
        />
      </div>
      {error && (
        <div className="error">
          <span>{error}</span>
          <button className="btn icon" title="关闭" onClick={pane.dismissError}>
            <Icon name="x" />
          </button>
        </div>
      )}
      {!connected ? (
        <div className="empty">{placeholder}</div>
      ) : entries.length === 0 ? (
        <div className="empty">{loading ? "加载中…" : "空目录"}</div>
      ) : (
        <div className="filelist" tabIndex={0} onKeyDown={onKeyDown}>
          <table className="files">
            <colgroup>
              <col className="col-chk" />
              <col />
              <col className="col-size" />
              <col className="col-time" />
            </colgroup>
            <thead>
              <tr>
                <th className="chk">
                  <input
                    type="checkbox"
                    checked={allSelected}
                    onChange={() => pane.setSelection(() => new Set(allSelected ? [] : selectable))}
                  />
                </th>
                <th>名称</th>
                <th className="num">大小</th>
                <th>修改时间</th>
              </tr>
            </thead>
            <tbody>
              {entries.map((entry, index) => {
                const selected = selection.has(entry.name);
                return (
                  <tr
                    key={entry.name}
                    className={selected ? "selected" : ""}
                    onClick={(e) => clickRow(e, index, entry.name)}
                    onDoubleClick={() => {
                      if (TRANSFERABLE.has(entry.kind)) onActivateEntry(entry);
                    }}
                  >
                    <td className="chk">
                      <input
                        type="checkbox"
                        checked={selected}
                        onClick={(e) => e.stopPropagation()}
                        onDoubleClick={(e) => e.stopPropagation()}
                        onChange={() => {
                          setAnchor(index);
                          pane.setSelection((prev) => toggle(prev, entry.name));
                        }}
                      />
                    </td>
                    <td>
                      <span className="name">
                        <Icon
                          name={KIND_ICON[entry.kind] ?? "file"}
                          className={entry.kind === "dir" ? "icon-dir" : "icon-file"}
                        />
                        {entry.name}
                      </span>
                    </td>
                    <td className="num">{formatSize(entry.size)}</td>
                    <td className="time">{formatTime(entry.mtime)}</td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      )}
      <div className="pane-footer">
        <span className="sel-info">
          {selection.size > 0
            ? `已选 ${selection.size} 项${selectedBytes > 0 ? ` · ${formatSize(selectedBytes)}` : ""}`
            : `${entries.length} 项`}
        </span>
        <button className="btn primary" title={action.hint} disabled={action.disabled} onClick={action.onClick}>
          <Icon name={action.icon} />
          {action.label}
        </button>
      </div>
    </section>
  );
}
