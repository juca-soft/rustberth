import type { Deployment } from "../lib/api";
import { duration } from "../lib/format";
import { cx } from "./ui";

// O "momento" do painel: as quatro etapas de um deploy, como uma régua de atracação.
const STEPS = [
  { key: "fetching", label: "Buscar código", hint: "git ou pasta local" },
  { key: "building", label: "Build", hint: "instalar e compilar" },
  { key: "starting", label: "Iniciar", hint: "subir e testar" },
  { key: "ready", label: "No ar", hint: "release ativa" },
] as const;

const ORDER = ["queued", "fetching", "building", "starting", "ready"];

export function DeploySteps({ dep }: { dep: Deployment }) {
  const failed = dep.status === "failed" || dep.status === "cancelled";
  // em que etapa parou: deduzida do que já foi gravado no deploy
  const reached = failed
    ? dep.image_tag || dep.release_path
      ? dep.image_tag
        ? 3
        : 2
      : 1
    : dep.status === "superseded"
      ? 4
      : Math.max(0, ORDER.indexOf(dep.status));

  return (
    <ol className="grid grid-cols-4 gap-px overflow-hidden rounded-box border border-line bg-line max-sm:grid-cols-2">
      {STEPS.map((s, i) => {
        const n = i + 1;
        const done = n < reached || (n === reached && !failed && dep.status !== "queued" && (dep.status === "ready" || dep.status === "superseded"));
        const current = n === reached && !done;
        const broke = failed && current;
        return (
          <li key={s.key} className="relative bg-surface px-5 pt-5 pb-4">
            {/* trilho */}
            <div className="mb-4 h-1 overflow-hidden rounded-full bg-raised">
              <div
                className={cx(
                  "h-full rounded-full transition-[width] duration-500 ease-out",
                  broke ? "w-full bg-err" : done ? "w-full bg-ok" : current ? "dot-live w-1/2 bg-accent" : "w-0",
                )}
              />
            </div>
            <div className="flex items-baseline justify-between gap-2">
              <span className={cx("text-sm font-medium", done || current ? "text-fg" : "text-fg3")}>{s.label}</span>
              <span className="font-mono text-[11px] text-fg3 tabular-nums">{String(n).padStart(2, "0")}</span>
            </div>
            <p className={cx("mt-1 text-xs", broke ? "text-err" : "text-fg3")}>
              {broke ? "Falhou aqui" : s.key === "ready" && done ? duration(dep.started_at ?? dep.created_at, dep.finished_at) : s.hint}
            </p>
          </li>
        );
      })}
    </ol>
  );
}
