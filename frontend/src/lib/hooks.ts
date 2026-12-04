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
      setError(e instanceof Error ? e.message : String(e));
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
  try {
    localStorage.setItem("rustberth.theme", t);
  } catch {
    /* sem storage */
  }
}
