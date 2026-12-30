import { ArrowUpRight, ExternalLink, FolderOpen, GitBranch, RotateCcw, Search, Undo2, X } from "lucide-react";
import { useState } from "react";
import { Link, useNavigate, useParams } from "react-router";
import { DeploymentList } from "../components/DeploymentList";
import { DeploySteps } from "../components/DeploySteps";
import { LogView } from "../components/LogView";
import { Button, Card, ConfirmButton, ErrorNote, PageTitle, Skeleton, StatusLabel } from "../components/ui";
import { api } from "../lib/api";
import { ago, canCancel, canPromote, canRollback, dateTime, deployTitle, duration, inProgress, isLive, repoLabel, shortSha, triggerLabel } from "../lib/format";
import { useAction, useApi } from "../lib/hooks";

export function Deployments() {
  const { data, error, reload } = useApi(() => api.deployments(100), [], 4000);
  return (
    <div className="space-y-6">
      <PageTitle title="Deploys">Todos os projetos deste servidor, do mais recente ao mais antigo</PageTitle>
      {error && <ErrorNote>{error}</ErrorNote>}
      {data ? <DeploymentList rows={data} showProject onChange={reload} /> : !error && <Skeleton className="h-64" />}
    </div>
  );
}

export function DeploymentPage() {
  const { id = "" } = useParams();
  const nav = useNavigate();
  const dep = useApi(() => api.deployment(id), [id], 2000);
  const d = dep.data?.id === id ? dep.data : null;
  const project = useApi(() => (d ? api.project(d.project_id) : Promise.resolve(null)), [d?.project_id, d?.status]);
  const previews = useApi(() => (d?.preview_id ? api.previews(d.project_id) : Promise.resolve([])), [d?.preview_id, d?.status]);
  const { busy, error, run } = useAction();
  const [filter, setFilter] = useState("");

  if (dep.error && !d) return <ErrorNote>{dep.error}</ErrorNote>;
  if (!d) return <Skeleton className="h-64" />;
  const p = project.data;
  const preview = previews.data?.find((v) => v.id === d.preview_id);
  const host = d.preview_id ? preview?.hostname : p?.hostname;
  const go = async (next: Promise<{ id: string }>) => nav(`/deployments/${(await next).id}`);

  return (
    <div className="space-y-6">
      <div className="flex flex-wrap items-start justify-between gap-4">
        <div className="min-w-0">
          {p && (
            <Link to={`/projects/${p.slug}`} className="text-[13px] text-fg2 hover:text-fg">
              {p.name}
            </Link>
          )}
          <h1 className="mt-1 text-2xl font-semibold tracking-[-0.02em] break-words">{deployTitle(d)}</h1>
          <p className="mt-2 flex flex-wrap items-center gap-x-4 gap-y-1 text-[13px] text-fg2">
            <StatusLabel status={d.status} />
            <span className="text-fg">{d.environment === "preview" ? "Preview" : "Produção"}</span>
            <span title={dateTime(d.created_at)}>{ago(d.created_at)}</span>
            <span className="font-mono text-xs text-fg3">{duration(d.started_at ?? d.created_at, d.finished_at)}</span>
          </p>
        </div>
        <div className="flex flex-wrap gap-2">
          {host && isLive(d) && (
            <a href={`https://${host}`} target="_blank" rel="noreferrer">
              <Button icon={<ExternalLink size={16} strokeWidth={1.5} />}>Visitar</Button>
            </a>
          )}
          {canCancel(d) && (
            <ConfirmButton
              icon={<X size={16} strokeWidth={1.5} />}
              title="Cancelar este deploy?"
              confirm="Cancelar deploy"
              effect="O build para agora e é descartado. A versão que está no ar não muda."
              onConfirm={async () => {
                await api.cancel(d.id);
                await dep.reload();
              }}
            >
              Cancelar
            </ConfirmButton>
          )}
          {canRollback(d) && (
            <ConfirmButton
              icon={<Undo2 size={16} strokeWidth={1.5} />}
              title="Voltar para esta versão?"
              confirm="Voltar para esta"
              effect={<RollbackEffect title={deployTitle(d)} />}
              onConfirm={() => go(api.rollback(d.id))}
            >
              Voltar para esta
            </ConfirmButton>
          )}
          {canPromote(d) && (
            <ConfirmButton
              icon={<ArrowUpRight size={16} strokeWidth={1.5} />}
              title="Promover para produção?"
              confirm="Promover"
              effect={`Este commit passa por um build novo, com as variáveis de produção, e substitui o que está no ar em ${p?.hostname ?? p?.name ?? "produção"}. Se o build falhar, a versão atual continua.`}
              onConfirm={() => go(api.promote(d.id))}
            >
              Promover
            </ConfirmButton>
          )}
          {!inProgress(d.status) && (
            <Button variant="primary" disabled={!!busy} icon={<RotateCcw size={16} strokeWidth={1.5} />} onClick={() => run("redeploy", () => go(api.redeploy(d.id)))}>
              {busy ? "Enviando" : "Refazer"}
            </Button>
          )}
        </div>
      </div>

      {error && <ErrorNote>{error}</ErrorNote>}

      <DeploySteps dep={d} />

      <Card className="grid grid-cols-4 gap-6 px-6 py-5 text-[13px] max-md:grid-cols-2 max-sm:px-4">
        <Meta label="Origem">
          {p?.source_type === "local" ? (
            <span className="flex items-center gap-2 font-mono break-all">
              <FolderOpen size={14} strokeWidth={1.5} className="shrink-0 text-fg3" />
              {p.local_path}
            </span>
          ) : (
            <span className="flex min-w-0 items-center gap-2">
              <GitBranch size={14} strokeWidth={1.5} className="shrink-0 text-fg3" />
              <span className="truncate">{repoLabel(p?.repo_url)}</span>
            </span>
          )}
        </Meta>
        {p?.source_type !== "local" && (
          <Meta label="Branch">
            <span className="font-mono break-all">{d.branch ?? p?.branch}</span>
          </Meta>
        )}
        <Meta label="Commit">
          <span className="font-mono">{shortSha(d.commit_sha) || "Sem commit"}</span>
          {d.commit_author && <span className="ml-2 text-fg2">{d.commit_author}</span>}
        </Meta>
        <Meta label="Gatilho">{triggerLabel[d.trigger]}</Meta>
      </Card>

      {d.error && <ErrorNote>{d.error}</ErrorNote>}

      <div className="space-y-3">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <h2 className="text-sm font-medium">Log do build</h2>
          <SearchBox value={filter} onChange={setFilter} />
        </div>
        <LogView key={d.id} path={`/deployments/${d.id}/logs`} height="h-[560px] max-h-[75vh]" filter={filter} onEnd={dep.reload} />
      </div>
    </div>
  );
}

function Meta({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <div className="min-w-0">
      <p className="mb-1.5 text-fg3">{label}</p>
      <div className="min-w-0">{children}</div>
    </div>
  );
}

export function RollbackEffect({ title }: { title: string }) {
  return <>A produção passa a servir "{title}", sem build novo. As variáveis usadas são as de agora. A versão atual fica guardada para você voltar a ela.</>;
}

export function SearchBox({ value, onChange }: { value: string; onChange: (v: string) => void }) {
  return (
    <label className="flex h-9 w-64 items-center gap-2 rounded-md border border-line bg-surface px-3 text-fg3 focus-within:border-line-strong max-sm:w-full">
      <Search size={16} strokeWidth={1.5} />
      <input value={value} onChange={(e) => onChange(e.target.value)} placeholder="Buscar no log" className="min-w-0 flex-1 bg-transparent text-sm text-fg outline-none placeholder:text-fg3" />
    </label>
  );
}
