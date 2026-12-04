import { Check, Minus, X } from "lucide-react";
import { Card, ErrorNote, Skeleton } from "../components/ui";
import { api } from "../lib/api";
import { useApi } from "../lib/hooks";

export function System() {
  const info = useApi(api.systemInfo, []);
  const checks = useApi(api.doctor, []);
  const i = info.data;

  return (
    <div className="max-w-3xl space-y-8">
      <div>
        <h1 className="text-2xl font-semibold tracking-[-0.02em]">Configurações</h1>
        <p className="mt-1 text-sm text-fg2">
          Este servidor. Para mudar algo, edite o <code className="font-mono text-fg">rustberth.toml</code> e reinicie o serviço.
        </p>
      </div>

      {info.error && <ErrorNote>{info.error}</ErrorNote>}

      <section className="space-y-3">
        <h2 className="font-medium">Servidor</h2>
        {i ? (
          <Card>
            <dl className="divide-y divide-line text-[13px]">
              <Row label="Versão">
                <span className="font-mono">v{i.version}</span> <span className="text-fg3">({i.os})</span>
              </Row>
              <Row label="Painel e API">
                <span className="font-mono">{i.listen}</span>
              </Row>
              <Row label="Portas dos projetos">
                <span className="font-mono tabular-nums">
                  {i.port_range[0]} a {i.port_range[1]}
                </span>
                <span className="ml-2 text-fg3">({i.port_range[1] - i.port_range[0] + 1} vagas)</span>
              </Row>
              <Row label="Agente desktop">
                <span className="font-mono">{i.agent_listen}</span> <span className="text-fg3">(Windows)</span>
              </Row>
              <Row label="Dados">
                <span className="font-mono break-all">{i.data_dir}</span>
              </Row>
              <Row label="Releases mantidas">{i.keep_releases} por projeto</Row>
              <Row label="Containers">
                <span className="font-mono">{i.container_command}</span>
              </Row>
              <Row label="GitHub">{i.github ? (i.github.token ? "Conectado com token" : "Só webhook, sem token") : <span className="text-fg3">Não configurado</span>}</Row>
              <Row label="Cloudflare Tunnel">
                {i.cloudflare ? <span className="font-mono">{i.cloudflare.tunnel_id}</span> : <span className="text-fg3">Não configurado</span>}
              </Row>
            </dl>
          </Card>
        ) : (
          <Skeleton className="h-72" />
        )}
      </section>

      <section className="space-y-3">
        <div className="flex items-baseline justify-between">
          <h2 className="font-medium">Dependências</h2>
          <span className="text-[13px] text-fg3">
            Instale o que falta com <code className="font-mono text-fg2">rustberth setup</code>
          </span>
        </div>
        {checks.data ? (
          <Card>
            <ul className="divide-y divide-line text-[13px]">
              {checks.data.map((c) => (
                <li key={c.name} className="grid grid-cols-[1.25rem_7rem_minmax(0,1fr)] items-start gap-3 px-5 py-3.5 max-sm:grid-cols-[1.25rem_minmax(0,1fr)]">
                  {c.ok ? (
                    <Check size={16} strokeWidth={1.75} className="mt-0.5 text-ok" aria-label="Instalado" />
                  ) : c.required ? (
                    <X size={16} strokeWidth={1.75} className="mt-0.5 text-err" aria-label="Faltando" />
                  ) : (
                    <Minus size={16} strokeWidth={1.75} className="mt-0.5 text-fg3" aria-label="Opcional" />
                  )}
                  <span className="font-medium">{c.name}</span>
                  <span className="min-w-0 max-sm:col-start-2">
                    <span className="block truncate font-mono text-xs text-fg2">{c.detail}</span>
                    <span className="mt-0.5 block text-xs text-fg3">Para {c.needed_for}</span>
                  </span>
                </li>
              ))}
            </ul>
          </Card>
        ) : (
          <Skeleton className="h-60" />
        )}
      </section>
    </div>
  );
}

function Row({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <div className="grid grid-cols-[12rem_minmax(0,1fr)] gap-4 px-5 py-3.5 max-sm:grid-cols-1 max-sm:gap-1">
      <dt className="text-fg3">{label}</dt>
      <dd>{children}</dd>
    </div>
  );
}
