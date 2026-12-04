-- RustBerth: schema inicial

CREATE TABLE projects (
    id                    TEXT PRIMARY KEY,                 -- uuid v4
    name                  TEXT NOT NULL,
    slug                  TEXT NOT NULL UNIQUE,             -- usado em pastas, containers e CLI
    driver                TEXT NOT NULL CHECK (driver IN ('static', 'container', 'native')),

    -- origem do código
    source_type           TEXT NOT NULL CHECK (source_type IN ('github', 'git', 'local')),
    repo_url              TEXT,                             -- github/git
    branch                TEXT NOT NULL DEFAULT 'main',
    local_path            TEXT,                             -- local
    root_dir              TEXT NOT NULL DEFAULT '',         -- subpasta (monorepo)

    -- comandos
    install_cmd           TEXT,                             -- ex.: pnpm install / pip install -r requirements.txt
    build_cmd             TEXT,                             -- ex.: pnpm build
    start_cmd             TEXT,                             -- native: ex.: python main.py
    output_dir            TEXT NOT NULL DEFAULT 'dist',     -- static
    dockerfile_path       TEXT NOT NULL DEFAULT 'Dockerfile', -- container
    container_port        INTEGER,                          -- container: porta interna do app

    -- rede
    internal_port         INTEGER UNIQUE,                   -- 127.0.0.1:<porta>, alocada automaticamente
    hostname              TEXT UNIQUE,                      -- subdomínio público (Cloudflare)
    health_path           TEXT,                             -- ex.: /health

    -- comportamento
    auto_deploy           INTEGER NOT NULL DEFAULT 1,       -- deploy a cada push na branch
    desktop_session       INTEGER NOT NULL DEFAULT 0,       -- Windows: rodar via agente na sessão do usuário (GUI/Office)
    desired_state         TEXT NOT NULL DEFAULT 'stopped' CHECK (desired_state IN ('running', 'stopped')),
    active_deployment_id  TEXT,

    created_at            TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at            TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE TABLE deployments (
    id              TEXT PRIMARY KEY,
    project_id      TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    status          TEXT NOT NULL DEFAULT 'queued'
                    CHECK (status IN ('queued', 'fetching', 'building', 'starting', 'ready', 'failed', 'cancelled', 'superseded')),
    trigger         TEXT NOT NULL CHECK (trigger IN ('manual', 'webhook', 'local', 'cli', 'rollback')),
    git_ref         TEXT,
    commit_sha      TEXT,
    commit_message  TEXT,
    commit_author   TEXT,
    release_path    TEXT,
    image_tag       TEXT,
    error           TEXT,
    created_at      TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    started_at      TEXT,
    finished_at     TEXT
);

CREATE INDEX idx_deployments_project ON deployments(project_id, created_at DESC);

CREATE TABLE env_vars (
    project_id      TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    key             TEXT NOT NULL,
    value_enc       TEXT NOT NULL,                          -- base64(nonce || ciphertext), ChaCha20-Poly1305
    scope           TEXT NOT NULL DEFAULT 'both' CHECK (scope IN ('build', 'runtime', 'both')),
    PRIMARY KEY (project_id, key)
);

CREATE TABLE settings (
    key             TEXT PRIMARY KEY,
    value           TEXT NOT NULL
);
