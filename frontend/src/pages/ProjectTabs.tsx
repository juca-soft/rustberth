import { useEffect, useState } from "react";
import { useNavigate } from "react-router";
import { DeploymentList } from "../components/DeploymentList";
import { EnvEditor } from "../components/EnvEditor";
import { FrameworkMark } from "../components/FrameworkMark";
import { LogView } from "../components/LogView";
import { Button, Checkbox, ErrorNote, Field, Input, Section, Select } from "../components/ui";
import { api, type EnvVar, type Preset, type ProjectInput } from "../lib/api";
import { driverLabel, groupByLanguage } from "../lib/presets";
import { useProject } from "./Project";

export function ProjectDeployments() {
  const { project, deployments, reload } = useProject();
  return <DeploymentList rows={deployments} activeId={project.active_deployment_id} onChange={reload} />;
}

export function ProjectLogs() {
  const { project } = useProject();
  return (
    <div className="space-y-3">
      <p className="text-[13px] text-fg2">Saída da aplicação rodando (stdout e stderr), ao vivo</p>
      <LogView path={`/projects/${project.id}/runtime-logs`} height="h-[calc(100vh-320px)] min-h-[360px]" empty="Nada escrito ainda. Os logs aparecem aqui quando a aplicação imprimir algo." />
    </div>
  );
}

export function ProjectSettings() {
  const { project: p, reload } = useProject();
  const nav = useNavigate();
  const [presets, setPresets] = useState<Preset[]>([]);
  const [f, setF] = useState<ProjectInput>(() => toInput(p));
  const [saved, setSaved] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [env, setEnv] = useState<EnvVar[] | null>(null);
  const [confirm, setConfirm] = useState("");

  useEffect(() => {
    api.frameworks().then(setPresets).catch(() => {});
    api.env(p.id).then(setEnv).catch((e) => setError(e.message));
  }, [p.id]);
  useEffect(() => setF(toInput(p)), [p]);

  const set = <K extends keyof ProjectInput>(k: K, v: ProjectInput[K]) => setF((s) => ({ ...s, [k]: v }));
  const text = (k: keyof ProjectInput, placeholder = "") => (
    <Input mono placeholder={placeholder} value={(f[k] as string | null) ?? ""} onChange={(e) => set(k, (e.target.value || null) as never)} />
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
      setError(e instanceof Error ? e.message : String(e));
    }
  };

  const savedNote = (what: string) => saved === what && <span className="text-[13px] text-fg2">Salvo. Vale a partir do próximo deploy.</span>;

  return (
    <div className="max-w-3xl space-y-6">
      {error && <ErrorNote>{error}</ErrorNote>}

      <Section title="Geral" action={<div className="flex items-center gap-3">{savedNote("geral")}<Button size="sm" variant="primary" onClick={() => save("geral")}>Salvar</Button></div>}>
        <div className="grid grid-cols-2 gap-4 max-sm:grid-cols-1">
          <Field label="Nome">
            <Input value={f.name} onChange={(e) => set("name", e.target.value)} />
          </Field>
          <Field label="Subdomínio público" hint="Alterar atualiza o Cloudflare Tunnel">
            {text("hostname", "app.cliente.com.br")}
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
              Deploy automático a cada push
            </Checkbox>
          )}
          {f.driver === "native" && (
            <Checkbox checked={f.desktop_session} onChange={(v) => set("desktop_session", v)}>
              Rodar na sessão do usuário (Windows)
            </Checkbox>
          )}
        </div>
      </Section>

      <Section title="Build e execução" description={`Roda como ${driverLabel[f.driver].toLowerCase()}`} action={<div className="flex items-center gap-3">{savedNote("build")}<Button size="sm" variant="primary" onClick={() => save("build")}>Salvar</Button></div>}>
        <div className="space-y-4">
          <Field label="Framework" hint="Trocar o framework não muda os comandos abaixo">
            <div className="flex items-center gap-2">
              <FrameworkMark id={f.framework} size={24} />
              <Select
                className="flex-1"
                value={f.framework ?? "other"}
                onChange={(v) => {
                  const pr = presets.find((x) => x.id === v);
                  setF((s) => ({ ...s, framework: v, driver: pr?.driver ?? s.driver }));
                }}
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
          <div className="grid grid-cols-2 gap-4 max-sm:grid-cols-1">
            <Field label="Comando de instalação">{text("install_cmd")}</Field>
            <Field label="Comando de build">{text("build_cmd")}</Field>
            {f.driver === "static" && <Field label="Pasta de saída">{text("output_dir", "dist")}</Field>}
            {f.driver === "native" && <Field label="Comando de início" hint="$PORT vira a porta interna">{text("start_cmd")}</Field>}
            {f.driver === "container" && (
              <>
                <Field label="Dockerfile">{text("dockerfile_path", "Dockerfile")}</Field>
                <Field label="Porta do app no container">
                  <Input mono type="number" value={f.container_port ?? ""} onChange={(e) => set("container_port", e.target.value ? Number(e.target.value) : null)} />
                </Field>
              </>
            )}
            {f.driver !== "static" && <Field label="Healthcheck">{text("health_path", "/health")}</Field>}
          </div>
        </div>
      </Section>

      <Section
        title="Variáveis de ambiente"
        description="Guardadas criptografadas neste servidor"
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
                  setError(e instanceof Error ? e.message : String(e));
                }
              }}
            >
              Salvar
            </Button>
          </div>
        }
      >
        {env ? <EnvEditor value={env} onChange={setEnv} /> : <p className="text-sm text-fg3">Carregando</p>}
      </Section>

      <Section title="Apagar projeto" description="Para a aplicação, remove releases, logs e a rota na Cloudflare. Não dá para desfazer.">
        <div className="flex flex-wrap items-end gap-3">
          <Field label={`Digite ${p.slug} para confirmar`}>
            <Input mono value={confirm} onChange={(e) => setConfirm(e.target.value)} className="w-72" />
          </Field>
          <Button
            variant="danger"
            disabled={confirm !== p.slug}
            onClick={async () => {
              try {
                await api.deleteProject(p.id);
                nav("/projects");
              } catch (e) {
                setError(e instanceof Error ? e.message : String(e));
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

function toInput(p: ProjectInput & { id?: string }): ProjectInput {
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
  };
}
