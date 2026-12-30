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
  cpu_limit: number | null;
  memory_limit_mb: number | null;
  previews_enabled: boolean;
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
  cpu_limit: number | null;
  memory_limit_mb: number | null;
  previews_enabled: boolean;
}

export type Environment = "production" | "preview";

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
  environment: Environment;
  branch: string | null;
  preview_id: string | null;
  port: number | null;
}

export interface Preview {
  id: string;
  project_id: string;
  branch: string;
  slug: string;
  pr_number: number | null;
  port: number | null;
  hostname: string | null;
  active_deployment_id: string | null;
  created_at: string;
}

export interface Domain {
  hostname: string;
  status: "pending" | "active" | "manual" | "error";
  error: string | null;
  created_at: string;
}

/** Uso por instância: a chave é o slug do projeto ou `slug--preview`. */
export type UsageMap = Record<string, { cpu_percent: number | null; memory_mb: number }>;

export interface LogMatch {
  file: string;
  line: number;
  text: string;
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
  target: "all" | "production" | "preview";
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
  /** Projetos deste servidor que já usam o repositório. */
  projects: string[];
}

export interface GithubStatus {
  connected: boolean;
  app: { slug: string; html_url: string; install_url: string; webhook: boolean } | null;
  installations: { account: string; html_url: string; all_repos: boolean; suspended: boolean }[];
  fixed_token: boolean;
  public_url: string | null;
  error: string | null;
}

export interface ServerSettings {
  server_name: string;
  public_url: string | null;
  preview_domain: string | null;
  log_retention_days: number;
  update_check: boolean;
  auto_update: boolean;
  /** Hora local do servidor, de 0 a 23. */
  auto_update_hour: number;
  auto_backup: boolean;
  backup_keep: number;
}

export interface CloudflareStatus {
  connected: boolean;
  account_id: string | null;
  tunnel_id: string | null;
  /** Veio do rustberth.toml, não do painel. */
  from_file: boolean;
}

export interface CloudflareAccount {
  id: string;
  name: string;
  tunnels: { id: string; name: string; status: string; remote: boolean }[];
}

export interface Metrics {
  hostname: string;
  cores: number;
  cpu: number;
  mem_used: number;
  mem_total: number;
  disk_used: number;
  disk_total: number;
  uptime: number;
  history: { t: number; cpu: number; mem: number }[];
}

export interface UpdateStatus {
  current: string;
  latest: { version: string; notes: string; url: string; published_at: string | null } | null;
  available: boolean;
  checked_at: string | null;
  error: string | null;
  can_install: boolean;
  /** Por que o painel não instala sozinho, e o que fazer. */
  manual: string | null;
  /** A versão anterior volta sozinha se a nova não responder. */
  can_roll_back: boolean;
  last: {
    op: "update" | "uninstall";
    step: "downloading" | "installing" | "checking" | "done" | "rolled_back" | "failed";
    version: string | null;
    error: string | null;
    at: string;
  } | null;
}

/** O que fica no servidor depois da remoção. */
export interface Keep {
  projects: boolean;
  config: boolean;
  logs: boolean;
  tools: boolean;
}

export interface Toolchain {
  id: string;
  name: string;
  pinned: string;
  note: string | null;
  installed: string | null;
  in_use: string | null;
  latest: string | null;
  installing: boolean;
  error: string | null;
}

export interface AuthState {
  user: string | null;
  setup_required: boolean;
  /** O assistente do primeiro acesso já terminou. */
  onboarded: boolean;
  server_name: string | null;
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
  /** O RustBerth gera a imagem deste framework sem precisar de Dockerfile. */
  container_ready: boolean;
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
  dirs: { path: string; detection: Detection | null; compose: string | null; dockerfile: boolean }[];
  /** O Docker (ou Podman) responde neste servidor. */
  container_engine: boolean;
}

export interface Check {
  name: string;
  ok: boolean;
  required: boolean;
  detail: string;
  needed_for: string;
  fix: string | null;
}

export interface SystemInfo {
  version: string;
  os: string;
  listen: string;
  proxy_listen: string;
  data_dir: string;
  port_range: [number, number];
  keep_releases: number;
  container_command: string;
  agent_listen: string;
  cloudflare: { account_id: string; tunnel_id: string } | null;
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
    headers: body !== undefined ? { "Content-Type": "application/json" } : undefined,
    body: body !== undefined ? JSON.stringify(body) : undefined,
  });
  if (r.status === 401) {
    if (!/^\/(login|setup)/.test(location.pathname)) location.assign("/login");
    throw new ApiError("Sessão expirada", 401);
  }
  if (!r.ok) {
    const e = await r.json().catch(() => ({}));
    throw new ApiError(e.error ?? `Erro ${r.status}`, r.status);
  }
  // 202 e 204 podem vir sem corpo
  const text = await r.text();
  return (text ? JSON.parse(text) : undefined) as T;
}

