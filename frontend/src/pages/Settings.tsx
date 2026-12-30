import { Cloud, FolderGit2, LogOut, Moon, RefreshCw, Server, SlidersHorizontal, Sun, UserRound, Wrench } from "lucide-react";
import { useEffect, useState } from "react";
import { NavLink, Outlet, useNavigate } from "react-router";
import { toast } from "sonner";
import { CheckList, ToolList } from "../components/Checks";
import { CloudflareForm } from "../components/CloudflareForm";
import { Uninstall } from "../components/Uninstall";
import { Button, Card, Code, ConfirmButton, cx, ErrorNote, Field, Input, Note, PageTitle, PasswordInput, Section, Select, Skeleton, SwitchRow, Tabs } from "../components/ui";
import { api, type ServerSettings } from "../lib/api";
import { useAction, useApi, useTheme } from "../lib/hooks";
import { useServer } from "../lib/server";

const PAGES = [
  { to: "", label: "Geral", end: true, icon: SlidersHorizontal },
  { to: "github", label: "GitHub", icon: FolderGit2 },
  { to: "cloudflare", label: "Cloudflare", icon: Cloud },
  { to: "tools", label: "Ferramentas", icon: Wrench },
  { to: "updates", label: "Atualizações", icon: RefreshCw },
  { to: "server", label: "Servidor", icon: Server },
  { to: "account", label: "Conta", icon: UserRound },
];

export function SettingsLayout() {
  const { update } = useServer();
  return (
    <div className="space-y-6">
      <PageTitle title="Configurações" />
      <div className="lg:hidden">
        <Tabs items={PAGES} />
      </div>
      <div className="grid grid-cols-[200px_minmax(0,720px)] gap-10 max-lg:grid-cols-1">
        <nav aria-label="Configurações" className="space-y-0.5 max-lg:hidden">
          {PAGES.map(({ to, label, end, icon: Icon }) => (
            <NavLink key={label} to={to} end={end} className={({ isActive }) => cx("flex h-9 items-center gap-3 rounded-lg px-3 text-sm font-medium transition-colors", isActive ? "bg-raised text-fg" : "text-fg2 hover:text-fg")}>
              <Icon size={16} strokeWidth={1.75} />
              {label}
              {to === "updates" && update?.available && <span className="ml-auto size-2 rounded-full bg-primary" aria-label="Há versão nova" />}
            </NavLink>
          ))}
        </nav>
        <div className="min-w-0">
          <Outlet />
        </div>
      </div>
    </div>
  );
}

// ---------------------------------------------------------------- geral

export function GeneralSettings() {
  const load = useApi(api.settings, []);
  const info = useApi(api.systemInfo, []);
  const [f, setF] = useState<ServerSettings | null>(null);
  const { reloadAuth } = useServer();
  const { busy, error, run } = useAction();
  useEffect(() => setF(load.data), [load.data]);

  if (load.error) return <ErrorNote>{load.error}</ErrorNote>;
  if (!f) return <Skeleton className="h-72" />;
  const set = (p: Partial<ServerSettings>) => setF({ ...f, ...p });

  return (
    <div className="space-y-6">
      <form
        onSubmit={async (e) => {
          e.preventDefault();
          const { server_name, public_url, preview_domain, log_retention_days } = f;
          if (await run("save", async () => load.setData(await api.saveSettings({ server_name, public_url, preview_domain, log_retention_days })))) {
            toast.success("Configurações salvas");
            reloadAuth();
          }
        }}
      >
        <Section
          title="Servidor"
          action={
            <Button type="submit" size="sm" variant="primary" disabled={!!busy}>
              {busy ? "Salvando" : "Salvar"}
            </Button>
          }
        >
          <div className="space-y-5">
            {error && <ErrorNote>{error}</ErrorNote>}
            <Field label="Nome">
              <Input maxLength={40} value={f.server_name} onChange={(e) => set({ server_name: e.target.value })} />
            </Field>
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
                <Code>{`http://${info.data.listen}`}</Code>
              </div>
            )}
          </div>
        </Section>
      </form>
      <BackupSettings />
    </div>
  );
}

