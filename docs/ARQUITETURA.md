# RustBerth — Arquitetura (v0.6)

> "Vercel privada" para servidores próprios e de clientes, em **Linux** e **Windows / Windows Server**.
> Um binário em Rust com o painel React embutido, e um aplicativo de janela que conversa com ele.

Documentos ligados: [escopo do MVP](MVP.md) · [decisões](DECISOES.md) · [changelog](CHANGELOG.md).

**Como ler:** o texto descreve o que o código faz hoje. O que já foi testado em cada sistema está em [Estado atual](../README.md#estado-atual).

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
                       │  ingress: app.cliente.com → http://127.0.0.1:29102
                       ▼
┌──────────────────────────── Servidor (Linux ou Windows) ───────────────────────────┐
│                                                                                     │
│  rustberth serve  (sempre ligado: systemd / serviço do Windows)                     │
│  ├─ Proxy reverso (:29102): Host → porta da versão no ar                            │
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

| Componente | Onde fica | O que faz |
|------------|-----------|-----------|
| **Painel** | `frontend/`, embutido por `web.rs` | Assistente do primeiro acesso, visão geral, projetos, deploys, previews, domínios, logs e configurações |
| **Serviço local** | `main.rs` (`serve`), `api/`, `auth.rs`, `service.rs`, `agent.rs` | API REST + SSE; systemd no Linux, serviço no Windows |
| **Motor de deploy** | `deploy.rs`, `source.rs`, `ports.rs`, `drivers/`, `imagegen.rs` | Fila por instância, cancelamento, preview, troca sem downtime, promoção e rollback |
| **Proxy reverso** | `proxy.rs` | Leva cada domínio à versão no ar (seção 9.1) |
| **GitHub** | `github.rs`, `api/webhooks.rs` | Conexão por GitHub App, webhooks, status e comentários |
| **Atualização e remoção** | `updates.rs`, `helper.rs` | Procura versões novas e troca, volta ou remove o RustBerth (seção 7.3) |
| **Instalador** | `installer/` | Cada item do setup: verificar, instalar e conferir de novo (seção 7.1) |
| **Gerenciamento local** | `manage/`, `svc.rs` | Comandos da CLI, backup, configuração e a ponte do aplicativo (seção 7.4) |
| **Aplicativo e setup de janela** | `desktop/` | Janela, bandeja e setup, sem lógica própria: tudo passa pela ponte |
| **Toolchains** | `toolchains.rs` | Node.js, pnpm, Go e Rust em versões fixas (seção 7.2) |
| **Banco local** | `db.rs`, `repo.rs`, `migrations/` | SQLite com migrações aplicadas pelo próprio binário |
| **CLI** | `main.rs`, `manage/cli.rs`, `system.rs` | Comandos abaixo |

**Instância** é o que roda de cada vez: a produção de um projeto ou um preview dele. Cada uma tem fila, porta, log e versão ativa próprios.

### Papéis do binário (CLI)

| Comando | Onde | Para quê |
|---------|------|----------|
| `rustberth init` | todos | Cria `rustberth.toml`, a pasta `data/`, a chave mestra e o token de admin |
| `rustberth serve` | todos | Servidor principal (API, painel, builds, drivers) |
| `rustberth agent` | Windows | Agente desktop: executa os processos `native` na sessão do usuário |
| `rustberth status` | todos | O que está no ar e o que pede atenção |
| `rustberth doctor` | todos | Mostra o que está instalado, o que falta e o conserto |
| `rustberth config list` \| `get` \| `set` | todos | Lê e altera a configuração, com validação |
| `rustberth service start` \| `stop` \| `restart` | todos | Controla o serviço |
| `rustberth projects [slug]` | todos | Projetos, ou os deploys de um |
| `rustberth promote` \| `rollback <slug>` | todos | Leva um preview para a produção ou volta a versão |
| `rustberth logs <slug>` \| `--server` | todos | Logs de build, de execução ou do RustBerth |
| `rustberth backup create` \| `list` \| `restore` | todos | Cópias de configuração, banco e projetos |
| `rustberth completions <shell>` | todos | Complemento de comandos |
| `rustberth bridge` | interno | Conversa com o aplicativo (seção 7.4) |
| `rustberth setup [--yes] [--tunnel-token T]` | todos | Instala o que falta e registra a inicialização com o sistema |
| `rustberth link` | todos | Mostra o endereço do painel e, no primeiro acesso, o link com o código |
| `rustberth update [--check]` | todos | Atualiza para a última versão, ou só diz se há uma |
| `rustberth uninstall [--yes] [--keep LISTA]` | todos | Remove o RustBerth e pergunta o que manter |
| `rustberth user <nome>` | todos | Cria um usuário do painel ou redefine a senha, com o servidor rodando |
| `rustberth deploy <slug> [--ref REF]` | todos | Dispara o deploy pela linha de comando e acompanha o log |

Todos aceitam `--json` (uma linha; nos que acompanham algo, a última é o resultado) e `--yes`. Saída: 0 certo, 1 erro, 2 comando inválido, 3 algo essencial parado.

---

## 3. Fontes de código

| `source_type` | Descrição | Como o código chega à release |
|---------------|-----------|-------------------------------|
| `github` | Repo da tua conta (público ou privado) | `git fetch` no cache `repo/`, depois `git worktree add releases/<id> <sha>` |
| `git` | Qualquer URL git (GitLab, Gitea…) | Igual ao `github`, sem integração de webhook/listagem |
| `local` | Pasta que já está no servidor | Cópia da pasta para `releases/<id>` (ignora `.git`, `node_modules`, `.venv`, `target`, `__pycache__`) |

**Autenticação no GitHub:**

- **GitHub App pelo painel** ([D7](DECISOES.md#d7-github-app-criado-pelo-painel-no-lugar-de-oauth)): o botão envia um manifesto e o GitHub cria um App só para esta instalação. A chave e o segredo do webhook ficam cifrados no banco; os tokens de instalação duram 1 hora e só existem em memória. Desconectar revoga a instalação e mantém os projetos.
- **Token no `rustberth.toml`** (PAT fine-grained): alternativa para quem não quer o App. O webhook é criado à mão.

No clone, o token vai em `http.extraHeader`, então não fica gravado no `.git/config`.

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
   │  ├─ runtime.log             # stdout/stderr da produção
   │  └─ runtime-<preview>.log   # stdout/stderr de cada preview
   └─ env/<deploy_id>.env        # arquivo de env para o docker (apagado ao parar)
```

Cada projeto e cada preview guarda `active_deployment_id`, sem symlink `current`, porque symlinks no Windows dão dor de cabeça.

| Driver | Artefato da release | Rollback |
|--------|---------------------|----------|
| static | `releases/<id>/<output_dir>` | Aponta o servidor HTTP interno para a pasta antiga |
| container | Imagem `rustberth/<slug>:<8 primeiros caracteres do deploy_id>` | `docker run` da tag antiga |
| native | `releases/<id>/` com a própria `.venv` | Para o processo atual e inicia o da pasta antiga |

Retenção: manter as **N últimas releases** de cada instância, com N = 5 configurável. As mais antigas são apagadas, junto com as imagens Docker correspondentes, e deixam de aceitar rollback.

---

## 5. Pipeline de deploy

### Do push até a produção

```mermaid
flowchart TD
    push([git push]) --> gh[GitHub]
    gh -->|webhook push| hook["/webhooks/github"]
    hook --> hmac{HMAC válido?}
    hmac -->|não| r401[401]
    hmac -->|sim| dup{Entrega repetida?}
    dup -->|sim| ign[Nenhum deploy]
    dup -->|não| match{Qual branch?}
    match -->|produção| fila[queued<br/>um deploy por vez na instância]
    match -->|outra, com previews ligados| fila
    match -->|sem deploy automático| ign
    manual([Painel ou rustberth deploy]) --> fila
    fila --> fetch[fetching<br/>git fetch + worktree da release]
    fetch --> build[building<br/>install e build, ou docker build]
    build --> start[starting<br/>sobe a versão nova]
    start --> health{Healthcheck}
    health -->|passou| troca[Proxy aponta para<br/>a versão nova]
    troca --> ready[ready<br/>a anterior é encerrada]
    health -->|falhou| volta[A versão anterior<br/>continua ou é reativada]
    fetch -->|erro| failed[failed]
    build -->|erro| failed
    start -->|erro| volta
    volta --> failed
    ready --> prod([Produção ou preview<br/>Cloudflare Tunnel → proxy])
```

Falha em `fetching` ou `building` não toca na versão que está no ar. Em container, falha em `starting` ou no healthcheck também não: a versão nova sobe ao lado da antiga e é descartada. Em processo e Compose, a anterior é reativada.

### Preview, status e comentários

- Push fora da branch de produção abre ou atualiza o preview da branch, se o projeto tiver previews ligados ([D9](DECISOES.md#d9-preview-por-branch)).
- O commit recebe os status `pending`, `success` ou `failure`, com link para o deploy no painel.
- O pull request recebe um comentário com a URL e o estado. O mesmo comentário é atualizado a cada deploy.
- Fechar o PR ou apagar a branch encerra o preview, libera a porta e apaga as versões dele.
- **Promover** faz um build de produção do commit do preview.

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
   - container: sobe em uma porta nova, ao lado do antigo. Com Compose, para o antigo antes.
   - native: para o processo antigo e inicia o novo. Um bot não pode rodar em dobro.
4. **Healthcheck:** com `health_path`, exige 2xx em até 60 s. Sem ele, um container precisa responder qualquer coisa em até 30 s; se continuar vivo sem responder, segue com um aviso, porque pode não ser HTTP.
5. **Swap:** `active_deployment_id = novo`, o proxy troca o destino e só então o deploy aparece como "no ar". A versão antiga ganha 2 s para terminar as requisições e é encerrada.

Deploys da mesma instância entram numa **fila**, um por vez. Um commit mais novo cancela o que ainda está esperando ou construindo; depois que a versão começa a subir, ela termina. Entrega repetida do webhook é reconhecida pelo id e ignorada.

Se o servidor reinicia no meio, os deploys interrompidos viram `failed` e as instâncias voltam: containers que continuaram vivos são adotados, o resto é iniciado de novo.

---

## 6. Drivers (`BerthDriver`)

```rust
#[async_trait]
pub trait BerthDriver: Send + Sync {
    fn kind(&self) -> DriverKind;
    /// Constrói a release (install/build ou docker build).
    async fn build(&self, ctx: &DeployCtx, log: &LogSink) -> Result<BuildOutput>;
    /// true: a versão nova roda ao lado da antiga até o tráfego virar.
    fn side_by_side(&self, project: &Project) -> bool;
    async fn start(&self, ctx: &DeployCtx, log: &LogSink) -> Result<()>;
    /// Volta a cuidar do que continuou no ar enquanto o RustBerth reiniciava.
    async fn adopt(&self, ctx: &DeployCtx, log: &LogSink) -> bool;
    /// O tráfego já virou: encerra as outras versões.
    async fn retire(&self, ctx: &DeployCtx, log: &LogSink);
    /// A versão nova falhou: remove só ela.
    async fn discard(&self, ctx: &DeployCtx);
    async fn stop(&self, project: &Project, key: &str) -> Result<()>;
    async fn status(&self, project: &Project, key: &str) -> Result<RuntimeStatus>;
    async fn usage(&self) -> Vec<(String, Usage)>;
}
```

Os logs são centralizados (seção 8). Por isso, `stream_logs` não precisa existir em cada driver: todos escrevem em `runtime.log`, e esse arquivo é transmitido por SSE.

### 6.1 `static`
- O build roda no host, com o Node.js e o pnpm instalados pelo RustBerth ou os do sistema.
- O próprio RustBerth serve o `output_dir` (`tower-http::ServeDir`) em `127.0.0.1:<porta>`, com fallback SPA para `index.html`.
- Não depende de Docker, nginx nem `serve`.

### 6.2 `container`
- Usa o **CLI** `docker`/`podman`, não a API, porque o mesmo código funciona nos dois.
- O comando é configurável:
  - Linux: `["docker"]` ou `["podman"]`
  - Windows: `["wsl", "-d", "Ubuntu", "--", "docker"]` (Docker Engine instalado dentro do WSL2, sem o Docker Desktop)
- No Windows, o RustBerth converte os caminhos (`C:\rustberth\data\...` → `/mnt/c/rustberth/data/...`).
- Mapeamento: `-p 127.0.0.1:<porta>:<container_port>`, `--restart unless-stopped` e `--env-file`.
- **Imagem:** usa o Dockerfile do repo. Sem ele, `imagegen.rs` gera um em duas etapas para Node.js (npm, pnpm, yarn ou bun), Python, Go e Rust, copiando primeiro o manifesto e o lockfile para aproveitar o cache de dependências. O arquivo gerado aparece no log do build.
- **Variáveis:** as de build entram como `ARG` só na etapa de build; as de execução vão por `--env-file`, fora da imagem.
- **Limites:** `cpu_limit` (`--cpus`) e `memory_limit_mb` (`--memory`), por projeto.
- **Compose** ([D10](DECISOES.md#d10-compose-só-quando-escolhido)): quando `dockerfile_path` termina em `.yml` ou `.yaml`. O arquivo resolvido é reescrito para publicar só o serviço web.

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

> **Atalho:** o `.msi` instala o binário e abre o `rustberth setup`, que faz os passos 2, 3 e 6 abaixo sozinho (winget → Git/Python/cloudflared, WSL + Docker, serviço e tarefa do agente). O passo 1 (usuário dedicado + autologon) continua manual. No Linux, o equivalente é `.deb` + `sudo rustberth setup`.

1. Criar um usuário local dedicado (ex.: `rpa`) e configurar o **logon automático** (Sysinternals Autologon), para a sessão existir depois de um reboot.
2. Rodar `rustberth serve` como **serviço do Windows**, com esse mesmo usuário.
   - Precisa ser o **mesmo usuário** porque as distros do WSL (onde está o Docker) são por usuário. Com `LocalSystem`, o `wsl docker` não as enxerga.
3. Rodar `rustberth agent` como **tarefa agendada "No logon"** do usuário `rpa`.
4. **RDP:** ao terminar de usar, **não minimize nem desconecte simplesmente**. Ao desconectar, a sessão fica sem tela e o Playwright headed/Office podem falhar. Use o script `scripts/windows/desconectar-rdp.ps1`, que roda `tscon %sessionname% /dest:console` e devolve a sessão ao console, mantendo o desktop "vivo".
5. Office: automação COM exige um perfil de usuário carregado e uma sessão interativa. Com o agente, as duas coisas estão garantidas. Ative o Office uma vez, manualmente, com esse usuário.
6. Requisito para o driver `container`: **Windows Server 2022 ou superior** (WSL2). Se o servidor for uma VM, a virtualização aninhada precisa estar habilitada.

Os scripts de instalação ficam em `scripts/windows/` e `scripts/linux/` (unit do systemd).

### 7.1 Modelo de instalação

Decisão registrada em [D3](DECISOES.md#d3-instalação-como-serviço-do-sistema).

| | Linux | Windows e Windows Server |
|---|---|---|
| **Pacote** | `.deb` (Debian 12+, Ubuntu 22.04+) | Setup em `.exe`, que é o aplicativo com o `.msi` (WiX) dentro |
| **`serve`** | Unit `rustberth.service`, usuário `rustberth` | Serviço `RustBerth`, com o usuário que instalou e reinício automático em falha |
| **`agent`** | Não se aplica | Tarefa agendada no logon. Continua assim: um serviço roda na Session 0, sem desktop |
| **Dependências** | Setup de janela ou `sudo rustberth setup`, com `apt` | Setup de janela ou `rustberth setup`, com os instaladores oficiais |
| **Atualização** | Pelo painel, sozinha ou com `rustberth update` (seção 7.3). Instalar o `.deb` novo por cima também funciona | Pelo painel, sozinha ou com `rustberth update`. Instalar o `.msi` novo por cima também funciona |
| **Remoção** | Pelo painel ou com `rustberth uninstall`. `apt remove` mantém configuração e dados; `apt purge` apaga tudo | Pelo painel, com `rustberth uninstall` ou pelo atalho **Remover o RustBerth**. Desinstalar direto pelo Windows mantém `C:\ProgramData\RustBerth` |

As migrações do SQLite rodam quando o `serve` sobe. Voltar para uma versão anterior do binário não desfaz migração. Por isso a atualização copia o banco antes, e a volta usa essa cópia. Quem instala o pacote à mão deve copiar a pasta de dados.

O setup é uma lista de itens em etapas (verificar sistema, dependências, serviço, painel e conclusão). Cada item sabe se verificar, se instalar e se conferir de novo. Pode ser repetido: o que está certo não é tocado, uma falha não para os outros e dá para tentar só o item que falhou. A janela, o terminal e o `doctor` usam a mesma lista.

No Windows, os programas vêm dos endereços oficiais fixados em `installer/pins.rs`, com a versão e a soma SHA-256 de cada release do RustBerth. Não usa winget, Microsoft Store nem conta Microsoft ([D16](DECISOES.md#d16-instaladores-oficiais-no-lugar-do-winget)). O detalhe de cada download fica no registro do setup, que a janela mostra em **Ver detalhes**.

A validar num Windows: `wsl docker` chamado pelo serviço, sem ninguém logado.

### 7.2 Toolchains

Node.js, pnpm, Go e Rust (via rustup) ficam em `<data_dir>/toolchains`, em versões fixadas em `toolchains.rs`, com a soma SHA-256 conferida. Só os builds e processos do RustBerth usam essa pasta, que vem primeiro no `PATH`; o que já está instalado no sistema não muda. O painel mostra a versão instalada e a última publicada, e instala ou atualiza. O Python vem do sistema: `apt` no Linux e o instalador do python.org no Windows.

### 7.3 Atualização e remoção

O `serve` roda sem permissão de administrador e não consegue trocar o próprio pacote. No Linux, quem faz isso é o **ajudante**, uma unit que só roda quando há um pedido ([D11](DECISOES.md#d11-ajudante-com-root-só-para-atualizar-e-remover)):

```mermaid
flowchart LR
    P[Painel ou hora marcada] --> S["serve<br/>usuário rustberth"]
    S -->|"request.json"| D["/run/rustberth"]
    D -->|"rustberth-helper.path"| H["rustberth helper<br/>root"]
    H -->|"baixa e confere"| G[GitHub Releases]
    H -->|"copia o banco, instala"| N[Versão nova]
    N -->|"não respondeu"| V[Volta binário e banco]
    H -->|"state.json"| S
```

- **Procura:** a cada 6 horas em `releases/latest` do repositório de `[update]`. Não envia nada sobre o servidor além do pedido em si.
- **Pedido:** o arquivo só diz `update` ou `uninstall` com o que manter. A versão, o endereço e a soma são consultados de novo pelo ajudante, então quem controlar o `serve` não escolhe o que o root instala.
- **Conferência:** o pacote precisa bater com o SHA-256 que o GitHub publica para o arquivo, vir por HTTPS e ser de uma versão mais nova que a atual.
- **Volta:** se `/api/health` não responder com a versão nova, os executáveis e o banco anteriores são restaurados e o painel mostra o motivo. A atualização automática não insiste na mesma versão.
- **Automática:** roda na hora escolhida (padrão 4h, hora do servidor) e espera se houver deploy em andamento.
- **Cópias do banco antes de atualizar:** as 3 últimas ficam em `<data_dir>/backups`, legíveis só pelo serviço.
- **Remoção pelo painel:** pede a senha e o nome do servidor. Encerra processos e containers, tira os domínios da Cloudflare se os projetos não forem mantidos, desinstala o pacote e apaga o que não foi marcado.
- **Windows:** o processo é iniciado pelo `serve` ou pelo terminal e usa o `msiexec`. A volta devolve os executáveis guardados, e o Windows continua listando a versão nova até a próxima atualização. A testar.

O caminho manual, `rustberth update` ou `uninstall`, é o mesmo código rodando com `sudo`.

### 7.4 Aplicativo, CLI e backup

A CLI é o motor e o aplicativo é uma janela para ela ([D15](DECISOES.md#d15-o-aplicativo-é-uma-janela-para-a-cli)):

```mermaid
flowchart LR
    A["rustberth-app<br/>usuário comum"] -->|"stdin/stdout, JSON por linha"| B["rustberth bridge<br/>administrador"]
    T[Terminal] --> C["rustberth ..."]
    B --> M["manage/"]
    C --> M
    M -->|"painel no ar: API com o admin_token"| S[serve]
    M -->|"painel parado: arquivo e banco"| D[(rustberth.toml e SQLite)]
    M --> V["systemd ou serviço do Windows"]
```

- **Ponte:** o aplicativo inicia `rustberth bridge` e troca uma linha de JSON por pedido. Nenhuma porta de rede é aberta. No Linux a ponte sobe pelo `pkexec`, que pede a senha uma vez por sessão do aplicativo. No Windows, só a ação que precisa pede a elevação.
- **Painel parado:** `status`, `config`, `logs`, `backup` e `service` continuam funcionando, com o motivo da parada. Um subprocesso com o usuário do serviço lê o banco, para não deixar arquivo do root na pasta de dados.
- **Configuração:** as chaves do painel ficam no banco e as do servidor no `rustberth.toml`, que é editado mantendo comentários. As duas aparecem juntas em `config list`, com aviso quando a mudança reinicia o serviço.
- **Abrir o painel conectado:** a CLI troca o `admin_token` por um código de uso único, válido por um minuto. O token não sai do servidor nem aparece no navegador.
- **Segredos:** valores secretos nunca são impressos, nem com `--json`.
- **Backup:** um `.tar.gz` com o `rustberth.toml`, a chave mestra, uma cópia consistente do banco e, se pedido, os projetos. Só o serviço e o administrador leem. É diário por padrão, mantém os 7 últimos e, ao restaurar, conserva a pasta de dados e o motor de containers deste servidor.

---

## 8. Logs

- **Logs de build:** cada linha de stdout/stderr vai para `logs/<deploy_id>.log` e para um `broadcast` em memória.
  - `GET /api/deployments/{id}/logs` (SSE): primeiro reenvia o arquivo e depois segue o broadcast ao vivo.
- **Logs de execução:** todos os drivers escrevem em `logs/runtime.log`. No container, isso é feito por um `docker logs -f` seguido pelo RustBerth; no native, pelo stdout/stderr redirecionado (inclusive pelo agente).
  - `GET /api/projects/{id}/runtime-logs` (SSE): faz tail do arquivo.
- **Busca:** `GET /api/projects/{id}/logs/search?q=` procura também nos arquivos já rotacionados.
- **Rotação:** o `runtime.log` que passa de 10 MB é rotacionado, mesmo com a aplicação rodando, mantendo 3 arquivos.
- **Retenção:** logs sem alteração há mais dias que o configurado no painel (padrão 30) são apagados.

---

## 9. Domínios, proxy reverso e Cloudflare Tunnel

### 9.1 Proxy reverso

O proxy roda dentro do `serve` ([D4](DECISOES.md#d4-proxy-reverso-dentro-do-serve)):

```
Cloudflare Tunnel ──► 127.0.0.1:29102 (proxy no serve) ──┬─► app.cliente.com            → porta da versão no ar
                                                         └─► app-feat-login.cliente.com → porta do preview
```

- Escolhe o destino pelo cabeçalho `Host`. Host desconhecido recebe 404; projeto parado, 503.
- Troca o destino em memória depois do healthcheck. É o que dá a troca sem downtime.
- Em container, também mantém a **porta fixa** do projeto apontando para a versão no ar ([D8](DECISOES.md#d8-regra-de-porta)).
- Repassa WebSocket e SSE.
- O HTTPS termina na Cloudflare ou no servidor web que você puser na frente. Certificado próprio fica fora do MVP.

Cada projeto pode ter vários domínios, geridos no painel. Com a Cloudflare configurada, eles são publicados sozinhos; sem ela, o painel mostra como apontar o DNS e o servidor web para o proxy.

### 9.2 Cloudflare Tunnel

Pré-requisito: o túnel precisa ser **gerenciado remotamente**, ou seja, criado no painel Zero Trust e rodando com `cloudflared tunnel run --token ...`. Túneis com `config.yml` local ignoram a API.

Ao adicionar um domínio ou abrir um preview com endereço:

1. `GET /accounts/{acc}/cfd_tunnel/{tunnel}/configurations` → lista de ingress.
2. Insere ou atualiza `{hostname, service: "http://127.0.0.1:29102"}` e garante `{service: "http_status:404"}` no **final**.
3. `PUT` com a configuração nova.
4. Descobre a zona pelo sufixo do hostname (`GET /zones?name=...`).
5. Cria ou atualiza o CNAME `hostname → <tunnel_id>.cfargotunnel.com` com `proxied: true`.

Ao remover o domínio, encerrar o preview ou apagar o projeto, a regra de ingress sai e o CNAME é apagado, mas **só** se o conteúdo apontar para este túnel.

Permissões do API Token: `Account › Cloudflare Tunnel › Edit` e `Zone › DNS › Edit`, nas zonas usadas.

---

## 10. Segurança

| Ponto | Decisão |
|-------|---------|
| Acesso ao painel | Usuário e senha (argon2id) e cookie de sessão `HttpOnly`, `SameSite=Lax` e `Secure` em HTTPS, com 14 dias. Cinco erros em 5 minutos bloqueiam o IP |
| Primeiro acesso | Criar o administrador exige o código de `rustberth link` ou o `admin_token`, que só quem tem acesso ao servidor lê. O código vem do token por HMAC, vai depois do `#` do link (não chega a logs de servidor) e deixa de valer quando o administrador existe |
| Pedidos de outros sites | Escrita com cookie exige `Origin` igual ao do painel |
| Aplicativo | Conversa com o motor por stdin/stdout, sem porta de rede. Ação destrutiva ou de configuração pede administrador e confirmação que explica o efeito |
| Backup | Contém a chave mestra: o arquivo só é legível pelo serviço e pelo administrador |
| CLI e automações | `Authorization: Bearer <admin_token>`. O token não é aceito na URL |
| Portas | Bloco 29100–29199: painel 29100, agente 29101, proxy 29102, 29103–29109 reservadas, projetos 29110–29199 |
| Porta do projeto | Fixa, só em `127.0.0.1`. Regra completa em [D8](DECISOES.md#d8-regra-de-porta) |
| Exposição | O painel escuta em `127.0.0.1:29100`. Se for publicado pelo túnel, use **Cloudflare Access** na frente |
| Webhook | `/webhooks/github` é público, mas só aceita HMAC SHA-256 válido (comparação em tempo constante) |
| Env vars | Criptografadas no SQLite (ChaCha20-Poly1305); a chave fica em `master.key`, fora do banco |
| Atualização | O `serve` só deixa um pedido; o ajudante com root confere origem, versão e soma (seção 7.3) |
| Credenciais da Cloudflare | Token cifrado no banco quando conectado pelo painel |
| Credenciais do GitHub | Chave do App e segredo do webhook cifrados no banco. O token de 1 hora nunca vai para o `.git/config` |
| Agente Windows | Escuta só em `127.0.0.1`, com token compartilhado no `rustberth.toml` |
| Docker | No Linux, o usuário `rustberth` entra no grupo `docker`, o que equivale a root na máquina. Só importe repositórios confiáveis |
| Preview de PR | PR vindo de fork não gera build, porque executaria código de terceiros com acesso ao servidor |
| Comandos | Rodam como o usuário do RustBerth. Em servidores de clientes, use um usuário dedicado e não admin quando possível |

---

## 11. Modelo de dados (SQLite)

- `projects`: nome, slug, driver, origem (`github|git|local`), repo/branch/caminho local, `root_dir`, comandos (install/build/start), `output_dir`, porta do container, Dockerfile, porta fixa, healthcheck, limites de CPU e memória, `auto_deploy`, `previews_enabled`, `desktop_session`, `desired_state`, `active_deployment_id`
- `deployments`: projeto, status, gatilho (`manual|webhook|local|cli|rollback`), commit (sha, mensagem, autor), ambiente (`production|preview`), branch, porta da versão, caminho da release, tag da imagem, início/fim, erro
- `env_vars`: projeto, chave, valor criptografado, escopo (`build|runtime|both`), ambiente (`all|production|preview`)
- `previews`: projeto, branch, PR, porta, endereço, comentário no GitHub, versão ativa
- `domains`: hostname, projeto e situação (`pending|active|manual|error`)
- `users` e `sessions`: usuários do painel e sessões abertas
- `webhook_deliveries`: ids já recebidos, para ignorar repetidos
- `settings`: chave/valor das configurações do painel e da conexão com o GitHub

Detalhes em `backend/migrations/`.

---

## 12. API

Rotas públicas: `/api/health`, `/api/auth/*` (menos `password` e `users`), a volta do GitHub e o webhook. As outras pedem sessão ou `Bearer`. Erros vêm como `{ "error": "mensagem" }`.

| Método | Rota | Descrição |
|--------|------|-----------|
| GET | `/api/health` | Saúde |
| GET | `/api/auth/state` | Quem está conectado e se falta criar o administrador |
| POST | `/api/auth/setup` \| `login` \| `logout` \| `password` | Primeiro acesso, entrada, saída e troca de senha |
| POST | `/api/auth/users` | Cria usuário ou redefine senha (só `Bearer`) |
| GET/POST | `/api/projects` | Listar / criar |
| GET/PUT/DELETE | `/api/projects/{id}` | Detalhe / editar / apagar |
| GET/PUT | `/api/projects/{id}/env` | Env vars (o PUT substitui todas) |
| POST | `/api/projects/{id}/deploy` | Deploy manual (`{ "ref": "main" }` opcional) |
| POST | `/api/projects/{id}/start` \| `stop` \| `restart` | Controle |
| GET | `/api/projects/{id}/status` | Estado do processo, container ou site |
| GET | `/api/projects/{id}/deployments` | Histórico do projeto |
| GET | `/api/projects/{id}/runtime-logs` | SSE dos logs de execução (`?preview=`) |
| GET | `/api/projects/{id}/logs/search` | Busca nos logs (`?q=&preview=&deployment=`) |
| GET/POST | `/api/projects/{id}/previews` | Previews abertos / abrir um (`{ "branch": "..." }`) |
| DELETE | `/api/previews/{id}` | Encerra o preview |
| GET/POST | `/api/projects/{id}/domains` | Domínios / adicionar |
| DELETE | `/api/projects/{id}/domains/{host}` | Remove o domínio |
| POST | `/api/projects/{id}/domains/{host}/retry` | Tenta publicar de novo |
| GET | `/api/usage` | CPU e memória por instância |
| GET | `/api/deployments` | Deploys de todos os projetos |
| GET | `/api/deployments/{id}` | Detalhe do deploy |
| GET | `/api/deployments/{id}/logs` | SSE dos logs de build |
| POST | `/api/deployments/{id}/rollback` \| `redeploy` \| `promote` \| `cancel` | Volta para a versão, refaz, promove o preview ou cancela |
| GET/DELETE | `/api/github` | Estado da conexão / desconectar |
| POST | `/api/github/connect` | Manifesto que o navegador envia ao GitHub |
| GET | `/api/github/repos` | Repositórios liberados |
| GET | `/api/frameworks` | Presets de framework |
| POST | `/api/inspect` | Detecta os frameworks de um repo ou pasta |
| GET/PUT/DELETE | `/api/cloudflare` | Estado / conectar / desconectar |
| POST | `/api/cloudflare/discover` | Contas e túneis que o token alcança |
| GET | `/api/system/overview` | Estado resumido do servidor, usado pela CLI e pelo aplicativo |
| POST | `/api/auth/ticket` | Cria o link de entrada de uso único (só `Bearer`) |
| GET | `/api/auth/ticket/{code}` | Entra com o link |
| GET/PUT | `/api/settings` | Nome, endereço público, previews, logs, backup e atualização. O PUT aceita só os campos que mudam |
| POST | `/api/onboarding/finish` | Encerra o assistente |
| GET | `/api/metrics` | CPU, memória e disco do servidor, com a última hora |
| GET/POST | `/api/update` | Versão atual e disponível / instalar |
| POST | `/api/update/check` | Procura agora |
| POST | `/api/system/uninstall` | Remove o RustBerth (senha, nome do servidor e o que manter) |
| GET | `/api/toolchains` | Versões instaladas e disponíveis |
| POST | `/api/toolchains/{id}` | Instala ou atualiza |
| GET | `/api/system/info` | Dados do servidor |
| GET | `/api/system/doctor` | Mesmo diagnóstico do `rustberth doctor` |
| POST | `/webhooks/github` | Push e pull request (público, HMAC) |

---

## 13. Roadmap

| Etapa | Entrega |
|-------|---------|
| **MVP (código pronto)** | Tudo o que está descrito aqui. Falta a [validação em ambientes reais](MVP.md#o-que-falta-validar) |
| **Depois do MVP** | HTTPS próprio sem Cloudflare e modo hub: um painel central gerenciando vários servidores, cada um com seu `serve` |