const q = encodeURIComponent;

export const api = {
  health: () => fetch("/api/health").then((r) => r.json() as Promise<{ ok: boolean; version: string }>),
  authState: () => req<AuthState>("GET", "/auth/state"),
  setup: (username: string, password: string, token: string) => req("POST", "/auth/setup", { username, password, token }),
  login: (username: string, password: string) => req("POST", "/auth/login", { username, password }),
  logout: () => req<void>("POST", "/auth/logout"),
  changePassword: (current: string, next: string) => req<void>("POST", "/auth/password", { current, new: next }),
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
  redeploy: (depId: string) => req<Deployment>("POST", `/deployments/${depId}/redeploy`),
  promote: (depId: string) => req<Deployment>("POST", `/deployments/${depId}/promote`),
  cancel: (depId: string) => req<void>("POST", `/deployments/${depId}/cancel`),
  previews: (id: string) => req<Preview[]>("GET", `/projects/${id}/previews`),
  createPreview: (id: string, branch: string) => req<Deployment>("POST", `/projects/${id}/previews`, { branch }),
  closePreview: (previewId: string) => req<void>("DELETE", `/previews/${previewId}`),
  domains: (id: string) => req<Domain[]>("GET", `/projects/${id}/domains`),
  addDomain: (id: string, hostname: string) => req<Domain>("POST", `/projects/${id}/domains`, { hostname }),
  retryDomain: (id: string, hostname: string) => req<Domain>("POST", `/projects/${id}/domains/${q(hostname)}/retry`),
  removeDomain: (id: string, hostname: string) => req<void>("DELETE", `/projects/${id}/domains/${q(hostname)}`),
  usage: () => req<UsageMap>("GET", "/usage"),
  searchLogs: (id: string, text: string, preview: string) =>
    req<LogMatch[]>("GET", `/projects/${id}/logs/search?q=${q(text)}&preview=${q(preview)}`),
  env: (id: string) => req<EnvVar[]>("GET", `/projects/${id}/env`),
  setEnv: (id: string, vars: EnvVar[]) => req<void>("PUT", `/projects/${id}/env`, vars),
  repos: () => req<Repo[]>("GET", "/github/repos"),
  github: () => req<GithubStatus>("GET", "/github"),
  connectGithub: (org: string) => req<{ action: string; manifest: string }>("POST", "/github/connect", { org: org || null }),
  disconnectGithub: () => req<{ warnings: string[] }>("DELETE", "/github"),
  settings: () => req<ServerSettings>("GET", "/settings"),
  saveSettings: (s: Partial<ServerSettings>) => req<ServerSettings>("PUT", "/settings", s),
  finishOnboarding: () => req<void>("POST", "/onboarding/finish"),
  metrics: () => req<Metrics>("GET", "/metrics"),
  cloudflare: () => req<CloudflareStatus>("GET", "/cloudflare"),
  discoverCloudflare: (api_token: string) => req<CloudflareAccount[]>("POST", "/cloudflare/discover", { api_token }),
  connectCloudflare: (c: { api_token: string; account_id: string; tunnel_id: string }) => req<void>("PUT", "/cloudflare", c),
  disconnectCloudflare: () => req<void>("DELETE", "/cloudflare"),
  update: () => req<UpdateStatus>("GET", "/update"),
  checkUpdate: () => req<UpdateStatus>("POST", "/update/check"),
  installUpdate: () => req<void>("POST", "/update"),
  uninstall: (password: string, confirm: string, keep: Keep) => req<void>("POST", "/system/uninstall", { password, confirm, keep }),
  toolchains: () => req<Toolchain[]>("GET", "/toolchains"),
  installToolchain: (id: string, version?: string) => req<void>("POST", `/toolchains/${id}`, { version: version ?? null }),
  frameworks: () => req<Preset[]>("GET", "/frameworks"),
  inspect: (body: { source_type: SourceType; repo_url?: string; branch?: string; local_path?: string }) =>
    req<InspectResult>("POST", "/inspect", body),
  doctor: () => req<Check[]>("GET", "/system/doctor"),
  systemInfo: () => req<SystemInfo>("GET", "/system/info"),
};

/** `onOpen` roda também a cada reconexão, quando o servidor reenvia o histórico. */
export function logStream(path: string, on: { open: () => void; line: (l: string) => void; end?: () => void }): () => void {
  const es = new EventSource(`/api${path}`);
  es.onopen = on.open;
  es.onmessage = (e) => {
    if (e.data === "[fim]") {
      es.close();
      on.end?.();
      return;
    }
    on.line(e.data);
  };
  es.onerror = () => {
    // CONNECTING: o navegador tenta de novo sozinho
    if (es.readyState === EventSource.CLOSED) on.end?.();
  };
  return () => es.close();
}
