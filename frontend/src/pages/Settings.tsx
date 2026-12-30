import { Check, LogOut, Minus, Moon, Sun, X } from "lucide-react";
import { useEffect, useState } from "react";
import { Outlet, useNavigate } from "react-router";
import { Button, Card, Code, ErrorNote, Field, Input, PageTitle, Section, Skeleton, Tabs } from "../components/ui";
import { api, type ServerSettings, type Toolchain } from "../lib/api";
import { useAction, useApi, useTheme } from "../lib/hooks";

export function SettingsLayout() {
  return (
    <div className="max-w-3xl space-y-6">
      <PageTitle title="Configurações" />
      <Tabs
        items={[
          { to: "", label: "Geral", end: true },
          { to: "github", label: "GitHub" },
          { to: "tools", label: "Ferramentas" },
          { to: "server", label: "Servidor" },
          { to: "account", label: "Conta" },
        ]}
      />
      <Outlet />
    </div>
  );
}

// ---------------------------------------------------------------- geral

export function GeneralSettings() {
  const load = useApi(api.settings, []);
  const info = useApi(api.systemInfo, []);
  const [f, setF] = useState<ServerSettings | null>(null);
  const [saved, setSaved] = useState(false);
  const { busy, error, run } = useAction();
  useEffect(() => setF(load.data), [load.data]);

  if (load.error) return <ErrorNote>{load.error}</ErrorNote>;
  if (!f) return <Skeleton className="h-72" />;
  const set = (p: Partial<ServerSettings>) => {
    setSaved(false);
    setF({ ...f, ...p });
  };

  return (
    <form
      onSubmit={async (e) => {
        e.preventDefault();
        setSaved(await run("save", async () => load.setData(await api.saveSettings(f))));
      }}
    >
      <Section
        title="Endereços e logs"
        action={
          <div className="flex items-center gap-3">
            {saved && <span className="text-[13px] text-fg2">Salvo</span>}
            <Button type="submit" size="sm" variant="primary" disabled={!!busy}>
              Salvar
            </Button>
          </div>
        }
      >
        <div className="space-y-5">
          {error && <ErrorNote>{error}</ErrorNote>}
          <Field label="Endereço público do painel" hint="Onde o GitHub entrega os avisos de push e para onde apontam os links nos pull requests. Vazio: só deploy manual.">
            <Input mono placeholder="https://painel.cliente.com.br" value={f.public_url ?? ""} onChange={(e) => set({ public_url: e.target.value || null })} />
          </Field>
          <Field
            label="Domínio dos previews"
            hint={
              <>
                Cada branch ganha um endereço como <span className="font-mono">app-branch.{f.preview_domain || "cliente.com.br"}</span>. Vazio: previews só na porta local do servidor.
              </>
            }
          >
            <Input mono placeholder="cliente.com.br" value={f.preview_domain ?? ""} onChange={(e) => set({ preview_domain: e.target.value || null })} />
          </Field>
          <Field label="Guardar logs por (dias)">
            <Input mono type="number" min={1} max={3650} className="max-w-32" value={f.log_retention_days || ""} onChange={(e) => set({ log_retention_days: Number(e.target.value) })} />
          </Field>
          {info.data && !info.data.cloudflare && (
            <div className="space-y-2 text-[13px] text-fg2">
              <p>Sem Cloudflare Tunnel configurado, encaminhe o endereço do painel para:</p>
              <Code>http://{info.data.listen}</Code>
            </div>
          )}
        </div>
      </Section>
    </form>
  );
}

// ---------------------------------------------------------------- ferramentas

