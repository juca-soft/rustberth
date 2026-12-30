import { createContext, useContext } from "react";
import type { AuthState, UpdateStatus } from "./api";

export interface ServerCtx {
  auth: AuthState;
  reloadAuth: () => Promise<void>;
  update: UpdateStatus | null;
  setUpdate: (u: UpdateStatus) => void;
  /** Pede a instalação da versão nova e mostra o andamento. */
  installUpdate: () => void;
}

export const ServerContext = createContext<ServerCtx | null>(null);

/** Quem está conectado, nome do servidor e versões. Vale dentro do Shell. */
export function useServer(): ServerCtx {
  const c = useContext(ServerContext);
  if (!c) throw new Error("useServer fora do Shell");
  return c;
}
