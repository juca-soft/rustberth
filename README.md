# ⚓ RustBerth

Deploy estilo Vercel para os teus servidores **Linux e Windows Server**: conecte o GitHub (ou aponte uma pasta local), faça push e o projeto sobe sozinho, exposto pelo Cloudflare Tunnel.

## Visão

Projeto open source, em Rust, para ter a experiência de Vercel, Netlify, Cloudflare e AWS Amplify na tua própria infraestrutura. Ele é instalado direto no Windows Server, no Windows ou no Linux, usa Docker como runtime das aplicações e instala as toolchains sozinho.

O que já funciona está em [Estado atual](#estado-atual). O que falta para o MVP está em [Roadmap](#roadmap).

## Tipos de projeto

| Tipo | Para quê | Onde roda |
|------|----------|-----------|
| **Estático** | Sites React/Vite | O próprio RustBerth serve o `dist/` |
| **Container** | APIs (Hono, Node, Python) | Docker/Podman (no Windows: Docker Engine no WSL2) |
| **Nativo** | Bots, RPA com Brave/Playwright, Office | Direto no sistema; no Windows, pelo **agente desktop** na sessão do usuário |

| Documento | Conteúdo |
|-----------|----------|
| [Arquitetura](docs/ARQUITETURA.md) | Componentes, fluxo do push até a produção, Windows, segurança e API |
| [MVP](docs/MVP.md) | O que entra, o que fica fora e as issues |
| [Decisões](docs/DECISOES.md) | Licença, referência ao forkrail, instalação e proxy |
| [Changelog](docs/CHANGELOG.md) | O que mudou |
| [Como contribuir](CONTRIBUTING.md) | Commits, branches e PRs |

## Frameworks detectados

Ao importar um repositório (ou pasta), o RustBerth lê os manifestos de cada pasta e sugere o framework e os comandos. O gerenciador de pacotes vem do lockfile (npm, pnpm, yarn ou bun). Nos comandos, `$PORT` vira a porta interna do projeto, no Linux e no Windows.

| Linguagem | Frameworks | Roda como |
|-----------|-----------|-----------|
| JavaScript (estático) | Vite, Astro, Angular, Create React App, Gatsby, Docusaurus, Vue CLI, HTML | Site estático |
| JavaScript (servidor) | Next.js, Nuxt, SvelteKit (adapter-node), Remix, NestJS, Hono, Express, Node.js | Processo |
| Python | FastAPI, Flask, Django, Streamlit, script (bots e RPA) | Processo com `.venv` |
| Outras | Go, Rust, PHP | Processo |
| Container | Dockerfile (porta lida do `EXPOSE`) | Docker ou Podman |

## Painel

| Rota | Tela |
|------|------|
| `/projects` | Projetos com o último deploy de cada um |
| `/new` | Importar do GitHub, URL git ou pasta do servidor |
| `/new/configure` | Pasta raiz (com detecção por pasta), framework, build, variáveis e domínio |
| `/projects/:slug` | Visão geral, deploys, logs ao vivo e configurações |
| `/deployments` e `/deployments/:id` | Todos os deploys e o detalhe com etapas e log do build |
| `/settings` | Servidor e dependências (`rustberth doctor`) |

Tema escuro e claro. Tipografia Geist, ícones lucide.

## Estrutura

```
rustberth/
├─ backend/                 # Rust (axum + sqlx/SQLite + rust-embed)
│  ├─ migrations/           # schema SQLite
│  └─ src/
│     ├─ main.rs            # CLI: init | serve | agent | deploy
│     ├─ api/               # rotas REST, SSE e webhook do GitHub
│     ├─ drivers/           # trait BerthDriver + static | container | native
│     │  └─ native/         # supervisão de processos, Job Objects (Win) / pgid (Linux)
│     ├─ deploy.rs          # pipeline fetch → build → start → healthcheck → ativar
│     ├─ source.rs          # GitHub/git (cache + worktree) e pasta local
│     ├─ cloudflare.rs      # ingress do túnel + CNAME
│     ├─ agent.rs           # agente desktop (Windows)
│     ├─ system.rs          # doctor + setup (instala dependências)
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
cargo run -- serve                    # http://127.0.0.1:29100 (token no rustberth.toml)

# painel com hot reload (opcional, proxy para :29100)
cd frontend && npm run dev
```

## Configuração (`rustberth.toml`)

```toml
listen = "127.0.0.1:29100"
data_dir = "/opt/rustberth/data"      # Windows: "C:\\rustberth\\data"
port_range = [29110, 29199]
keep_releases = 5

[auth]
admin_token = "..."                   # gerado pelo init

[container]
command = ["docker"]                  # Windows: ["wsl", "-d", "Ubuntu", "--", "docker"]

[agent]                               # só no Windows
listen = "127.0.0.1:29101"
token = "..."

[github]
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
| 29102–29109 | Reservadas |
| 29110–29199 | Projetos, alocadas automaticamente (90 vagas; aumente `port_range` se precisar) |

**Webhook no GitHub:** Settings → Webhooks → `https://<painel>/webhooks/github`, content type `application/json`, secret = `webhook_secret`, evento *push*.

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
sudo rustberth setup                           # Node 22, Docker, cloudflared e o túnel (pergunta antes)
sudo grep admin_token /etc/rustberth/rustberth.toml
```

- Serviço: `systemctl status rustberth`. Logs: `journalctl -u rustberth -f`.
- Configuração em `/etc/rustberth/rustberth.toml` e dados em `/var/lib/rustberth`.
- `apt remove` mantém configuração e dados. `apt purge` apaga tudo.

### Windows Server 2022+ / Windows 10-11

1. Faça login com o usuário que vai rodar os sistemas (para RPA, o usuário dedicado com logon automático).
2. Execute o `rustberth-0.2.0-x64.msi`. No final, ele abre o **Configurar RustBerth** (`rustberth setup`), que:
   - instala o winget se faltar, e com ele Git, Node LTS, Python 3.12 e cloudflared;
   - instala WSL2 + Ubuntu + Docker Engine. Na primeira vez pede reinício; depois, rode **Configurar RustBerth** de novo pelo Menu Iniciar;
   - liga o túnel da Cloudflare, se você colar o token;
   - cria as tarefas "RustBerth Server" (na inicialização) e "RustBerth Agent" (no logon, sem janela).
3. Configuração em `C:\ProgramData\RustBerth\rustberth.toml`. O diagnóstico está no Menu Iniciar ("Diagnostico do RustBerth") ou em `rustberth doctor`.

### Gerar os instaladores

Compile o painel antes (`cd frontend && npm ci && npm run build`), porque ele vai embutido no binário.

- **`.deb`**, no Linux: `cargo install cargo-deb && cargo deb -p rustberth`.
- **`.msi`**, no Windows: `cargo build --release` e depois `wix build` com o [`packaging/wix/main.wxs`](packaging/wix/main.wxs), que explica as variáveis no início do arquivo.

Ainda não há workflow de CI no repositório para gerar e publicar os pacotes.

## Estado atual

| Parte | Estado |
|-------|--------|
| Schema, API, CLI, auth por token | ✅ |
| Driver static (zero downtime) | ✅ testado |
| Driver native (supervisão, crashloop, árvore de processos) | ✅ testado no Linux · Windows a testar |
| Agente desktop (Windows) | ✅ implementado · testar no servidor |
| Driver container (docker/podman/WSL) | ✅ implementado · testar com Docker |
| Fonte GitHub/git (worktree) e local (cópia) | ✅ (local testado) |
| Webhook com HMAC, rollback, reconcile no boot | ✅ |
| Cloudflare (ingress + CNAME) | ✅ implementado · testar com o túnel |
| Painel React com rotas, detecção de frameworks e temas | ✅ testado (fluxo completo pela interface) |
| `rustberth doctor` / `setup` | ✅ Linux testado · Windows (winget/WSL) a testar |
| Pacote .deb | ✅ gerado e instalado/purgado em teste |
| Instalador .msi | ✅ escrito · a gerar e testar no Windows |
| Conexão do GitHub pelo painel, preview por PR, imagem sem Dockerfile, proxy reverso, login com senha | 🔜 [MVP](docs/MVP.md) |

## Roadmap

O MVP está fechado nestas issues. Os detalhes, a ordem e o que fica fora estão em [docs/MVP.md](docs/MVP.md).

| Issue | Entrega |
|-------|---------|
| [#2](https://github.com/juca-soft/rustberth/issues/2) | Instalador completo e serviço do Windows |
| [#3](https://github.com/juca-soft/rustberth/issues/3) | Conectar o GitHub e importar repositórios pelo painel |
| [#4](https://github.com/juca-soft/rustberth/issues/4) | Deploy por commit e preview por pull request |
| [#5](https://github.com/juca-soft/rustberth/issues/5) | Imagens Docker por linguagem e troca sem downtime |
| [#6](https://github.com/juca-soft/rustberth/issues/6) | Painel completo, com login, previews e domínios |

Depois do MVP: HTTPS próprio sem Cloudflare e um painel central para vários servidores.

## Licença

[MIT](LICENSE). O [forkrail](https://github.com/forkrail/forkrail) (Apache-2.0) é referência de produto; não há código dele aqui. As regras para reaproveitamento estão em [Decisões](docs/DECISOES.md#d2-forkrail-como-referência-de-produto).
