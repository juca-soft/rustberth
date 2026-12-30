import { cx } from "./ui";

// Monogramas neutros no lugar de logos de marcas.
const MONO: Record<string, string> = {
  vite: "Vi",
  astro: "As",
  angular: "Ng",
  cra: "Re",
  gatsby: "Ga",
  docusaurus: "Do",
  vue: "Vu",
  html: "</>",
  nextjs: "N",
  nuxt: "Nu",
  sveltekit: "Sv",
  remix: "Rx",
  nestjs: "Ne",
  hono: "Ho",
  express: "Ex",
  node: "JS",
  fastapi: "Fa",
  flask: "Fl",
  django: "Dj",
  streamlit: "St",
  python: "Py",
  go: "Go",
  rust: "Rs",
  php: "Php",
  docker: "Dk",
  other: "·",
};

export function FrameworkMark({ id, size = 32, className }: { id: string | null | undefined; size?: 24 | 32 | 40; className?: string }) {
  const text = (id && MONO[id]) || "·";
  return (
    <span
      aria-hidden
      style={{ width: size, height: size }}
      className={cx(
        "inline-flex shrink-0 items-center justify-center border border-line bg-raised font-mono font-medium text-fg2",
        size === 24 ? "rounded-[7px] text-[10px]" : size === 32 ? "rounded-[9px] text-[11px]" : "rounded-[11px] text-xs",
        className,
      )}
    >
      {text}
    </span>
  );
}
