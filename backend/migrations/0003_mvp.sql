-- MVP: previews, domínios, usuários, limites e variáveis por ambiente

ALTER TABLE projects ADD COLUMN cpu_limit REAL;                                 -- container: núcleos (ex.: 0.5)
ALTER TABLE projects ADD COLUMN memory_limit_mb INTEGER;                        -- container
ALTER TABLE projects ADD COLUMN previews_enabled INTEGER NOT NULL DEFAULT 1;    -- preview por PR e branch
-- Processo nativo pode ser um bot, que não pode rodar em dobro, e quem desligou o deploy
-- automático não espera que um push publique algo: nesses, preview só se a pessoa ligar.
UPDATE projects SET previews_enabled = 0 WHERE driver = 'native' OR auto_deploy = 0;

-- Um preview por branch. O PR, quando existe, fica ligado ao preview da branch dele.
CREATE TABLE previews (
    id                    TEXT PRIMARY KEY,
    project_id            TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    branch                TEXT NOT NULL,
    slug                  TEXT NOT NULL,                    -- usado em container, log e URL
    pr_number             INTEGER,
    port                  INTEGER,                          -- 127.0.0.1:<porta>; NULL depois de encerrado
    hostname              TEXT,
    comment_id            INTEGER,                          -- comentário do PR (sempre o mesmo)
    active_deployment_id  TEXT,
    created_at            TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    closed_at             TEXT,
    UNIQUE (project_id, branch),
    UNIQUE (project_id, slug)
);

ALTER TABLE deployments ADD COLUMN environment TEXT NOT NULL DEFAULT 'production';
ALTER TABLE deployments ADD COLUMN branch TEXT;
ALTER TABLE deployments ADD COLUMN preview_id TEXT;
ALTER TABLE deployments ADD COLUMN port INTEGER;            -- porta em que esta versão roda (NULL = a do projeto)

-- Domínios do projeto. projects.hostname continua sendo o principal (o primeiro).
CREATE TABLE domains (
    hostname        TEXT PRIMARY KEY,
    project_id      TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    status          TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'active', 'manual', 'error')),
    error           TEXT,
    created_at      TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);
INSERT INTO domains (hostname, project_id, status)
    SELECT lower(hostname), id, 'active' FROM projects WHERE hostname IS NOT NULL AND hostname <> '';

-- A mesma chave pode ter um valor por ambiente.
CREATE TABLE env_vars_new (
    project_id      TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    key             TEXT NOT NULL,
    value_enc       TEXT NOT NULL,
    scope           TEXT NOT NULL DEFAULT 'both' CHECK (scope IN ('build', 'runtime', 'both')),
    target          TEXT NOT NULL DEFAULT 'all' CHECK (target IN ('all', 'production', 'preview')),
    PRIMARY KEY (project_id, key, target)
);
INSERT INTO env_vars_new (project_id, key, value_enc, scope) SELECT project_id, key, value_enc, scope FROM env_vars;
DROP TABLE env_vars;
ALTER TABLE env_vars_new RENAME TO env_vars;

-- Entregas de webhook já processadas (X-GitHub-Delivery)
CREATE TABLE webhook_deliveries (
    id              TEXT PRIMARY KEY,
    received_at     TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE TABLE users (
    id              TEXT PRIMARY KEY,
    username        TEXT NOT NULL UNIQUE,
    password_hash   TEXT NOT NULL,                          -- argon2id
    created_at      TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE TABLE sessions (
    token_hash      TEXT PRIMARY KEY,                       -- sha256 do cookie
    user_id         TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    expires_at      TEXT NOT NULL,
    created_at      TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);
