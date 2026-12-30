import { ExternalLink } from "lucide-react";
import { useState } from "react";
import { Link, useSearchParams } from "react-router";
import { Button, ConfirmButton, ErrorNote, Field, Input, Note, Section, Skeleton, Tag } from "../components/ui";
import { api, type GithubStatus } from "../lib/api";
import { useAction, useApi } from "../lib/hooks";

const NOTICE: Record<string, string> = {
  conectado: "GitHub conectado. Os repositórios liberados já aparecem em Novo projeto.",
  aprovacao: "Pedido enviado. Um dono da organização precisa aprovar no GitHub para os repositórios aparecerem aqui.",
};

const PERMISSIONS: [string, string][] = [
  ["Ler o código", "para clonar e fazer o build"],
  ["Escrever o resultado nos commits", "o ✓ ou ✗ ao lado de cada commit"],
  ["Comentar nos pull requests", "com o endereço do preview"],
];

export function GithubSettings() {
  const [params] = useSearchParams();
  const st = useApi(api.github, []);
  const [warnings, setWarnings] = useState<string[]>([]);
  const failed = params.get("erro");
  const notice = NOTICE[params.get("aviso") ?? ""];

  return (
    <div className="space-y-6">
      {failed && <ErrorNote>A conexão não terminou: {failed}</ErrorNote>}
      {notice && <Note>{notice}</Note>}
      {warnings.length > 0 && <ErrorNote>{warnings.join("\n")}</ErrorNote>}
      {st.error && <ErrorNote>{st.error}</ErrorNote>}
      {st.data ? (
        st.data.connected && st.data.app ? (
          <Connected s={st.data} app={st.data.app} onDisconnect={async () => {
            setWarnings((await api.disconnectGithub()).warnings);
            await st.reload();
          }} />
        ) : (
          <Connect s={st.data} />
        )
      ) : (
        !st.error && <Skeleton className="h-64" />
      )}
    </div>
  );
}

function Connect({ s }: { s: GithubStatus }) {
  return (
    <Section title="Conectar GitHub" description="O GitHub cria um App só deste servidor, e você escolhe quais repositórios ele enxerga.">
      <GithubConnectForm s={s} />
    </Section>
  );
}

/** Também usado no assistente do primeiro acesso, que já perguntou o endereço público. */
export function GithubConnectForm({ s, setup }: { s: GithubStatus; setup?: boolean }) {
  const [org, setOrg] = useState("");
  const { busy, error, run } = useAction();

  const connect = () =>
    run("connect", async () => {
      const { action, manifest } = await api.connectGithub(org.trim());
      // o GitHub só aceita o manifesto por um formulário enviado pelo navegador
      const form = document.createElement("form");
      form.method = "post";
      form.action = action;
      const field = document.createElement("input");
      field.type = "hidden";
      field.name = "manifest";
      field.value = manifest;
      form.append(field);
      document.body.append(form);
      form.submit();
    });

  return (
      <div className="space-y-6 text-sm">
        <div>
          <p className="mb-2 font-medium">O que o App pode fazer</p>
          <ul className="list-disc space-y-1 pl-5 text-fg2">
            {PERMISSIONS.map(([what, why]) => (
              <li key={what}>
                <span className="text-fg">{what}</span>, {why}
              </li>
            ))}
          </ul>
          <p className="mt-3 text-fg2">Ele não altera código nem configurações. As credenciais ficam cifradas neste servidor.</p>
        </div>
        {!s.public_url && (
          <Note>
            Sem o {setup ? "endereço público do painel" : <Link to="/settings" className="text-accent hover:underline">endereço público do painel</Link>}, o GitHub não consegue avisar dos pushes e o deploy automático não funciona. {setup ? "Se já tiver um, volte ao passo Servidor e preencha antes de conectar." : "Preencha antes de conectar: depois, é preciso desconectar e conectar de novo."}
          </Note>
        )}
        {s.fixed_token && <Note>Hoje os repositórios vêm do token gravado no rustberth.toml. O App passa a valer no lugar dele.</Note>}
        <Field label="Organização (opcional)" hint="Vazio: o App é criado na sua conta pessoal">
          <Input mono placeholder="minha-empresa" className="max-w-sm" value={org} onChange={(e) => setOrg(e.target.value)} />
        </Field>
        {error && <ErrorNote>{error}</ErrorNote>}
        <Button variant="primary" disabled={!!busy} icon={<ExternalLink size={16} strokeWidth={1.5} />} onClick={connect}>
          {busy ? "Abrindo o GitHub" : "Continuar no GitHub"}
        </Button>
      </div>
  );
}

function Connected({ s, app, onDisconnect }: { s: GithubStatus; app: NonNullable<GithubStatus["app"]>; onDisconnect: () => Promise<void> }) {
  return (
    <>
      <Section
        title="GitHub conectado"
        description={
          <>
            Pelo App{" "}
            <a href={app.html_url} target="_blank" rel="noreferrer" className="text-accent hover:underline">
              {app.slug}
            </a>
          </>
        }
        action={
          <a href={app.install_url} target="_blank" rel="noreferrer">
            <Button size="sm" icon={<ExternalLink size={14} strokeWidth={1.5} />}>
              Adicionar repositórios
            </Button>
          </a>
        }
      >
        <div className="space-y-4 text-sm">
          {s.error && <ErrorNote>{s.error}</ErrorNote>}
          {!app.webhook && <Note>Este App foi criado sem endereço público, então não há deploy automático por push. Para ligar, preencha o endereço em Geral, desconecte e conecte de novo.</Note>}
          {s.installations.length === 0 && !s.error ? (
            <p className="text-fg2">Nenhuma conta liberou repositórios ainda. Use "Adicionar repositórios" para escolher.</p>
          ) : (
            <ul className="-my-3 divide-y divide-line">
              {s.installations.map((i) => (
                <li key={i.account} className="flex flex-wrap items-center gap-3 py-3">
                  <span className="font-medium">{i.account}</span>
                  <Tag>{i.suspended ? "Suspenso no GitHub" : i.all_repos ? "Todos os repositórios" : "Repositórios escolhidos"}</Tag>
                  <a href={i.html_url} target="_blank" rel="noreferrer" className="ml-auto text-[13px] text-accent hover:underline">
                    Mudar no GitHub
                  </a>
                </li>
              ))}
            </ul>
          )}
        </div>
      </Section>

      <Section title="Desconectar">
        <div className="flex flex-wrap items-center justify-between gap-4">
          <p className="max-w-md text-sm text-fg2">Os projetos continuam no ar, sem deploy automático.</p>
          <ConfirmButton
            variant="danger"
            title="Desconectar o GitHub?"
            confirm="Desconectar"
            effect="O acesso aos repositórios é revogado e as credenciais são apagadas deste servidor. Os projetos continuam no ar, mas pushes e pull requests param de gerar deploys até você conectar de novo."
            onConfirm={onDisconnect}
          >
            Desconectar
          </ConfirmButton>
        </div>
      </Section>
    </>
  );
}
