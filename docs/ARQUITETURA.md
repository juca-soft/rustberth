# RustBerth — Arquitetura (v0.3)

> "Vercel privada" para servidores próprios e de clientes, em **Linux** e **Windows / Windows Server**.
> Um único binário em Rust com o painel React embutido.

Documentos ligados: [escopo do MVP](MVP.md) · [decisões](DECISOES.md) · [changelog](CHANGELOG.md).

**Como ler:** o texto descreve o que o código faz hoje. O que ainda não existe aparece como **Alvo do MVP**, com a issue que entrega.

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

**Solução:** dois papéis no mesmo binário, `serve` e `agent`.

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

### Componentes

| Componente | Onde fica | Hoje | Alvo do MVP |
|------------|-----------|------|-------------|
| **Painel** | `frontend/`, embutido por `backend/src/web.rs` | Projetos, importação, deploys, logs e diagnóstico; entra com token de admin | Login com usuário e senha, previews e domínios ([#6](https://github.com/juca-soft/rustberth/issues/6)) |
| **Serviço local** | `main.rs` (`serve`), `api/`, `agent.rs` | API REST + SSE; systemd no Linux, tarefas agendadas no Windows | Serviço do Windows ([#2](https://github.com/juca-soft/rustberth/issues/2)) |
| **Motor de deploy** | `deploy.rs`, `source.rs`, `drivers/` | Fila por projeto, healthcheck, reativação da versão anterior e rollback | Preview por PR ([#4](https://github.com/juca-soft/rustberth/issues/4)), imagem sem Dockerfile e troca sem downtime ([#5](https://github.com/juca-soft/rustberth/issues/5)) |
| **Proxy reverso** | Não existe: o túnel aponta direto para a porta do projeto | — | Proxy dentro do `serve` (seção 9.1) |
| **Banco local** | `db.rs`, `repo.rs`, `migrations/` | SQLite com migrações aplicadas pelo próprio binário | Mesmo banco, com previews e usuários |
| **CLI** | `main.rs`, `system.rs` | `init`, `serve`, `agent`, `doctor`, `setup` e `deploy` | Mesmos comandos |

### Papéis do binário (CLI)

| Comando | Onde | Para quê |
|---------|------|----------|
| `rustberth init` | todos | Cria `rustberth.toml`, a pasta `data/`, a chave mestra e o token de admin |
| `rustberth serve` | todos | Servidor principal (API, painel, builds, drivers) |
| `rustberth agent` | Windows | Agente desktop: executa os processos `native` na sessão do usuário |
| `rustberth doctor [--json]` | todos | Mostra o que está instalado e o que falta |
| `rustberth setup [--yes] [--tunnel-token T]` | todos | Instala o que falta e registra a inicialização com o sistema |
| `rustberth deploy <slug> [--ref REF]` | todos | Dispara o deploy pela linha de comando e acompanha o log |

---

## 3. Fontes de código

| `source_type` | Descrição | Como o código chega à release |
|---------------|-----------|-------------------------------|
| `github` | Repo da tua conta (público ou privado) | `git fetch` no cache `repo/`, depois `git worktree add releases/<id> <sha>` |
| `git` | Qualquer URL git (GitLab, Gitea…) | Igual ao `github`, sem integração de webhook/listagem |
| `local` | Pasta que já está no servidor | Cópia da pasta para `releases/<id>` (ignora `.git`, `node_modules`, `.venv`, `target`, `__pycache__`) |

**Autenticação no GitHub:**

- **Hoje:** token fine-grained (PAT) no `rustberth.toml`. Lista os repos, faz clone privado com `http.extraHeader` (o token não fica gravado no `.git/config`) e valida o webhook com o segredo HMAC.
- **Alvo do MVP ([#3](https://github.com/juca-soft/rustberth/issues/3)):** conectar a conta pelo painel. A recomendação é um **GitHub App via fluxo de manifest**, como o Coolify faz: o botão "Conectar GitHub" cria um App só para aquela instância, os tokens de instalação duram 1 hora, os webhooks são configurados sozinhos e o acesso fica limitado aos repos escolhidos. A issue pede OAuth e a avaliação do App; a escolha final é registrada nela.

**Deploy local**, de duas formas:

- Projeto `local` apontando para `D:\sistemas\robo-cartorio`; o deploy é feito pelo botão no painel.
- `rustberth deploy robo-cartorio`, executado no próprio servidor, chama a API local com o token. A pasta é sempre a cadastrada no projeto.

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
| container | Imagem `rustberth/<slug>:<8 primeiros caracteres do deploy_id>` | `docker run` da tag antiga |
| native | `releases/<id>/` com a própria `.venv` | Para o processo atual e inicia o da pasta antiga |

Retenção: manter as **N últimas releases**, com N = 5 configurável. As mais antigas são apagadas, junto com as imagens Docker correspondentes.

---

## 5. Pipeline de deploy

### Do push até a produção

```mermaid
flowchart TD
    push([git push]) --> gh[GitHub]
    gh -->|webhook push| hook["/webhooks/github"]
    hook --> hmac{HMAC válido?}
    hmac -->|não| r401[401]
    hmac -->|sim| match{Projeto com auto_deploy<br/>nesta branch?}
    match -->|não| ign[Nenhum deploy]
    match -->|sim| fila[queued<br/>um deploy por vez no projeto]
    manual([Painel ou rustberth deploy]) --> fila
    fila --> fetch[fetching<br/>git fetch + worktree da release]
    fetch --> build[building<br/>install e build, ou docker build]
    build --> start[starting<br/>sobe a versão nova]
    start --> health{Healthcheck}
    health -->|2xx ou não configurado| ready[ready<br/>vira a release ativa]
    health -->|sem 2xx| volta[Reativa a versão anterior]
    fetch -->|erro| failed[failed]
    build -->|erro| failed
    start -->|erro| volta
    volta --> failed
    ready --> prod([Produção<br/>Cloudflare Tunnel → 127.0.0.1:porta])
```

Falha em `fetching` ou `building` não toca na versão que está no ar. Falha em `starting` ou no healthcheck reativa a anterior, se houver uma.

**Alvo do MVP:** o mesmo fluxo com preview e troca de tráfego pelo proxy ([#4](https://github.com/juca-soft/rustberth/issues/4) e [#5](https://github.com/juca-soft/rustberth/issues/5)).

```mermaid
flowchart LR
    ev([Evento do GitHub]) --> tipo{Tipo}
    tipo -->|push na branch de produção| bp[Build]
    tipo -->|PR aberto ou atualizado| bv[Build do preview]
    tipo -->|PR fechado| fim[Encerra o preview<br/>e libera a porta]
    bp --> np[Sobe em porta nova] --> hp{Healthcheck}
    hp -->|ok| troca[Proxy aponta o domínio<br/>para a porta nova]
    hp -->|falhou| mantem[Versão atual<br/>continua no ar]
    troca --> prod([Produção])
    bv --> nv[Sobe em porta própria] --> url([URL do preview<br/>comentada no PR])
```

### Estados

```
queued → fetching → building → starting → ready
                          ↘         ↘
                          failed    failed (a release anterior continua no ar)
```

1. **Fetch:** atualiza o cache git, resolve o SHA e cria a release. Na fonte `local`, copia a pasta.
2. **Build:** `install_cmd` e `build_cmd` dentro de `releases/<id>/<root_dir>`, com as env vars do projeto. No driver `container`, é o `docker build`.
3. **Start:** sobe a nova versão.
   - static: troca a pasta servida (atômico).
   - container: remove o container `rb-<slug>` e sobe o novo com o mesmo nome e a mesma porta. Há alguns segundos fora do ar, que a troca pelo proxy elimina ([#5](https://github.com/juca-soft/rustberth/issues/5)).
   - native: para o processo antigo e inicia o novo. Um bot não pode rodar em dobro.
4. **Healthcheck** (opcional): `GET http://127.0.0.1:<porta><health_path>` até responder 2xx: 30 tentativas, com 2 s entre elas.
5. **Swap:** `active_deployment_id = novo`. Se algo falhar, a anterior é reativada.

Deploys do mesmo projeto entram numa **fila**, um por vez. Hoje todos rodam até o fim. Cancelar o build substituído por um commit mais novo e ignorar entrega repetida do webhook são **Alvo do MVP** ([#4](https://github.com/juca-soft/rustberth/issues/4)).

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
- O Dockerfile fica no repo; sem ele, o build falha. **Alvo do MVP:** gerar a imagem por linguagem (Node.js com pnpm, Python, Rust e Go) quando o repo não tiver Dockerfile ([#5](https://github.com/juca-soft/rustberth/issues/5)).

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
   - **Alvo do MVP:** o `serve` vira um serviço do Windows (seção 7.1).
3. Rodar `rustberth agent` como **tarefa agendada "No logon"** do usuário `rpa`.
4. **RDP:** ao terminar de usar, **não minimize nem desconecte simplesmente**. Ao desconectar, a sessão fica sem tela e o Playwright headed/Office podem falhar. Use o script `scripts/windows/desconectar-rdp.ps1`, que roda `tscon %sessionname% /dest:console` e devolve a sessão ao console, mantendo o desktop "vivo".
5. Office: automação COM exige um perfil de usuário carregado e uma sessão interativa. Com o agente, as duas coisas estão garantidas. Ative o Office uma vez, manualmente, com esse usuário.
6. Requisito para o driver `container`: **Windows Server 2022 ou superior** (WSL2). Se o servidor for uma VM, a virtualização aninhada precisa estar habilitada.

Os scripts de instalação ficam em `scripts/windows/` e `scripts/linux/` (unit do systemd).

### 7.1 Modelo de instalação

Decisão registrada em [D3](DECISOES.md#d3-instalação-como-serviço-do-sistema).

| | Linux | Windows e Windows Server |
|---|---|---|
| **Pacote** | `.deb` (Debian 12+, Ubuntu 22.04+) | `.msi` (WiX) |
| **`serve` hoje** | Unit `rustberth.service`, usuário `rustberth` | Tarefa agendada na inicialização, com o usuário que instalou |
| **`serve` no MVP** | Igual | Serviço do Windows, com o mesmo usuário dedicado, porque as distros do WSL são por usuário |
| **`agent`** | Não se aplica | Tarefa agendada no logon. Continua assim: um serviço roda na Session 0, sem desktop |
| **Dependências** | `apt` + `sudo rustberth setup` | `rustberth setup`, com winget e WSL2 |
| **Atualização** | Instalar o `.deb` novo por cima: o `postinst` reinicia o serviço | Instalar o `.msi` novo por cima: para os processos, troca o binário e roda as tarefas de novo |
| **Desinstalação** | `apt remove` mantém configuração e dados; `apt purge` apaga tudo | Remove binário e tarefas; `C:\ProgramData\RustBerth` fica |

As migrações do SQLite rodam quando o `serve` sobe. Voltar para uma versão anterior do binário não desfaz migração, então copie a pasta de dados antes de atualizar.

A validar na [#2](https://github.com/juca-soft/rustberth/issues/2): `wsl docker` chamado por um serviço do Windows com usuário dedicado, sem ninguém logado.

---

## 8. Logs

- **Logs de build:** cada linha de stdout/stderr vai para `logs/<deploy_id>.log` e para um `broadcast` em memória.
  - `GET /api/deployments/{id}/logs` (SSE): primeiro reenvia o arquivo e depois segue o broadcast ao vivo.
- **Logs de execução:** todos os drivers escrevem em `logs/runtime.log`. No container, isso é feito por um `docker logs -f` seguido pelo RustBerth; no native, pelo stdout/stderr redirecionado (inclusive pelo agente).
  - `GET /api/projects/{id}/runtime-logs` (SSE): faz tail do arquivo.
- Rotação: se o `runtime.log` passou de 10 MB quando o processo ou container (re)inicia, ele é rotacionado, mantendo 3 arquivos. Um processo que nunca reinicia não rotaciona; retenção configurável está na [#5](https://github.com/juca-soft/rustberth/issues/5).

---

## 9. Domínios, proxy reverso e Cloudflare Tunnel

### 9.1 Proxy reverso (alvo do MVP)

Hoje cada hostname do túnel aponta direto para a porta do projeto. Isso prende o projeto a uma porta só e impede subir a versão nova ao lado da antiga.

No MVP, o `serve` ganha um proxy próprio ([D4](DECISOES.md#d4-proxy-reverso-dentro-do-serve)):

```
Cloudflare Tunnel ──► 127.0.0.1:29102 (proxy no serve) ──┬─► app.cliente.com       → porta da release ativa
                                                         └─► app-pr-12.cliente.com → porta do preview
```

- Escolhe o destino pelo cabeçalho `Host`; host desconhecido recebe 404.
- Troca o destino em memória depois do healthcheck. É o que dá a troca sem downtime e o rollback rápido.
- Repassa WebSocket e SSE.
- Usa a 29102, já reservada na faixa do RustBerth.
- O HTTPS termina na Cloudflare. Certificado próprio (ACME, portas 80 e 443) fica fora do MVP.

Projeto sem hostname, como um bot, não passa pelo proxy e continua no modelo "para o antigo, inicia o novo".

### 9.2 Cloudflare Tunnel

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
| Acesso ao painel | Hoje: token de admin (`Authorization: Bearer`, ou `?token=` nas rotas SSE). Alvo do MVP: login com usuário e senha (argon2) e cookie de sessão ([#6](https://github.com/juca-soft/rustberth/issues/6)) |
| Portas | Bloco 29100–29199: painel 29100, agente 29101, proxy 29102 (alvo do MVP), 29103–29109 reservadas, projetos 29110–29199 |
| Porta do projeto | Alocada ao criar o projeto: a menor livre da faixa que não está no banco nem em uso no sistema. Fica fixa e só escuta em `127.0.0.1` |
| Exposição | O painel escuta em `127.0.0.1:29100`. Se for publicado pelo túnel, use **Cloudflare Access** na frente |
| Webhook | `/webhooks/github` é a única rota pública sem token, e só com HMAC SHA-256 válido (comparação em tempo constante) |
| Env vars | Criptografadas no SQLite (ChaCha20-Poly1305); a chave fica em `master.key`, fora do banco |
| Token do GitHub | Nunca vai para o `.git/config`; é passado por `-c http.extraHeader` a cada comando |
| Agente Windows | Escuta só em `127.0.0.1`, com token compartilhado no `rustberth.toml` |
| Docker | No Linux, o usuário `rustberth` entra no grupo `docker`, o que equivale a root na máquina. Só importe repositórios confiáveis |
| Preview de PR | Alvo do MVP: PR vindo de fork não gera build automático, porque executaria código de terceiros com acesso ao servidor ([#4](https://github.com/juca-soft/rustberth/issues/4)) |
| Comandos | Rodam como o usuário do RustBerth. Em servidores de clientes, use um usuário dedicado e não admin quando possível |

---

## 11. Modelo de dados (SQLite)

- `projects`: nome, slug, driver, origem (`github|git|local`), repo/branch/caminho local, `root_dir`, comandos (install/build/start), `output_dir`, porta do container, Dockerfile, porta interna, hostname, healthcheck, `auto_deploy`, `desktop_session`, `desired_state`, `active_deployment_id`
- `deployments`: projeto, status, gatilho (`manual|webhook|local|cli|rollback`), commit (sha, mensagem, autor), caminho da release, tag da imagem, início/fim, erro
- `env_vars`: projeto, chave, valor criptografado, escopo (`build|runtime|both`)
- `settings`: chave/valor, para configurações editáveis pelo painel no futuro

Detalhes em `backend/migrations/`.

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
| GET | `/api/projects/{id}/status` | Estado do processo, container ou site |
| GET | `/api/projects/{id}/deployments` | Histórico do projeto |
| GET | `/api/projects/{id}/runtime-logs` | SSE dos logs de execução |
| GET | `/api/deployments` | Deploys de todos os projetos |
| GET | `/api/deployments/{id}` | Detalhe do deploy |
| GET | `/api/deployments/{id}/logs` | SSE dos logs de build |
| POST | `/api/deployments/{id}/rollback` | Reativa a release |
| GET | `/api/github/repos` | Lista os repos da conta conectada |
| GET | `/api/frameworks` | Presets de framework |
| POST | `/api/inspect` | Detecta os frameworks de um repo ou pasta |
| GET | `/api/system/info` | Dados do servidor |
| GET | `/api/system/doctor` | Mesmo diagnóstico do `rustberth doctor` |
| POST | `/webhooks/github` | Webhook de push (público, HMAC) |

---

## 13. Roadmap

| Etapa | Entrega |
|-------|---------|
| **Base (pronta)** | Schema, API, painel, drivers `static`, `container` (com Dockerfile) e `native`, agente Windows, deploy por GitHub (PAT), git e pasta local, webhook de push, rollback, Cloudflare, `.deb` e `.msi` |
| **MVP** | Issues [#2](https://github.com/juca-soft/rustberth/issues/2) a [#6](https://github.com/juca-soft/rustberth/issues/6), detalhadas em [MVP.md](MVP.md) |
| **Depois do MVP** | HTTPS próprio sem Cloudflare e modo hub: um painel central gerenciando vários servidores, cada um com seu `serve` |

"Pronta" quer dizer implementada. O que já foi testado em cada sistema está em [Estado atual](../README.md#estado-atual).
