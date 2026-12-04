import { Anchor } from "lucide-react";
import { useState } from "react";
import { useNavigate } from "react-router";
import { Button, ErrorNote, Field, Input } from "../components/ui";
import { setToken } from "../lib/api";

export function Login() {
  const nav = useNavigate();
  const [token, setT] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setError(null);
    const r = await fetch("/api/projects", { headers: { Authorization: `Bearer ${token.trim()}` } }).catch(() => null);
    setBusy(false);
    if (r?.ok) {
      setToken(token.trim());
      nav("/projects", { replace: true });
    } else {
      setError(r ? "Token incorreto" : "Não consegui falar com o servidor");
    }
  };

  return (
    <div className="flex min-h-full items-center justify-center px-4">
      <form onSubmit={submit} className="enter w-full max-w-sm">
        <div className="mb-8 flex items-center gap-2">
          <Anchor size={20} strokeWidth={1.75} />
          <span className="text-lg font-semibold">RustBerth</span>
        </div>
        <h1 className="text-2xl font-semibold tracking-[-0.02em]">Entrar no painel</h1>
        <p className="mt-2 text-sm text-fg2">Use o token de administrador deste servidor</p>
        <div className="mt-8 space-y-4">
          <Field
            label="Token"
            hint={
              <>
                Linux: <code className="font-mono">sudo grep admin_token /etc/rustberth/rustberth.toml</code>
              </>
            }
          >
            <Input mono type="password" autoFocus value={token} onChange={(e) => setT(e.target.value)} />
          </Field>
          {error && <ErrorNote>{error}</ErrorNote>}
          <Button type="submit" variant="primary" size="lg" className="w-full" disabled={!token || busy}>
            {busy ? "Verificando" : "Entrar"}
          </Button>
        </div>
      </form>
    </div>
  );
}
