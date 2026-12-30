import { ArrowUpCircle, Boxes, ChevronsUpDown, LayoutDashboard, LogOut, Moon, PanelLeft, Plus, Rocket, Search, Settings, Sun, UserRound } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { DropdownMenu } from "radix-ui";
import { useEffect, useRef, useState } from "react";
import { Navigate, NavLink, Outlet, useLocation, useNavigate } from "react-router";
import { toast } from "sonner";
import { api } from "../lib/api";
import { useApi, useTheme } from "../lib/hooks";
import { ServerContext } from "../lib/server";
import { CommandPalette } from "./CommandPalette";
import { Logo } from "./Logo";
import { cx, ErrorNote, Kbd, Tooltip } from "./ui";
import { UpdateProgress } from "./UpdateProgress";

const NAV = [
  { to: "/", label: "Visão geral", icon: LayoutDashboard },
  { to: "/projects", label: "Projetos", icon: Boxes },
  { to: "/deployments", label: "Deploys", icon: Rocket },
  { to: "/settings", label: "Configurações", icon: Settings },
];

const COLLAPSED = "rustberth.sidebar";
const readCollapsed = () => {
  try {
    return localStorage.getItem(COLLAPSED) === "1";
  } catch {
    return false;
  }
};

export function Shell() {
  const loc = useLocation();
  const nav = useNavigate();
  const [theme, setTheme] = useTheme();
  const auth = useApi(api.authState, []);
  const logged = !!auth.data?.user;
  const update = useApi(() => (logged ? api.update() : Promise.resolve(null)), [logged], 60_000);
  const [palette, setPalette] = useState(false);
  const [collapsed, setCollapsed] = useState(readCollapsed);
  const [installing, setInstalling] = useState(false);
  const loaded = useRef<string | null>(null);

  // o servidor se atualizou sozinho com esta página aberta
  const current = update.data?.current;
  useEffect(() => {
    if (!current) return;
    if (loaded.current && loaded.current !== current && !installing) {
      toast.info(`O RustBerth foi atualizado para ${current}`, { duration: Infinity, action: { label: "Recarregar", onClick: () => location.reload() } });
    }
    loaded.current ??= current;
  }, [current, installing]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        setPalette((o) => !o);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const collapse = () => {
    setCollapsed(!collapsed);
    try {
      localStorage.setItem(COLLAPSED, collapsed ? "0" : "1");
    } catch {
      /* sem storage: vale só nesta visita */
    }
  };

  if (auth.error && !auth.data) return <div className="mx-auto max-w-lg p-8"><ErrorNote>Não consegui falar com o servidor: {auth.error}</ErrorNote></div>;
  if (!auth.data) return null;
  if (auth.data.setup_required) return <Navigate to="/setup" replace />;
  if (!auth.data.user) return <Navigate to="/login" replace />;
  if (!auth.data.onboarded) return <Navigate to="/setup" replace />;

  const user = auth.data.user;
  const name = auth.data.server_name ?? "RustBerth";
  const isActive = (to: string) => (to === "/" ? loc.pathname === "/" : loc.pathname.startsWith(to) || (to === "/projects" && loc.pathname.startsWith("/new")));
  const available = update.data?.available ? update.data.latest : null;
  // troca de página, não de aba
  const page = loc.pathname.split("/").slice(1, 3).join("/");

  const menu = (
    <DropdownMenu.Portal>
      <DropdownMenu.Content align="start" side="top" sideOffset={8} collisionPadding={12} className="pop z-50 min-w-56 rounded-box bg-surface p-1.5 text-sm shadow-pop">
        <DropdownMenu.Label className="px-3 py-2">
          <span className="block font-medium">{user}</span>
          <span className="block text-xs text-fg3">
            {name}
            {current && `, versão ${current}`}
          </span>
        </DropdownMenu.Label>
        <DropdownMenu.Separator className="mx-1.5 my-1 h-px bg-line" />
        {[
          { label: "Conta e senha", icon: UserRound, run: () => nav("/settings/account") },
          { label: theme === "dark" ? "Tema claro" : "Tema escuro", icon: theme === "dark" ? Sun : Moon, run: () => setTheme(theme === "dark" ? "light" : "dark") },
          { label: "Sair", icon: LogOut, run: () => api.logout().finally(() => nav("/login")) },
        ].map(({ label, icon: Icon, run }) => (
          <DropdownMenu.Item key={label} onSelect={run} className="flex h-9 cursor-pointer items-center gap-3 rounded-lg px-3 text-fg2 outline-none data-highlighted:bg-raised data-highlighted:text-fg">
            <Icon size={16} strokeWidth={1.75} />
            {label}
          </DropdownMenu.Item>
        ))}
      </DropdownMenu.Content>
    </DropdownMenu.Portal>
  );

  return (
    <ServerContext value={{ auth: auth.data, reloadAuth: auth.reload, update: update.data, setUpdate: update.setData, installUpdate: () => setInstalling(true) }}>
      <div className="flex h-full">
        <motion.aside initial={false} animate={{ width: collapsed ? 68 : 248 }} transition={{ duration: 0.22, ease: [0.22, 1, 0.36, 1] }} className="flex shrink-0 flex-col overflow-hidden border-r border-line bg-side max-md:hidden">
          <div className={cx("flex h-16 shrink-0 items-center gap-2.5", collapsed ? "justify-center" : "pr-3 pl-4")}>
            {collapsed ? (
              <Tooltip text="Abrir menu">
                <button aria-label="Abrir menu" onClick={collapse} className="group relative flex size-10 items-center justify-center rounded-xl hover:bg-raised">
                  <Logo size={28} className="group-hover:opacity-0" />
                  <PanelLeft size={18} strokeWidth={1.75} className="absolute text-fg2 opacity-0 group-hover:opacity-100" />
                </button>
              </Tooltip>
            ) : (
              <>
                <Logo size={28} />
                <span className="min-w-0 flex-1">
                  <span className="block truncate text-[15px] leading-5 font-semibold tracking-[-0.01em]">RustBerth</span>
                  <span className="block truncate text-xs leading-4 text-fg3">{name}</span>
                </span>
                <button aria-label="Recolher menu" onClick={collapse} className="flex size-8 items-center justify-center rounded-lg text-fg3 hover:bg-raised hover:text-fg">
                  <PanelLeft size={17} strokeWidth={1.75} />
                </button>
              </>
            )}
          </div>

          <div className="space-y-2 px-3">
            {collapsed ? (
              <Tooltip text="Buscar">
                <button aria-label="Buscar" onClick={() => setPalette(true)} className="flex h-10 w-full items-center justify-center rounded-xl text-fg2 hover:bg-raised hover:text-fg">
                  <Search size={18} strokeWidth={1.75} />
                </button>
              </Tooltip>
            ) : (
              <button onClick={() => setPalette(true)} className="flex h-9 w-full items-center gap-2.5 rounded-field border border-line bg-surface px-3 text-[13px] text-fg3 hover:border-line-strong">
                <Search size={15} strokeWidth={1.75} />
                Buscar
                <span className="ml-auto flex gap-1">
                  <Kbd>Ctrl</Kbd>
                  <Kbd>K</Kbd>
                </span>
              </button>
            )}
          </div>

          <nav className="mt-3 space-y-0.5 px-3">
            {NAV.map(({ to, label, icon: Icon }) => {
              const active = isActive(to);
              const link = (
                <NavLink key={to} to={to} aria-label={label} className={cx("relative flex h-10 items-center gap-3 rounded-xl text-sm font-medium transition-colors", collapsed ? "justify-center" : "px-3", active ? "text-fg" : "text-fg2 hover:text-fg")}>
                  {active && <motion.span layoutId="nav" className="absolute inset-0 rounded-xl bg-raised" transition={{ type: "spring", bounce: 0.12, duration: 0.4 }} />}
                  <Icon size={18} strokeWidth={1.75} className={cx("relative shrink-0", active && "text-accent")} />
                  {!collapsed && <span className="relative whitespace-nowrap">{label}</span>}
                </NavLink>
              );
              return collapsed ? (
                <Tooltip key={to} text={label}>
                  {link}
                </Tooltip>
              ) : (
                link
              );
            })}
          </nav>

          <div className="mt-auto space-y-2 p-3">
            <AnimatePresence>
              {available && !collapsed && loc.pathname !== "/" && (
                <motion.div initial={{ opacity: 0, y: 8 }} animate={{ opacity: 1, y: 0 }} exit={{ opacity: 0 }} className="rounded-box bg-soft p-3.5 text-[13px]">
                  <p className="font-semibold">Versão {available.version} disponível</p>
                  <NavLink to="/settings/updates" className="mt-1 inline-block font-medium text-accent hover:underline">
                    Ver o que muda
                  </NavLink>
                </motion.div>
              )}
              {available && collapsed && (
                <Tooltip text={`Versão ${available.version} disponível`}>
                  <NavLink to="/settings/updates" aria-label="Atualização disponível" className="flex h-10 items-center justify-center rounded-xl bg-soft text-accent">
                    <ArrowUpCircle size={18} strokeWidth={1.75} />
                  </NavLink>
                </Tooltip>
              )}
            </AnimatePresence>
            <DropdownMenu.Root>
              <DropdownMenu.Trigger aria-label="Sua conta" className={cx("flex h-12 w-full items-center gap-2.5 rounded-xl text-left hover:bg-raised data-[state=open]:bg-raised", collapsed ? "justify-center" : "px-2")}>
                <Avatar name={user} />
                {!collapsed && (
                  <>
                    <span className="min-w-0 flex-1 truncate text-sm font-medium">{user}</span>
                    <ChevronsUpDown size={15} strokeWidth={1.75} className="shrink-0 text-fg3" />
                  </>
                )}
              </DropdownMenu.Trigger>
              {menu}
            </DropdownMenu.Root>
          </div>
        </motion.aside>

        <div className="flex min-w-0 flex-1 flex-col">
          <header className="flex h-14 shrink-0 items-center gap-2.5 border-b border-line px-4 md:hidden">
            <Logo size={26} />
            <span className="min-w-0 flex-1 truncate font-semibold">{name}</span>
            <button aria-label="Buscar" onClick={() => setPalette(true)} className="flex size-10 items-center justify-center rounded-full text-fg2 hover:bg-raised">
              <Search size={19} strokeWidth={1.75} />
            </button>
            <DropdownMenu.Root>
              <DropdownMenu.Trigger aria-label="Sua conta" className="flex size-10 items-center justify-center rounded-full">
                <Avatar name={user} />
              </DropdownMenu.Trigger>
              {menu}
            </DropdownMenu.Root>
          </header>
          <main className="scroll-thin min-h-0 flex-1 overflow-auto">
            <motion.div key={page} initial={{ opacity: 0, y: 8 }} animate={{ opacity: 1, y: 0 }} transition={{ duration: 0.24, ease: [0.22, 1, 0.36, 1] }} className="mx-auto w-full max-w-[1240px] px-8 py-8 max-md:px-4 max-md:py-6">
              <Outlet />
            </motion.div>
          </main>
          <nav aria-label="Principal" className="grid shrink-0 grid-cols-5 border-t border-line bg-side pb-[env(safe-area-inset-bottom)] md:hidden">
            {[...NAV.slice(0, 2), { to: "/new", label: "Novo", icon: Plus }, ...NAV.slice(2)].map(({ to, label, icon: Icon }) => {
              const active = to === "/new" ? loc.pathname.startsWith("/new") : isActive(to) && !loc.pathname.startsWith("/new");
              return (
                <NavLink key={to} to={to} aria-label={label} className={cx("flex h-15 flex-col items-center justify-center gap-1 text-[11px] font-medium", active ? "text-accent" : "text-fg3")}>
                  <Icon size={20} strokeWidth={1.75} />
                  {label === "Configurações" ? "Ajustes" : label === "Visão geral" ? "Início" : label}
                </NavLink>
              );
            })}
          </nav>
        </div>
      </div>
      <CommandPalette open={palette} onClose={() => setPalette(false)} theme={theme} setTheme={setTheme} />
      {installing && update.data && <UpdateProgress from={update.data} onClose={() => { setInstalling(false); update.reload(); }} />}
    </ServerContext>
  );
}

function Avatar({ name }: { name: string }) {
  return <span className="flex size-8 shrink-0 items-center justify-center rounded-full bg-soft text-[13px] font-semibold text-accent uppercase">{name[0]}</span>;
}
