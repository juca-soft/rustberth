import { Check, Minus, X } from "lucide-react";
import { useState } from "react";
import { api, type Check as CheckItem, type Toolchain } from "../lib/api";
import { useAction, useApi } from "../lib/hooks";
import { Button, cx, ErrorNote, Skeleton } from "./ui";

/** Diagnóstico do servidor. `compact` mostra só o que falta e esconde os detalhes do que está certo. */
export function CheckList({ checks, compact }: { checks: CheckItem[]; compact?: boolean }) {
  const [all, setAll] = useState(!compact);
  const missing = checks.filter((c) => !c.ok);
  const shown = all ? checks : missing;
  return (
    <>
      <ul className="divide-y divide-line text-[13px]">
        {shown.map((c) => (
          <li key={c.name} className="flex items-start gap-3 px-5 py-3.5 max-sm:px-4">
            <span className={cx("mt-px flex size-5 shrink-0 items-center justify-center rounded-full", c.ok ? "bg-ok/12 text-ok" : c.required ? "bg-err/12 text-err" : "bg-raised text-fg3")}>
              {c.ok ? <Check size={12} strokeWidth={3} aria-label="Certo" /> : c.required ? <X size={12} strokeWidth={3} aria-label="Faltando" /> : <Minus size={12} strokeWidth={3} aria-label="Opcional" />}
            </span>
            <span className="min-w-0 flex-1">
              <span className="flex flex-wrap items-baseline gap-x-2">
                <span className="text-sm font-medium">{c.name}</span>
                <span className="text-xs text-fg3">para {c.needed_for}</span>
              </span>
              <span className="mt-0.5 block font-mono text-xs break-words text-fg2">{c.detail}</span>
              {!c.ok && c.fix && <span className="mt-1.5 block break-words text-fg">{c.fix}</span>}
            </span>
          </li>
        ))}
        {!all && missing.length === 0 && <li className="px-5 py-3.5 text-sm">Tudo o que o RustBerth usa está instalado</li>}
      </ul>
      {!all && (
        <button type="button" onClick={() => setAll(true)} className="w-full border-t border-line px-5 py-3 text-left text-[13px] font-medium text-accent hover:bg-raised/50">
          Mostrar os {checks.length - missing.length} itens que já estão certos
        </button>
      )}
    </>
  );
}

/** Node.js, pnpm, Go e Rust que o RustBerth instala na pasta dele. */
export function ToolList({ only }: { only?: string[] }) {
  const tools = useApi(api.toolchains, [], 3000);
  const { busy, error, run } = useAction();
  const install = (t: Toolchain, version?: string) =>
    run(t.id, async () => {
      await api.installToolchain(t.id, version);
      await tools.reload();
    });

  return (
    <>
      {(error || tools.error) && (
        <div className="p-4">
          <ErrorNote>{error ?? tools.error}</ErrorNote>
        </div>
      )}
      {!tools.data && !tools.error && <Skeleton className="m-4 h-40" />}
      <ul className="divide-y divide-line">
        {tools.data
          ?.filter((t) => !only || only.includes(t.id))
          .map((t) => {
            const newer = t.installed && t.latest && t.latest !== t.installed ? t.latest : null;
            return (
              <li key={t.id} className="flex flex-wrap items-center justify-between gap-x-4 gap-y-3 px-5 py-4 max-sm:px-4">
                <div className="min-w-0 flex-1 basis-52 text-[13px]">
                  <p className="text-sm font-medium">{t.name}</p>
                  <p className="mt-0.5 text-fg2">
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
                  {t.note && <p className="mt-0.5 text-xs text-fg3">{t.note}</p>}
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
                  <span className="text-[13px] text-fg3">{t.latest ? "Em dia" : ""}</span>
                ) : (
                  <Button size="sm" disabled={!!busy} onClick={() => install(t)}>
                    Instalar {t.pinned}
                  </Button>
                )}
              </li>
            );
          })}
      </ul>
    </>
  );
}
