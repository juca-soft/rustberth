# RustBerth — Arquitetura (v0.2)

> "Vercel privada" para servidores próprios e de clientes, em **Linux** e **Windows / Windows Server**.
> Um único binário em Rust com o painel React embutido.

---

## 1. Objetivos

| # | Objetivo | Como o RustBerth resolve |
|---|----------|--------------------------|
| 1 | Deploy fácil, estilo Vercel | Conectar GitHub → escolher repo → deploy automático a cada `push` |
| 2 | Deploy local | Projeto com origem `local` (pasta já no servidor) + CLI `rustberth deploy` |
| 3 | Isolar websites/APIs | Driver `container` (Docker Engine/Podman) e driver `static` (servido pelo próprio RustBerth) |
| 4 | Rodar RPA (Brave/Playwright) e Office direto no Windows | Driver `native` executado pelo **agente desktop**, dentro da sessão do usuário |
| 5 | Não "bugar" como no deploy via PowerShell | Processos supervisionados pelo RustBerth, não pela sessão do PowerShell/SSH |
| 6 | Expor na internet | Cloudflare Tunnel já ativo + API da Cloudflare (Ingress + CNAME) |
| 7 | Vários servidores de clientes | Cada servidor roda sua instância independente (modo "hub" fica para depois) |

### Por que o deploy via PowerShell "buga" no Windows

São três causas clássicas, e a arquitetura ataca as três:

1. **O processo morre junto com a sessão.** Um `python bot.py` iniciado numa sessão de PowerShell (RDP/SSH/WinRM) é filho daquela sessão. Ao fechar a sessão, o Windows encerra o processo, ou ele fica órfão sem ninguém reiniciá-lo.
2. **Session 0.** Se o processo é iniciado por um serviço ou por uma tarefa agendada "sem usuário logado", ele roda na *Session 0*, que não tem desktop. O Brave em modo visível e o Office (COM/automação) falham ou travam.
3. **Ambiente diferente.** `PATH`, `.venv`, perfil do usuário, `%APPDATA%` e o idioma mudam conforme quem iniciou o processo.

**Solução:** dois papéis no mesmo binário.

---

## 2. Visão geral

```
                    Internet
                       │
              Cloudflare Tunnel (cloudflared já instalado)
                       │  ingress: app.cliente.com → http://127.0.0.1:29110
                       ▼
┌──────────────────────────── Servidor (Linux ou Windows) ───────────────────────────┐
│                                                                                     │
│  rustberth serve  (sempre ligado: systemd / tarefa "na inicialização")              │
│  ├─ API REST + SSE (axum) + painel React embutido (rust-embed)                      │
│  ├─ SQLite (projetos, deploys, env vars criptografadas)                             │
│  ├─ Fontes: GitHub (git clone/fetch) │ pasta local                                  │
│  ├─ Pipeline de deploy: fonte → release → build → start → healthcheck → swap        │
│  ├─ Drivers:                                                                        │
│  │   ├─ static     → servidor HTTP interno, uma porta por projeto                   │
│  │   ├─ container  → docker/podman CLI (no Windows: Docker Engine dentro do WSL2)   │
│  │   └─ native     → ProcessHost ──┬─ Local  (Linux, ou Windows sem GUI)            │
│  │                                 └─ Agente (Windows com GUI) ──────────┐          │
│  └─ Cloudflare API (Ingress + DNS)                                       │ HTTP     │
│                                                                          │ 127.0.0.1│
│  rustberth agent  (só no Windows; inicia no LOGON do usuário de RPA)  ◄──┘ + token  │
│  └─ Inicia/para/supervisiona processos DENTRO da sessão interativa                  │
│      → Brave visível, Playwright headed, Office/COM funcionam                       │
└─────────────────────────────────────────────────────────────────────────────────────┘
```

### Papéis do binário (CLI)

| Comando | Onde | Para quê |
|---------|------|----------|
| `rustberth init` | todos | Cria `rustberth.toml`, a pasta `data/`, a chave mestra e o token de admin |
| `rustberth serve` | todos | Servidor principal (API, painel, builds, drivers) |
| `rustberth agent` | Windows | Agente desktop: executa os processos `native` na sessão do usuário |
| `rustberth deploy <slug> [--path DIR]` | todos | Dispara o deploy pela linha de comando ("vercel deploy") |

---

## 3. Fontes de código

| `source_type` | Descrição | Como o código chega à release |
|---------------|-----------|-------------------------------|
| `github` | Repo da tua conta (público ou privado) | `git fetch` no cache `repo/`, depois `git worktree add releases/<id> <sha>` |
| `git` | Qualquer URL git (GitLab, Gitea…) | Igual ao `github`, sem integração de webhook/listagem |
| `local` | Pasta que já está no servidor | Cópia da pasta para `releases/<id>` (ignora `.git`, `node_modules`, `.venv`, `target`, `__pycache__`) |

