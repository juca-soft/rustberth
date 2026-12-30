import { ArrowLeft, ArrowRight, Check, CloudCog, FolderGit2, KeyRound, PartyPopper, RefreshCw, ServerCog, TriangleAlert, UserRound, Wrench } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { useEffect, useState, type ReactNode } from "react";
import { Navigate, useNavigate, useSearchParams } from "react-router";
import { CheckList, ToolList } from "../components/Checks";
import { CloudflareForm } from "../components/CloudflareForm";
import { Logo } from "../components/Logo";
import { Button, cx, ErrorNote, Field, Input, Note, PasswordInput, Section, Skeleton } from "../components/ui";
import { UpdatePrefs } from "../components/UpdatePrefs";
import { api, type ServerSettings } from "../lib/api";
import { useAction, useApi } from "../lib/hooks";
import { GithubConnectForm } from "./SettingsGithub";

const STEPS = [
  { id: "codigo", title: "Boas-vindas", icon: KeyRound },
  { id: "admin", title: "Administrador", icon: UserRound },
  { id: "servidor", title: "Servidor", icon: ServerCog },
  { id: "ambiente", title: "Ambiente", icon: Wrench },
  { id: "github", title: "GitHub", icon: FolderGit2 },
  { id: "dominios", title: "Domínios", icon: CloudCog },
  { id: "atualizacoes", title: "Atualizações", icon: RefreshCw },
  { id: "fim", title: "Tudo pronto", icon: PartyPopper },
] as const;

const SAVED = "rustberth.setup";
const FIRST_LOGGED = 2;

/** O código chega no link, depois do `#`, que não vai para nenhum servidor nem log. */
const codeFromLink = () => decodeURIComponent(location.hash.slice(1)).trim();

/** Primeiro acesso: cria o administrador e configura o servidor. Depois do administrador, tudo pode ser pulado. */
export function Setup() {
  const nav = useNavigate();
  const [params] = useSearchParams();
  const state = useApi(api.authState, []);
  const fromGithub = params.has("aviso") || params.has("erro");
  const [step, setStep] = useState(() => {
    if (fromGithub) return 4;
    const saved = Number(sessionStorage.getItem(SAVED));
    return Number.isInteger(saved) && saved > 0 && saved < STEPS.length ? saved : 0;
  });
  const [dir, setDir] = useState(1);
  const [code, setCode] = useState(codeFromLink);

  const a = state.data;
  // quem já tem sessão não volta ao cadastro, e quem não tem não passa dele
  const now = !a ? step : a.user ? Math.max(step, FIRST_LOGGED) : Math.min(step, 1);
  useEffect(() => {
    if (a?.user) sessionStorage.setItem(SAVED, String(now));
  }, [now, a?.user]);

  if (state.error && !a) return <div className="mx-auto max-w-lg p-8"><ErrorNote>Não consegui falar com o servidor: {state.error}</ErrorNote></div>;
  if (!a) return null;
  if (!a.setup_required && !a.user) return <Navigate to="/login" replace />;
  if (a.onboarded) return <Navigate to="/" replace />;

  const go = (n: number) => {
    setDir(n > now ? 1 : -1);
    setStep(n);
    // recarregar a página não deve voltar ao GitHub
    if (params.size) nav("/setup", { replace: true });
  };
  const next = () => go(now + 1);
  const back = now > FIRST_LOGGED || now === 1 ? () => go(now - 1) : undefined;
  const finish = async (to: string) => {
    await api.finishOnboarding();
    sessionStorage.removeItem(SAVED);
    nav(to, { replace: true });
  };

  const props: StepProps = { next, back };
  const body = [
    <Welcome key="0" {...props} code={code} setCode={setCode} />,
    <Admin key="1" {...props} code={code} onCreated={async () => { history.replaceState(null, "", "/setup"); await state.reload(); go(2); }} />,
    <Server key="2" {...props} />,
    <Environment key="3" {...props} />,
    <Github key="4" {...props} failed={params.get("erro")} notice={params.get("aviso")} />,
    <Domains key="5" {...props} />,
    <Updates key="6" {...props} />,
    <Done key="7" {...props} finish={finish} />,
  ][now];

  return (
    <div className="flex h-full max-lg:flex-col">
      <aside className="relative flex w-[340px] shrink-0 flex-col overflow-hidden bg-[#0e1a33] p-9 text-white max-lg:w-full max-lg:p-5">
        <Waves />
        <div className="relative flex items-center gap-3">
          <Logo size={36} />
          <span className="text-lg font-semibold tracking-[-0.01em]">RustBerth</span>
          <span className="ml-auto text-[13px] text-white/75 lg:hidden">
            {now + 1} de {STEPS.length}
          </span>
        </div>
        <ol className="relative mt-14 space-y-1 max-lg:hidden">
          {STEPS.map((s, i) => {
            const Icon = s.icon;
            const done = i < now;
            return (
              <li key={s.id} aria-current={i === now ? "step" : undefined} className="relative flex h-12 items-center gap-3.5 rounded-xl px-3">
                {i === now && <motion.span layoutId="setup-step" className="absolute inset-0 rounded-xl bg-white/10" transition={{ type: "spring", bounce: 0.15, duration: 0.45 }} />}
                <span className={cx("relative flex size-7 items-center justify-center rounded-full", done ? "bg-[#4cc38a] text-[#0e1a33]" : i === now ? "bg-white text-[#0e1a33]" : "bg-white/10 text-white/70")}>
                  {done ? <Check size={15} strokeWidth={3} /> : <Icon size={15} strokeWidth={2} />}
                </span>
                <span className={cx("relative text-sm font-medium", i > now && "text-white/70")}>{s.title}</span>
              </li>
            );
          })}
        </ol>
        <div className="relative mt-4 h-1 overflow-hidden rounded-full bg-white/15 lg:hidden">
          <motion.div className="h-full rounded-full bg-white" initial={false} animate={{ width: `${((now + 1) / STEPS.length) * 100}%` }} />
        </div>
      </aside>

      <main className="scroll-thin min-h-0 min-w-0 flex-1 overflow-auto">
        <div className="mx-auto flex min-h-full w-full max-w-[640px] flex-col justify-center px-6 py-12 max-lg:justify-start max-lg:py-8 max-sm:px-4">
          <AnimatePresence mode="wait" initial={false} custom={dir}>
            <motion.div
              key={now}
              custom={dir}
              variants={{ from: (d: number) => ({ opacity: 0, x: 28 * d }), on: { opacity: 1, x: 0 }, to: (d: number) => ({ opacity: 0, x: -28 * d }) }}
              initial="from"
              animate="on"
              exit="to"
              transition={{ duration: 0.22, ease: [0.22, 1, 0.36, 1] }}
            >
              {body}
            </motion.div>
          </AnimatePresence>
        </div>
      </main>
    </div>
  );
}

