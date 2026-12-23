import type { JobStatus, TransferJob } from "../types";
import { Icon } from "./Icon";

interface Props {
  jobs: TransferJob[];
  onCancel: (id: string) => void;
  onClearFinished: () => void;
}

const STATUS_TEXT: Record<JobStatus, string> = {
  running: "传输中",
  done: "已完成",
  error: "失败",
  cancelled: "已取消",
};

export function TransferPanel({ jobs, onCancel, onClearFinished }: Props) {
  const finished = jobs.filter((j) => j.status !== "running").length;
  return (
    <section className="transfers">
      <div className="transfers-head">
        <h2>
          传输队列{jobs.length > 0 && <span className="sub"> {jobs.length}</span>}
        </h2>
        {finished > 0 && (
          <button className="btn" onClick={onClearFinished}>
            清除已结束
          </button>
        )}
      </div>
      {jobs.length === 0 && <p className="muted transfers-empty">暂无传输任务</p>}
      {jobs.map((job) => (
        <div key={job.id} className={`job ${job.status}`} title={job.label}>
          <Icon name={job.direction === "upload" ? "upload" : "download"} />
          <div className="job-main">
            <div className="job-title">
              <strong>{job.name}</strong>
              {job.total > 1 && <span className="meta">第 {job.index + 1} / {job.total} 项</span>}
              {job.error && <span className="job-error">{job.error}</span>}
            </div>
            <div className="bar">
              <i style={{ width: `${job.percent}%` }} />
            </div>
          </div>
          <span className="job-stats">
            {job.status === "running"
              ? [`${job.percent}%`, job.speed, job.eta && job.eta !== "--:--" ? `剩余 ${job.eta}` : ""]
                  .filter(Boolean)
                  .join(" · ")
              : STATUS_TEXT[job.status]}
          </span>
          {job.status === "running" && (
            <button className="btn icon" title="取消" onClick={() => onCancel(job.id)}>
              <Icon name="x" />
            </button>
          )}
        </div>
      ))}
    </section>
  );
}
