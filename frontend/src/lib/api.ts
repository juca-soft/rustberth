// Cliente da API do RustBerth.

export type DriverKind = "static" | "container" | "native";
export type SourceType = "github" | "git" | "local";
export type DeployStatus =
  | "queued"
  | "fetching"
  | "building"
  | "starting"
  | "ready"
  | "failed"
  | "cancelled"
  | "superseded";
export type DeployTrigger = "manual" | "webhook" | "local" | "cli" | "rollback";

export interface Project {
  id: string;
  name: string;
  slug: string;
  driver: DriverKind;
  source_type: SourceType;
  repo_url: string | null;
  branch: string;
  local_path: string | null;
  root_dir: string;
  install_cmd: string | null;
  build_cmd: string | null;
  start_cmd: string | null;
  output_dir: string;
  dockerfile_path: string;
  container_port: number | null;
  internal_port: number | null;
  hostname: string | null;
  health_path: string | null;
  auto_deploy: boolean;
  desktop_session: boolean;
  desired_state: "running" | "stopped";
  active_deployment_id: string | null;
  framework: string | null;
  created_at: string;
  updated_at: string;
}

export interface ProjectSummary extends Project {
  last_status: DeployStatus | null;
  last_commit_message: string | null;
  last_commit_sha: string | null;
  last_trigger: DeployTrigger | null;
  last_deployed_at: string | null;
}

export interface ProjectInput {
  name: string;
  slug?: string;
  driver: DriverKind;
  source_type: SourceType;
  repo_url: string | null;
  branch: string;
  local_path: string | null;
  root_dir: string;
  install_cmd: string | null;
  build_cmd: string | null;
  start_cmd: string | null;
  output_dir: string;
  dockerfile_path: string;
  container_port: number | null;
  hostname: string | null;
  health_path: string | null;
  auto_deploy: boolean;
  desktop_session: boolean;
  framework: string | null;
}

export interface Deployment {
  id: string;
  project_id: string;
  status: DeployStatus;
  trigger: DeployTrigger;
  git_ref: string | null;
  commit_sha: string | null;
  commit_message: string | null;
  commit_author: string | null;
  release_path: string | null;
  image_tag: string | null;
  error: string | null;
  created_at: string;
  started_at: string | null;
  finished_at: string | null;
}

export interface DeploymentRow extends Deployment {
  project_name: string;
  project_slug: string;
  project_active_id: string | null;
}

export interface EnvVar {
  key: string;
  value: string;
  scope: "build" | "runtime" | "both";
}

export interface RuntimeStatus {
  state: "running" | "stopped" | "crashloop" | "unknown";
  pid?: number;
  restarts?: number;
  detail?: string;
}

export interface Repo {
  full_name: string;
  clone_url: string;
  default_branch: string;
  private: boolean;
  pushed_at: string | null;
}

export interface Preset {
  id: string;
  name: string;
  language: string;
  driver: DriverKind;
  install: string | null;
  build: string | null;
  output: string;
  start: string | null;
  container_port: number | null;
  note: string | null;
}

export interface Detection {
  framework: string;
  name: string;
  driver: DriverKind;
  install_cmd: string | null;
  build_cmd: string | null;
  output_dir: string;
  start_cmd: string | null;
  container_port: number | null;
  package_manager: string | null;
  note: string | null;
}

export interface InspectResult {
  branch: string | null;
  commit: string | null;
  suggested_root: string;
  suggested_name: string;
  dirs: { path: string; detection: Detection | null }[];
}

export interface Check {
  name: string;
  ok: boolean;
  required: boolean;
  detail: string;
  needed_for: string;
}

export interface SystemInfo {
  version: string;
  os: string;
  listen: string;
  data_dir: string;
  port_range: [number, number];
  keep_releases: number;
  container_command: string;
  agent_listen: string;
  github: { token: boolean } | null;
  cloudflare: { account_id: string; tunnel_id: string } | null;
}

const TOKEN_KEY = "rustberth.token";
let memoryToken = "";

