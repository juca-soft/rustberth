import { Anchor } from "lucide-react";
import { useState } from "react";
import { Navigate, useNavigate } from "react-router";
import { Button, ErrorNote, Field, Input, Skeleton } from "../components/ui";
import { api } from "../lib/api";
import { useAction, useApi } from "../lib/hooks";

/** Entrada no painel. No primeiro acesso, cria o administrador. */
export function Login() {
  const nav = useNavigate();
  const state = useApi(api.authState, []);
  const [user, setUser] = useState("");
  const [password, setPassword] = useState("");
  const [repeat, setRepeat] = useState("");
  const [token, setToken] = useState("");
  const { busy, error, setError, run } = useAction();

  if (state.data?.user) return <Navigate to="/projects" replace />;
  const setup = !!state.data?.setup_required;

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (setup && password !== repeat) return setError("As senhas não são iguais");
    if (await run("login", () => (setup ? api.setup(user.trim(), password, token.trim()) : api.login(user.trim(), password)))) {
      nav("/projects", { replace: true });
    }
  };

  return (
    <div className="flex min-h-full items-center justify-center px-4 py-8">
      <form onSubmit={submit} className="enter w-full max-w-sm">
        <div className="mb-8 flex items-center gap-2">
          <Anchor size={20} strokeWidth={1.75} />
          <span className="text-lg font-semibold">RustBerth</span>
        </div>
        {state.error ? (
          <ErrorNote>Não consegui falar com o servidor: {state.error}</ErrorNote>
        ) : !state.data ? (
          <Skeleton className="h-64" />
        ) : (
          <>
            <h1 className="text-2xl font-semibold tracking-[-0.02em]">{setup ? "Criar administrador" : "Entrar no painel"}</h1>
            {setup && <p className="mt-2 text-sm text-fg2">Primeiro acesso a este servidor. Escolha o usuário e a senha que você vai usar daqui em diante.</p>}
            <div className="mt-8 space-y-4">
              <Field label="Usuário">
                <Input autoFocus autoComplete="username" autoCapitalize="none" value={user} onChange={(e) => setUser(e.target.value)} />
              </Field>
              <Field label="Senha" hint={setup ? "Pelo menos 10 caracteres" : undefined}>
                <Input type="password" autoComplete={setup ? "new-password" : "current-password"} value={password} onChange={(e) => setPassword(e.target.value)} />
              </Field>
              {setup && (
                <>
                  <Field label="Repita a senha">
                    <Input type="password" autoComplete="new-password" value={repeat} onChange={(e) => setRepeat(e.target.value)} />
                  </Field>
                  <Field
                    label="Token da instalação"
                    hint={
                      <>
                        Prova que você tem acesso ao servidor. É o <code className="font-mono">admin_token</code> do arquivo{" "}
                        <code className="font-mono">/etc/rustberth/rustberth.toml</code> (Linux) ou <code className="font-mono">C:\ProgramData\RustBerth\rustberth.toml</code> (Windows)
                      </>
                    }
                  >
                    <Input mono type="password" autoComplete="off" value={token} onChange={(e) => setToken(e.target.value)} />
                  </Field>
                </>
              )}
              {error && <ErrorNote>{error}</ErrorNote>}
              <Button type="submit" variant="primary" size="lg" className="w-full" disabled={!!busy || !user.trim() || !password || (setup && (!token || !repeat))}>
                {busy ? "Verificando" : setup ? "Criar e entrar" : "Entrar"}
              </Button>
              {!setup && (
                <p className="text-xs text-fg3">
                  Esqueceu a senha? No servidor, rode <code className="font-mono text-fg2">rustberth user {user.trim() || "usuario"}</code>
                </p>
              )}
            </div>
          </>
        )}
      </form>
    </div>
  );
}