**Autenticação no GitHub, em duas fases:**

- **Fase 1 (MVP):** token fine-grained (PAT) no `rustberth.toml`. Lista os repos, faz clone privado com `http.extraHeader` (o token não fica gravado no `.git/config`) e valida o webhook com o segredo HMAC.
- **Fase 3:** **GitHub App via fluxo de manifest**, como o Coolify faz. O painel tem um botão "Conectar GitHub" que cria um App só para aquela instância. Os tokens de instalação duram 1 hora, os webhooks são configurados sozinhos e o acesso fica limitado aos repos escolhidos. Esse é o caminho certo para servidores de clientes.

**Deploy local**, de duas formas:

- Projeto `local` apontando para `D:\sistemas\robo-cartorio`; o deploy é feito pelo botão no painel.
- `rustberth deploy robo-cartorio --path .`, executado no próprio servidor, chama a API local com o token.

---

## 4. Releases, rollback e estrutura de pastas

Cada deploy gera uma **release imutável**. Para fazer rollback, basta reativar uma release antiga, sem precisar de um novo build.

```
<data_dir>/
├─ rustberth.db
├─ master.key                    # chave das env vars (fora do banco!)
└─ projects/<slug>/
   ├─ repo/                      # cache git (fontes github/git)
   ├─ releases/<deploy_id>/      # código + build daquela versão
   ├─ logs/
   │  ├─ <deploy_id>.log         # log do build
   │  └─ runtime.log             # stdout/stderr da aplicação rodando
   └─ env/<deploy_id>.env        # arquivo de env para o docker (apagado ao parar)
```

O projeto guarda `active_deployment_id`, sem symlink `current`, porque symlinks no Windows dão dor de cabeça.

| Driver | Artefato da release | Rollback |
|--------|---------------------|----------|
| static | `releases/<id>/<output_dir>` | Aponta o servidor HTTP interno para a pasta antiga |
| container | Imagem `rustberth/<slug>:<deploy_id>` | `docker run` da tag antiga |
| native | `releases/<id>/` com a própria `.venv` | Para o processo atual e inicia o da pasta antiga |

Retenção: manter as **N últimas releases**, com N = 5 configurável. As mais antigas são apagadas, junto com as imagens Docker correspondentes.

---

## 5. Pipeline de deploy

```
queued → fetching → building → starting → ready
                          ↘         ↘
                          failed    failed (a release anterior continua no ar)
```

1. **Fetch:** atualiza o cache git, resolve o SHA e cria a release. Na fonte `local`, copia a pasta.
2. **Build:** `install_cmd` e `build_cmd` dentro de `releases/<id>/<root_dir>`, com as env vars do projeto. No driver `container`, é o `docker build`.
3. **Start:** sobe a nova versão.
   - static: troca a pasta servida (atômico).
   - container: sobe `rb-<slug>-<id>` e só depois remove o container antigo.
   - native: para o processo antigo e inicia o novo. Um bot não pode rodar em dobro.
4. **Healthcheck** (opcional): `GET http://127.0.0.1:<porta><health_path>` até responder 2xx, com timeout.
5. **Swap:** `active_deployment_id = novo`. Se algo falhar, a anterior é reativada.

Deploys do mesmo projeto entram numa **fila**, um por vez. Um push novo durante um build cancela o build antigo.

---

## 6. Drivers (`BerthDriver`)

```rust
#[async_trait]
pub trait BerthDriver: Send + Sync {
    fn kind(&self) -> DriverKind;
    /// Constrói a release (install/build ou docker build).
    async fn build(&self, ctx: &DeployCtx, log: &LogSink) -> Result<()>;
    /// Coloca a release no ar.
    async fn start(&self, ctx: &RunCtx, log: &LogSink) -> Result<()>;
    async fn stop(&self, project: &Project) -> Result<()>;
    async fn restart(&self, ctx: &RunCtx, log: &LogSink) -> Result<()>; // padrão: stop + start
    async fn status(&self, project: &Project) -> Result<RuntimeStatus>;
}
```

Os logs são centralizados (seção 8). Por isso, `stream_logs` não precisa existir em cada driver: todos escrevem em `runtime.log`, e esse arquivo é transmitido por SSE.

### 6.1 `static`
- O build roda no host. Isso exige Node instalado (npm, pnpm ou yarn, conforme o projeto); dá para ter um modo "build em container" depois.
- O próprio RustBerth serve o `output_dir` (`tower-http::ServeDir`) em `127.0.0.1:<porta>`, com fallback SPA para `index.html`.
- Não depende de Docker, nginx nem `serve`.

