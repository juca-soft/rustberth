import { Folder, FolderOpen, GitBranch } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { Link, useNavigate, useSearchParams } from "react-router";
import { EnvEditor } from "../components/EnvEditor";
import { FrameworkMark } from "../components/FrameworkMark";
import { Button, Card, Checkbox, cx, Disclosure, ErrorNote, Field, Input, Modal, Select, Skeleton, Switch } from "../components/ui";
import { api, type DriverKind, type EnvVar, type InspectResult, type Preset, type ProjectInput, type SourceType } from "../lib/api";
import { repoLabel, shortSha } from "../lib/format";
import { errorText } from "../lib/hooks";
import { defaultsFor, driverLabel, groupByLanguage } from "../lib/presets";

/** `compose` é um container cujo arquivo é o do Docker Compose. */
type Mode = DriverKind | "compose";

type Overrides = { install: boolean; build: boolean; output: boolean; start: boolean };

const MODE: Record<Mode, { label: string; hint: string }> = {
  static: { label: driverLabel.static, hint: "" },
  container: { label: driverLabel.container, hint: "O RustBerth gera a imagem. Troca de versão sem sair do ar." },
  compose: { label: "Docker Compose", hint: "" },
  native: { label: driverLabel.native, hint: "Direto no sistema, com acesso à máquina. Para bots e automações." },
};

