import { ArrowUpRight, Undo2, X } from "lucide-react";
import { useState } from "react";
import { Link, useNavigate } from "react-router";
import type { Deployment, DeploymentRow, Environment } from "../lib/api";
import { api } from "../lib/api";
import { ago, canCancel, canPromote, canRollback, dateTime, deployTitle, duration, inProgress, isLive, shortSha, statusLabel, triggerLabel } from "../lib/format";
import { RollbackEffect } from "../pages/Deployments";
import { Card, ConfirmButton, cx, StatusDot, Tag } from "./ui";

const FILTERS: ["" | Environment, string][] = [
  ["", "Todos"],
  ["production", "Produção"],
  ["preview", "Preview"],
];

/** Histórico de deploys, com as ações que cabem em cada um. */
export function DeploymentList({ rows, showProject, onChange }: { rows: (Deployment | DeploymentRow)[]; showProject?: boolean; onChange?: () => void }) {
  const nav = useNavigate();
  const [env, setEnv] = useState<"" | Environment>("");
  const shown = rows.filter((d) => !env || d.environment === env);
  const go = async (next: Promise<Deployment>) => nav(`/deployments/${(await next).id}`);

  return (
    <div className="space-y-3">
      {rows.some((d) => d.environment === "preview") && (
        <div role="group" aria-label="Ambiente" className="inline-flex rounded-md border border-line bg-surface p-0.5 text-[13px]">
          {FILTERS.map(([k, label]) => (
            <button key={k} aria-pressed={env === k} onClick={() => setEnv(k)} className={cx("h-8 rounded px-3", env === k ? "bg-raised text-fg" : "text-fg2 hover:text-fg")}>
              {label}
            </button>
          ))}
        </div>
      )}
      <Card className="overflow-hidden">
        {shown.length === 0 && <p className="px-6 py-10 text-center text-sm text-fg2">Nenhum deploy {rows.length ? "neste ambiente" : "ainda"}</p>}
        <ul className="divide-y divide-line">
          {shown.map((d) => (
            <li key={d.id} className="flex flex-wrap items-center gap-x-6 gap-y-3 px-5 py-3.5 text-[13px] hover:bg-raised/40 max-sm:px-4">
              <Link to={`/deployments/${d.id}`} className="min-w-0 flex-1 basis-64">
                <span className="flex items-center gap-2">
                  {showProject && <span className="shrink-0 font-medium">{(d as DeploymentRow).project_name}</span>}
                  <span className={cx("truncate", showProject ? "text-fg2" : "font-medium text-fg")}>{deployTitle(d)}</span>
                </span>
                <span className="mt-1 flex min-w-0 items-center gap-3 text-xs text-fg3">
                  {d.branch && <span className="truncate font-mono">{d.branch}</span>}
                  {d.commit_sha && <span className="shrink-0 font-mono">{shortSha(d.commit_sha)}</span>}
                  <span className="shrink-0">{triggerLabel[d.trigger]}</span>
                  {d.environment === "preview" && <Tag>Preview</Tag>}
                </span>
              </Link>
              <span className="flex w-40 items-center gap-2 max-sm:w-auto">
                <StatusDot status={d.status} />
                <span className={d.status === "failed" ? "text-err" : isLive(d) ? "text-fg" : "text-fg2"}>{statusLabel[d.status]}</span>
              </span>
              <span className="w-28 text-fg3" title={dateTime(d.created_at)}>
                {ago(d.created_at)}
                <span className="ml-2 font-mono text-[11px]">{inProgress(d.status) || d.finished_at ? duration(d.started_at ?? d.created_at, d.finished_at) : ""}</span>
              </span>
              <span className="flex w-36 justify-end max-md:w-auto max-sm:empty:hidden">
                {canCancel(d) ? (
                  <ConfirmButton
                    size="sm"
                    variant="ghost"
                    icon={<X size={14} strokeWidth={1.5} />}
                    title="Cancelar este deploy?"
                    confirm="Cancelar deploy"
                    effect="O build para agora e é descartado. A versão que está no ar não muda."
                    onConfirm={async () => {
                      await api.cancel(d.id);
                      onChange?.();
                    }}
                  >
                    Cancelar
                  </ConfirmButton>
                ) : canRollback(d) ? (
                  <ConfirmButton
                    size="sm"
                    variant="ghost"
                    icon={<Undo2 size={14} strokeWidth={1.5} />}
                    title="Voltar para esta versão?"
                    confirm="Voltar para esta"
                    effect={<RollbackEffect title={deployTitle(d)} />}
                    onConfirm={() => go(api.rollback(d.id))}
                  >
                    Voltar para esta
                  </ConfirmButton>
                ) : isLive(d) && canPromote(d) ? (
                  <ConfirmButton
                    size="sm"
                    variant="ghost"
                    icon={<ArrowUpRight size={14} strokeWidth={1.5} />}
                    title="Promover para produção?"
                    confirm="Promover"
                    effect="Este commit passa por um build novo, com as variáveis de produção, e substitui o que está no ar. Se o build falhar, a versão atual continua."
                    onConfirm={() => go(api.promote(d.id))}
                  >
                    Promover
                  </ConfirmButton>
                ) : null}
              </span>
            </li>
          ))}
        </ul>
      </Card>
    </div>
  );
}
