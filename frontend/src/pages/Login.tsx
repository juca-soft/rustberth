import { useState } from "react";
import { motion } from "motion/react";
import { Navigate, useNavigate } from "react-router";
import { Logo } from "../components/Logo";
import { Button, ErrorNote, Field, Input, PasswordInput, Skeleton } from "../components/ui";
import { api } from "../lib/api";
import { useAction, useApi } from "../lib/hooks";

export function Login() {
  const nav = useNavigate();
  const state = useApi(api.authState, []);
  const [user, setUser] = useState("");
  const [password, setPassword] = useState("");
  const { busy, error, run } = useAction();

  if (state.data?.user) return <Navigate to="/" replace />;
  if (state.data?.setup_required) return <Navigate to="/setup" replace />;

  return (
    <div className="flex min-h-full flex-col items-center justify-center bg-side px-4 py-10">
      <motion.form
        initial={{ opacity: 0, y: 12 }}
        animate={{ opacity: 1, y: 0 }}
        transition={{ duration: 0.35, ease: [0.22, 1, 0.36, 1] }}
        onSubmit={async (e) => {
          e.preventDefault();
          if (await run("login", () => api.login(user.trim(), password))) nav("/", { replace: true });
        }}
        className="w-full max-w-[400px]"
      >
        <div className="mb-7 flex flex-col items-center text-center">
          <Logo size={52} />
          <h1 className="mt-5 text-[22px] font-semibold tracking-[-0.02em]">Entrar no RustBerth</h1>
        </div>
        <div className="rounded-[18px] bg-frame p-1 ring-1 ring-line ring-inset">
          <div className="space-y-5 rounded-box bg-surface p-6 ring-1 ring-line max-sm:p-5">
            {state.error ? (
              <ErrorNote>Não consegui falar com o servidor: {state.error}</ErrorNote>
            ) : !state.data ? (
              <Skeleton className="h-52" />
            ) : (
              <>
                <Field label="Usuário">
                  <Input autoFocus autoComplete="username" autoCapitalize="none" value={user} onChange={(e) => setUser(e.target.value)} />
                </Field>
                <Field label="Senha">
                  <PasswordInput autoComplete="current-password" value={password} onChange={(e) => setPassword(e.target.value)} />
                </Field>
                {error && <ErrorNote>{error}</ErrorNote>}
                <Button type="submit" variant="primary" size="lg" className="w-full" disabled={!!busy || !user.trim() || !password}>
                  {busy ? "Entrando" : "Entrar"}
                </Button>
              </>
            )}
          </div>
        </div>
        <p className="mt-5 text-center text-[13px] text-fg3">
          Esqueceu a senha? No servidor, rode <code className="font-mono text-fg2">rustberth user {user.trim() || "usuario"}</code>
        </p>
      </motion.form>
    </div>
  );
}
