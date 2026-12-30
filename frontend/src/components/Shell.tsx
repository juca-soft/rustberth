import { Anchor, Boxes, LogOut, Moon, Rocket, Search, Settings, Sun } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { Navigate, NavLink, Outlet, useLocation, useNavigate } from "react-router";
import { api } from "../lib/api";
import { useApi, useTheme } from "../lib/hooks";
import { cx, ErrorNote, Kbd } from "./ui";

const NAV = [
  { to: "/projects", label: "Projetos", icon: Boxes },
  { to: "/deployments", label: "Deploys", icon: Rocket },
  { to: "/settings", label: "Configurações", icon: Settings },
];

const TITLES: [RegExp, string][] = [
  [/^\/projects\/?$/, "Projetos"],
  [/^\/new/, "Novo projeto"],
  [/^\/projects\/[^/]+/, "Projeto"],
  [/^\/deployments\/[^/]+/, "Deploy"],
  [/^\/deployments/, "Deploys"],
  [/^\/settings/, "Configurações"],
];

export function Shell() {
  const loc = useLocation();
  const nav = useNavigate();
  const [theme, setTheme] = useTheme();
  const auth = useApi(api.authState, []);
  const [version, setVersion] = useState("");
  const find = useRef<HTMLInputElement>(null);

  useEffect(() => {
    api.health().then((h) => setVersion(h.version)).catch(() => {});
  }, []);
  // "F" foca a busca, como no painel de referência
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const typing = (e.target as HTMLElement)?.closest("input, textarea, select");
      if (!typing && e.key.toLowerCase() === "f" && !e.metaKey && !e.ctrlKey) {
        e.preventDefault();
        find.current?.focus();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  if (auth.error && !auth.data) return <div className="p-8"><ErrorNote>Não consegui falar com o servidor: {auth.error}</ErrorNote></div>;
  if (!auth.data) return null;
  if (!auth.data.user) return <Navigate to="/login" replace />;
  const title = TITLES.find(([re]) => re.test(loc.pathname))?.[1] ?? "";

  return (
    <div className="flex h-full">
      <aside className="flex w-60 shrink-0 flex-col border-r border-line bg-bg max-md:hidden">
        <div className="flex h-14 items-center gap-2 px-4">
          <Anchor size={18} strokeWidth={1.75} className="text-fg" />
          <span className="text-[15px] font-semibold">RustBerth</span>
        </div>

        <form
          className="px-3"
          onSubmit={(e) => {
            e.preventDefault();
            const q = find.current?.value.trim() ?? "";
            nav(`/projects${q ? `?q=${encodeURIComponent(q)}` : ""}`);
          }}
        >
          <label className="flex h-9 items-center gap-2 rounded-md border border-line bg-surface px-3 text-fg3 focus-within:border-line-strong">
            <Search size={16} strokeWidth={1.5} />
            <input ref={find} placeholder="Buscar" className="min-w-0 flex-1 bg-transparent text-sm text-fg outline-none placeholder:text-fg3" />
            <Kbd>F</Kbd>
          </label>
        </form>

        <nav className="mt-4 space-y-0.5 px-3">
          {NAV.map(({ to, label, icon: Icon }) => (
            <NavLink
              key={to}
              to={to}
              className={({ isActive }) =>
                cx(
                  "flex h-9 items-center gap-3 rounded-md px-3 text-sm transition-colors duration-150",
                  isActive || (to === "/projects" && loc.pathname.startsWith("/new"))
                    ? "bg-raised text-fg shadow-[inset_0_1px_0_rgba(255,255,255,0.04)]"
                    : "text-fg2 hover:bg-raised/60 hover:text-fg",
                )
              }
            >
              <Icon size={16} strokeWidth={1.5} />
              {label}
            </NavLink>
          ))}
        </nav>

        <div className="mt-auto space-y-1 border-t border-line p-3">
          <button
            onClick={() => setTheme(theme === "dark" ? "light" : "dark")}
            className="flex h-9 w-full items-center gap-3 rounded-md px-3 text-sm text-fg2 hover:bg-raised/60 hover:text-fg"
          >
            {theme === "dark" ? <Sun size={16} strokeWidth={1.5} /> : <Moon size={16} strokeWidth={1.5} />}
            {theme === "dark" ? "Tema claro" : "Tema escuro"}
          </button>
          <button
            onClick={() => api.logout().finally(() => nav("/login"))}
            className="flex h-9 w-full items-center gap-3 rounded-md px-3 text-sm text-fg2 hover:bg-raised/60 hover:text-fg"
          >
            <LogOut size={16} strokeWidth={1.5} />
            Sair
          </button>
          <p className="flex justify-between gap-2 px-3 pt-2 text-[11px] text-fg3">
            <span className="truncate">{auth.data.user}</span>
            {version && <span className="font-mono">v{version}</span>}
          </p>
        </div>
      </aside>

      <div className="flex min-w-0 flex-1 flex-col">
        <header className="flex h-14 shrink-0 items-center justify-between border-b border-line px-8 max-md:px-4">
          <div className="flex items-center gap-3">
            <Anchor size={18} strokeWidth={1.75} className="md:hidden" />
            <span className="text-sm font-medium">{title}</span>
          </div>
          <nav className="flex gap-1 md:hidden">
            {NAV.map(({ to, icon: Icon, label }) => (
              <NavLink
                key={to}
                to={to}
                aria-label={label}
                className={({ isActive }) => cx("flex size-10 items-center justify-center rounded-md hover:bg-raised", isActive ? "bg-raised text-fg" : "text-fg2")}
              >
                <Icon size={18} strokeWidth={1.5} />
              </NavLink>
            ))}
          </nav>
        </header>
        <main className="scroll-thin min-h-0 flex-1 overflow-auto">
          <div className="mx-auto w-full max-w-[1400px] px-8 py-8 max-md:px-4 max-md:py-6">
            <Outlet />
          </div>
        </main>
      </div>
    </div>
  );
}
