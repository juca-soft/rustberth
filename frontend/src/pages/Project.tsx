import { ExternalLink, FolderOpen, GitBranch, Play, RefreshCw, RotateCcw, Square } from "lucide-react";
import { Link, Outlet, useNavigate, useOutletContext, useParams } from "react-router";
import { FrameworkMark } from "../components/FrameworkMark";
import { Berth, Button, Card, ConfirmButton, ErrorNote, Skeleton, StatusDot, StatusLabel, Tabs } from "../components/ui";
import { api, type Deployment, type Preview, type Project, type RuntimeStatus, type UsageMap } from "../lib/api";
import { ago, dateTime, deployTitle, duration, inProgress, repoLabel, shortSha, usageText } from "../lib/format";
import { useAction, useApi } from "../lib/hooks";
import { driverLabel } from "../lib/presets";

export interface ProjectCtx {
  project: Project;
  deployments: Deployment[];
  previews: Preview[];
  usage: UsageMap;
  runtime: RuntimeStatus | null;
  reload: () => void;
}

export const useProject = () => useOutletContext<ProjectCtx>();

export function ProjectLayout() {
  const { id = "" } = useParams();
  const nav = useNavigate();
  const project = useApi(() => api.project(id), [id], 4000);
  const deps = useApi(() => api.projectDeployments(id), [id], 3000);
  const runtime = useApi(() => api.status(id), [id], 5000);
  const previews = useApi(() => api.previews(id), [id], 5000);
  const usage = useApi(api.usage, [], 10000);
  const { busy: acting, error, run } = useAction();

  if (project.error && !project.data) return <ErrorNote>{project.error}</ErrorNote>;
  if (!project.data) return <Skeleton className="h-40" />;
  const p = project.data;
  const reload = () => {
    project.reload();
    deps.reload();
    runtime.reload();
    previews.reload();
  };

  const act = (name: string, fn: () => Promise<unknown>) => () =>
    run(name, async () => {
      await fn();
      reload();
    });

  const tabs = [
    { to: "", label: "Visão geral", end: true },
    { to: "deployments", label: "Deploys" },
    ...(p.source_type === "local" ? [] : [{ to: "previews", label: "Previews" }]),
    { to: "domains", label: "Domínios" },
    { to: "logs", label: "Logs" },
    { to: "settings", label: "Configurações" },
  ];

  return (
    <div className="space-y-6">
      <div className="flex flex-wrap items-start justify-between gap-4">
        <div className="flex min-w-0 items-center gap-4">
          <FrameworkMark id={p.framework} size={40} />
          <div className="min-w-0">
            <h1 className="truncate text-2xl font-semibold tracking-[-0.02em]">{p.name}</h1>
            <p className="mt-0.5 flex items-center gap-2 text-[13px] text-fg2">
              {driverLabel[p.driver]}
              <Berth port={p.internal_port} />
            </p>
          </div>
        </div>
        <div className="flex flex-wrap gap-2">
          {p.hostname && (
            <a href={`https://${p.hostname}`} target="_blank" rel="noreferrer">
              <Button icon={<ExternalLink size={16} strokeWidth={1.5} />}>Visitar</Button>
            </a>
          )}
          {p.desired_state === "running" ? (
            <>
              <Button disabled={!!acting} icon={<RefreshCw size={16} strokeWidth={1.5} />} onClick={act("restart", () => api.restart(p.id))}>
                {acting === "restart" ? "Reiniciando" : "Reiniciar"}
              </Button>
              <ConfirmButton
                disabled={!!acting}
                icon={<Square size={14} strokeWidth={1.75} />}
                title={`Parar ${p.name}?`}
                confirm="Parar"
                effect="A produção sai do ar e os domínios passam a responder que o projeto está parado. Um deploy em andamento é cancelado. Previews continuam. Para voltar, use Iniciar."
                onConfirm={async () => {
                  await api.stop(p.id);
                  reload();
                }}
              >
                Parar
              </ConfirmButton>
            </>
          ) : (
            p.active_deployment_id && (
              <Button disabled={!!acting} icon={<Play size={16} strokeWidth={1.5} />} onClick={act("start", () => api.start(p.id))}>
                {acting === "start" ? "Iniciando" : "Iniciar"}
              </Button>
            )
          )}
          <Button
            variant="primary"
            disabled={!!acting}
            icon={<RotateCcw size={16} strokeWidth={1.5} />}
            onClick={() => run("deploy", async () => nav(`/deployments/${(await api.deploy(p.id)).id}`))}
          >
            {acting === "deploy" ? "Enviando" : "Deploy"}
          </Button>
        </div>
      </div>

      {error && <ErrorNote>{error}</ErrorNote>}

      <Tabs items={tabs} />

      <Outlet context={{ project: p, deployments: deps.data ?? [], previews: previews.data ?? [], usage: usage.data ?? {}, runtime: runtime.data, reload } satisfies ProjectCtx} />
    </div>
  );
}