export function getToken(): string {
  try {
    return localStorage.getItem(TOKEN_KEY) ?? memoryToken;
  } catch {
    return memoryToken;
  }
}

export function setToken(t: string) {
  memoryToken = t;
  try {
    if (t) localStorage.setItem(TOKEN_KEY, t);
    else localStorage.removeItem(TOKEN_KEY);
  } catch {
    /* sem storage: o token vale só nesta aba */
  }
}

export class ApiError extends Error {
  constructor(
    message: string,
    public status: number,
  ) {
    super(message);
  }
}

async function req<T>(method: string, path: string, body?: unknown): Promise<T> {
  const r = await fetch(`/api${path}`, {
    method,
    headers: {
      Authorization: `Bearer ${getToken()}`,
      ...(body !== undefined ? { "Content-Type": "application/json" } : {}),
    },
    body: body !== undefined ? JSON.stringify(body) : undefined,
  });
  if (r.status === 401) {
    setToken("");
    if (!location.pathname.startsWith("/login")) location.assign("/login");
    throw new ApiError("Sessão expirada", 401);
  }
  if (!r.ok) {
    const e = await r.json().catch(() => ({}));
    throw new ApiError(e.error ?? `Erro ${r.status}`, r.status);
  }
  return r.status === 204 ? (undefined as T) : r.json();
}

export const api = {
  health: () => fetch("/api/health").then((r) => r.json() as Promise<{ ok: boolean; version: string }>),
  projects: () => req<ProjectSummary[]>("GET", "/projects"),
  project: (id: string) => req<Project>("GET", `/projects/${id}`),
  createProject: (p: ProjectInput) => req<Project>("POST", "/projects", p),
  updateProject: (id: string, p: ProjectInput) => req<Project>("PUT", `/projects/${id}`, p),
  deleteProject: (id: string) => req<void>("DELETE", `/projects/${id}`),
  deploy: (id: string, ref?: string) => req<Deployment>("POST", `/projects/${id}/deploy`, ref ? { ref } : {}),
  start: (id: string) => req("POST", `/projects/${id}/start`),
  stop: (id: string) => req("POST", `/projects/${id}/stop`),
  restart: (id: string) => req("POST", `/projects/${id}/restart`),
  status: (id: string) => req<RuntimeStatus>("GET", `/projects/${id}/status`),
  projectDeployments: (id: string) => req<Deployment[]>("GET", `/projects/${id}/deployments`),
  deployments: (limit = 100) => req<DeploymentRow[]>("GET", `/deployments?limit=${limit}`),
  deployment: (id: string) => req<Deployment>("GET", `/deployments/${id}`),
  rollback: (depId: string) => req<Deployment>("POST", `/deployments/${depId}/rollback`),
  env: (id: string) => req<EnvVar[]>("GET", `/projects/${id}/env`),
  setEnv: (id: string, vars: EnvVar[]) => req<void>("PUT", `/projects/${id}/env`, vars),
  repos: () => req<Repo[]>("GET", "/github/repos"),
  frameworks: () => req<Preset[]>("GET", "/frameworks"),
  inspect: (body: { source_type: SourceType; repo_url?: string; branch?: string; local_path?: string }) =>
    req<InspectResult>("POST", "/inspect", body),
  doctor: () => req<Check[]>("GET", "/system/doctor"),
  systemInfo: () => req<SystemInfo>("GET", "/system/info"),
};

/** EventSource não manda headers: o token vai na query. */
export function logStream(path: string, onLine: (l: string) => void, onEnd?: () => void): () => void {
  const es = new EventSource(`/api${path}?token=${encodeURIComponent(getToken())}`);
  es.onmessage = (e) => {
    if (e.data === "[fim]") {
      es.close();
      onEnd?.();
      return;
    }
    onLine(e.data);
  };
  es.onerror = () => {
    // o servidor fecha o stream quando o deploy termina
    if (es.readyState === EventSource.CLOSED) onEnd?.();
  };
  return () => es.close();
}
