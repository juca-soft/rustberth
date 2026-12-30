import { ArrowUpRight, ExternalLink, GitBranch, X } from "lucide-react";
import { useState } from "react";
import { Link, useNavigate } from "react-router";
import { Button, Card, ConfirmButton, ErrorNote, Field, Input, Section, StatusLabel, Tag } from "../components/ui";
import { api } from "../lib/api";
import { ago, canPromote, deployTitle, repoLabel, usageText } from "../lib/format";
import { useAction, useApi } from "../lib/hooks";
import { useProject } from "./Project";

export function ProjectPreviews() {
  const { project: p, deployments, previews, usage, reload } = useProject();
  const nav = useNavigate();
  const settings = useApi(api.settings, []);
  const [branch, setBranch] = useState("");
  const { busy, error, run } = useAction();

  return (
    <div className="max-w-4xl space-y-6">
      <Section
        title="Novo preview"
        description={
          p.previews_enabled && p.auto_deploy ? (
            <>
              Push em qualquer branch fora <span className="font-mono text-fg">{p.branch}</span> já abre um. Aqui você abre à mão.
            </>
          ) : (
            "Os previews automáticos estão desligados neste projeto. Aqui você abre à mão."
          )
        }
      >
        <form
          className="flex flex-wrap items-end gap-3"
          onSubmit={(e) => {
            e.preventDefault();
            run("new", async () => nav(`/deployments/${(await api.createPreview(p.id, branch.trim())).id}`));
          }}
        >
          <div className="min-w-0 flex-1 basis-60">
            <Field label="Branch">
              <Input mono placeholder="feat/nova-tela" autoCapitalize="none" value={branch} onChange={(e) => setBranch(e.target.value)} />
            </Field>
          </div>
          <Button type="submit" variant="primary" disabled={!!busy || !branch.trim()}>
            {busy ? "Criando" : "Criar preview"}
          </Button>
        </form>
        {settings.data && !settings.data.preview_domain && (
          <p className="mt-4 text-[13px] text-fg2">
            Sem um domínio de previews, eles só abrem no próprio servidor.{" "}
            <Link to="/settings" className="text-accent hover:underline">
              Definir domínio
            </Link>
          </p>
        )}
        {error && (
          <div className="mt-4">
            <ErrorNote>{error}</ErrorNote>
          </div>
        )}
      </Section>

      {previews.length === 0 ? (
        <Card className="px-6 py-10 text-center text-sm text-fg2">Nenhum preview aberto</Card>
      ) : (
        <ul className="space-y-3">
          {previews.map((v) => {
            const last = deployments.find((d) => d.preview_id === v.id);
            const live = deployments.find((d) => d.id === v.active_deployment_id);
            const use = usageText(usage[`${p.slug}--${v.slug}`]);
            return (
              <li key={v.id}>
                <Card className="flex flex-wrap items-center gap-x-6 gap-y-4 px-5 py-4">
                  <div className="min-w-0 flex-1 basis-72 text-[13px]">
                    <p className="flex min-w-0 items-center gap-2 text-sm">
                      <GitBranch size={14} strokeWidth={1.5} className="shrink-0 text-fg3" />
                      <span className="truncate font-mono text-[13px] font-medium">{v.branch}</span>
                      {v.pr_number && (
                        <a href={`https://github.com/${repoLabel(p.repo_url)}/pull/${v.pr_number}`} target="_blank" rel="noreferrer">
                          <Tag>PR {v.pr_number}</Tag>
                        </a>
                      )}
                    </p>
                    <p className="mt-1.5 truncate font-mono text-xs text-fg2">{v.hostname ?? `127.0.0.1:${v.port}`}</p>
                    {last && (
                      <Link to={`/deployments/${last.id}`} className="mt-2 flex min-w-0 items-center gap-3 text-fg3 hover:text-fg">
                        <StatusLabel status={last.status} />
                        <span className="truncate">{deployTitle(last)}</span>
                        <span className="shrink-0">{ago(last.created_at)}</span>
                      </Link>
                    )}
                    {use && <p className="mt-1.5 font-mono text-xs text-fg3">{use}</p>}
                  </div>
                  <div className="flex flex-wrap gap-2">
                    {v.hostname && live && (
                      <a href={`https://${v.hostname}`} target="_blank" rel="noreferrer">
                        <Button size="sm" icon={<ExternalLink size={14} strokeWidth={1.5} />}>
                          Abrir
                        </Button>
                      </a>
                    )}
                    {live && canPromote(live) && (
                      <ConfirmButton
                        size="sm"
                        icon={<ArrowUpRight size={14} strokeWidth={1.5} />}
                        title="Promover para produção?"
                        confirm="Promover"
                        effect={
                          <>
                            O commit "{deployTitle(live)}" passa por um build novo, com as variáveis de produção, e substitui o que está no ar em {p.hostname ?? p.name}. Se o build falhar, a versão atual continua.
                          </>
                        }
                        onConfirm={async () => nav(`/deployments/${(await api.promote(live.id)).id}`)}
                      >
                        Promover
                      </ConfirmButton>
                    )}
                    <ConfirmButton
                      size="sm"
                      variant="danger"
                      icon={<X size={14} strokeWidth={1.5} />}
                      title={`Encerrar o preview de ${v.branch}?`}
                      confirm="Encerrar preview"
                      effect="O endereço sai do ar e as versões deste preview são apagadas do servidor. A branch não muda. Um push novo nela abre o preview de novo."
                      onConfirm={async () => {
                        await api.closePreview(v.id);
                        reload();
                      }}
                    >
                      Encerrar
                    </ConfirmButton>
                  </div>
                </Card>
              </li>
            );
          })}
        </ul>
      )}
    </div>
  );
}
