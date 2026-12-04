import type { DeployStatus, DeployTrigger } from "./api";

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