interface StepProps {
  next: () => void;
  back?: () => void;
}

function Head({ title, children }: { title: string; children: ReactNode }) {
  return (
    <div className="mb-8">
      <h1 className="text-[28px] leading-9 font-semibold tracking-[-0.025em] max-sm:text-2xl">{title}</h1>
      <p className="mt-2 text-[15px] leading-6 text-fg2">{children}</p>
    </div>
  );
}

/** Rodapé do passo. `skip` aparece quando ainda não há nada para salvar. */
function Foot({ back, label = "Continuar", skip, disabled, onNext }: { back?: () => void; label?: string; skip?: boolean; disabled?: boolean; onNext?: () => void }) {
  return (
    <div className="mt-8 flex items-center justify-between gap-3">
      {back ? (
        <Button type="button" variant="ghost" size="lg" className="-ml-3 px-4" icon={<ArrowLeft size={16} strokeWidth={2} />} onClick={back}>
          Voltar
        </Button>
      ) : (
        <span />
      )}
      <Button type={onNext ? "button" : "submit"} variant={skip ? "secondary" : "primary"} size="lg" disabled={disabled} onClick={onNext}>
        {skip ? "Pular por enquanto" : label}
        <ArrowRight size={16} strokeWidth={2} />
      </Button>
    </div>
  );
}

// ---------------------------------------------------------------- passos

function Welcome({ next, code, setCode }: StepProps & { code: string; setCode: (c: string) => void }) {
  const [linked] = useState(() => !!codeFromLink());
  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        next();
      }}
    >
      <Head title="Vamos preparar este servidor">Em poucos minutos ele vai publicar seus projetos a cada push. Só o administrador é obrigatório: o resto pode ficar para depois.</Head>
      {linked ? (
        <Note>O código do link foi reconhecido.</Note>
      ) : (
        <Field
          label="Código do primeiro acesso"
          hint={
            <>
              Prova que você tem acesso ao servidor. Aparece no fim da instalação e também com <code className="font-mono text-fg">sudo rustberth link</code> (no Windows, <code className="font-mono text-fg">rustberth link</code>)
            </>
          }
        >
          <Input autoFocus mono autoComplete="off" autoCapitalize="characters" placeholder="XXXX-XXXX" value={code} onChange={(e) => setCode(e.target.value)} className="h-12 text-base tracking-[0.12em]" />
        </Field>
      )}
      <Foot disabled={!code.trim()} label="Começar" />
    </form>
  );
}

