import { ExternalLink, FolderOpen, GitBranch, Undo2 } from "lucide-react";
import { useState } from "react";
import { Link, useNavigate, useParams } from "react-router";
import { DeploymentList } from "../components/DeploymentList";
import { DeploySteps } from "../components/DeploySteps";
import { LogView } from "../components/LogView";
import { Button, Card, ErrorNote, Skeleton, StatusLabel } from "../components/ui";
import { api } from "../lib/api";
import { ago, dateTime, deployTitle, duration, inProgress, repoLabel, shortSha, triggerLabel } from "../lib/format";
import { useApi } from "../lib/hooks";

export function Deployments() {
  const { data, error, reload } = useApi(() => api.deployments(100), [], 4000);
  return (
    <div className="space-y-6">
      <div>
        <h1 className="text-2xl font-semibold tracking-[-0.02em]">Deploys</h1>
        <p className="mt-1 text-sm text-fg2">Todos os projetos deste servidor, do mais recente ao mais antigo</p>
      </div>
      {error && <ErrorNote>{error}</ErrorNote>}
      {data ? <DeploymentList rows={data} showProject onChange={reload} /> : <Skeleton className="h-64" />}
    </div>
  );
}

export function DeploymentPage() {
  const { id = "" } = useParams();
  const nav = useNavigate();
  const dep = useApi(() => api.deployment(id), [id], 2000);
  const d = dep.data;
  const project = useApi(() => (d ? api.project(d.project_id) : Promise.resolve(null)), [d?.project_id, d?.status]);
  const [busy, setBusy] = useState(false);

  if (dep.error && !d) return <ErrorNote>{dep.error}</ErrorNote>;
  if (!d) return <Skeleton className="h-64" />;
  const p = project.data;
  const isActive = p?.active_deployment_id === d.id;
  const live = inProgress(d.status);

  return (
    <div className="space-y-6">
      <div className="flex flex-wrap items-start justify-between gap-4">
        <div className="min-w-0">
          {p && (
            <Link to={`/projects/${p.slug}`} className="text-[13px] text-fg2 hover:text-fg">
              {p.name}
            </Link>
          )}
          <h1 className="mt-1 truncate text-2xl font-semibold tracking-[-0.02em]">{deployTitle(d)}</h1>
          <p className="mt-2 flex flex-wrap items-center gap-x-4 gap-y-1 text-[13px] text-fg2">
            <StatusLabel status={d.status} />
            {isActive && <span className="text-fg">Em produção</span>}
            <span title={dateTime(d.created_at)}>{ago(d.created_at)}</span>
            <span className="font-mono text-xs text-fg3">{duration(d.started_at ?? d.created_at, d.finished_at)}</span>
          </p>
        </div>
        <div className="flex gap-2">
          {p?.hostname && d.status === "ready" && (
            <a href={`https://${p.hostname}`} target="_blank" rel="noreferrer">
              <Button icon={<ExternalLink size={16} strokeWidth={1.5} />}>Visitar</Button>
            </a>
          )}
          {!isActive && (d.status === "ready" || d.status === "superseded") && d.release_path && p && (
            <Button
              disabled={busy}
              icon={<Undo2 size={16} strokeWidth={1.5} />}
              onClick={async () => {
                setBusy(true);
                try {
                  const r = await api.rollback(d.id);
                  nav(`/deployments/${r.id}`);
                } finally {
                  setBusy(false);
                }
              }}
            >
              {busy ? "Voltando" : "Voltar para este"}
            </Button>
          )}
          {p && !live && (
            <Button
              variant="primary"
              onClick={async () => {
                const r = await api.deploy(p.id, d.commit_sha ?? undefined);
                nav(`/deployments/${r.id}`);
              }}
            >
              Refazer deploy
            </Button>
          )}
        </div>
      </div>

      <DeploySteps dep={d} />

      <Card className="grid grid-cols-4 gap-6 px-6 py-5 text-[13px] max-md:grid-cols-2">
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
        <Meta label="Commit">
          <span className="font-mono">{shortSha(d.commit_sha) || "Sem commit"}</span>
          {d.commit_author && <span className="ml-2 text-fg2">{d.commit_author}</span>}
        </Meta>
        <Meta label="Gatilho">{triggerLabel[d.trigger]}</Meta>
        <Meta label="Imagem">{d.image_tag ? <span className="font-mono break-all">{d.image_tag}</span> : <span className="text-fg3">Não se aplica</span>}</Meta>
      </Card>

      {d.error && <ErrorNote>{d.error}</ErrorNote>}

      <div className="space-y-3">
        <h2 className="text-sm font-medium">Log do build</h2>
        <LogView key={d.id} path={`/deployments/${d.id}/logs`} height="h-[560px]" onEnd={dep.reload} />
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