export function ToolSettings() {
  const tools = useApi(api.toolchains, [], 3000);
  const { busy, error, run } = useAction();
  const install = (t: Toolchain, version?: string) =>
    run(t.id, async () => {
      await api.installToolchain(t.id, version);
      await tools.reload();
    });

  return (
    <Section title="Ferramentas de build" description="Usadas só pelos builds e processos do RustBerth. O que já está instalado no sistema não muda.">
      {(error || tools.error) && <ErrorNote>{error ?? tools.error}</ErrorNote>}
      {!tools.data && !tools.error && <Skeleton className="h-52" />}
      <ul className="-my-4 divide-y divide-line">
        {tools.data?.map((t) => {
          const newer = t.installed && t.latest && t.latest !== t.installed ? t.latest : null;
          return (
            <li key={t.id} className="flex flex-wrap items-center justify-between gap-x-4 gap-y-3 py-4">
              <div className="min-w-0 flex-1 basis-52 text-[13px]">
                <p className="text-sm font-medium">{t.name}</p>
                <p className="mt-1 text-fg2">
                  {t.installed ? (
                    <>
                      Versão <span className="font-mono text-fg">{t.installed}</span>
                    </>
                  ) : t.in_use ? (
                    <>
                      Usando a do sistema, <span className="font-mono text-fg">{t.in_use}</span>
                    </>
                  ) : (
                    "Não instalado"
                  )}
                </p>
                {t.note && <p className="mt-1 text-xs text-fg3">{t.note}</p>}
                {t.error && <p className="mt-2 break-words text-err">{t.error}</p>}
              </div>
              {t.installing ? (
                <span className="flex items-center gap-2 text-[13px] text-fg2">
                  <span className="dot-live size-2 rounded-full bg-accent" />
                  Instalando
                </span>
              ) : newer ? (
                <Button size="sm" disabled={!!busy} onClick={() => install(t, newer)}>
                  Atualizar para {newer}
                </Button>
              ) : t.installed ? (
                <span className="text-[13px] text-fg3">{t.latest ? "Atualizado" : ""}</span>
              ) : (
                <Button size="sm" disabled={!!busy} onClick={() => install(t)}>
                  Instalar {t.pinned}
                </Button>
              )}
            </li>
          );
        })}
      </ul>
    </Section>
  );
}

// ---------------------------------------------------------------- servidor

export function ServerInfo() {
  const info = useApi(api.systemInfo, []);
  const checks = useApi(api.doctor, []);
  const i = info.data;

  return (
    <div className="space-y-6">
      {(info.error || checks.error) && <ErrorNote>{info.error ?? checks.error}</ErrorNote>}
      <Section
        title="Diagnóstico"
        action={
          <Button size="sm" disabled={checks.loading} onClick={() => checks.reload()}>
            Verificar de novo
          </Button>
        }
      >
        {checks.data ? (
          <ul className="-my-4 divide-y divide-line text-[13px]">
            {checks.data.map((c) => (
              <li key={c.name} className="grid grid-cols-[1.25rem_7rem_minmax(0,1fr)] items-start gap-3 py-3.5 max-sm:grid-cols-[1.25rem_minmax(0,1fr)]">
                {c.ok ? (
                  <Check size={16} strokeWidth={1.75} className="mt-0.5 text-ok" aria-label="Certo" />
                ) : c.required ? (
                  <X size={16} strokeWidth={1.75} className="mt-0.5 text-err" aria-label="Faltando" />
                ) : (
                  <Minus size={16} strokeWidth={1.75} className="mt-0.5 text-fg3" aria-label="Opcional" />
                )}
                <span className="font-medium">{c.name}</span>
                <span className="min-w-0 max-sm:col-start-2">
                  <span className="block font-mono text-xs break-words text-fg2">{c.detail}</span>
                  <span className="mt-0.5 block text-xs text-fg3">Para {c.needed_for}</span>
                  {!c.ok && c.fix && <span className="mt-1.5 block break-words text-fg">{c.fix}</span>}
                </span>
              </li>
            ))}
          </ul>
        ) : (
          !checks.error && <Skeleton className="h-60" />
        )}
      </Section>

      <Section
        title="Instalação"
        description={
          <>
            Para mudar algo, edite o <code className="font-mono text-fg">rustberth.toml</code> e reinicie o serviço
          </>
        }
      >
        {i ? (
          <dl className="-my-4 divide-y divide-line text-[13px]">
            <Row label="Versão">
              <span className="font-mono">v{i.version}</span> <span className="text-fg3">({i.os})</span>
            </Row>
            <Row label="Painel e API">
              <span className="font-mono">{i.listen}</span>
            </Row>
            <Row label="Domínios (proxy)">
              <span className="font-mono">{i.proxy_listen}</span>
            </Row>
            <Row label="Portas dos projetos">
              <span className="font-mono tabular-nums">
                {i.port_range[0]} a {i.port_range[1]}
              </span>
            </Row>
            {i.os === "windows" && (
              <Row label="Agente desktop">
                <span className="font-mono">{i.agent_listen}</span>
              </Row>
            )}
            <Row label="Dados">
              <span className="font-mono break-all">{i.data_dir}</span>
            </Row>
            <Row label="Versões guardadas">{i.keep_releases} por projeto</Row>
            <Row label="Containers">
              <span className="font-mono">{i.container_command}</span>
            </Row>
            <Row label="Cloudflare Tunnel">
              {i.cloudflare ? <span className="font-mono break-all">{i.cloudflare.tunnel_id}</span> : <span className="text-fg3">Não configurado</span>}
            </Row>
          </dl>
        ) : (
          <Skeleton className="h-72" />
        )}
      </Section>
    </div>
  );
}