const STRENGTH = ["Curta demais", "Dá para adivinhar", "Boa", "Forte"];

/** 0 a 3: o tamanho conta mais do que a variedade. */
function strength(p: string): number {
  if (p.length < 10) return 0;
  const kinds = [/[a-z]/, /[A-Z]/, /\d/, /[^\w]|_/].filter((r) => r.test(p)).length;
  if (new Set(p).size < 5 || (p.length < 14 && kinds < 2)) return 1;
  return p.length >= 16 || (p.length >= 12 && kinds >= 3) ? 3 : 2;
}

function Admin({ back, code, onCreated }: StepProps & { code: string; onCreated: () => Promise<void> }) {
  const [user, setUser] = useState("");
  const [password, setPassword] = useState("");
  const [repeat, setRepeat] = useState("");
  const { busy, error, setError, run } = useAction();
  const level = strength(password);

  return (
    <form
      onSubmit={async (e) => {
        e.preventDefault();
        if (password !== repeat) return setError("As senhas não são iguais");
        if (await run("create", () => api.setup(user.trim(), password, code.trim()))) await onCreated();
      }}
    >
      <Head title="Crie o administrador">É com esta conta que você entra no painel. Ela existe só neste servidor.</Head>
      <div className="space-y-5">
        <Field label="Usuário">
          <Input autoFocus autoComplete="username" autoCapitalize="none" value={user} onChange={(e) => setUser(e.target.value)} />
        </Field>
        <Field label="Senha" hint={password ? undefined : "Pelo menos 10 caracteres. Uma frase curta é fácil de lembrar e difícil de adivinhar."}>
          <PasswordInput autoComplete="new-password" value={password} onChange={(e) => setPassword(e.target.value)} />
        </Field>
        {password && (
          <div className="-mt-2.5 flex items-center gap-3" aria-live="polite">
            <span className="grid flex-1 grid-cols-3 gap-1.5">
              {[1, 2, 3].map((i) => (
                <span key={i} className={cx("h-1 rounded-full transition-colors duration-200", level >= i ? (level === 1 ? "bg-warn" : "bg-ok") : "bg-raised")} />
              ))}
            </span>
            <span className="w-32 text-right text-xs text-fg2">{STRENGTH[level]}</span>
          </div>
        )}
        <Field label="Repita a senha">
          <PasswordInput autoComplete="new-password" value={repeat} onChange={(e) => setRepeat(e.target.value)} />
        </Field>
        {error && <ErrorNote>{error}</ErrorNote>}
      </div>
      <Foot back={back} label={busy ? "Criando" : "Criar administrador"} disabled={!!busy || !user.trim() || level === 0 || !repeat} />
    </form>
  );
}

/** Configurações do servidor, salvas ao sair do passo. */
function useDraft() {
  const load = useApi(api.settings, []);
  const [draft, setDraft] = useState<Partial<ServerSettings>>({});
  const action = useAction();
  return {
    ...action,
    loadError: load.error,
    value: load.data && { ...load.data, ...draft },
    set: (p: Partial<ServerSettings>) => setDraft((d) => ({ ...d, ...p })),
    save: () => action.run("save", () => api.saveSettings(draft)),
  };
}

function Server({ next, back }: StepProps) {
  const s = useDraft();
  if (!s.value) return s.loadError ? <ErrorNote>{s.loadError}</ErrorNote> : <Skeleton className="h-72" />;
  return (
    <form
      onSubmit={async (e) => {
        e.preventDefault();
        if (await s.save()) next();
      }}
    >
      <Head title="Dê um nome ao servidor">Ajuda a saber onde você está quando houver mais de um.</Head>
      <div className="space-y-5">
        <Field label="Nome">
          <Input autoFocus maxLength={40} value={s.value.server_name} onChange={(e) => s.set({ server_name: e.target.value })} />
        </Field>
        <Field label="Endereço público do painel (opcional)" hint="Se o painel já tem um domínio na internet, informe aqui. É por ele que o GitHub avisa dos pushes. Dá para preencher depois.">
          <Input mono placeholder="https://painel.cliente.com.br" value={s.value.public_url ?? ""} onChange={(e) => s.set({ public_url: e.target.value || null })} />
        </Field>
        {s.error && <ErrorNote>{s.error}</ErrorNote>}
      </div>
      <Foot back={back} disabled={!!s.busy || !s.value.server_name.trim()} />
    </form>
  );
}

