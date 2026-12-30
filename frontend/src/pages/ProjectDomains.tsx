import { ExternalLink, RefreshCw } from "lucide-react";
import { useState } from "react";
import { Button, Code, ConfirmButton, cx, ErrorNote, Field, Input, Section, Skeleton } from "../components/ui";
import { api, type Domain } from "../lib/api";
import { useAction, useApi } from "../lib/hooks";
import { useProject } from "./Project";

const STATUS: Record<Domain["status"], { label: string; dot: string }> = {
  pending: { label: "Publicando", dot: "bg-accent dot-live" },
  active: { label: "Publicado na Cloudflare, com HTTPS", dot: "bg-ok" },
  manual: { label: "Publicação manual, veja abaixo", dot: "bg-fg3" },
  error: { label: "Falhou ao publicar", dot: "bg-err" },
};

export function ProjectDomains() {
  const { project: p, reload } = useProject();
  const list = useApi(() => api.domains(p.id), [p.id], 5000);
  const info = useApi(api.systemInfo, []);
  const [host, setHost] = useState("");
  const { busy, error, run } = useAction();
  const refresh = async () => {
    await list.reload();
    reload();
  };
  const manual = list.data?.filter((d) => d.status === "manual") ?? [];

  return (
    <div className="max-w-3xl space-y-6">
      <Section title="Domínios" description={info.data?.cloudflare ? "O RustBerth cria a rota e o DNS na Cloudflare, com HTTPS" : undefined}>
        <form
          className="flex flex-wrap items-end gap-3"
          onSubmit={(e) => {
            e.preventDefault();
            run("add", async () => {
              await api.addDomain(p.id, host.trim());
              setHost("");
              await refresh();
            });
          }}
        >
          <div className="min-w-0 flex-1 basis-60">
            <Field label="Novo domínio">
              <Input mono placeholder="app.cliente.com.br" autoCapitalize="none" value={host} onChange={(e) => setHost(e.target.value)} />
            </Field>
          </div>
          <Button type="submit" variant="primary" disabled={!!busy || !host.trim()}>
            {busy === "add" ? "Adicionando" : "Adicionar"}
          </Button>
        </form>
        {(error || list.error) && (
          <div className="mt-4">
            <ErrorNote>{error ?? list.error}</ErrorNote>
          </div>
        )}
        {!list.data && !list.error && <Skeleton className="mt-5 h-16" />}
        {list.data && list.data.length > 0 && (
          <ul className="mt-5 divide-y divide-line border-t border-line">
            {list.data.map((d) => (
              <li key={d.hostname} className="flex flex-wrap items-center gap-x-4 gap-y-3 py-4 last:pb-0">
                <div className="min-w-0 flex-1 basis-60">
                  <a href={`https://${d.hostname}`} target="_blank" rel="noreferrer" className="inline-flex max-w-full items-center gap-2 text-sm font-medium hover:underline">
                    <span className="truncate">{d.hostname}</span>
                    <ExternalLink size={14} strokeWidth={1.5} className="shrink-0 text-fg3" />
                  </a>
                  <p className="mt-1 flex items-center gap-2 text-[13px] text-fg2">
                    <span className={cx("size-2 shrink-0 rounded-full", STATUS[d.status].dot)} />
                    {STATUS[d.status].label}
                  </p>
                  {d.error && <p className="mt-1.5 text-[13px] break-words text-err">{d.error}</p>}
                </div>
                <div className="flex gap-2">
                  {d.status === "error" && (
                    <Button
                      size="sm"
                      disabled={!!busy}
                      icon={<RefreshCw size={14} strokeWidth={1.5} />}
                      onClick={() =>
                        run(d.hostname, async () => {
                          await api.retryDomain(p.id, d.hostname);
                          await refresh();
                        })
                      }
                    >
                      {busy === d.hostname ? "Tentando" : "Tentar de novo"}
                    </Button>
                  )}
                  <ConfirmButton
                    size="sm"
                    variant="danger"
                    title={`Remover ${d.hostname}?`}
                    confirm="Remover domínio"
                    effect={`Quem abrir ${d.hostname} deixa de chegar neste projeto${info.data?.cloudflare ? ", e a rota e o DNS são apagados da Cloudflare" : ""}. A aplicação continua rodando.`}
                    onConfirm={async () => {
                      await api.removeDomain(p.id, d.hostname);
                      await refresh();
                    }}
                  >
                    Remover
                  </ConfirmButton>
                </div>
              </li>
            ))}
          </ul>
        )}
      </Section>

      {manual.length > 0 && info.data && !info.data.cloudflare && (
        <Section title="Como publicar" description="Sem Cloudflare Tunnel, o HTTPS e a entrada da internet ficam com o seu servidor web">
          <ol className="list-decimal space-y-4 pl-5 text-sm text-fg2">
            <li>
              No DNS, aponte <span className="font-mono text-fg">{manual[0].hostname}</span> para o IP deste servidor.
            </li>
            <li className="space-y-2">
              <p>
                No servidor web, encaminhe o domínio para <span className="font-mono text-fg">{info.data.proxy_listen}</span>, mantendo o cabeçalho Host. Com o Caddy, que já cuida do HTTPS:
              </p>
              <Code>{`${manual.map((d) => d.hostname).join(", ")} {\n    reverse_proxy ${info.data.proxy_listen}\n}`}</Code>
            </li>
          </ol>
        </Section>
      )}
    </div>
  );
}
