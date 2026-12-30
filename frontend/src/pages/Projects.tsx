import { FolderOpen, GitBranch, Plus, Search } from "lucide-react";
import { Link, useNavigate, useSearchParams } from "react-router";
import { FrameworkMark } from "../components/FrameworkMark";
import { Button, Empty, ErrorNote, Skeleton, StatusDot } from "../components/ui";
import { api, type ProjectSummary, type UsageMap } from "../lib/api";
import { ago, deployTitle, projectState, repoLabel, usageText } from "../lib/format";
import { useApi } from "../lib/hooks";

export function Projects() {
  const nav = useNavigate();
  const [params, setParams] = useSearchParams();
  const q = params.get("q") ?? "";
  const { data, error, loading } = useApi(api.projects, [], 5000);
  const usage = useApi(api.usage, [], 10000);

  const list = (data ?? []).filter((p) => {
    const t = q.toLowerCase();
    return !t || [p.name, p.slug, p.hostname, p.repo_url, p.local_path, p.branch].some((v) => v?.toLowerCase().includes(t));
  });

  return (
    <div className="space-y-6">
      <div className="flex gap-3">
        <label className="flex h-10 flex-1 items-center gap-3 rounded-md border border-line bg-surface px-3 text-fg3 focus-within:border-line-strong">
          <Search size={16} strokeWidth={1.5} />
          <input
            value={q}
            onChange={(e) => setParams(e.target.value ? { q: e.target.value } : {}, { replace: true })}
            placeholder="Buscar projetos"
            className="min-w-0 flex-1 bg-transparent text-sm text-fg outline-none placeholder:text-fg3"
          />
        </label>
        <Button variant="primary" size="lg" icon={<Plus size={16} strokeWidth={1.75} />} onClick={() => nav("/new")}>
          Novo projeto
        </Button>
      </div>

      {error && <ErrorNote>{error}</ErrorNote>}

      {loading && !data ? (
        <div className="grid grid-cols-1 gap-4 md:grid-cols-2 xl:grid-cols-3">
          {[0, 1, 2].map((i) => (
            <Skeleton key={i} className="h-36" />
          ))}
        </div>
      ) : data && data.length === 0 ? (
        <Empty icon={<FolderOpen size={24} strokeWidth={1.5} />} title="Nenhum projeto neste servidor">
          Importe um repositório do GitHub ou aponte uma pasta que já está aqui. O RustBerth detecta o framework e sugere os comandos.
          <div className="mt-6">
            <Button variant="primary" onClick={() => nav("/new")}>
              Novo projeto
            </Button>
          </div>
        </Empty>
      ) : (
        <>
          <h2 className="text-sm font-medium text-fg2">
            Projetos <span className="font-mono text-fg3 tabular-nums">{list.length}</span>
          </h2>
          <div className="grid grid-cols-1 gap-4 md:grid-cols-2 xl:grid-cols-3">
            {list.map((p) => (
              <ProjectCard key={p.id} p={p} usage={usage.data?.[p.slug]} />
            ))}
          </div>
          {list.length === 0 && <p className="text-sm text-fg3">Nenhum projeto com "{q}"</p>}
        </>
      )}
    </div>
  );
}

function ProjectCard({ p, usage }: { p: ProjectSummary; usage: UsageMap[string] | undefined }) {
  const state = projectState(p);
  const local = p.source_type === "local";
  const Icon = local ? FolderOpen : GitBranch;

  return (
    <Link to={`/projects/${p.slug}`} className="block min-w-0 rounded-xl border border-line bg-surface p-5 transition-colors duration-150 hover:border-line-strong">
      <div className="flex items-start gap-3">
        <FrameworkMark id={p.framework} />
        <div className="min-w-0 flex-1">
          <p className="truncate font-medium">{p.name}</p>
          <p className="mt-0.5 truncate text-[13px] text-fg2">{p.hostname ?? (p.internal_port ? `127.0.0.1:${p.internal_port}` : "sem domínio")}</p>
        </div>
      </div>

      <p className="mt-4 flex items-center gap-2 text-[13px]">
        <StatusDot status={state.status} />
        <span className={state.status === "failed" ? "text-err" : "text-fg"}>{state.label}</span>
        {usage && <span className="ml-auto shrink-0 font-mono text-xs text-fg3 tabular-nums">{usageText(usage)}</span>}
      </p>

      <p className="mt-4 truncate border-t border-line pt-4 text-[13px] text-fg2">
        {p.last_trigger ? deployTitle({ commit_message: p.last_commit_message, trigger: p.last_trigger }) : "Ainda sem deploy"}
      </p>
      <p className="mt-1 flex items-center gap-2 text-[13px] text-fg3">
        <Icon size={14} strokeWidth={1.5} className="shrink-0" />
        <span className="truncate">{local ? p.local_path : repoLabel(p.repo_url)}</span>
        {!local && <span className="shrink-0 font-mono text-xs">{p.branch}</span>}
        {p.last_deployed_at && <span className="ml-auto shrink-0">{ago(p.last_deployed_at)}</span>}
      </p>
    </Link>
  );
}