/** Têm lista própria, com o botão de instalar. */
const TOOLS = ["node", "pnpm", "go", "rust"];

function Environment({ next, back }: StepProps) {
  const checks = useApi(api.doctor, []);
  const broken = checks.data?.some((c) => c.required && !c.ok);
  return (
    <>
      <Head title="Confira o ambiente">O que este servidor já tem para construir e rodar projetos. O que faltar só limita os projetos que precisam dele.</Head>
      <div className="space-y-5">
        <Section
          title="Programas"
          flush
          action={
            <Button size="sm" variant="ghost" disabled={checks.loading} onClick={() => checks.reload()}>
              Verificar de novo
            </Button>
          }
        >
          {checks.data ? <CheckList checks={checks.data.filter((c) => !TOOLS.includes(c.name))} compact /> : checks.error ? <div className="p-4"><ErrorNote>{checks.error}</ErrorNote></div> : <Skeleton className="m-4 h-32" />}
        </Section>
        <Section title="Ferramentas de build" description="Instaladas numa pasta só do RustBerth, sem mexer no sistema" flush>
          <ToolList />
        </Section>
        {broken && (
          <p className="flex gap-2 text-[13px] text-fg2">
            <TriangleAlert size={16} strokeWidth={1.75} className="mt-0.5 shrink-0 text-warn" />
            Falta algo obrigatório. Dá para seguir, mas os deploys podem falhar até você corrigir.
          </p>
        )}
      </div>
      <Foot back={back} onNext={next} />
    </>
  );
}

function Github({ next, back, failed, notice }: StepProps & { failed: string | null; notice: string | null }) {
  const st = useApi(api.github, []);
  const done = st.data?.connected;
  return (
    <>
      <Head title="Conecte o GitHub">Para escolher repositórios de uma lista, inclusive os privados, e publicar a cada push.</Head>
      <div className="space-y-5">
        {failed && <ErrorNote>A conexão não terminou: {failed}</ErrorNote>}
        {notice === "aprovacao" && <Note>Pedido enviado. Um dono da organização precisa aprovar no GitHub para os repositórios aparecerem aqui.</Note>}
        {st.error && <ErrorNote>{st.error}</ErrorNote>}
        {!st.data && !st.error && <Skeleton className="h-64" />}
        {st.data &&
          (done ? (
            <Connected>
              GitHub conectado
              {st.data.installations.length > 0 && <span className="block text-[13px] font-normal text-fg2">{st.data.installations.map((i) => i.account).join(", ")}</span>}
            </Connected>
          ) : (
            <Section title="App deste servidor">
              <GithubConnectForm s={st.data} setup />
            </Section>
          ))}
      </div>
      <Foot back={back} skip={!done} onNext={next} />
    </>
  );
}

function Domains({ next, back }: StepProps) {
  const s = useDraft();
  const cf = useApi(api.cloudflare, []);
  if (!s.value) return s.loadError ? <ErrorNote>{s.loadError}</ErrorNote> : <Skeleton className="h-72" />;
  const filled = !!s.value.preview_domain || cf.data?.connected;
  return (
    <>
      <Head title="Publique em domínios">Com o Cloudflare Tunnel, cada domínio ganha rota, DNS e HTTPS sozinho, sem abrir portas no roteador.</Head>
      <div className="space-y-5">
        <Section title="Cloudflare Tunnel">{cf.data?.connected ? <Connected>Cloudflare conectada</Connected> : cf.data ? <CloudflareForm onDone={cf.reload} /> : <Skeleton className="h-40" />}</Section>
        <Section title="Previews">
          <Field
            label="Domínio dos previews"
            hint={
              <>
                Cada branch ganha um endereço como <span className="font-mono text-fg2">app-branch.{s.value.preview_domain || "cliente.com.br"}</span>
              </>
            }
          >
            <Input mono placeholder="cliente.com.br" value={s.value.preview_domain ?? ""} onChange={(e) => s.set({ preview_domain: e.target.value || null })} />
          </Field>
        </Section>
        {s.error && <ErrorNote>{s.error}</ErrorNote>}
      </div>
      <Foot
        back={back}
        skip={!filled}
        disabled={!!s.busy}
        onNext={async () => {
          if (await s.save()) next();
        }}
      />
    </>
  );
}

/** O assistente sugere uma vez ligar as atualizações, e instalar sozinho só onde há volta automática. Voltar ao passo não desfaz a escolha da pessoa. */
let suggested = false;

