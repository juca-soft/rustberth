import { useCallback, useEffect, useRef, useState } from "react";

/** Carrega dados da API, com recarga manual e polling opcional. */
export function useApi<T>(load: () => Promise<T>, deps: unknown[], pollMs?: number) {
  const [data, setData] = useState<T | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const loadRef = useRef(load);
  loadRef.current = load;

  const reload = useCallback(async () => {
    try {
      const d = await loadRef.current();
      setData(d);
      setError(null);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    setLoading(true);
    reload();
    if (!pollMs) return;
    const t = setInterval(() => {
      if (document.visibilityState === "visible") reload();
    }, pollMs);
    return () => clearInterval(t);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [...deps, pollMs]);

  return { data, error, loading, reload, setData };
}

export const errorText = (e: unknown) => (e instanceof Error ? e.message : String(e));

/** Roda uma ação por vez, com o nome dela em `busy` e a falha em `error`. */
export function useAction() {
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const run = useCallback(async (name: string, fn: () => Promise<unknown>) => {
    setBusy(name);
    setError(null);
    try {
      await fn();
      return true;
    } catch (e) {
      setError(errorText(e));
      return false;
    } finally {
      setBusy(null);
    }
  }, []);
  return { busy, error, setError, run };
}

/** Tema: segue o sistema até a pessoa escolher. */
export type Theme = "dark" | "light";

export function initialTheme(): Theme {
  try {
    const saved = localStorage.getItem("rustberth.theme");
    if (saved === "dark" || saved === "light") return saved;
  } catch {
    /* sem storage */
  }
  return window.matchMedia("(prefers-color-scheme: light)").matches ? "light" : "dark";
}

export function applyTheme(t: Theme) {
  document.documentElement.classList.remove("dark", "light");
  document.documentElement.classList.add(t);
}

/** Tema atual, igual em todas as telas abertas. */
export function useTheme(): [Theme, (t: Theme) => void] {
  const [theme, set] = useState<Theme>(initialTheme);
  useEffect(() => {
    const on = () => set(initialTheme());
    window.addEventListener("rustberth:theme", on);
    return () => window.removeEventListener("rustberth:theme", on);
  }, []);
  return [
    theme,
    (t) => {
      applyTheme(t);
      set(t);
      try {
        localStorage.setItem("rustberth.theme", t);
      } catch {
        /* sem storage: vale só nesta visita */
      }
      window.dispatchEvent(new Event("rustberth:theme"));
    },
  ];
}
