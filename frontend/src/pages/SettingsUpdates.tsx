import { ExternalLink, RefreshCw } from "lucide-react";
import { toast } from "sonner";
import { Button, Code, ErrorNote, Note, Section, Skeleton, Tag } from "../components/ui";
import { UpdatePrefs } from "../components/UpdatePrefs";
import { api, type ServerSettings } from "../lib/api";
import { ago, dateTime } from "../lib/format";
import { errorText, useAction, useApi } from "../lib/hooks";
import { useServer } from "../lib/server";

export function UpdateSettings() {
  const { update: u, setUpdate, installUpdate } = useServer();
  const prefs = useApi(api.settings, []);
  const { busy, error, run } = useAction();
  if (!u) return <Skeleton className="h-64" />;
  const last = u.last?.op === "update" ? u.last : null;
  const windows = u.manual?.includes("rustberth update");

  const save = async (p: Partial<ServerSettings>) => {
    if (!prefs.data) return;
    const before = prefs.data;
    prefs.setData({ ...before, ...p });
    try {
      prefs.setData(await api.saveSettings(p));
    } catch (e) {
      prefs.setData(before);
      toast.error(errorText(e));
    }
  };

  return (
    <div className="space-y-6">
      <Section
        title={u.available && u.latest ? `Versão ${u.latest.version} disponível` : "Versão"}
        action={
          <Button size="sm" variant="ghost" disabled={!!busy} icon={<RefreshCw size={14} strokeWidth={2} className={busy ? "animate-spin" : undefined} />} onClick={() => run("check", async () => setUpdate(await api.checkUpdate()))}>
            {busy ? "Procurando" : "Procurar agora"}
          </Button>
        }
      >
        <div className="space-y-5">
          <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
            <span className="text-2xl font-semibold tracking-[-0.02em]">{u.current}</span>
            {u.available ? <Tag tone="accent">Há uma mais nova</Tag> : u.latest && !u.error ? <Tag tone="ok">Em dia</Tag> : null}
            <span className="text-[13px] text-fg3" title={dateTime(u.checked_at)}>
              {u.checked_at ? `Verificado ${ago(u.checked_at)}` : "Ainda não verificado"}
            </span>
          </div>
          {!u.latest && u.checked_at && !u.error && <p className="text-sm text-fg2">Nenhuma versão publicada no GitHub até agora.</p>}
          {(error ?? u.error) && <ErrorNote>{error ?? u.error}</ErrorNote>}
          {last && (last.step === "failed" || last.step === "rolled_back") && (
            <ErrorNote>
              {last.step === "rolled_back" ? `A atualização para ${last.version} não funcionou e a versão anterior voltou ao ar.` : "A última atualização não terminou."} {last.error}
            </ErrorNote>
          )}

          {u.available && u.latest && (
            <>
              {u.latest.notes && (
                <div className="border-t border-line pt-5">
                  <ReleaseNotes text={u.latest.notes} />
                </div>
              )}
              <div className="flex flex-wrap items-center gap-3">
                {u.can_install && (
                  <Button variant="primary" onClick={installUpdate}>
                    Atualizar para {u.latest.version}
                  </Button>
                )}
                <a href={u.latest.url} target="_blank" rel="noreferrer" className="inline-flex items-center gap-1.5 text-[13px] font-medium text-accent hover:underline">
                  Ver no GitHub
                  <ExternalLink size={14} strokeWidth={1.75} />
                </a>
              </div>
            </>
          )}
          {u.manual && (
            <div className="space-y-3">
              <Note>O painel não consegue instalar por aqui: {u.manual}.</Note>
              {windows && <Code>sudo rustberth update</Code>}
            </div>
          )}
        </div>
      </Section>

      <Section title="Atualização automática">
        {prefs.data ? <UpdatePrefs value={prefs.data} onChange={save} /> : prefs.error ? <ErrorNote>{prefs.error}</ErrorNote> : <Skeleton className="h-28" />}
      </Section>
    </div>
  );
}

/** O pouco de Markdown que as notas de versão usam: títulos, listas, negrito, código e links. */
function ReleaseNotes({ text }: { text: string }) {
  const inline = (s: string) =>
    s
      .replace(/\[([^\]]+)\]\([^)]*\)/g, "$1")
      .split(/(\*\*[^*]+\*\*|`[^`]+`)/)
      .map((p, i) =>
        p.startsWith("**") ? (
          <strong key={i} className="font-semibold text-fg">
            {p.slice(2, -2)}
          </strong>
        ) : p.startsWith("`") ? (
          <code key={i} className="rounded bg-raised px-1 font-mono text-[12.5px] text-fg">
            {p.slice(1, -1)}
          </code>
        ) : (
          p
        ),
      );
  return (
    <div className="scroll-thin max-h-80 space-y-1.5 overflow-auto text-sm text-fg2">
      {text.split(/\r?\n/).map((l, i) => {
        const head = /^#{1,6}\s+(.*)/.exec(l);
        const item = /^(\s*)[-*]\s+(.*)/.exec(l);
        if (head)
          return (
            <h3 key={i} className="pt-2 text-sm font-semibold text-fg first:pt-0">
              {inline(head[1])}
            </h3>
          );
        if (item)
          return (
            <p key={i} className="flex gap-2.5" style={{ paddingLeft: item[1].length * 8 }}>
              <span aria-hidden className="mt-2 size-1 shrink-0 rounded-full bg-fg3" />
              <span className="min-w-0">{inline(item[2])}</span>
            </p>
          );
        return l.trim() && !/^-{3,}$/.test(l.trim()) ? <p key={i}>{inline(l)}</p> : null;
      })}
    </div>
  );
}