// ---------------------------------------------------------------- visão geral

export function ProjectOverview() {
  const { project: p, deployments, previews, usage, runtime } = useProject();
  const active = deployments.find((d) => d.id === p.active_deployment_id);
  const production = deployments.filter((d) => d.environment === "production");
  const latest = production[0];
  const building = latest && inProgress(latest.status) ? latest : null;

  return (
    <div className="grid grid-cols-1 gap-6 xl:grid-cols-[1fr_380px]">
      <Card>
        <div className="flex items-center justify-between border-b border-line px-6 py-4">
          <h2 className="font-medium">Deploy de produção</h2>
          {active && (
            <Link to={`/deployments/${active.id}`} className="text-[13px] text-fg2 hover:text-fg">
              Ver build
            </Link>
          )}
        </div>
        {active ? (
          <dl className="grid grid-cols-2 gap-x-8 gap-y-6 px-6 py-6 max-sm:grid-cols-1">
            <Item label="Status">
              <StatusLabel status={active.status === "superseded" ? "ready" : active.status} />
            </Item>
            <Item label="Processo">
              <RuntimeLine runtime={runtime} />
            </Item>
            <Item label="Domínio">
              {p.hostname ? (
                <a href={`https://${p.hostname}`} target="_blank" rel="noreferrer" className="text-accent hover:underline">
                  {p.hostname}
                </a>
              ) : (
                <Link to="domains" className="text-accent hover:underline">
                  Adicionar
                </Link>
              )}
            </Item>
            <Item label="Endereço interno">
              <span className="font-mono text-[13px]">127.0.0.1:{p.internal_port}</span>
            </Item>
            <Item label="Uso agora">
              {usage[p.slug] ? <span className="font-mono text-[13px] tabular-nums">{usageText(usage[p.slug])}</span> : <span className="text-fg3">Sem processo próprio</span>}
            </Item>
            <Item label="Commit">
              <span className="flex min-w-0 items-center gap-2">
                {active.commit_sha && <span className="font-mono text-[13px] text-fg2">{shortSha(active.commit_sha)}</span>}
                <span className="truncate">{deployTitle(active)}</span>
              </span>
            </Item>
            <Item label="Publicado">
              <span title={dateTime(active.finished_at ?? active.created_at)}>{ago(active.finished_at ?? active.created_at)}</span>
              <span className="ml-2 font-mono text-xs text-fg3">{duration(active.started_at ?? active.created_at, active.finished_at)}</span>
            </Item>
          </dl>
        ) : (
          <p className="px-6 py-8 text-sm text-fg2">{building ? "O primeiro deploy está em andamento" : "Nenhum deploy no ar ainda. Clique em Deploy para publicar."}</p>
        )}
        {building && (
          <Link to={`/deployments/${building.id}`} className="flex items-center gap-3 border-t border-line px-6 py-4 text-sm hover:bg-raised/50">
            <StatusDot status={building.status} />
            <span>Deploy em andamento</span>
            <span className="truncate text-fg3">{deployTitle(building)}</span>
          </Link>
        )}
      </Card>

      <div className="space-y-6">
        <Card className="px-6 py-5">
          <h2 className="mb-4 font-medium">Origem</h2>
          <div className="space-y-3 text-[13px]">
            {p.source_type === "local" ? (
              <p className="flex items-center gap-2 font-mono break-all">
                <FolderOpen size={14} strokeWidth={1.5} className="shrink-0 text-fg3" />
                {p.local_path}
              </p>
            ) : (
              <>
                <p className="flex items-center gap-2">
                  <GitBranch size={14} strokeWidth={1.5} className="shrink-0 text-fg3" />
                  <span className="truncate">{repoLabel(p.repo_url)}</span>
                </p>
                <p className="text-fg2">
                  Branch <span className="font-mono text-fg">{p.branch}</span>
                  {p.auto_deploy ? ", deploy a cada push" : ", deploy manual"}
                </p>
              </>
            )}
            {p.root_dir && (
              <p className="text-fg2">
                Pasta <span className="font-mono text-fg">./{p.root_dir}</span>
              </p>
            )}
          </div>
        </Card>

        {previews.length > 0 && (
          <Card>
            <div className="flex items-center justify-between px-6 pt-5 pb-3">
              <h2 className="font-medium">Previews</h2>
              <Link to="previews" className="text-[13px] text-fg2 hover:text-fg">
                Todos
              </Link>
            </div>
            <ul className="pb-2">
              {previews.slice(0, 5).map((v) => (
                <li key={v.id} className="flex h-11 items-center gap-3 px-6 text-[13px]">
                  <StatusDot status={deployments.find((d) => d.preview_id === v.id)?.status} />
                  <span className="truncate font-mono">{v.branch}</span>
                  {v.hostname && (
                    <a href={`https://${v.hostname}`} target="_blank" rel="noreferrer" className="ml-auto shrink-0 text-accent hover:underline">
                      Abrir
                    </a>
                  )}
                </li>
              ))}
            </ul>
          </Card>
        )}

        <Card>
          <div className="flex items-center justify-between px-6 pt-5 pb-3">
            <h2 className="font-medium">Últimos deploys</h2>
            <Link to="deployments" className="text-[13px] text-fg2 hover:text-fg">
              Todos
            </Link>
          </div>
          <ul className="pb-2">
            {deployments.slice(0, 5).map((d) => (
              <li key={d.id}>
                <Link to={`/deployments/${d.id}`} className="flex h-11 items-center gap-3 px-6 text-[13px] hover:bg-raised/50">
                  <StatusDot status={d.status} />
                  <span className="truncate">{deployTitle(d)}</span>
                  {d.environment === "preview" && <span className="shrink-0 text-fg3">preview</span>}
                  <span className="ml-auto shrink-0 text-fg3">{ago(d.created_at)}</span>
                </Link>
              </li>
            ))}
            {deployments.length === 0 && <li className="px-6 py-3 text-[13px] text-fg3">Nenhum ainda</li>}
          </ul>
        </Card>
      </div>
    </div>
  );
}

function Item({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <div className="min-w-0">
      <dt className="mb-1.5 text-[13px] text-fg3">{label}</dt>
      <dd className="text-sm">{children}</dd>
    </div>
  );
}

function RuntimeLine({ runtime }: { runtime: RuntimeStatus | null }) {
  if (!runtime) return <span className="text-fg3">Consultando</span>;
  switch (runtime.state) {
    case "running":
      return (
        <span className="inline-flex items-center gap-2">
          <span className="size-2 rounded-full bg-ok" />
          Rodando{runtime.pid ? <span className="font-mono text-xs text-fg3">pid {runtime.pid}</span> : null}
        </span>
      );
    case "stopped":
      return (
        <span className="inline-flex items-center gap-2 text-fg2">
          <span className="size-2 rounded-full bg-fg3" />
          Parado
        </span>
      );
    case "crashloop":
      return (
        <span className="inline-flex items-center gap-2 text-err">
          <span className="size-2 rounded-full bg-err" />
          Caindo em sequência, {runtime.restarts} reinícios
        </span>
      );
    default:
      return <span className="text-warn">{runtime.detail}</span>;
  }
}
