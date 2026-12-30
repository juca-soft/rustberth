import type { IconType } from "react-icons";
import {
  SiAngular,
  SiAstro,
  SiCreatereactapp,
  SiDjango,
  SiDocker,
  SiDocusaurus,
  SiExpress,
  SiFastapi,
  SiFlask,
  SiGatsby,
  SiGo,
  SiHono,
  SiHtml5,
  SiNestjs,
  SiNextdotjs,
  SiNodedotjs,
  SiNuxt,
  SiPhp,
  SiPython,
  SiRemix,
  SiRust,
  SiStreamlit,
  SiSvelte,
  SiVite,
  SiVuedotjs,
} from "react-icons/si";
import { Box } from "lucide-react";
import { cx } from "./ui";

/** Logo e cor de cada marca. Sem cor: o logo é preto ou branco e acompanha o tema. */
const LOGO: Record<string, { icon: IconType; color?: string }> = {
  vite: { icon: SiVite, color: "#8b5cf6" },
  astro: { icon: SiAstro, color: "#e0560b" },
  angular: { icon: SiAngular, color: "#dd0031" },
  cra: { icon: SiCreatereactapp, color: "#09a3d5" },
  gatsby: { icon: SiGatsby, color: "#8f4fd0" },
  docusaurus: { icon: SiDocusaurus, color: "#2e9e4f" },
  vue: { icon: SiVuedotjs, color: "#3aa876" },
  html: { icon: SiHtml5, color: "#e34f26" },
  nextjs: { icon: SiNextdotjs },
  nuxt: { icon: SiNuxt, color: "#00b368" },
  sveltekit: { icon: SiSvelte, color: "#ff3e00" },
  remix: { icon: SiRemix },
  nestjs: { icon: SiNestjs, color: "#e0234e" },
  hono: { icon: SiHono, color: "#e36002" },
  express: { icon: SiExpress },
  node: { icon: SiNodedotjs, color: "#4f9d46" },
  fastapi: { icon: SiFastapi, color: "#009688" },
  flask: { icon: SiFlask },
  django: { icon: SiDjango, color: "#2f9a6c" },
  streamlit: { icon: SiStreamlit, color: "#ff4b4b" },
  python: { icon: SiPython, color: "#4b8bbe" },
  go: { icon: SiGo, color: "#00a0c6" },
  rust: { icon: SiRust },
  php: { icon: SiPhp, color: "#777bb4" },
  docker: { icon: SiDocker, color: "#2496ed" },
};

export function FrameworkMark({ id, size = 32, className }: { id: string | null | undefined; size?: 24 | 32 | 40; className?: string }) {
  const logo = id ? LOGO[id] : undefined;
  const Icon = logo?.icon ?? Box;
  // decorativo: o nome do framework ou do projeto está sempre ao lado
  return (
    <span
      aria-hidden
      style={{ width: size, height: size }}
      className={cx(
        "inline-flex shrink-0 items-center justify-center border border-line bg-raised",
        logo ? "text-fg" : "text-fg3",
        size === 24 ? "rounded-[7px]" : size === 32 ? "rounded-[9px]" : "rounded-[11px]",
        className,
      )}
    >
      <Icon size={size === 24 ? 14 : size === 32 ? 18 : 22} color={logo?.color} />
    </span>
  );
}