function Updates({ next, back }: StepProps) {
  const s = useDraft();
  const status = useApi(api.update, []).data;
  useEffect(() => {
    if (!s.value || !status || suggested) return;
    suggested = true;
    s.set({ auto_update: status.can_roll_back, update_check: true });
  }, [s, status]);
  if (!s.value) return s.loadError ? <ErrorNote>{s.loadError}</ErrorNote> : <Skeleton className="h-72" />;
  return (
    <>
      <Head title="Mantenha o RustBerth em dia">Correções de segurança chegam por aqui. Antes de cada atualização, o banco é copiado.</Head>
      <Section title="Atualizações">
        <UpdatePrefs value={s.value} onChange={s.set} />
      </Section>
      {s.error && (
        <div className="mt-5">
          <ErrorNote>{s.error}</ErrorNote>
        </div>
      )}
      <Foot
        back={back}
        disabled={!!s.busy}
        onNext={async () => {
          if (await s.save()) next();
        }}
      />
    </>
  );
}

function Done({ back, finish }: StepProps & { finish: (to: string) => Promise<void> }) {
  const settings = useApi(api.settings, []);
  const github = useApi(api.github, []);
  const cf = useApi(api.cloudflare, []);
  const { busy, error, run } = useAction();
  const rows: [string, string, boolean][] = [
    ["Servidor", settings.data?.server_name ?? "", true],
    ["GitHub", github.data?.connected ? "Conectado" : "Depois, em Configurações", !!github.data?.connected],
    ["Cloudflare", cf.data?.connected ? "Conectada" : "Depois, em Configurações", !!cf.data?.connected],
    ["Atualizações", settings.data?.auto_update ? `Sozinhas, às ${settings.data.auto_update_hour}h` : settings.data?.update_check ? "Só aviso" : "Desligadas", !!settings.data?.update_check],
  ];
  return (
    <>
      <motion.div initial={{ scale: 0.6, opacity: 0 }} animate={{ scale: 1, opacity: 1 }} transition={{ type: "spring", bounce: 0.4, duration: 0.6 }} className="mb-6 flex size-14 items-center justify-center rounded-2xl bg-ok/15 text-ok">
        <Check size={28} strokeWidth={2.5} />
      </motion.div>
      <Head title="Servidor pronto">Agora é só trazer o primeiro projeto. O framework e os comandos são detectados.</Head>
      <Section title="Resumo" flush>
        <dl className="divide-y divide-line text-sm">
          {rows.map(([k, v, on]) => (
            <div key={k} className="flex items-center justify-between gap-4 px-5 py-3.5">
              <dt className="text-fg2">{k}</dt>
              <dd className={cx("truncate", on ? "font-medium" : "text-fg3")}>{v}</dd>
            </div>
          ))}
        </dl>
      </Section>
      {error && (
        <div className="mt-5">
          <ErrorNote>{error}</ErrorNote>
        </div>
      )}
      <div className="mt-8 flex flex-wrap items-center justify-between gap-3">
        <Button variant="ghost" size="lg" className="-ml-3 px-4" icon={<ArrowLeft size={16} strokeWidth={2} />} onClick={back}>
          Voltar
        </Button>
        <div className="flex flex-wrap gap-2">
          <Button size="lg" disabled={!!busy} onClick={() => run("fim", () => finish("/"))}>
            Ir para o painel
          </Button>
          <Button variant="primary" size="lg" disabled={!!busy} onClick={() => run("fim", () => finish("/new"))}>
            Importar projeto
          </Button>
        </div>
      </div>
    </>
  );
}

function Connected({ children }: { children: ReactNode }) {
  return (
    <div className="flex items-center gap-3 rounded-inner bg-ok/10 px-4 py-3.5 text-sm font-medium">
      <span className="flex size-6 shrink-0 items-center justify-center rounded-full bg-ok/20 text-ok">
        <Check size={14} strokeWidth={3} />
      </span>
      <span>{children}</span>
    </div>
  );
}

/** Curvas de profundidade, como numa carta náutica. */
function Waves() {
  return (
    <svg aria-hidden viewBox="0 0 340 900" preserveAspectRatio="xMidYMax slice" className="absolute inset-0 size-full" fill="none">
      {Array.from({ length: 9 }, (_, i) => (
        <path key={i} d={`M-40 ${620 + i * 38}C60 ${560 + i * 40} 130 ${690 + i * 34} 210 ${630 + i * 38}S350 ${560 + i * 42} 400 ${600 + i * 40}`} stroke="#6f9bf0" strokeOpacity={0.09 + i * 0.03} strokeWidth="1.5" />
      ))}
    </svg>
  );
}