### 6.2 `container`
- Usa o **CLI** `docker`/`podman`, não a API, porque o mesmo código funciona nos dois.
- O comando é configurável:
  - Linux: `["docker"]` ou `["podman"]`
  - Windows: `["wsl", "-d", "Ubuntu", "--", "docker"]` (Docker Engine instalado dentro do WSL2, sem o Docker Desktop)
- No Windows, o RustBerth converte os caminhos (`C:\rustberth\data\...` → `/mnt/c/rustberth/data/...`).
- Mapeamento: `-p 127.0.0.1:<porta>:<container_port>`, `--restart unless-stopped` e `--env-file`.
- O Dockerfile fica no repo. Se não existir, a fase 2 gera um a partir de templates (Node/Hono, Python).

### 6.3 `native`
- Roda **sem container**, direto no sistema: bots, RPA, Office, scripts.
- Python: cria `.venv` dentro da release e instala `requirements.txt`. O `start_cmd` roda com a `.venv` ativada, ou seja, com `PATH` e `VIRTUAL_ENV` ajustados.
- **ProcessHost** (onde o processo realmente roda):
  - `LocalProcessHost`: o próprio `serve` cria o processo. Usado no Linux e em projetos Windows sem GUI.
  - `AgentProcessHost`: envia o pedido ao `rustberth agent` por HTTP em `127.0.0.1`, com token. Usado quando o projeto tem `desktop_session = true`, como Brave visível e Office.
- **Árvore de processos:**
  - Linux: `setsid` (novo grupo de processos) e `kill(-pgid, SIGTERM)`; depois de 10 s, `SIGKILL`.
  - Windows: **Job Object** com `KILL_ON_JOB_CLOSE`. Ao parar, o RustBerth fecha o job e mata a árvore inteira, inclusive os `chrome.exe`/`brave.exe` que o Playwright abriu.
- **Supervisão:** se o processo cai e o estado desejado é "rodando", ele é reiniciado com backoff (1 s, 2 s, 4 s… até 60 s). Depois de 5 quedas em 5 min, o status vira `crashloop` e ele para.

---

## 7. Windows: como instalar para RPA/Office funcionar

> **Atalho:** o `.msi` instala o binário e abre o `rustberth setup`, que faz os passos 2, 3 e 6 abaixo sozinho (winget → Git/Node/Python/cloudflared, WSL + Docker, tarefas agendadas). O passo 1 (usuário dedicado + autologon) continua manual. No Linux, o equivalente é `.deb` + `sudo rustberth setup`.

1. Criar um usuário local dedicado (ex.: `rpa`) e configurar o **logon automático** (Sysinternals Autologon), para a sessão existir depois de um reboot.
2. Rodar `rustberth serve` como **tarefa agendada "Na inicialização"**, com esse mesmo usuário e a opção "executar estando o usuário conectado ou não".
   - Precisa ser o **mesmo usuário** porque as distros do WSL (onde está o Docker) são por usuário. Com SYSTEM, o `wsl docker` não as enxerga.
   - Na fase 2, o `serve` vira um Windows Service de verdade (crate `windows-service`) com `DOCKER_HOST` apontando para o daemon do WSL.
3. Rodar `rustberth agent` como **tarefa agendada "No logon"** do usuário `rpa`.
4. **RDP:** ao terminar de usar, **não minimize nem desconecte simplesmente**. Ao desconectar, a sessão fica sem tela e o Playwright headed/Office podem falhar. Use o script `scripts/windows/desconectar-rdp.ps1`, que roda `tscon %sessionname% /dest:console` e devolve a sessão ao console, mantendo o desktop "vivo".
5. Office: automação COM exige um perfil de usuário carregado e uma sessão interativa. Com o agente, as duas coisas estão garantidas. Ative o Office uma vez, manualmente, com esse usuário.
6. Requisito para o driver `container`: **Windows Server 2022 ou superior** (WSL2). Se o servidor for uma VM, a virtualização aninhada precisa estar habilitada.

Os scripts de instalação ficam em `scripts/windows/` e `scripts/linux/` (unit do systemd).

---

## 8. Logs

- **Logs de build:** cada linha de stdout/stderr vai para `logs/<deploy_id>.log` e para um `broadcast` em memória.
  - `GET /api/deployments/{id}/logs` (SSE): primeiro reenvia o arquivo e depois segue o broadcast ao vivo.
- **Logs de execução:** todos os drivers escrevem em `logs/runtime.log`. No container, isso é feito por um `docker logs -f` seguido pelo RustBerth; no native, pelo stdout/stderr redirecionado (inclusive pelo agente).
  - `GET /api/projects/{id}/runtime-logs` (SSE): faz tail do arquivo.
