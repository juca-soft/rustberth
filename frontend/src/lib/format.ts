import type { Deployment, DeployStatus, DeployTrigger, ProjectSummary } from "./api";

const rtf = new Intl.RelativeTimeFormat("pt-BR", { numeric: "auto" });

/** "há 3 min", "ontem", "12 de nov." */
export function ago(iso: string | null | undefined): string {
  if (!iso) return "";
  const then = new Date(iso).getTime();
  const s = Math.round((then - Date.now()) / 1000);
  const abs = Math.abs(s);
  if (abs < 45) return "agora";
  if (abs < 3600) return rtf.format(Math.round(s / 60), "minute");
  if (abs < 86400) return rtf.format(Math.round(s / 3600), "hour");
  if (abs < 86400 * 7) return rtf.format(Math.round(s / 86400), "day");
  return new Date(iso).toLocaleDateString("pt-BR", { day: "numeric", month: "short" });
}

export function dateTime(iso: string | null | undefined): string {
  if (!iso) return "";
  return new Date(iso).toLocaleString("pt-BR", { dateStyle: "short", timeStyle: "medium" });
}

/** Duração entre dois instantes: "48s", "2m 05s". */
export function duration(from: string | null, to: string | null): string {
  if (!from) return "";
  const ms = (to ? new Date(to).getTime() : Date.now()) - new Date(from).getTime();
  const s = Math.max(0, Math.round(ms / 1000));
  if (s < 60) return `${s}s`;
  return `${Math.floor(s / 60)}m ${String(s % 60).padStart(2, "0")}s`;
}

export const statusLabel: Record<DeployStatus, string> = {
  queued: "Na fila",
  fetching: "Buscando código",
  building: "Construindo",
  starting: "Iniciando",
  ready: "No ar",
  failed: "Falhou",
  cancelled: "Cancelado",
  superseded: "Substituído",
};

export const triggerLabel: Record<DeployTrigger, string> = {
  manual: "Manual",
  webhook: "Push",
  local: "Pasta local",
  cli: "Terminal",
  rollback: "Rollback",
};

const fallbackTitle: Record<DeployTrigger, string> = {
  manual: "Deploy manual",
  webhook: "Deploy por push",
  local: "Deploy da pasta local",
  cli: "Deploy pelo terminal",
  rollback: "Rollback",
};

/** Título de um deploy: a mensagem do commit ou, sem commit, o que o disparou. */
export const deployTitle = (d: { commit_message: string | null; trigger: DeployTrigger }) => d.commit_message ?? fallbackTitle[d.trigger];

export const inProgress = (s: DeployStatus | null | undefined) =>
  s === "queued" || s === "fetching" || s === "building" || s === "starting";

export const shortSha = (sha: string | null | undefined) => (sha ? sha.slice(0, 7) : "");

/** "github.com/user/repo" a partir de qualquer URL git. */
export function repoLabel(url: string | null | undefined): string {
  if (!url) return "";
  return url
    .replace(/^https?:\/\//, "")
    .replace(/^git@([^:]+):/, "$1/")
    .replace(/\.git$/, "")
    .replace(/^github\.com\//, "");
}

/** "0,4% CPU, 52 MB" */
export function usageText(u: { cpu_percent: number | null; memory_mb: number } | undefined): string {
  if (!u) return "";
  const n = (v: number, d: number) => v.toLocaleString("pt-BR", { maximumFractionDigits: d });
  const mem = u.memory_mb >= 1024 ? `${n(u.memory_mb / 1024, 1)} GB` : `${n(u.memory_mb, 0)} MB`;
  return u.cpu_percent === null ? mem : `${n(u.cpu_percent, 1)}% CPU, ${mem}`;
}

/** Situação da produção em uma frase: o que está no ar vale mais que o último deploy. */
export function projectState(p: ProjectSummary): { status: DeployStatus | null; label: string } {
  if (!p.last_status) return { status: null, label: "Sem deploy" };
  if (inProgress(p.last_status)) return { status: p.last_status, label: statusLabel[p.last_status] };
  if (!p.active_deployment_id) return { status: p.last_status, label: statusLabel[p.last_status] };
  if (p.desired_state === "stopped") return { status: "superseded", label: "Parado" };
  if (p.last_status === "failed") return { status: "failed", label: "No ar, último deploy falhou" };
  return { status: "ready", label: "No ar" };
}

/** Só uma versão por ambiente fica "ready"; as anteriores viram "superseded". */
export const isLive = (d: Deployment) => d.status === "ready";
export const canCancel = (d: Deployment) => d.status === "queued" || d.status === "fetching" || d.status === "building";
export const canRollback = (d: Deployment) => d.environment === "production" && d.status === "superseded" && !!d.release_path;
export const canPromote = (d: Deployment) => d.environment === "preview" && !!d.commit_sha && (d.status === "ready" || d.status === "superseded");

/** "3,2 GB" a partir de bytes. */
export function bytes(n: number): string {
  const units = ["B", "KB", "MB", "GB", "TB"];
  let i = 0;
  while (n >= 1024 && i < units.length - 1) {
    n /= 1024;
    i++;
  }
  return `${n.toLocaleString("pt-BR", { maximumFractionDigits: n < 100 && i > 2 ? 1 : 0 })} ${units[i]}`;
}

/** Tempo ligado: "12 dias", "3 h 20 min". */
export function uptime(s: number): string {
  const d = Math.floor(s / 86400);
  if (d >= 1) return d === 1 ? "1 dia" : `${d} dias`;
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  return h ? `${h} h ${m} min` : `${m} min`;
}
