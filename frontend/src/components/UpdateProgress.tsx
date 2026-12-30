import { Check, LoaderCircle } from "lucide-react";
import { motion } from "motion/react";
import { useEffect, useState } from "react";
import { api, ApiError, type UpdateStatus } from "../lib/api";
import { Logo } from "./Logo";
import { Button, cx, ErrorNote } from "./ui";

const STEPS = [
  ["downloading", "Baixar e conferir"],
  ["installing", "Guardar uma cópia e instalar"],
  ["checking", "Verificar se o painel responde"],
] as const;

/** Tela cheia durante a atualização. O servidor reinicia no meio, então ficar sem resposta é normal. */
export function UpdateProgress({ from, onClose }: { from: UpdateStatus; onClose: () => void }) {
  const [step, setStep] = useState(0);
  const [error, setError] = useState<string | null>(null);
  const [done, setDone] = useState(false);
  const target = from.latest?.version;

  useEffect(() => {
    let stop = false;
    const started = Date.now();
    const before = from.last?.at;
    const finish = () => {
      setDone(true);
      setTimeout(() => location.reload(), 1200);
    };
    const poll = async () => {
      if (stop) return;
      try {
        const u = await api.update();
        // só vale o andamento deste pedido, não o do anterior
        const last = u.last?.op === "update" && u.last.at !== before ? u.last : null;
        if (last?.step === "failed" || last?.step === "rolled_back") {
          return setError((last.step === "rolled_back" ? "A versão nova não funcionou e a anterior já está de volta, com os seus dados.\n\nMotivo: " : "A atualização não terminou.\n\nMotivo: ") + (last.error ?? "desconhecido"));
        }
        if (u.current === target && last?.step === "done") return finish();
        const i = STEPS.findIndex(([k]) => k === last?.step);
        if (i >= 0) setStep(i);
      } catch (e) {
        // respondeu com erro: a versão nova pode ter mudado a sessão
        if (e instanceof ApiError && e.status === 401) return location.reload();
      }
      if (Date.now() - started > 15 * 60_000) return setError("Está demorando mais do que o normal. No servidor, veja `journalctl -u rustberth-helper`.");
      setTimeout(poll, 1000);
    };
    api
      .installUpdate()
      .then(poll)
      .catch((e) => setError(e.message));
    return () => {
      stop = true;
    };
    // o pedido sai uma vez só, ao abrir
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  return (
    <motion.div role="dialog" aria-modal="true" aria-label="Atualizando o RustBerth" initial={{ opacity: 0 }} animate={{ opacity: 1 }} className="fixed inset-0 z-[60] flex items-center justify-center bg-bg p-6">
      <div className="w-full max-w-sm">
        <Logo size={48} />
        <h1 className="mt-6 text-2xl font-semibold tracking-[-0.02em]">{error ? "Não deu para atualizar" : done ? "Tudo certo" : `Atualizando para ${target}`}</h1>
        {error ? (
          <div className="mt-6 space-y-5">
            <ErrorNote>{error}</ErrorNote>
            <Button onClick={onClose}>Voltar ao painel</Button>
          </div>
        ) : (
          <>
            <p className="mt-2 text-sm text-fg2">{done ? "Recarregando o painel" : "Leva cerca de um minuto. Os projetos em container continuam no ar; os que rodam direto no sistema e os domínios param por alguns segundos."}</p>
            <ol className="mt-8 space-y-4" aria-live="polite">
              {STEPS.map(([k, label], i) => {
                const ok = done || i < step;
                return (
                  <li key={k} className={cx("flex items-center gap-3 text-sm", ok || i === step ? "text-fg" : "text-fg3")}>
                    <span className={cx("flex size-6 items-center justify-center rounded-full", ok ? "bg-ok/15 text-ok" : i === step ? "bg-soft text-accent" : "bg-raised")}>
                      {ok ? <Check size={14} strokeWidth={2.5} /> : i === step && <LoaderCircle size={14} strokeWidth={2.25} className="animate-spin" />}
                    </span>
                    {label}
                  </li>
                );
              })}
            </ol>
          </>
        )}
      </div>
    </motion.div>
  );
}