export function Configure() {
  const nav = useNavigate();
  const [params] = useSearchParams();
  const source = (params.get("source") ?? "github") as SourceType;
  const repo = params.get("repo") ?? "";
  const localPath = params.get("path") ?? "";

  const [info, setInfo] = useState<InspectResult | null>(null);
  const [presets, setPresets] = useState<Preset[]>([]);
  const [inspectError, setInspectError] = useState<string | null>(null);

  const [name, setName] = useState("");
  const [branch, setBranch] = useState(params.get("branch") ?? "");
  const [root, setRoot] = useState("");
  const [presetId, setPresetId] = useState("other");
  const [over, setOver] = useState<Overrides>({ install: false, build: false, output: false, start: false });
  const [custom, setCustom] = useState({ install: "", build: "", output: "", start: "" });
  const [containerPort, setContainerPort] = useState<number | null>(null);
  const [hostname, setHostname] = useState("");
  const [picked, setPicked] = useState<Mode | null>(null);
  const [previews, setPreviews] = useState(true);
  const [healthPath, setHealthPath] = useState("");
  const [autoDeploy, setAutoDeploy] = useState(true);
  const [desktop, setDesktop] = useState(false);
  const [env, setEnv] = useState<EnvVar[]>([]);
  const [pickRoot, setPickRoot] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [created, setCreated] = useState<string | null>(null);

  // inspeciona o repositório / pasta
  useEffect(() => {
    api.frameworks().then(setPresets).catch(() => {});
    api
      .inspect(source === "local" ? { source_type: "local", local_path: localPath } : { source_type: source, repo_url: repo, branch: params.get("branch") ?? undefined })
      .then((r) => {
        setInfo(r);
        setRoot(r.suggested_root);
        if (r.branch) setBranch(r.branch);
      })
      .catch((e) => setInspectError(errorText(e)));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [source, repo, localPath]);

  const dir = useMemo(() => info?.dirs.find((d) => d.path === root) ?? null, [info, root]);
  const detection = dir?.detection ?? null;

  // quando a pasta muda, o preset (e o nome, se ninguém mexeu nele) acompanham
  const [nameTouched, setNameTouched] = useState(false);
  useEffect(() => {
    if (!info) return;
    if (!nameTouched) setName(root ? root.split("/").pop()! : info.suggested_name);
    setPresetId(detection?.framework ?? "other");
    setOver({ install: false, build: false, output: false, start: false });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [detection, info, root]);

  const preset = presets.find((p) => p.id === presetId);
  const defaults = preset ? defaultsFor(preset, detection) : null;
  const base = defaults?.driver ?? "native";
  // só o que funciona para esta pasta; a primeira opção é a sugerida
  const modes: Mode[] =
    base === "static"
      ? ["static"]
      : [
          ...(dir?.compose && !dir.dockerfile ? (["compose"] as const) : []),
          ...(base === "container" || preset?.container_ready || dir?.dockerfile ? (["container"] as const) : []),
          ...(dir?.compose && dir.dockerfile ? (["compose"] as const) : []),
          ...(base === "native" ? (["native"] as const) : []),
        ];
  // sem Docker neste servidor, container continua na lista mas não é a sugestão
  const suggested = (!info?.container_engine && modes.includes("native") ? "native" : modes[0]) ?? "native";
  const mode = picked && modes.includes(picked) ? picked : suggested;
  const driver: DriverKind = mode === "compose" ? "container" : mode;

  useEffect(() => {
    setPicked(null);
    setContainerPort(defaults?.container_port ?? null);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [presetId, detection]);
  // a imagem gerada recebe a porta em $PORT: qualquer uma serve
  const port = containerPort ?? (mode === "container" && !dir?.dockerfile ? 3000 : null);

  const value = (k: keyof Overrides, def: string) => (over[k] ? custom[k] : def);

  const deploy = async () => {
    if (!defaults) return;
    setBusy(true);
    setError(null);
    const input: ProjectInput = {
      name: name.trim(),
      driver,
      source_type: source,
      repo_url: source === "local" ? null : repo,
      branch: branch || "main",
      local_path: source === "local" ? localPath : null,
      root_dir: root,
      install_cmd: value("install", defaults.install_cmd) || null,
      build_cmd: value("build", defaults.build_cmd) || null,
      start_cmd: value("start", defaults.start_cmd) || null,
      output_dir: value("output", defaults.output_dir) || (driver === "static" ? "dist" : "."),
      dockerfile_path: mode === "compose" ? dir!.compose! : "Dockerfile",
      container_port: driver === "container" ? port : null,
      hostname: hostname.trim() || null,
      health_path: healthPath.trim() || null,
      auto_deploy: source === "local" ? false : autoDeploy,
      desktop_session: driver === "native" && desktop,
      framework: presetId,
      cpu_limit: null,
      memory_limit_mb: null,
      previews_enabled: source !== "local" && autoDeploy && driver !== "native" && previews,
    };
    try {
      const project = await api.createProject(input);
      try {
        const vars = env.filter((v) => v.key);
        if (vars.length) await api.setEnv(project.id, vars);
        nav(`/deployments/${(await api.deploy(project.id)).id}`);
      } catch (e) {
        // o projeto já existe: insistir daqui criaria outro
        setCreated(project.slug);
        throw e;
      }
    } catch (e) {
      setError(errorText(e));
      setBusy(false);
    }
  };

  const missingStart = driver === "native" && !value("start", defaults?.start_cmd ?? "");
  const missingPort = driver === "container" && !port;

  return (
    <div className="mx-auto max-w-2xl">
      <Card className="p-8 max-sm:p-5">
        <h1 className="text-[22px] leading-7 font-semibold tracking-[-0.02em]">Novo projeto</h1>

        <div className="mt-6 rounded-inner bg-raised px-4 py-3">
          <p className="text-xs text-fg3">{source === "local" ? "Pasta deste servidor" : source === "github" ? "Importando do GitHub" : "Importando repositório Git"}</p>
          <div className="mt-1 flex flex-wrap items-center gap-x-3 gap-y-1 text-sm">
            {source === "local" ? (
              <span className="inline-flex items-center gap-2 font-mono text-[13px]">
                <FolderOpen size={16} strokeWidth={1.5} className="text-fg3" />
                {localPath}
              </span>
            ) : (
              <>
                <span className="inline-flex items-center gap-2 font-medium">
                  <GitBranch size={16} strokeWidth={1.5} className="text-fg3" />
                  {repoLabel(repo)}
                </span>
                {branch && <span className="font-mono text-[13px] text-fg2">{branch}</span>}
                {info?.commit && <span className="font-mono text-xs text-fg3">{shortSha(info.commit)}</span>}
              </>
            )}
          </div>
        </div>

        {inspectError ? (
          <div className="mt-6 space-y-4">
            <ErrorNote>{inspectError}</ErrorNote>
            <Button onClick={() => nav("/new")}>Voltar</Button>
          </div>
        ) : !info || !defaults ? (
          <div className="mt-8 space-y-4">
            <Skeleton className="h-9" />
            <Skeleton className="h-9" />
            <Skeleton className="h-24" />
            <p className="text-[13px] text-fg3">Lendo o repositório e detectando o framework</p>
          </div>
        ) : (
          <div className="mt-8 space-y-6">
            <div className={cx("grid gap-4 max-sm:grid-cols-1", source !== "local" && "grid-cols-2")}>
              <Field label="Nome do projeto">
                <Input
                  value={name}
                  onChange={(e) => {
                    setNameTouched(true);
                    setName(e.target.value);
                  }}
                />
              </Field>
              {source !== "local" && (
                <Field label="Branch de produção">
                  <Input mono value={branch} onChange={(e) => setBranch(e.target.value)} />
                </Field>
              )}
            </div>

            <div className="h-px bg-line" />

            <div className="grid grid-cols-2 gap-4 max-sm:grid-cols-1">
              <Field label="Pasta raiz">
                <button
                  type="button"
                  onClick={() => setPickRoot(true)}
                  className="flex h-10 w-full items-center gap-2 rounded-field border border-line-strong/70 bg-surface px-3 text-left font-mono text-[13px] hover:border-accent"
                >
                  <Folder size={16} strokeWidth={1.5} className="shrink-0 text-fg3" />
                  <span className="truncate">./{root}</span>
                  <span className="ml-auto font-sans text-xs text-fg3">Alterar</span>
                </button>
              </Field>
              <Field label="Framework">
                <div className="flex items-center gap-2">
                  <FrameworkMark id={presetId} size={24} className="shrink-0" />
                  <Select value={presetId} onChange={setPresetId} className="flex-1">
                    {groupByLanguage(presets).map(([lang, list]) => (
                      <optgroup key={lang} label={lang}>
                        {list.map((p) => (
                          <option key={p.id} value={p.id}>
                            {p.name}
                            {p.id === detection?.framework ? " (detectado)" : ""}
                          </option>
                        ))}
                      </optgroup>
                    ))}
                  </Select>
                </div>
              </Field>
            </div>

            {modes.length > 1 ? (
              <fieldset>
                <legend className="mb-2 text-[13px] text-fg2">Como roda</legend>
                <div className="space-y-2">
                  {modes.map((m) => (
                    <label key={m} className={cx("flex cursor-pointer items-start gap-3 rounded-inner border px-4 py-3 text-sm", mode === m ? "border-accent bg-soft" : "border-line hover:bg-raised/50")}>
                      <input type="radio" name="mode" checked={mode === m} onChange={() => setPicked(m)} className="mt-0.5 size-4 accent-[var(--c-primary)]" />
                      <span>
                        {MODE[m].label}
                        {m === suggested && <span className="ml-2 text-xs text-fg3">sugerido</span>}
                        <span className="block text-xs text-fg3">
                          {m === "compose" ? <span className="font-mono">{dir?.compose}</span> : m === "container" && dir?.dockerfile ? "Com o Dockerfile do repositório" : MODE[m].hint}
                        </span>
                      </span>
                    </label>
                  ))}
                </div>
              </fieldset>
            ) : (
              <p className="-mt-2 text-[13px] text-fg2">
                Roda como <span className="text-fg">{driverLabel[driver].toLowerCase()}</span>
              </p>
            )}
            {driver === "container" && !info.container_engine && (
              <p className="text-[13px] text-warn">
                O Docker não respondeu neste servidor, então o deploy vai falhar.{" "}
                <Link to="/settings/server" className="underline">
                  Ver diagnóstico
                </Link>
              </p>
            )}
            {defaults.note && <p className="text-[13px] text-fg3">{defaults.note}</p>}

            <Disclosure title="Build e saída">
              <OverrideField
                label="Comando de instalação"
                emptyLabel={preset?.language === "Python" ? "automático: cria .venv e instala o requirements.txt" : undefined}
                def={defaults.install_cmd} on={over.install} v={custom.install} set={(on, v) => { setOver({ ...over, install: on }); setCustom({ ...custom, install: v }); }} />
              <OverrideField label="Comando de build" def={defaults.build_cmd} on={over.build} v={custom.build} set={(on, v) => { setOver({ ...over, build: on }); setCustom({ ...custom, build: v }); }} />
              {driver === "static" && (
                <OverrideField label="Pasta de saída" def={defaults.output_dir} on={over.output} v={custom.output} set={(on, v) => { setOver({ ...over, output: on }); setCustom({ ...custom, output: v }); }} />
              )}
              {(mode === "native" || (mode === "container" && !dir?.dockerfile)) && (
                <OverrideField
                  label="Comando de início"
                  hint="$PORT vira a porta do app"
                  def={defaults.start_cmd}
                  on={over.start || !defaults.start_cmd}
                  v={custom.start}
                  set={(on, v) => { setOver({ ...over, start: on }); setCustom({ ...custom, start: v }); }}
                />
              )}
              {driver === "container" && (
                <Field label="Porta do app dentro do container" hint={mode === "compose" ? "A porta que o serviço web escuta" : dir?.dockerfile ? "Lida do EXPOSE do Dockerfile quando existe" : "O app recebe esta porta em $PORT"}>
                  <Input mono type="number" min={1} max={65535} placeholder={port ? String(port) : ""} value={containerPort ?? ""} onChange={(e) => setContainerPort(e.target.value ? Number(e.target.value) : null)} />
                </Field>
              )}
              {driver !== "static" && (
                <Field label="Healthcheck (opcional)" hint="O deploy só fica ativo quando esta rota responder 2xx">
                  <Input mono placeholder="/health" value={healthPath} onChange={(e) => setHealthPath(e.target.value)} />
                </Field>
              )}
            </Disclosure>

            <Disclosure title="Variáveis de ambiente">
              <EnvEditor environments={source !== "local"} value={env} onChange={setEnv} />
            </Disclosure>

            <Disclosure title="Domínio e execução">
              <Field label="Domínio (opcional)" hint="Você pode adicionar outros depois, em Domínios">
                <Input mono placeholder="app.cliente.com.br" value={hostname} onChange={(e) => setHostname(e.target.value)} />
              </Field>
              {source !== "local" && (
                <Checkbox checked={autoDeploy} onChange={setAutoDeploy}>
                  Deploy automático a cada push em <span className="font-mono text-[13px]">{branch || "main"}</span>
                </Checkbox>
              )}
              {source !== "local" && autoDeploy && driver !== "native" && (
                <Checkbox checked={previews} onChange={setPreviews}>
                  Preview automático das outras branches e pull requests
                </Checkbox>
              )}
              {driver === "native" && (
                <Checkbox checked={desktop} onChange={setDesktop}>
                  Rodar na sessão do usuário (Windows)
                  <span className="block text-xs text-fg3">Para Brave visível, Playwright com janela e automação do Office</span>
                </Checkbox>
              )}
            </Disclosure>

            {error && <ErrorNote>{error}</ErrorNote>}
            {missingStart && <p className="text-[13px] text-err">Informe o comando de início</p>}
            {missingPort && <p className="text-[13px] text-err">Informe a porta do app dentro do container</p>}

            {created ? (
              <Button variant="primary" size="lg" className="w-full" onClick={() => nav(`/projects/${created}/settings`)}>
                O projeto foi criado. Abrir configurações
              </Button>
            ) : (
              <Button variant="primary" size="lg" className="w-full" disabled={busy || !name.trim() || missingStart || missingPort} onClick={deploy}>
                {busy ? "Criando projeto" : "Deploy"}
              </Button>
            )}
          </div>
        )}
      </Card>

      {pickRoot && info && (
        <RootPicker
          info={info}
          title={source === "local" ? localPath : repoLabel(repo)}
          local={source === "local"}
          value={root}
          onClose={() => setPickRoot(false)}
          onPick={(p) => {
            setRoot(p);
            setPickRoot(false);
          }}
        />
      )}
    </div>
  );
}

function OverrideField({ label, hint, emptyLabel, def, on, v, set }: { label: string; hint?: string; emptyLabel?: string; def: string; on: boolean; v: string; set: (on: boolean, v: string) => void }) {
  return (
    <Field label={label} hint={hint}>
      <div className="flex items-center gap-3">
        <Input mono value={on ? v : def} placeholder={on ? def || "vazio" : emptyLabel ?? "nenhum"} disabled={!on} onChange={(e) => set(true, e.target.value)} />
        <Switch label={`Personalizar ${label.toLowerCase()}`} checked={on} onChange={(c) => set(c, c ? v || def : v)} />
      </div>
    </Field>
  );
}

function RootPicker({ info, title, local, value, onClose, onPick }: { info: InspectResult; title: string; local: boolean; value: string; onClose: () => void; onPick: (p: string) => void }) {
  const [sel, setSel] = useState(value);
  return (
    <Modal
      title="Pasta raiz"
      description="Escolha a pasta com o código do projeto. Em monorepos, cada app pode virar um projeto separado."
      onClose={onClose}
      footer={
        <>
          <Button onClick={onClose}>Cancelar</Button>
          <Button variant="primary" onClick={() => onPick(sel)}>
            Continuar
          </Button>
        </>
      }
    >
      <p className="flex items-center gap-2 px-6 pb-3 text-sm font-medium">
        {local ? <FolderOpen size={16} strokeWidth={1.5} className="text-fg3" /> : <GitBranch size={16} strokeWidth={1.5} className="text-fg3" />}
        {title}
      </p>
      <ul className="border-t border-line">
        {info.dirs.map((d) => {
          const depth = d.path ? d.path.split("/").length : 0;
          const label = d.path ? d.path.split("/").pop() : `${info.suggested_name} (raiz)`;
          return (
            <li key={d.path}>
              <label
                className={cx("flex h-12 cursor-pointer items-center gap-3 border-b border-line pr-6 text-sm hover:bg-raised/60", sel === d.path && "bg-raised")}
                style={{ paddingLeft: 24 + depth * 20 }}
              >
                <input type="radio" name="root" checked={sel === d.path} onChange={() => setSel(d.path)} className="size-4 accent-[var(--c-primary)]" />
                <span className={cx("truncate", sel === d.path ? "font-medium text-fg" : "text-fg2")}>{label}</span>
                {d.detection && (
                  <span className="ml-auto flex shrink-0 items-center gap-2 text-xs text-fg3">
                    {d.detection.name}
                    <FrameworkMark id={d.detection.framework} size={24} />
                  </span>
                )}
              </label>
            </li>
          );
        })}
      </ul>
    </Modal>
  );
}
