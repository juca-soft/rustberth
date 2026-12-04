import { Undo2 } from "lucide-react";
import { useState } from "react";
import { Link, useNavigate } from "react-router";
import type { Deployment, DeploymentRow } from "../lib/api";
import { api } from "../lib/api";
import { ago, dateTime, deployTitle, duration, inProgress, shortSha, statusLabel, triggerLabel } from "../lib/format";
import { Button, Card, cx, StatusDot } from "./ui";

/** Tabela de deploys. Com `activeId`, mostra qual está no ar e oferece rollback. */
export function DeploymentList({
  rows,
  activeId,
  showProject,
  onChange,
}: {
  rows: (Deployment | DeploymentRow)[];
  activeId?: string | null;
  showProject?: boolean;
  onChange?: () => void;
}) {
  const nav = useNavigate();
  const [busy, setBusy] = useState<string | null>(null);

  if (rows.length === 0) return <Card className="px-6 py-10 text-center text-sm text-fg2">Nenhum deploy ainda</Card>;

  return (
    <Card className="overflow-hidden">
      <ul className="divide-y divide-line">
        {rows.map((d) => {
          const row = d as DeploymentRow;
          const active = (activeId ?? row.project_active_id) === d.id;
          const canRollback = !active && (d.status === "ready" || d.status === "superseded") && !!d.release_path;
          return (
            <li key={d.id} className="grid grid-cols-[minmax(0,1fr)_9rem_8rem_auto] items-center gap-4 px-5 py-3.5 text-[13px] hover:bg-raised/40 max-md:grid-cols-[minmax(0,1fr)_auto]">
              <Link to={`/deployments/${d.id}`} className="min-w-0">
                <span className="flex items-center gap-2">
                  {showProject && <span className="shrink-0 font-medium">{row.project_name}</span>}
                  <span className={cx("truncate", showProject ? "text-fg2" : "font-medium text-fg")}>{deployTitle(d)}</span>
                </span>
                <span className="mt-1 flex items-center gap-3 text-xs text-fg3">
                  {d.commit_sha && <span className="font-mono">{shortSha(d.commit_sha)}</span>}
                  <span>{triggerLabel[d.trigger]}</span>
                  {active && <span className="text-fg">Em produção</span>}
                </span>
              </Link>
              <span className="flex items-center gap-2 max-md:hidden">
                <StatusDot status={d.status} />
                <span className={d.status === "failed" ? "text-err" : "text-fg2"}>{statusLabel[d.status]}</span>
              </span>
              <span className="text-fg3 max-md:hidden" title={dateTime(d.created_at)}>
                {ago(d.created_at)}
                <span className="ml-2 font-mono text-[11px]">{inProgress(d.status) || d.finished_at ? duration(d.started_at ?? d.created_at, d.finished_at) : ""}</span>
              </span>
              <span className="flex justify-end">
                {canRollback ? (
                  <Button
                    size="sm"
                    variant="ghost"
                    disabled={!!busy}
                    icon={<Undo2 size={14} strokeWidth={1.5} />}
                    onClick={async () => {
                      setBusy(d.id);
                      try {
                        const r = await api.rollback(d.id);
                        onChange?.();
                        nav(`/deployments/${r.id}`);
                      } finally {
                        setBusy(null);
                      }
                    }}
                  >
                    {busy === d.id ? "Voltando" : "Voltar para este"}
                  </Button>
                ) : (
                  <span className="w-8 md:hidden">
                    <StatusDot status={d.status} />
                  </span>
                )}
              </span>
            </li>
          );
        })}
      </ul>
    </Card>
  );
}
