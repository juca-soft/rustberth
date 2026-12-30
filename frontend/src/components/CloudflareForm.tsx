import { ExternalLink } from "lucide-react";
import { useState } from "react";
import { api, type CloudflareAccount } from "../lib/api";
import { useAction } from "../lib/hooks";
import { Button, ErrorNote, Field, Note, PasswordInput, Select } from "./ui";

const PERMISSIONS = [
  ["Conta", "Cloudflare Tunnel", "Editar"],
  ["Zona", "DNS", "Editar"],
  ["Zona", "Zona", "Ler"],
];

/** Token primeiro; a conta e o túnel são escolhidos do que ele enxerga. */
export function CloudflareForm({ onDone }: { onDone: () => void }) {
  const [token, setToken] = useState("");
  const [accounts, setAccounts] = useState<CloudflareAccount[] | null>(null);
  const [choice, setChoice] = useState("");
  const { busy, error, run } = useAction();

  const options = (accounts ?? []).flatMap((a) => a.tunnels.map((t) => ({ key: `${a.id}/${t.id}`, account: a, tunnel: t })));
  const picked = options.find((o) => o.key === choice);

  const discover = () =>
    run("discover", async () => {
      const found = await api.discoverCloudflare(token.trim());
      setAccounts(found);
      const first = found.flatMap((a) => a.tunnels.map((t) => ({ a, t })))[0];
      setChoice(first ? `${first.a.id}/${first.t.id}` : "");
    });

  return (
    <form
      className="space-y-5"
      onSubmit={async (e) => {
        e.preventDefault();
        if (!accounts) return discover();
        if (picked && (await run("connect", () => api.connectCloudflare({ api_token: token.trim(), account_id: picked.account.id, tunnel_id: picked.tunnel.id })))) onDone();
      }}
    >
      <div className="text-[13px] text-fg2">
        <p>
          Crie um token em{" "}
          <a href="https://dash.cloudflare.com/profile/api-tokens" target="_blank" rel="noreferrer" className="inline-flex items-center gap-1 font-medium text-accent hover:underline">
            Cloudflare, API Tokens
            <ExternalLink size={13} strokeWidth={1.75} />
          </a>{" "}
          com estas permissões:
        </p>
        <ul className="mt-2 flex flex-wrap gap-2">
          {PERMISSIONS.map((p) => (
            <li key={p.join()} className="rounded-full bg-raised px-3 py-1 text-xs text-fg">
              {p.join(" › ")}
            </li>
          ))}
        </ul>
      </div>
      <Field label="Token da API" hint="Fica cifrado neste servidor">
        <PasswordInput
          autoComplete="off"
          value={token}
          onChange={(e) => {
            setToken(e.target.value);
            setAccounts(null);
          }}
        />
      </Field>
      {accounts && options.length === 0 && (
        <Note>
          Esta conta ainda não tem um túnel. Crie um em Zero Trust › Networks › Tunnels, instale o conector neste servidor e busque de novo.
        </Note>
      )}
      {options.length > 0 && (
        <Field label="Túnel deste servidor" hint={picked && !picked.tunnel.remote ? "Este túnel é configurado por um arquivo local. Migre-o para o painel da Cloudflare, senão as rotas criadas aqui não têm efeito." : undefined}>
          <Select value={choice} onChange={setChoice}>
            {options.map((o) => (
              <option key={o.key} value={o.key}>
                {o.tunnel.name} ({o.account.name}){o.tunnel.status === "healthy" ? "" : ", sem conector ativo"}
              </option>
            ))}
          </Select>
        </Field>
      )}
      {error && <ErrorNote>{error}</ErrorNote>}
      {options.length > 0 ? (
        <Button type="submit" variant="primary" disabled={!!busy || !picked}>
          {busy ? "Conferindo" : "Conectar"}
        </Button>
      ) : (
        <Button type={accounts ? "button" : "submit"} onClick={accounts ? discover : undefined} disabled={!!busy || !token.trim()}>
          {busy ? "Buscando" : accounts ? "Buscar de novo" : "Buscar túneis"}
        </Button>
      )}
    </form>
  );
}