function Row({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <div className="grid grid-cols-[12rem_minmax(0,1fr)] gap-4 py-3.5 max-sm:grid-cols-1 max-sm:gap-1">
      <dt className="text-fg3">{label}</dt>
      <dd>{children}</dd>
    </div>
  );
}

// ---------------------------------------------------------------- conta

export function AccountSettings() {
  const nav = useNavigate();
  const auth = useApi(api.authState, []);
  const [theme, setTheme] = useTheme();
  const [current, setCurrent] = useState("");
  const [next, setNext] = useState("");
  const [repeat, setRepeat] = useState("");
  const [done, setDone] = useState(false);
  const { busy, error, setError, run } = useAction();

  return (
    <div className="space-y-6">
      <form
        onSubmit={async (e) => {
          e.preventDefault();
          setDone(false);
          if (next !== repeat) return setError("As senhas novas não são iguais");
          if (await run("senha", () => api.changePassword(current, next))) {
            setDone(true);
            setCurrent("");
            setNext("");
            setRepeat("");
          }
        }}
      >
        <Section title="Trocar senha" description="As outras sessões abertas com este usuário são encerradas">
          <div className="max-w-sm space-y-4">
            <input type="text" autoComplete="username" value={auth.data?.user ?? ""} readOnly hidden />
            <Field label="Senha atual">
              <Input type="password" autoComplete="current-password" value={current} onChange={(e) => setCurrent(e.target.value)} />
            </Field>
            <Field label="Senha nova" hint="Pelo menos 10 caracteres">
              <Input type="password" autoComplete="new-password" value={next} onChange={(e) => setNext(e.target.value)} />
            </Field>
            <Field label="Repita a senha nova">
              <Input type="password" autoComplete="new-password" value={repeat} onChange={(e) => setRepeat(e.target.value)} />
            </Field>
            {error && <ErrorNote>{error}</ErrorNote>}
            {done && <p className="text-[13px] text-fg2">Senha trocada</p>}
            <Button type="submit" variant="primary" disabled={!!busy || !current || !next || !repeat}>
              Trocar senha
            </Button>
          </div>
        </Section>
      </form>

      <Card className="flex flex-wrap items-center justify-between gap-3 px-6 py-5 max-sm:px-4">
        <p className="text-sm">
          Conectado como <span className="font-medium">{auth.data?.user}</span>
        </p>
        <div className="flex flex-wrap gap-2">
          <Button icon={theme === "dark" ? <Sun size={16} strokeWidth={1.5} /> : <Moon size={16} strokeWidth={1.5} />} onClick={() => setTheme(theme === "dark" ? "light" : "dark")}>
            {theme === "dark" ? "Tema claro" : "Tema escuro"}
          </Button>
          <Button icon={<LogOut size={16} strokeWidth={1.5} />} onClick={() => api.logout().finally(() => nav("/login"))}>
            Sair
          </Button>
        </div>
      </Card>
    </div>
  );
}
