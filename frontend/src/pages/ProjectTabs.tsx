import { useEffect, useState } from "react";
import { useNavigate } from "react-router";
import { DeploymentList } from "../components/DeploymentList";
import { EnvEditor } from "../components/EnvEditor";
import { FrameworkMark } from "../components/FrameworkMark";
import { LogView, stripAnsi } from "../components/LogView";
import { Button, Checkbox, ConfirmButton, cx, ErrorNote, Field, Input, Section, Select } from "../components/ui";
import { api, type DriverKind, type EnvVar, type LogMatch, type Preset, type Project, type ProjectInput } from "../lib/api";
import { errorText } from "../lib/hooks";
import { driverLabel, groupByLanguage } from "../lib/presets";
import { SearchBox } from "./Deployments";
import { useProject } from "./Project";

export function ProjectDeployments() {
  const { deployments, reload } = useProject();
  return <DeploymentList rows={deployments} onChange={reload} />;
}

export function ProjectLogs() {
  const { project, previews } = useProject();
  const [preview, setPreview] = useState("");
  const [query, setQuery] = useState("");
  const [found, setFound] = useState<LogMatch[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  // o preview escolhido pode ter sido encerrado
  const current = previews.some((v) => v.id === preview) ? preview : "";

  // busca nos arquivos do servidor, que guardam mais do que as linhas na tela
  useEffect(() => {
    setFound(null);
    setError(null);
    if (!query.trim()) return;
    let stale = false;
    const t = setTimeout(() => {
      api
        .searchLogs(project.id, query.trim(), current)
        .then((r) => !stale && setFound(r))
        .catch((e) => !stale && setError(errorText(e)));
    }, 300);
    return () => {
      stale = true;
      clearTimeout(t);
    };
  }, [project.id, query, current]);

  const height = "h-[calc(100vh-340px)] min-h-[360px]";
  return (
    <div className="space-y-3">
      <div className="flex flex-wrap items-center gap-3">
        {previews.length > 0 && (
          <Select value={current} onChange={setPreview} className="w-56 max-sm:w-full" label="Ambiente">
            <option value="">Produção</option>
            {previews.map((v) => (
              <option key={v.id} value={v.id}>
                Preview {v.branch}
              </option>
            ))}
          </Select>
        )}
        <SearchBox value={query} onChange={setQuery} />
        <span className="text-[13px] text-fg3">{!query.trim() ? "Ao vivo" : found ? found.length === 1 ? "1 linha" : `${found.length === 500 ? "500 ou mais" : found.length} linhas, da mais nova para a mais antiga` : error ? "" : "Buscando"}</span>
      </div>
      {error && <ErrorNote>{error}</ErrorNote>}
      {query.trim() ? (
        <ul className={cx("scroll-thin overflow-auto rounded-xl border border-line bg-surface py-3 font-mono text-[12.5px] leading-5", height)}>
          {found?.map((m) => (
            <li key={`${m.file}:${m.line}`} className="px-4 break-all whitespace-pre-wrap text-fg2 hover:bg-raised/50">
              {stripAnsi(m.text)}
            </li>
          ))}
          {found?.length === 0 && <li className="px-4 text-fg3">Nenhuma linha com "{query.trim()}"</li>}
        </ul>
      ) : (
        <LogView
          path={`/projects/${project.id}/runtime-logs?preview=${encodeURIComponent(current)}`}
          height={height}
          empty="Nada escrito ainda. Os logs aparecem aqui quando a aplicação imprimir algo."
        />
      )}
    </div>
  );
}

export function ProjectSettings() {
  const { project: p, reload } = useProject();
  const nav = useNavigate();
  const [presets, setPresets] = useState<Preset[]>([]);
  const [f, setF] = useState<ProjectInput>(() => toInput(p));
  const [saved, setSaved] = useState<string | null>(null);
  const [error, setError] = useState<{ at: string; text: string } | null>(null);
  const [env, setEnv] = useState<EnvVar[] | null>(null);
  const [confirm, setConfirm] = useState("");

  useEffect(() => {
    api.frameworks().then(setPresets).catch(() => {});
    api.env(p.id).then(setEnv).catch((e) => setError({ at: "env", text: errorText(e) }));
  }, [p.id]);
  // o projeto é relido a cada poucos segundos: só refaz o formulário quando ele muda de verdade
  useEffect(() => setF(toInput(p)), [p.updated_at]); // eslint-disable-line react-hooks/exhaustive-deps

  const set = <K extends keyof ProjectInput>(k: K, v: ProjectInput[K]) => setF((s) => ({ ...s, [k]: v }));
  const text = (k: keyof ProjectInput, placeholder = "") => (
    <Input mono placeholder={placeholder} value={(f[k] as string | null) ?? ""} onChange={(e) => set(k, (e.target.value || null) as never)} />
  );

  const number = (k: "container_port" | "cpu_limit" | "memory_limit_mb", rest: React.ComponentProps<typeof Input>) => (
    <Input mono type="number" {...rest} value={f[k] ?? ""} onChange={(e) => set(k, e.target.value ? Number(e.target.value) : null)} />
  );

  const save = async (what: string) => {
    setError(null);
    setSaved(null);
    try {
      await api.updateProject(p.id, {
        ...f,
        root_dir: f.root_dir ?? "",
        output_dir: f.output_dir || (f.driver === "static" ? "dist" : "."),
        dockerfile_path: f.dockerfile_path || "Dockerfile",
        branch: f.branch || "main",
      });
      setSaved(what);
      reload();
    } catch (e) {
      setError({ at: what, text: errorText(e) });
    }
  };

  const savedNote = (what: string) => saved === what && <span className="text-[13px] text-fg2">Salvo. Vale a partir do próximo deploy.</span>;

  const failed = (what: string) =>
    error?.at === what && (
      <div className="mb-5">
        <ErrorNote>{error.text}</ErrorNote>
      </div>
    );

  return (
    <div className="max-w-3xl space-y-6">

      <Section title="Geral" action={<div className="flex items-center gap-3">{savedNote("geral")}<Button size="sm" variant="primary" onClick={() => save("geral")}>Salvar</Button></div>}>
        {failed("geral")}
        <div className="grid grid-cols-2 gap-4 max-sm:grid-cols-1">
          <Field label="Nome">
            <Input value={f.name} onChange={(e) => set("name", e.target.value)} />
          </Field>
          {p.source_type === "local" ? (
            <Field label="Pasta no servidor">{text("local_path")}</Field>
          ) : (
            <>
              <Field label="Repositório">{text("repo_url")}</Field>
              <Field label="Branch de produção">{text("branch")}</Field>
            </>
          )}
          <Field label="Pasta raiz">{text("root_dir", "vazio = raiz do repositório")}</Field>
        </div>
        <div className="mt-5 space-y-3">
          {p.source_type !== "local" && (
            <Checkbox checked={f.auto_deploy} onChange={(v) => set("auto_deploy", v)}>
              Deploy automático a cada push em <span className="font-mono text-[13px]">{f.branch}</span>
            </Checkbox>
          )}
          {p.source_type !== "local" && (
            <Checkbox checked={f.previews_enabled} onChange={(v) => set("previews_enabled", v)}>
              Preview automático das outras branches e pull requests
              {f.driver === "native" && <span className="block text-xs text-fg3">Cada preview roda em paralelo com a produção. Evite em bots e automações que não podem rodar em dobro.</span>}
            </Checkbox>
          )}
          {f.driver === "native" && (
            <Checkbox checked={f.desktop_session} onChange={(v) => set("desktop_session", v)}>
              Rodar na sessão do usuário (Windows)
            </Checkbox>
          )}
        </div>
      </Section>

      <Section
        title="Build e execução"
        action={
          <div className="flex items-center gap-3">
            {savedNote("build")}
            {f.driver !== p.driver ? (
              <ConfirmButton
                size="sm"
                variant="primary"
                title="Trocar o modo de execução?"
                confirm="Trocar e salvar"
                effect={`O projeto passa de ${driverLabel[p.driver].toLowerCase()} para ${driverLabel[f.driver].toLowerCase()}. A produção sai do ar e os previews são encerrados agora. Volta com o próximo deploy.`}
                onConfirm={() => save("build")}
              >
                Salvar
              </ConfirmButton>
            ) : (
              <Button size="sm" variant="primary" onClick={() => save("build")}>
                Salvar
              </Button>
            )}
          </div>
        }
      >
        {failed("build")}
        <div className="space-y-4">
          <Field label="Framework" hint="Trocar o framework não muda os comandos abaixo">
            <div className="flex items-center gap-2">
              <FrameworkMark id={f.framework} size={24} />
              <Select
                className="flex-1"
                value={f.framework ?? "other"}
                onChange={(v) => set("framework", v)}
              >
                {groupByLanguage(presets).map(([lang, list]) => (
                  <optgroup key={lang} label={lang}>
                    {list.map((x) => (
                      <option key={x.id} value={x.id}>
                        {x.name}
                      </option>
                    ))}
                  </optgroup>
                ))}
              </Select>
            </div>
          </Field>
          <Field label="Como roda" hint={DRIVER_HINT[f.driver]}>
            <Select value={f.driver} onChange={(v) => set("driver", v as DriverKind)}>
              {(["static", "container", "native"] as const).map((d) => (
                <option key={d} value={d}>
                  {driverLabel[d]}
                </option>
              ))}
            </Select>
          </Field>
          <div className="grid grid-cols-2 gap-4 max-sm:grid-cols-1">
            <Field label="Comando de instalação">{text("install_cmd")}</Field>
            <Field label="Comando de build">{text("build_cmd")}</Field>
            {f.driver === "static" && <Field label="Pasta de saída">{text("output_dir", "dist")}</Field>}
            {f.driver !== "static" && <Field label="Comando de início" hint="$PORT vira a porta do app">{text("start_cmd")}</Field>}
            {f.driver === "container" && (
              <>
                <Field label="Dockerfile ou Compose" hint="Um arquivo .yml ou .yaml sobe com o Docker Compose">
                  {text("dockerfile_path", "Dockerfile")}
                </Field>
                <Field label="Porta do app no container">
                  {number("container_port", { min: 1, max: 65535 })}
                </Field>
              </>
            )}
            {f.driver !== "static" && (
              <Field label="Healthcheck" hint="A versão nova só entra no ar se esta rota responder 2xx">
                {text("health_path", "/health")}
              </Field>
            )}
            {f.driver === "container" && (
              <>
                <Field label="Limite de CPU (núcleos)" hint="Vazio: sem limite">
                  {number("cpu_limit", { min: 0.05, step: "any", placeholder: "0.5" })}
                </Field>
                <Field label="Limite de memória (MB)" hint="Vazio: sem limite">
                  {number("memory_limit_mb", { min: 32, placeholder: "512" })}
                </Field>
              </>
            )}
          </div>
        </div>
      </Section>

      <Section
        title="Variáveis de ambiente"
        description="Guardadas cifradas neste servidor. Valem a partir do próximo deploy."
        action={
          <div className="flex items-center gap-3">
            {savedNote("env")}
            <Button
              size="sm"
              variant="primary"
              disabled={!env}
              onClick={async () => {
                setError(null);
                try {
                  await api.setEnv(p.id, (env ?? []).filter((v) => v.key));
                  setSaved("env");
                } catch (e) {
                  setError({ at: "env", text: errorText(e) });
                }
              }}
            >
              Salvar
            </Button>
          </div>
        }
      >
        {failed("env")}
        {env ? <EnvEditor environments={p.source_type !== "local"} value={env} onChange={setEnv} /> : <p className="text-sm text-fg3">Carregando</p>}
      </Section>

      <Section title="Apagar projeto" description="Tira do ar a produção e os previews e apaga versões, logs, variáveis e domínios deste servidor. O repositório não muda. Não dá para desfazer.">
        {failed("apagar")}
        <div className="flex flex-wrap items-end gap-3">
          <Field label={`Digite ${p.slug} para confirmar`}>
            <Input mono value={confirm} onChange={(e) => setConfirm(e.target.value)} className="w-72 max-w-full" />
          </Field>
          <Button
            variant="danger"
            disabled={confirm !== p.slug}
            onClick={async () => {
              try {
                await api.deleteProject(p.id);
                nav("/projects");
              } catch (e) {
                setError({ at: "apagar", text: errorText(e) });
              }
            }}
          >
            Apagar projeto
          </Button>
        </div>
      </Section>
    </div>
  );
}

const DRIVER_HINT: Record<DriverKind, string> = {
  static: "O build gera arquivos e o RustBerth serve direto",
  container: "Sem Dockerfile no repositório, o RustBerth gera a imagem",
  native: "Roda direto no sistema, com acesso à máquina",
};

function toInput(p: Project): ProjectInput {
  return {
    name: p.name,
    driver: p.driver,
    source_type: p.source_type,
    repo_url: p.repo_url,
    branch: p.branch,
    local_path: p.local_path,
    root_dir: p.root_dir,
    install_cmd: p.install_cmd,
    build_cmd: p.build_cmd,
    start_cmd: p.start_cmd,
    output_dir: p.output_dir,
    dockerfile_path: p.dockerfile_path,
    container_port: p.container_port,
    hostname: p.hostname,
    health_path: p.health_path,
    auto_deploy: p.auto_deploy,
    desktop_session: p.desktop_session,
    framework: p.framework,
    cpu_limit: p.cpu_limit,
    memory_limit_mb: p.memory_limit_mb,
    previews_enabled: p.previews_enabled,
  };
}
