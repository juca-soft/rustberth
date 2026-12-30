import { FolderOpen, GitBranch, Lock, Plus, Search } from "lucide-react";
import { useState } from "react";
import { Link, useNavigate } from "react-router";
import { Button, Card, Skeleton, Tag } from "../components/ui";
import { api } from "../lib/api";
import { ago } from "../lib/format";
import { useApi } from "../lib/hooks";

export function NewProject() {
  const nav = useNavigate();
  const [url, setUrl] = useState("");
  const [path, setPath] = useState("");
  const [q, setQ] = useState("");
  const [all, setAll] = useState(false);
  const repos = useApi(() => api.repos(), []);
  const github = useApi(api.github, []);
  const offline = github.data && !github.data.connected && !github.data.fixed_token;

  const go = (params: Record<string, string>) => nav(`/new/configure?${new URLSearchParams(params)}`);

  const matches = (repos.data ?? []).filter((r) => r.full_name.toLowerCase().includes(q.toLowerCase()));
  const filtered = matches.slice(0, all ? undefined : 8);

  return (
    <div className="enter mx-auto max-w-3xl space-y-10">
      <div>
        <h1 className="text-[32px] leading-10 font-semibold tracking-[-0.03em]">Novo projeto</h1>
        <p className="mt-2 text-fg2">Escolha de onde vem o código. O framework é detectado no próximo passo.</p>
      </div>

      <section className="space-y-4">
        <h2 className="text-xl font-semibold tracking-[-0.01em]">Importar repositório Git</h2>
        <form
          className="flex gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            if (url.trim()) go({ source: url.includes("github.com") || /^[\w.-]+\/[\w.-]+$/.test(url.trim()) ? "github" : "git", repo: url.trim() });
          }}
        >
          <label className="flex h-10 flex-1 items-center gap-3 rounded-md border border-line bg-surface px-3 text-fg3 focus-within:border-line-strong">
            <Plus size={16} strokeWidth={1.5} />
            <input
              value={url}
              onChange={(e) => setUrl(e.target.value)}
              placeholder="URL do repositório ou usuario/repo"
              className="min-w-0 flex-1 bg-transparent text-sm text-fg outline-none placeholder:text-fg3"
            />
          </label>
          <Button type="submit" size="lg" disabled={!url.trim()}>
            Continuar
          </Button>
        </form>

        <Card className="overflow-hidden">
          {offline ? (
            <div className="flex flex-wrap items-center justify-between gap-4 px-6 py-6 text-sm text-fg2">
              <div className="min-w-0 flex-1 basis-64">
                <p className="font-medium text-fg">Conecte o GitHub para escolher da lista</p>
                <p className="mt-1">Inclui os privados e liga o deploy a cada push. Repositórios públicos também entram pela URL acima.</p>
              </div>
              <Button variant="primary" onClick={() => nav("/settings/github")}>
                Conectar GitHub
              </Button>
            </div>
          ) : (
            <>
              <label className="flex h-11 items-center gap-3 border-b border-line px-4 text-fg3">
                <Search size={16} strokeWidth={1.5} />
                <input value={q} onChange={(e) => setQ(e.target.value)} placeholder="Buscar" className="min-w-0 flex-1 bg-transparent text-sm text-fg outline-none placeholder:text-fg3" />
              </label>
              {repos.loading ? (
                <div className="space-y-3 p-4">
                  <Skeleton className="h-10" />
                  <Skeleton className="h-10" />
                </div>
              ) : repos.error ? (
                <p className="px-6 py-6 text-sm text-err">{repos.error}</p>
              ) : (
                <ul className="divide-y divide-line">
                  {filtered.map((r) => (
                    <li key={r.full_name} className="flex min-h-16 items-center gap-3 px-4 py-2">
                      <GitBranch size={16} strokeWidth={1.5} className="shrink-0 text-fg3 max-sm:hidden" />
                      <span className="min-w-0">
                        <span className="block truncate font-medium">{r.full_name}</span>
                        {r.projects.length > 0 && (
                          <span className="mt-1 flex flex-wrap gap-1.5">
                            {r.projects.map((slug) => (
                              <Link key={slug} to={`/projects/${slug}`} title="Já importado neste projeto">
                                <Tag>Já é o projeto {slug}</Tag>
                              </Link>
                            ))}
                          </span>
                        )}
                      </span>
                      {r.private && <Lock size={14} strokeWidth={1.5} className="shrink-0 text-fg3" aria-label="Privado" />}
                      <span className="shrink-0 text-[13px] text-fg3 max-sm:hidden">{ago(r.pushed_at)}</span>
                      <Button className="ml-auto" size="sm" variant={r.projects.length ? "secondary" : "primary"} onClick={() => go({ source: "github", repo: r.clone_url, branch: r.default_branch })}>
                        Importar
                      </Button>
                    </li>
                  ))}
                  {matches.length > filtered.length && (
                    <li className="px-4 py-2">
                      <Button size="sm" variant="ghost" onClick={() => setAll(true)}>
                        Mostrar todos os {matches.length}
                      </Button>
                    </li>
                  )}
                  {filtered.length === 0 && (
                    <li className="px-6 py-6 text-sm text-fg2">
                      Nenhum repositório {q ? `com "${q}"` : "liberado"}.{" "}
                      {github.data?.app && (
                        <a href={github.data.app.install_url} target="_blank" rel="noreferrer" className="text-accent hover:underline">
                          Liberar mais no GitHub
                        </a>
                      )}
                    </li>
                  )}
                </ul>
              )}
            </>
          )}
        </Card>
      </section>

      <section className="space-y-4">
        <div>
          <h2 className="text-xl font-semibold tracking-[-0.01em]">Usar uma pasta deste servidor</h2>
          <p className="mt-1 text-sm text-fg2">Para código que já está na máquina. A cada deploy o RustBerth copia a pasta e faz o build na área dele.</p>
        </div>
        <form
          className="flex gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            if (path.trim()) go({ source: "local", path: path.trim() });
          }}
        >
          <label className="flex h-10 flex-1 items-center gap-3 rounded-md border border-line bg-surface px-3 text-fg3 focus-within:border-line-strong">
            <FolderOpen size={16} strokeWidth={1.5} />
            <input
              value={path}
              onChange={(e) => setPath(e.target.value)}
              placeholder="/home/usuario/projetos/site ou D:\sistemas\robo"
              className="min-w-0 flex-1 bg-transparent font-mono text-[13px] text-fg outline-none placeholder:font-sans placeholder:text-sm placeholder:text-fg3"
            />
          </label>
          <Button type="submit" size="lg" disabled={!path.trim()}>
            Continuar
          </Button>
        </form>
      </section>
    </div>
  );
}
