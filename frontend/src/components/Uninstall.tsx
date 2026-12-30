import { Trash2 } from "lucide-react";
import { useEffect, useState } from "react";
import { api, type Keep } from "../lib/api";
import { useAction } from "../lib/hooks";
import { useServer } from "../lib/server";
import { Logo } from "./Logo";
import { Button, Checkbox, Code, ErrorNote, Field, Input, Modal, Note, PasswordInput, Section } from "./ui";

const ITEMS: [keyof Keep, string, string][] = [
  ["projects", "Projetos", "Código, versões publicadas e volumes dos containers"],
  ["config", "Configuração", "Usuários, variáveis, domínios, conexões e o rustberth.toml"],
  ["logs", "Logs", "De builds, dos projetos e do próprio RustBerth"],
  ["tools", "Ferramentas de build", "Node.js, pnpm, Go e Rust que o RustBerth instalou"],
];

export function Uninstall() {
  const { auth, update } = useServer();
  const [open, setOpen] = useState(false);
  const blocked = update?.manual?.includes("versão não tem instalador") ? null : update?.manual;

  return (
    <Section title="Remover o RustBerth">
      <div className="flex flex-wrap items-center justify-between gap-4">
        <p className="max-w-md text-sm text-fg2">Tira o sistema deste servidor. Você escolhe o que fica no disco, para reinstalar depois de onde parou.</p>
        {!blocked && (
          <Button variant="danger" icon={<Trash2 size={15} strokeWidth={1.75} />} onClick={() => setOpen(true)}>
            Remover
          </Button>
        )}
      </div>
      {blocked && (
        <div className="mt-4 space-y-3">
          <Note>O painel não consegue remover por aqui: {blocked}.</Note>
          <Code>sudo rustberth uninstall</Code>
        </div>
      )}
      {open && <UninstallDialog name={auth.server_name ?? ""} onClose={() => setOpen(false)} />}
    </Section>
  );
}

function UninstallDialog({ name, onClose }: { name: string; onClose: () => void }) {
  const [keep, setKeep] = useState<Keep>({ projects: true, config: true, logs: true, tools: true });
  const [confirm, setConfirm] = useState("");
  const [password, setPassword] = useState("");
  const [started, setStarted] = useState(false);
  const { busy, error, run } = useAction();
  const gone = ITEMS.filter(([k]) => !keep[k]).map(([, t]) => t.toLowerCase());

  if (started) return <Removing keep={keep} />;
  return (
    <Modal
      title="Remover o RustBerth"
      description="Todos os projetos saem do ar. Marque o que deve continuar no disco."
      onClose={onClose}
      footer={
        <>
          <Button onClick={onClose}>Cancelar</Button>
          <Button
            variant="danger"
            disabled={!!busy || confirm.trim() !== name || !password}
            onClick={async () => {
              if (await run("remover", () => api.uninstall(password, confirm.trim(), keep))) setStarted(true);
            }}
          >
            {busy ? "Conferindo" : "Remover agora"}
          </Button>
        </>
      }
    >
      <div className="space-y-6 px-6 pb-6">
        <div className="divide-y divide-line rounded-inner ring-1 ring-line">
          {ITEMS.map(([k, title, text]) => (
            <div key={k} className="px-4 py-3">
              <Checkbox checked={keep[k]} onChange={(v) => setKeep({ ...keep, [k]: v })}>
                <span className="font-medium">Manter {title.toLowerCase()}</span>
                <span className="block text-[13px] text-fg2">{text}</span>
              </Checkbox>
            </div>
          ))}
        </div>
        {gone.length > 0 && (
          <ErrorNote>
            Será apagado sem volta: {gone.join(", ")}.{!keep.projects && " Os domínios também saem da Cloudflare."}
          </ErrorNote>
        )}
        <div className="grid grid-cols-2 gap-4 max-sm:grid-cols-1">
          <Field label={`Digite ${name}`}>
            <Input autoComplete="off" value={confirm} onChange={(e) => setConfirm(e.target.value)} />
          </Field>
          <Field label="Sua senha">
            <PasswordInput autoComplete="current-password" value={password} onChange={(e) => setPassword(e.target.value)} />
          </Field>
        </div>
        {error && <ErrorNote>{error}</ErrorNote>}
      </div>
    </Modal>
  );
}

/** O painel some no meio da própria remoção: silêncio do servidor é o sinal de que deu certo. */
function Removing({ keep }: { keep: Keep }) {
  const [state, setState] = useState<"running" | "done" | string>("running");
  useEffect(() => {
    let silent = 0;
    const t = setInterval(async () => {
      try {
        const last = (await api.update()).last;
        silent = 0;
        if (last?.op === "uninstall" && last.step === "failed") setState(last.error ?? "motivo desconhecido");
      } catch {
        if (++silent >= 4) {
          setState("done");
          clearInterval(t);
        }
      }
    }, 1000);
    return () => clearInterval(t);
  }, []);
  const kept = ITEMS.filter(([k]) => keep[k]).map(([, title]) => title.toLowerCase());
  return (
    <div role="dialog" aria-modal="true" aria-label="Removendo" className="fade fixed inset-0 z-[60] flex items-center justify-center bg-bg p-6">
      <div className="max-w-sm">
        <Logo size={48} />
        <h1 className="mt-6 text-2xl font-semibold tracking-[-0.02em]">{state === "running" ? "Removendo" : state === "done" ? "RustBerth fora do ar" : "Não deu para remover"}</h1>
        {state === "running" ? (
          <p className="mt-2 text-sm text-fg2">Encerrando os projetos e o serviço.</p>
        ) : state === "done" ? (
          <p className="mt-2 text-sm text-fg2">
            O servidor termina a limpeza em instantes{kept.length ? ` e mantém ${kept.join(", ")}` : ""}. Pode fechar esta página.
          </p>
        ) : (
          <div className="mt-5 space-y-5">
            <ErrorNote>{state}</ErrorNote>
            <Button onClick={() => location.reload()}>Voltar ao painel</Button>
          </div>
        )}
      </div>
    </div>
  );
}
