import { Command } from "cmdk";
import { Cloud, FolderGit2, Globe, LayoutDashboard, Moon, Plus, RefreshCw, Rocket, Search, Server, Settings, Sun, UserRound, Wrench } from "lucide-react";
import type { ReactNode } from "react";
import { Dialog } from "radix-ui";
import { useNavigate } from "react-router";
import { api } from "../lib/api";
import { projectState } from "../lib/format";
import { useApi, type Theme } from "../lib/hooks";
import { FrameworkMark } from "./FrameworkMark";
import { StatusDot } from "./ui";

const PAGES = [
  { label: "Visão geral", to: "/", icon: LayoutDashboard },
  { label: "Projetos", to: "/projects", icon: FolderGit2 },
  { label: "Deploys", to: "/deployments", icon: Rocket },
  { label: "Configurações", to: "/settings", icon: Settings },
  { label: "GitHub", to: "/settings/github", icon: FolderGit2 },
  { label: "Cloudflare", to: "/settings/cloudflare", icon: Cloud },
  { label: "Ferramentas de build", to: "/settings/tools", icon: Wrench },
  { label: "Atualizações", to: "/settings/updates", icon: RefreshCw },
  { label: "Servidor e diagnóstico", to: "/settings/server", icon: Server },
  { label: "Conta e senha", to: "/settings/account", icon: UserRound },
];

/** Ctrl+K: vai para qualquer projeto, tela ou ação. */
export function CommandPalette(props: { open: boolean; onClose: () => void; theme: Theme; setTheme: (t: Theme) => void }) {
  return (
    <Dialog.Root open={props.open} onOpenChange={(o) => !o && props.onClose()}>
      <Dialog.Portal>
        <Dialog.Overlay className="fade fixed inset-0 z-50 bg-black/50 backdrop-blur-[2px]" />
        <Dialog.Content aria-describedby={undefined} className="fixed inset-x-4 top-[12vh] z-50 mx-auto max-w-xl outline-none">
          <Dialog.Title className="sr-only">Buscar</Dialog.Title>
          <Body {...props} />
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

function Body({ onClose, theme, setTheme }: { onClose: () => void; theme: Theme; setTheme: (t: Theme) => void }) {
  const nav = useNavigate();
  const projects = useApi(api.projects, []);
  const go = (to: string) => () => {
    onClose();
    nav(to);
  };

  return (
    <Command loop label="Buscar" className="pop overflow-hidden rounded-[18px] bg-surface shadow-pop">
      <div className="flex h-13 items-center gap-3 border-b border-line px-4 text-fg3">
        <Search size={17} strokeWidth={1.75} />
        <Command.Input placeholder="Buscar projetos, telas e ações" className="min-w-0 flex-1 bg-transparent text-[15px] text-fg outline-none placeholder:text-fg3" />
      </div>
      <Command.List className="scroll-thin max-h-[min(420px,60vh)] overflow-auto p-1.5">
        <Command.Empty className="px-3 py-8 text-center text-sm text-fg2">Nada encontrado</Command.Empty>
        {!!projects.data?.length && (
          <Command.Group heading="Projetos">
            {projects.data.map((p) => (
              <Item key={p.id} value={`${p.name} ${p.slug} ${p.hostname ?? ""}`} onSelect={go(`/projects/${p.slug}`)}>
                <FrameworkMark id={p.framework} size={24} />
                <span className="truncate text-fg">{p.name}</span>
                <span className="truncate text-[13px] text-fg3">{p.hostname}</span>
                <StatusDot status={projectState(p).status} className="ml-auto" />
              </Item>
            ))}
          </Command.Group>
        )}
        <Command.Group heading="Ações">
          <Item value="novo projeto importar repositorio" onSelect={go("/new")}>
            <Plus size={17} strokeWidth={1.75} />
            Novo projeto
          </Item>
          <Item
            value="tema claro escuro aparencia"
            onSelect={() => {
              setTheme(theme === "dark" ? "light" : "dark");
              onClose();
            }}
          >
            {theme === "dark" ? <Sun size={17} strokeWidth={1.75} /> : <Moon size={17} strokeWidth={1.75} />}
            {theme === "dark" ? "Usar tema claro" : "Usar tema escuro"}
          </Item>
          <Item value="dominios previews endereco publico" onSelect={go("/settings")}>
            <Globe size={17} strokeWidth={1.75} />
            Mudar endereço e domínio dos previews
          </Item>
        </Command.Group>
        <Command.Group heading="Ir para">
          {PAGES.map(({ label, to, icon: Icon }) => (
            <Item key={to} value={`ir ${label}`} onSelect={go(to)}>
              <Icon size={17} strokeWidth={1.75} />
              {label}
            </Item>
          ))}
        </Command.Group>
      </Command.List>
    </Command>
  );
}

function Item({ value, onSelect, children }: { value: string; onSelect: () => void; children: ReactNode }) {
  return (
    <Command.Item value={value} onSelect={onSelect} className="flex h-11 cursor-pointer items-center gap-3 rounded-inner px-3 text-sm text-fg2 outline-none">
      {children}
    </Command.Item>
  );
}