function BackupSettings() {
  const load = useApi(api.settings, []);
  const { error, run } = useAction();
  const save = (p: Partial<ServerSettings>) => run("save", async () => load.setData(await api.saveSettings(p)));
  const s = load.data;
  return (
    <Section title="Backup">
      {error && <ErrorNote>{error}</ErrorNote>}
      {!s ? (
        <Skeleton className="h-16" />
      ) : (
        <div className="divide-y divide-line">
          <SwitchRow title="Fazer um backup por dia" checked={s.auto_backup} onChange={(v) => save({ auto_backup: v })}>
            Banco, chave dos segredos e rustberth.toml, na pasta de dados deste servidor. Para restaurar, use <code className="font-mono">rustberth backup restore</code> ou o aplicativo
          </SwitchRow>
          {s.auto_backup && (
            <div className="flex items-center justify-between gap-6 pt-3.5">
              <p className="text-sm">Guardar os últimos</p>
              <Select label="Backups guardados" className="w-28" value={String(s.backup_keep)} onChange={(v) => save({ backup_keep: Number(v) })}>
                {[...new Set([3, 7, 14, 30, 90, s.backup_keep])].sort((a, b) => a - b).map((n) => (
                  <option key={n} value={n}>
                    {n}
                  </option>
                ))}
              </Select>
            </div>
          )}
        </div>
      )}
    </Section>
  );
}

// ---------------------------------------------------------------- ferramentas

export function ToolSettings() {
  return (
    <Section title="Ferramentas de build" description="Usadas só pelos builds e processos do RustBerth. O que já está instalado no sistema não muda." flush>
      <ToolList />
    </Section>
  );
}

// ---------------------------------------------------------------- cloudflare

export function CloudflareSettings() {
  const st = useApi(api.cloudflare, []);
  const s = st.data;
  if (!s) return st.error ? <ErrorNote>{st.error}</ErrorNote> : <Skeleton className="h-64" />;
  if (!s.connected) {
    return (
      <Section title="Conectar Cloudflare" description="Cada domínio e preview ganha rota, DNS e HTTPS sozinho, pelo túnel deste servidor">
        <CloudflareForm
          onDone={() => {
            toast.success("Cloudflare conectada");
            st.reload();
          }}
        />
      </Section>
    );
  }
  return (
    <div className="space-y-6">
      <Section title="Cloudflare conectada" flush>
        <dl className="divide-y divide-line px-5 text-[13px]">
          <Row label="Conta">
            <span className="font-mono break-all">{s.account_id}</span>
          </Row>
          <Row label="Túnel">
            <span className="font-mono break-all">{s.tunnel_id}</span>
          </Row>
        </dl>
      </Section>
      {s.from_file ? (
        <Note>
          Esta conexão está no <code className="font-mono">rustberth.toml</code>. Para trocar, edite o arquivo e reinicie o serviço.
        </Note>
      ) : (
        <Section title="Desconectar">
          <div className="flex flex-wrap items-center justify-between gap-4">
            <p className="max-w-md text-sm text-fg2">Os domínios já publicados continuam funcionando. Os novos passam a ser publicados à mão.</p>
            <ConfirmButton
              variant="danger"
              title="Desconectar a Cloudflare?"
              confirm="Desconectar"
              effect="O token é apagado deste servidor. As rotas e o DNS que já existem ficam na Cloudflare e, se você remover um domínio daqui, precisa apagá-los lá."
              onConfirm={async () => {
                await api.disconnectCloudflare();
                await st.reload();
              }}
            >
              Desconectar
            </ConfirmButton>
          </div>
        </Section>
      )}
    </div>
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
        flush
        action={
          <Button size="sm" variant="ghost" disabled={checks.loading} onClick={() => checks.reload()}>
            Verificar de novo
          </Button>
        }
      >
        {checks.data ? <CheckList checks={checks.data} /> : !checks.error && <Skeleton className="m-4 h-60" />}
      </Section>

      <Section
        title="Instalação"
        flush
        description={
          <>
            Para mudar algo, edite o <code className="font-mono text-fg">rustberth.toml</code> e reinicie o serviço
          </>
        }
      >
        {i ? (
          <dl className="divide-y divide-line px-5 text-[13px] max-sm:px-4">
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
          <Skeleton className="m-4 h-72" />
        )}
      </Section>

      <Uninstall />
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
  const { busy, error, setError, run } = useAction();

  return (
    <div className="space-y-6">
      <form
        onSubmit={async (e) => {
          e.preventDefault();
          if (next !== repeat) return setError("As senhas novas não são iguais");
          if (await run("senha", () => api.changePassword(current, next))) {
            toast.success("Senha trocada");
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
              <PasswordInput autoComplete="current-password" value={current} onChange={(e) => setCurrent(e.target.value)} />
            </Field>
            <Field label="Senha nova" hint="Pelo menos 10 caracteres">
              <PasswordInput autoComplete="new-password" value={next} onChange={(e) => setNext(e.target.value)} />
            </Field>
            <Field label="Repita a senha nova">
              <PasswordInput autoComplete="new-password" value={repeat} onChange={(e) => setRepeat(e.target.value)} />
            </Field>
            {error && <ErrorNote>{error}</ErrorNote>}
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
