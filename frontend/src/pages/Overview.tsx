import { ArrowRight, Boxes, Cpu, HardDrive, MemoryStick, Plus, Rocket } from "lucide-react";
import { Link, useNavigate } from "react-router";
import { FrameworkMark } from "../components/FrameworkMark";
import { MeterCard, TrendCard } from "../components/MetricCard";
import { Button, Empty, ErrorNote, PageTitle, Section, Skeleton, StatusDot, Tag } from "../components/ui";
import { api } from "../lib/api";
import { ago, bytes, deployTitle, projectState, uptime, usageText } from "../lib/format";
import { useApi } from "../lib/hooks";
import { useServer } from "../lib/server";

/** Como o servidor está agora: recursos, projetos e o que foi publicado por último. */
export function Overview() {
  const nav = useNavigate();
  const { auth, update, installUpdate } = useServer();
  const metrics = useApi(api.metrics, [], 10_000);
  const projects = useApi(api.projects, [], 5000);
  const deploys = useApi(() => api.deployments(8), [], 5000);
  const usage = useApi(api.usage, [], 10_000);
  const m = metrics.data;
  const list = projects.data;
  const live = list?.filter((p) => p.active_deployment_id && p.desired_state === "running").length ?? 0;
  const failed = list?.filter((p) => p.last_status === "failed").length ?? 0;
  const error = projects.error ?? metrics.error;

  return (
    <div className="space-y-6">
      <PageTitle
        title={auth.server_name ?? "Visão geral"}
        action={
          <Button variant="primary" icon={<Plus size={16} strokeWidth={2} />} onClick={() => nav("/new")}>
            Novo projeto
          </Button>
        }
      >
        {list && list.length > 0 ? `${live} de ${list.length} ${list.length === 1 ? "projeto" : "projetos"} no ar` : "Seu servidor de deploys"}
        {failed > 0 && `, ${failed} com o último deploy falho`}
        {m && m.uptime > 0 && `. Servidor ligado há ${uptime(m.uptime)}`}
      </PageTitle>

      {error && <ErrorNote>{error}</ErrorNote>}

      {update?.available && update.latest && (
        <div className="flex flex-wrap items-center justify-between gap-4 rounded-box bg-soft px-5 py-4">
          <p className="text-sm">
            <span className="font-semibold">RustBerth {update.latest.version} disponível.</span> <span className="text-fg2">Você usa a {update.current}.</span>
          </p>
          <div className="flex gap-2">
            <Button size="sm" variant="ghost" onClick={() => nav("/settings/updates")}>
              Ver o que muda
            </Button>
            {update.can_install && (
              <Button size="sm" variant="primary" onClick={installUpdate}>
                Atualizar agora
              </Button>
            )}
          </div>
        </div>
      )}

      {m && m.mem_total > 0 ? (
        <div className="grid grid-cols-3 gap-4 max-lg:grid-cols-1">
          <TrendCard label="CPU" icon={<Cpu size={15} strokeWidth={1.75} />} now={m.cpu} detail={`${m.cores} núcleos`} points={m.history.map((h) => ({ t: h.t, v: h.cpu }))} />
          <TrendCard
            label="Memória"
            icon={<MemoryStick size={15} strokeWidth={1.75} />}
            now={(m.mem_used / m.mem_total) * 100}
            detail={`${bytes(m.mem_used)} de ${bytes(m.mem_total)}`}
            points={m.history.map((h) => ({ t: h.t, v: h.mem }))}
          />
          <MeterCard label="Disco" icon={<HardDrive size={15} strokeWidth={1.75} />} percent={m.disk_total ? (m.disk_used / m.disk_total) * 100 : 0} detail={`${bytes(m.disk_total - m.disk_used)} livres`} />
        </div>
      ) : (
        !metrics.error && (
          <div className="grid grid-cols-3 gap-4 max-lg:grid-cols-1">
            {[0, 1, 2].map((i) => (
              <Skeleton key={i} className="h-36" />
            ))}
          </div>
        )
      )}

      {list?.length === 0 ? (
        <Empty icon={<Boxes size={22} strokeWidth={1.75} />} title="Traga o primeiro projeto">
          Importe um repositório do GitHub ou aponte uma pasta que já está aqui. O RustBerth detecta o framework e sugere os comandos.
          <div className="mt-6">
            <Button variant="primary" onClick={() => nav("/new")}>
              Novo projeto
            </Button>
          </div>
        </Empty>
      ) : (
        <div className="grid grid-cols-2 items-start gap-6 max-lg:grid-cols-1">
          <Section title="Projetos" icon={<Boxes size={16} strokeWidth={1.75} />} action={<More to="/projects">Todos</More>} flush>
            {!list ? (
              <Skeleton className="m-4 h-48" />
            ) : (
              <ul className="divide-y divide-line">
                {list.slice(0, 6).map((p) => {
                  const state = projectState(p);
                  return (
                    <li key={p.id}>
                      <Link to={`/projects/${p.slug}`} className="flex h-16 items-center gap-3 px-4 hover:bg-raised/50">
                        <FrameworkMark id={p.framework} />
                        <span className="min-w-0 flex-1">
                          <span className="block truncate text-sm font-medium">{p.name}</span>
                          <span className="block truncate text-[13px] text-fg3">{p.hostname ?? `127.0.0.1:${p.internal_port}`}</span>
                        </span>
                        <span className="shrink-0 text-right">
                          <span className="flex items-center justify-end gap-2 text-[13px]">
                            <StatusDot status={state.status} />
                            {state.status === "failed" ? "Deploy falhou" : state.label}
                          </span>
                          <span className="block text-xs text-fg3 tabular-nums">{usageText(usage.data?.[p.slug])}</span>
                        </span>
                      </Link>
                    </li>
                  );
                })}
              </ul>
            )}
          </Section>

          <Section title="Últimos deploys" icon={<Rocket size={16} strokeWidth={1.75} />} action={<More to="/deployments">Todos</More>} flush>
            {!deploys.data ? (
              <Skeleton className="m-4 h-48" />
            ) : (
              <ul className="divide-y divide-line">
                {deploys.data.slice(0, 6).map((d) => (
                  <li key={d.id}>
                    <Link to={`/deployments/${d.id}`} className="flex h-16 items-center gap-3 px-4 hover:bg-raised/50">
                      <StatusDot status={d.status} />
                      <span className="min-w-0 flex-1">
                        <span className="block truncate text-sm">{deployTitle(d)}</span>
                        <span className="flex items-center gap-2 text-[13px] text-fg3">
                          <span className="truncate">{d.project_name}</span>
                          {d.environment === "preview" && <Tag>Preview</Tag>}
                        </span>
                      </span>
                      <span className="shrink-0 text-[13px] text-fg3">{ago(d.created_at)}</span>
                    </Link>
                  </li>
                ))}
                {deploys.data.length === 0 && <li className="px-4 py-8 text-center text-sm text-fg2">Nenhum deploy ainda</li>}
              </ul>
            )}
          </Section>
        </div>
      )}
    </div>
  );
}

function More({ to, children }: { to: string; children: string }) {
  return (
    <Link to={to} className="inline-flex items-center gap-1 text-[13px] font-medium text-fg2 hover:text-fg">
      {children}
      <ArrowRight size={14} strokeWidth={1.75} />
    </Link>
  );
}