- Rotação: `runtime.log` é rotacionado ao passar de 10 MB, mantendo 3 arquivos.

---

## 9. Cloudflare Tunnel

Pré-requisito: o túnel precisa ser **gerenciado remotamente**, ou seja, criado no painel Zero Trust e rodando com `cloudflared tunnel run --token ...`. Túneis com `config.yml` local ignoram a API.

Ao salvar um projeto com `hostname`:

1. `GET /accounts/{acc}/cfd_tunnel/{tunnel}/configurations` → lista de ingress.
2. Insere ou atualiza `{hostname, service: "http://127.0.0.1:<porta>"}` e garante `{service: "http_status:404"}` no **final**.
3. `PUT` com a configuração nova.
4. Descobre a zona pelo sufixo do hostname (`GET /zones?name=...`).
5. Cria ou atualiza o CNAME `hostname → <tunnel_id>.cfargotunnel.com` com `proxied: true`.

Ao remover o hostname ou apagar o projeto, a regra de ingress sai e o CNAME é apagado, mas **só** se o conteúdo apontar para este túnel.

Permissões do API Token: `Account › Cloudflare Tunnel › Edit` e `Zone › DNS › Edit`, nas zonas usadas.

---

## 10. Segurança

| Ponto | Decisão |
|-------|---------|
| Acesso ao painel | MVP: token de admin (`Authorization: Bearer`). Fase 2: login com usuário/senha (argon2) e cookie de sessão |
| Portas | Bloco 29100–29199: painel 29100, agente 29101, 29102–29109 reservadas, projetos 29110–29199 |
| Exposição | O painel escuta em `127.0.0.1:29100`. Se for publicado pelo túnel, use **Cloudflare Access** na frente |
| Webhook | `/webhooks/github` é a única rota pública sem token, e só com HMAC SHA-256 válido (comparação em tempo constante) |
| Env vars | Criptografadas no SQLite (ChaCha20-Poly1305); a chave fica em `master.key`, fora do banco |
| Token do GitHub | Nunca vai para o `.git/config`; é passado por `-c http.extraHeader` a cada comando |
| Agente Windows | Escuta só em `127.0.0.1`, com token compartilhado no `rustberth.toml` |
| Comandos | Rodam como o usuário do RustBerth. Em servidores de clientes, use um usuário dedicado e não admin quando possível |

---

## 11. Modelo de dados (SQLite)

- `projects`: nome, slug, driver, origem (`github|git|local`), repo/branch/caminho local, `root_dir`, comandos (install/build/start), `output_dir`, porta do container, Dockerfile, porta interna, hostname, healthcheck, `auto_deploy`, `desktop_session`, `desired_state`, `active_deployment_id`
- `deployments`: projeto, status, gatilho (`manual|webhook|local|cli|rollback`), commit (sha, mensagem, autor), caminho da release, tag da imagem, início/fim, erro
- `env_vars`: projeto, chave, valor criptografado, escopo (`build|runtime|both`)
- `settings`: chave/valor, para configurações editáveis pelo painel no futuro

Detalhes em `backend/migrations/0001_init.sql`.

---

## 12. API

| Método | Rota | Descrição |
|--------|------|-----------|
| GET | `/api/health` | Saúde |
| GET/POST | `/api/projects` | Listar / criar |
| GET/PUT/DELETE | `/api/projects/{id}` | Detalhe / editar / apagar |
| GET/PUT | `/api/projects/{id}/env` | Env vars (o PUT substitui todas) |
| POST | `/api/projects/{id}/deploy` | Deploy manual (`{ "ref": "main" }` opcional) |
| POST | `/api/projects/{id}/start` \| `stop` \| `restart` | Controle |
| GET | `/api/projects/{id}/deployments` | Histórico |
| GET | `/api/projects/{id}/runtime-logs` | SSE dos logs de execução |
| GET | `/api/deployments/{id}/logs` | SSE dos logs de build |
| POST | `/api/deployments/{id}/rollback` | Reativa a release |
| GET | `/api/github/repos` | Lista os repos da conta conectada |
| POST | `/webhooks/github` | Webhook de push (público, HMAC) |

---

## 13. Roadmap

| Fase | Entrega |
|------|---------|
| **1 — MVP** | Schema, API, driver `static` completo, deploy por GitHub (PAT) e local, logs SSE, webhook, Cloudflare, painel básico |
| **2** | Driver `container` completo, driver `native` com supervisão, agente Windows, healthcheck/rollback automático, login com senha, `serve` como Windows Service |
| **3** | GitHub App (manifest), comentários de status no commit/PR, templates de Dockerfile, retenção/limpeza, métricas (CPU/RAM por projeto) |
| **4** | Modo hub: um painel central gerenciando vários servidores (cada servidor com `serve` em modo "nó") |
