# ⚓ RustBerth

Deploy estilo Vercel para os teus servidores **Linux e Windows Server**: conecte o GitHub (ou aponte uma pasta local), faça push e o projeto sobe sozinho, exposto pelo Cloudflare Tunnel.

## Visão

Projeto open source, em Rust, para ter a experiência de Vercel, Netlify, Cloudflare e AWS Amplify na tua própria infraestrutura. Ele é instalado direto no Windows Server, no Windows ou no Linux, usa Docker como runtime das aplicações e instala as toolchains sozinho.

O que já funciona está em [Estado atual](#estado-atual). O que falta para o MVP está em [Roadmap](#roadmap).

## Tipos de projeto

| Tipo | Para quê | Onde roda |
|------|----------|-----------|
| **Estático** | Sites React/Vite | O próprio RustBerth serve o `dist/` |
| **Container** | Sites e APIs em Node.js, Python, Go e Rust, ou com Dockerfile ou Compose próprio | Docker/Podman (no Windows: Docker Engine no WSL2) |
| **Nativo** | Bots, RPA com Brave/Playwright, Office | Direto no sistema; no Windows, pelo **agente desktop** na sessão do usuário |

| Documento | Conteúdo |
|-----------|----------|
| [Arquitetura](docs/ARQUITETURA.md) | Componentes, fluxo do push até a produção, Windows, segurança e API |
| [MVP](docs/MVP.md) | O que entra, o que fica fora e as issues |
| [Decisões](docs/DECISOES.md) | Licença, referência ao forkrail, instalação e proxy |
| [Changelog](docs/CHANGELOG.md) | O que mudou |
| [Como contribuir](CONTRIBUTING.md) | Commits, branches e PRs |

## Frameworks detectados

Ao importar um repositório (ou pasta), o RustBerth lê os manifestos de cada pasta e sugere o framework e os comandos. O gerenciador de pacotes vem do lockfile (npm, pnpm, yarn ou bun). Nos comandos, `$PORT` vira a porta do app, no Linux e no Windows.

Com Docker no servidor, serviços web em Node.js, Python, Go e Rust rodam em container sem precisar de Dockerfile: o RustBerth gera a imagem. Sem Docker, ou se você preferir, rodam como processo.

| Linguagem | Frameworks | Roda como |
|-----------|-----------|-----------|
| JavaScript (estático) | Vite, Astro, Angular, Create React App, Gatsby, Docusaurus, Vue CLI, HTML | Site estático |
| JavaScript (servidor) | Next.js, Nuxt, SvelteKit (adapter-node), Remix, NestJS, Hono, Express, Node.js | Container ou processo |
| Python | FastAPI, Flask, Django, Streamlit | Container ou processo com `.venv` |
| Python | Script (bots e RPA) | Processo com `.venv` |
| Go e Rust | Qualquer serviço web | Container ou processo |
| PHP | Servidor embutido do PHP | Processo |
| Dockerfile ou Compose próprio | Porta lida do `EXPOSE` | Container |

## Painel

| Rota | Tela |
|------|------|
| `/login` | Entrada com usuário e senha. No primeiro acesso, cria o administrador |
| `/projects` | Projetos com estado, branch, domínio e uso de CPU e memória |
| `/new` | Importar do GitHub, URL git ou pasta do servidor |
| `/new/configure` | Pasta raiz (com detecção por pasta), framework, container ou processo, build, variáveis e domínio |
| `/projects/:slug` | Visão geral, deploys, previews, domínios, logs com busca e configurações |
| `/deployments` e `/deployments/:id` | Todos os deploys e o detalhe com etapas e log do build. Daqui se cancela, refaz, promove e volta de versão |
| `/settings` | Endereços e logs, conexão com o GitHub, ferramentas de build, diagnóstico e conta |

Tema escuro e claro. Tipografia Geist, ícones lucide.

## Estrutura

```
rustberth/
├─ backend/                 # Rust (axum + sqlx/SQLite + rust-embed)
│  ├─ migrations/           # schema SQLite
│  └─ src/
│     ├─ main.rs            # CLI: init | serve | agent | doctor | setup | user | deploy
│     ├─ api/               # rotas REST, SSE e webhook do GitHub
│     ├─ drivers/           # trait BerthDriver + static | container | native
│     │  └─ native/         # supervisão de processos, Job Objects (Win) / pgid (Linux)
│     ├─ deploy.rs          # fila, pipeline, preview, promoção e rollback
│     ├─ proxy.rs           # domínio → versão no ar
│     ├─ imagegen.rs        # Dockerfile gerado por linguagem
│     ├─ github.rs          # GitHub App: conexão, status e comentários
│     ├─ toolchains.rs      # Node.js, pnpm, Go e Rust em versões fixas
│     ├─ source.rs          # GitHub/git (cache + worktree) e pasta local
│     ├─ cloudflare.rs      # ingress do túnel + CNAME
│     ├─ agent.rs           # agente desktop (Windows)
│     ├─ system.rs          # doctor + setup (instala dependências)
│     ├─ service.rs         # serviço do Windows
│     └─ ...
├─ frontend/                # Vite + React + TS + Tailwind (embutido no binário)
├─ packaging/
│  ├─ deb/                 # postinst, prerm, postrm
│  └─ wix/main.wxs         # instalador MSI
├─ scripts/
│  ├─ linux/rustberth.service
│  └─ windows/install.ps1, desconectar-rdp.ps1
└─ docs/                    # arquitetura, MVP, decisões e changelog
```

## Rodando em desenvolvimento

```bash
# painel
cd frontend && npm ci && npm run build && cd ..

# backend
cargo run -- init --data-dir data     # gera ./rustberth.toml + chave mestra
cargo run -- doctor                   # mostra o que falta (Node, Docker...)
cargo run -- serve                    # http://127.0.0.1:29100 (o 1º acesso pede o admin_token do rustberth.toml)

# painel com hot reload (opcional, proxy para :29100)
cd frontend && npm run dev
```

## Configuração (`rustberth.toml`)

```toml
listen = "127.0.0.1:29100"
proxy_listen = "127.0.0.1:29102"      # proxy dos domínios dos projetos
data_dir = "/opt/rustberth/data"      # Windows: "C:\\rustberth\\data"
port_range = [29110, 29199]
keep_releases = 5

[auth]
admin_token = "..."                   # gerado pelo init: primeiro acesso, CLI e automações

[container]
command = ["docker"]                  # Windows: ["wsl", "-d", "Ubuntu", "--", "docker"]

[agent]                               # só no Windows
listen = "127.0.0.1:29101"
token = "..."

[github]                              # opcional: o normal é conectar pelo painel
token = "github_pat_..."              # fine-grained: Contents (read) + Metadata (read)
webhook_secret = "..."                # o mesmo do webhook no GitHub

[cloudflare]
api_token = "..."                     # Cloudflare Tunnel:Edit + DNS:Edit
account_id = "..."
tunnel_id = "..."                     # túnel gerenciado remotamente
```

**Portas** (bloco 29100–29199, longe de AnyDesk, Radarr e afins):

| Porta | Uso |
|-------|-----|
| 29100 | Painel e API |
| 29101 | Agente desktop (Windows) |
| 29102 | Proxy dos domínios |
| 29103–29109 | Reservadas |
| 29110–29199 | Projetos, previews e versões em troca, alocadas automaticamente (aumente `port_range` se precisar) |

**GitHub:** preencha o endereço público em Configurações › Geral e use Configurações › GitHub › **Continuar no GitHub**. O GitHub cria um App só para este servidor, com webhook e permissões prontos, e você escolhe os repositórios.

Sem o App, dá para usar o `token` acima e criar o webhook à mão: Settings → Webhooks → `https://<painel>/webhooks/github`, content type `application/json`, secret = `webhook_secret`, eventos *push* e *pull request*.

**Previews:** defina o domínio base em Configurações › Geral. Cada branch ganha `<projeto>-<branch>.<domínio>`. O certificado gratuito da Cloudflare cobre um nível abaixo da zona: use `cliente.com`, não `previews.cliente.com`.

## Deploy local (código já no servidor)

1. Crie o projeto com origem **Pasta local** (ex.: `D:\sistemas\robo-cartorio`).
2. Faça o deploy pelo botão no painel ou pelo terminal:

```powershell
rustberth deploy robo-cartorio
```

## Instalação em produção

### Linux (Ubuntu 22.04+ / Debian 12+)

```bash
sudo apt install ./rustberth_0.2.0_amd64.deb   # o apt baixa git, python3-venv e Docker
sudo rustberth setup                           # Docker, Node.js, pnpm, Go, Rust, cloudflared e o administrador (pergunta antes)
```

- O `setup` pode ser repetido: completa o que falta. Um passo que falha não para os outros, e o relatório final diz como corrigir.
- Esqueceu a senha do painel: `sudo rustberth user <nome>`.
- Serviço: `systemctl status rustberth`. Logs: `journalctl -u rustberth -f`.
- Configuração em `/etc/rustberth/rustberth.toml` e dados em `/var/lib/rustberth`.
- `apt remove` mantém configuração e dados. `apt purge` apaga tudo.

### Windows Server 2022+ / Windows 10-11

1. Faça login com o usuário que vai rodar os sistemas (para RPA, o usuário dedicado com logon automático).
2. Execute o `rustberth-0.2.0-x64.msi`. No final, ele abre o **Configurar RustBerth** (`rustberth setup`), que:
   - instala o winget se faltar, e com ele Git, Python 3.13 e cloudflared. Node.js, pnpm, Go e Rust vão para a pasta do RustBerth;
   - instala WSL2 + Ubuntu + Docker Engine. Na primeira vez pede reinício; depois, rode **Configurar RustBerth** de novo pelo Menu Iniciar;
   - liga o túnel da Cloudflare, se você colar o token;
   - registra o serviço do Windows "RustBerth" (pede a senha do usuário) e a tarefa "RustBerth Agent" (no logon, sem janela);
   - cria o administrador do painel.
3. Configuração em `C:\ProgramData\RustBerth\rustberth.toml`. O diagnóstico está no Menu Iniciar ("Diagnostico do RustBerth") ou em `rustberth doctor`.

### Gerar os instaladores

Compile o painel antes (`cd frontend && npm ci && npm run build`), porque ele vai embutido no binário.

- **`.deb`**, no Linux: `cargo install cargo-deb && cargo deb -p rustberth`.
- **`.msi`**, no Windows: `cargo build --release` e depois `wix build` com o [`packaging/wix/main.wxs`](packaging/wix/main.wxs), que explica as variáveis no início do arquivo.

Ainda não há workflow de CI no repositório para gerar e publicar os pacotes.

## Estado atual

| Parte | Estado |
|-------|--------|
| Login, API, CLI e SQLite | ✅ testado |
| Driver static | ✅ testado |
| Driver native (supervisão, crashloop, árvore de processos) | ✅ testado no Linux · Windows a testar |
| Driver container (imagem gerada, Compose, limites, troca sem downtime) | ✅ testado com um motor simulado · Docker real a testar |
| Proxy reverso, domínios e previews | ✅ testado |
| GitHub App, push, pull request, status e comentários | ✅ testado com um GitHub simulado · GitHub real a testar |
| Cloudflare (ingress + CNAME) | ✅ implementado · testar com o túnel |
| Painel em desktop e celular, temas claro e escuro | ✅ testado (fluxo completo pela interface) |
| Node.js, pnpm, Go e Rust fixados | ✅ instalação testada no Linux · Windows a testar |
| `rustberth doctor` / `setup` | ✅ `doctor` testado no Linux · `setup` a testar nos dois sistemas |
| Agente desktop e serviço do Windows | ✅ o código compila para Windows · testar no servidor |
| Pacotes `.deb` e `.msi` | ✅ escritos · gerar de novo e testar |

## Roadmap

O código das issues do MVP está pronto. Falta validar em máquina limpa, com Docker, GitHub e Cloudflare reais: veja [docs/MVP.md](docs/MVP.md#o-que-falta-validar).

Depois do MVP: HTTPS próprio sem Cloudflare e um painel central para vários servidores.

## Licença

[MIT](LICENSE). O [forkrail](https://github.com/forkrail/forkrail) (Apache-2.0) é referência de produto; não há código dele aqui. As regras para reaproveitamento estão em [Decisões](docs/DECISOES.md#d2-forkrail-como-referência-de-produto).
