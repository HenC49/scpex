import { useEffect, useState, type FormEvent } from "react";
import type { Connection } from "../types";
import { errorMessage } from "../usePane";
import { Icon } from "./Icon";

interface Props {
  connections: Connection[];
  onSave: (conn: Connection) => Promise<void>;
  onDelete: (id: string) => Promise<void>;
  onClose: () => void;
}

const BLANK: Connection = { id: "", name: "", host: "", port: 22, user: "" };

export function ConnectionDialog({ connections, onSave, onDelete, onClose }: Props) {
  const [form, setForm] = useState<Connection>(BLANK);
  // Kept as text so the field can be emptied while typing.
  const [port, setPort] = useState("22");
  const [error, setError] = useState<string | null>(null);
  const [confirmDelete, setConfirmDelete] = useState<string | null>(null);

  useEffect(() => {
    const onKey = (e: globalThis.KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  const edit = (conn: Connection) => {
    setForm(conn);
    setPort(String(conn.port));
    setError(null);
  };

  const reset = () => {
    setForm(BLANK);
    setPort("22");
    setError(null);
  };

  const set = <K extends keyof Connection>(key: K, value: Connection[K]) => {
    setForm((f) => ({ ...f, [key]: value }));
    setError(null);
  };

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    const portNumber = Number(port);
    if (!form.name.trim() || !form.host.trim() || !form.user.trim()) {
      setError("名称、主机和用户名不能为空");
      return;
    }
    if (!Number.isInteger(portNumber) || portNumber < 1 || portNumber > 65535) {
      setError("端口需在 1–65535 之间");
      return;
    }
    try {
      await onSave({
        ...form,
        name: form.name.trim(),
        host: form.host.trim(),
        user: form.user.trim(),
        port: portNumber,
      });
      reset();
    } catch (err) {
      setError(errorMessage(err));
    }
  };

  const remove = async (id: string) => {
    try {
      await onDelete(id);
      if (form.id === id) reset();
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setConfirmDelete(null);
    }
  };

  return (
    <div className="modal-backdrop" onMouseDown={onClose}>
      <div className="modal" onMouseDown={(e) => e.stopPropagation()}>
        <header>
          <h2>管理 SSH 连接</h2>
          <button className="btn icon" title="关闭" onClick={onClose}>
            <Icon name="x" />
          </button>
        </header>
        <div className="modal-body">
          <ul className="conn-list">
            {connections.length === 0 && <li className="muted">还没有连接，在右侧添加</li>}
            {connections.map((c) => (
              <li key={c.id} className={form.id === c.id ? "active" : ""} onClick={() => edit(c)}>
                <div>
                  <strong>{c.name}</strong>
                  <span className="sub">
                    {c.user}@{c.host}:{c.port}
                  </span>
                </div>
                {confirmDelete === c.id ? (
                  <button
                    className="btn danger"
                    onClick={(e) => {
                      e.stopPropagation();
                      void remove(c.id);
                    }}
                  >
                    确认删除
                  </button>
                ) : (
                  <button
                    className="btn icon"
                    title="删除"
                    onClick={(e) => {
                      e.stopPropagation();
                      setConfirmDelete(c.id);
                    }}
                  >
                    <Icon name="trash" />
                  </button>
                )}
              </li>
            ))}
          </ul>
          <form className="form" onSubmit={(e) => void submit(e)}>
            <h3>{form.id ? "编辑连接" : "新建连接"}</h3>
            <label>
              名称
              <input
                type="text"
                value={form.name}
                onChange={(e) => set("name", e.target.value)}
                placeholder="例如：生产服务器"
                autoFocus
              />
            </label>
            <div className="row2">
              <label>
                主机
                <input
                  type="text"
                  value={form.host}
                  spellCheck={false}
                  onChange={(e) => set("host", e.target.value)}
                  placeholder="IP、域名或 ~/.ssh/config 别名"
                />
              </label>
              <label>
                端口
                <input type="number" value={port} min={1} max={65535} onChange={(e) => setPort(e.target.value)} />
              </label>
            </div>
            <label>
              用户名
              <input type="text" value={form.user} spellCheck={false} onChange={(e) => set("user", e.target.value)} placeholder="root" />
            </label>
            {error && <p className="form-error">{error}</p>}
            <div className="form-actions">
              {form.id && (
                <button type="button" className="btn" onClick={reset}>
                  取消编辑
                </button>
              )}
              <button type="submit" className="btn primary">
                {form.id ? "保存修改" : "添加连接"}
              </button>
            </div>
          </form>
        </div>
        <p className="hint">
          认证完全交给系统 ssh：自动沿用 ~/.ssh/config、ssh-agent 和 known_hosts，这里不需要（也不会）保存任何密钥。需要密码或验证码登录的主机不在支持范围内。
        </p>
      </div>
    </div>
  );
}
