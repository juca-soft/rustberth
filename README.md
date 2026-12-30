<div align="center">

<img src="docs/assets/logo.svg" alt="" width="96">

# RustBerth

**Deploy estilo Vercel no seu próprio servidor, Linux ou Windows.**

Conecte o GitHub, faça push e o projeto sobe com domínio, HTTPS e preview por branch.

[![CI](https://github.com/juca-soft/rustberth/actions/workflows/ci.yml/badge.svg)](https://github.com/juca-soft/rustberth/actions/workflows/ci.yml)
![Versão](https://img.shields.io/badge/vers%C3%A3o-0.3.1-2b62cc)
[![Licença](https://img.shields.io/badge/licen%C3%A7a-MIT-2b62cc)](LICENSE)
![Rust](https://img.shields.io/badge/Rust-axum%20%2B%20SQLite-b7410e?logo=rust&logoColor=white)
![React](https://img.shields.io/badge/React-19-149eca?logo=react&logoColor=white)
![TypeScript](https://img.shields.io/badge/TypeScript-5-3178c6?logo=typescript&logoColor=white)
![Linux](https://img.shields.io/badge/Debian%20%7C%20Ubuntu-amd64%20%7C%20arm64-555?logo=linux&logoColor=white)
![Windows](https://img.shields.io/badge/Windows-10%20%7C%2011%20%7C%20Server%202022-555)

<img src="docs/screenshots/visao-geral.png" alt="Visão geral do painel, com uso do servidor, projetos e últimos deploys" width="900">

</div>

## Sumário

- [Funcionalidades](#funcionalidades)
- [Telas](#telas)
- [Instalação](#instalação)
- [Primeiro acesso](#primeiro-acesso)
- [Atualização](#atualização)
- [Remoção](#remoção)
- [Frameworks detectados](#frameworks-detectados)
- [Configuração](#configuração)
- [Tecnologias](#tecnologias)
- [Desenvolvimento](#desenvolvimento)
- [Estado atual](#estado-atual)
- [Documentação](#documentação)
- [Licença](#licença)

## Funcionalidades

- **Deploy a cada push:** o GitHub avisa, o RustBerth faz o build e troca a versão. Em container, a troca é sem downtime.
- **Preview por branch:** cada branch e pull request ganha um endereço próprio, com status no commit e comentário no PR.
- **Sem Dockerfile:** detecta o framework e gera a imagem para Node.js, Python, Go e Rust. Também aceita o seu Dockerfile ou Compose.
- **Volta em um clique:** qualquer versão guardada pode ser republicada, e um preview pode virar produção.
- **Domínios com HTTPS:** cria a rota e o DNS no Cloudflare Tunnel, sem abrir portas no roteador.
- **Processos nativos:** bots, RPA com navegador visível e automação de Office no Windows, dentro da sessão do usuário.
- **Logs e uso:** build e execução ao vivo, com busca, e CPU e memória por projeto e do servidor.
- **Atualiza sozinho:** encontra a versão nova, confere e instala. No Linux, volta para a anterior se ela não responder.
- **Fácil de remover:** pergunta o que você quer manter e apaga o resto.

## Telas

| Assistente do primeiro acesso | Projeto |
|:---:|:---:|
| <img src="docs/screenshots/assistente.png" alt="Assistente criando o administrador" width="440"> | <img src="docs/screenshots/projeto.png" alt="Visão geral de um projeto" width="440"> |
| **Previews por branch** | **Todos os deploys** |
| <img src="docs/screenshots/previews.png" alt="Previews abertos de um projeto" width="440"> | <img src="docs/screenshots/deploys.png" alt="Lista de deploys do servidor" width="440"> |
| **Importar repositório** | **Atualizações** |
| <img src="docs/screenshots/novo-projeto.png" alt="Lista de repositórios para importar" width="440"> | <img src="docs/screenshots/atualizacoes.png" alt="Notas da versão nova e atualização automática" width="440"> |

O painel tem tema claro e escuro, funciona no celular e abre a busca com <kbd>Ctrl</kbd> <kbd>K</kbd>. Os prints usam dados fictícios.

## Instalação

> [!NOTE]
> Os comandos abaixo baixam a última [versão publicada](https://github.com/juca-soft/rustberth/releases). Enquanto não houver nenhuma, [gere o pacote](#gerar-os-instaladores).

### Linux

Debian 12+ ou Ubuntu 22.04+, em amd64 ou arm64.

```bash
curl -fsSL https://raw.githubusercontent.com/juca-soft/rustberth/main/scripts/install.sh | sudo sh
```

```bash
sudo rustberth setup
```

O primeiro comando baixa o `.deb`, confere a soma SHA-256 e instala o serviço. O `setup` pergunta antes de instalar Docker, Node.js e o que mais faltar, e pode ser repetido.

### Windows

Windows 10, 11 ou Server 2022 em diante.

1. Entre com o usuário que vai rodar os projetos. Para RPA, use um usuário dedicado com logon automático.
2. Baixe e execute o `rustberth-<versão>-x64.msi`.
3. No final, o **Configurar RustBerth** instala Git, Python, cloudflared, WSL2 e Docker Engine, e registra o serviço. Na primeira vez ele pede para reiniciar; depois, abra-o de novo pelo Menu Iniciar.

## Primeiro acesso

O fim do `setup` mostra um link com o código do primeiro acesso. Para vê-lo de novo:

```bash
sudo rustberth link
```

O painel só escuta em `127.0.0.1:29100`. Se o servidor não tem navegador, abra um túnel do seu computador e use o link nele:

```bash
ssh -L 29100:127.0.0.1:29100 usuario@servidor
```

O assistente cria o administrador e segue por nome do servidor, ambiente, GitHub, domínios e atualizações. Só o administrador é obrigatório: o resto pode ser pulado e fica em **Configurações**.

Esqueceu a senha? Rode `sudo rustberth user <nome>`.

## Atualização

O RustBerth consulta as versões publicadas aqui a cada 6 horas e avisa no painel. Em **Configurações › Atualizações** você lê o que muda, atualiza na hora ou liga a instalação automática e escolhe o horário.

A cada atualização ele:

1. baixa o pacote e confere a soma SHA-256;
2. copia o banco de dados;
3. instala e espera o painel responder;
4. se não responder, volta para a versão anterior e para o banco copiado.

No Windows ainda não há o passo 4: o painel mostra o erro e a volta é instalar o `.msi` anterior.

Projetos em container continuam rodando. Processos nativos, sites estáticos e domínios param por alguns segundos.

Pelo terminal:

```bash
sudo rustberth update
```

## Remoção

Em **Configurações › Servidor › Remover o RustBerth**, ou pelo terminal:

```bash
sudo rustberth uninstall
```

Você escolhe o que fica no servidor:

| Opção | O que é |
|-------|---------|
| `projetos` | Código, versões publicadas e volumes dos containers |
| `config` | Usuários, variáveis, domínios, conexões e o `rustberth.toml` |
| `logs` | Logs de build, dos projetos e do RustBerth |
| `ferramentas` | Node.js, pnpm, Go e Rust instalados pelo RustBerth |

Mantendo projetos e configuração, uma instalação nova continua de onde parou. Em scripts, use `--yes --keep projetos,config`, `--keep tudo` ou `--keep nada`. Docker, Git e os outros programas do sistema não são removidos.

## Frameworks detectados

Ao importar, o RustBerth lê os manifestos de cada pasta e sugere o framework e os comandos. O gerenciador de pacotes vem do lockfile (npm, pnpm, yarn ou bun). Nos comandos, `$PORT` vira a porta do app.

| Linguagem | Frameworks | Roda como |
|-----------|-----------|-----------|
| JavaScript (estático) | Vite, Astro, Angular, Create React App, Gatsby, Docusaurus, Vue CLI, HTML | Site estático |
| JavaScript (servidor) | Next.js, Nuxt, SvelteKit (adapter-node), Remix, NestJS, Hono, Express, Node.js | Container ou processo |
| Python | FastAPI, Flask, Django, Streamlit | Container ou processo com `.venv` |
| Python | Script (bots e RPA) | Processo com `.venv` |
| Go e Rust | Qualquer serviço web | Container ou processo |
| PHP | Servidor embutido do PHP | Processo |
| Dockerfile ou Compose próprio | Porta lida do `EXPOSE` | Container |

O código também pode vir de uma pasta do servidor. Nesse caso, publique pelo painel ou com `rustberth deploy <projeto>`.

## Configuração

Quase tudo se ajusta pelo painel. O `rustberth.toml` fica em `/etc/rustberth/` no Linux e em `C:\ProgramData\RustBerth\` no Windows, e pede reinício do serviço ao mudar.

<details>
<summary><strong>Opções do <code>rustberth.toml</code></strong></summary>

```toml
listen = "127.0.0.1:29100"
proxy_listen = "127.0.0.1:29102"      # proxy dos domínios dos projetos
data_dir = "/var/lib/rustberth"
port_range = [29110, 29199]
keep_releases = 5

[auth]
admin_token = "..."                   # gerado na instalação: CLI, automações e código do primeiro acesso

[container]
command = ["docker"]                  # Windows: ["wsl", "-d", "Ubuntu", "--", "docker"]

[agent]                               # só no Windows
listen = "127.0.0.1:29101"
token = "..."

[github]                              # opcional: o normal é conectar pelo painel
token = "github_pat_..."              # fine-grained: Contents (read) + Metadata (read)
webhook_secret = "..."                # o mesmo do webhook no GitHub

[cloudflare]                          # opcional: o normal é conectar pelo painel
api_token = "..."
account_id = "..."
tunnel_id = "..."

[update]
repo = "juca-soft/rustberth"          # de onde vêm as versões novas
```

</details>

<details>
<summary><strong>Portas</strong></summary>

| Porta | Uso |
|-------|-----|
| 29100 | Painel e API |
| 29101 | Agente desktop (Windows) |
| 29102 | Proxy dos domínios |
| 29103–29109 | Reservadas |
| 29110–29199 | Projetos, previews e versões em troca. Aumente `port_range` se precisar |

</details>

<details>
<summary><strong>GitHub</strong></summary>

O painel cria um GitHub App só para o seu servidor, com webhook e permissões prontos, e você escolhe os repositórios. Para o deploy automático, o GitHub precisa alcançar o painel: preencha o endereço público em Configurações › Geral antes de conectar.

Sem o App, dá para usar o `token` acima e criar o webhook à mão: `https://<painel>/webhooks/github`, content type `application/json`, secret igual ao `webhook_secret`, eventos *push* e *pull request*.

</details>

<details>
<summary><strong>Cloudflare e domínio dos previews</strong></summary>

O túnel precisa ser gerenciado remotamente (criado no painel Zero Trust). O token da API precisa de `Conta › Cloudflare Tunnel › Editar`, `Zona › DNS › Editar` e `Zona › Zona › Ler`.

Cada branch ganha `<projeto>-<branch>.<domínio>`. O certificado gratuito da Cloudflare cobre um nível abaixo da zona: use `cliente.com`, não `previews.cliente.com`.

</details>

## Tecnologias

| Parte | Tecnologias |
|-------|-------------|
| **Servidor** | Rust, axum, tokio, SQLite (sqlx), rust-embed |
| **Painel** | React 19, TypeScript, Vite 7, Tailwind CSS 4, Motion, Radix UI, React Router 7 |
| **Execução** | Docker ou Podman (WSL2 no Windows), processos supervisionados e sites estáticos |
| **Publicação** | GitHub App, Cloudflare Tunnel, proxy reverso próprio |
| **Pacotes** | `.deb` com systemd, `.msi` (WiX) com serviço do Windows |

O painel vai embutido no binário: o servidor é um arquivo só.

## Desenvolvimento

Precisa de Rust estável, Node.js 22 e Git. Docker é opcional.

```bash
cd frontend && npm ci && npm run build && cd ..
cargo run -- init --data-dir data     # cria ./rustberth.toml e a chave mestra
cargo run -- serve                    # http://127.0.0.1:29100
cargo run -- link                     # link do primeiro acesso
```

Para o painel com hot reload, rode `npm run dev` em `frontend/`. Para os testes, `cargo test`.

<details>
<summary><strong>Estrutura do repositório</strong></summary>

```
rustberth/
├─ backend/                 # Rust
│  ├─ migrations/           # schema SQLite
│  └─ src/
│     ├─ main.rs            # comandos do binário
│     ├─ api/               # rotas REST, SSE e webhook do GitHub
│     ├─ drivers/           # static, container e native
│     ├─ deploy.rs          # fila, pipeline, preview, promoção e rollback
│     ├─ proxy.rs           # domínio → versão no ar
│     ├─ imagegen.rs        # Dockerfile gerado por linguagem
│     ├─ github.rs          # GitHub App: conexão, status e comentários
│     ├─ cloudflare.rs      # rotas do túnel e DNS
│     ├─ updates.rs         # procura e agenda versões novas
│     ├─ helper.rs          # atualização, volta e remoção, com permissão de root
│     ├─ toolchains.rs      # Node.js, pnpm, Go e Rust em versões fixas
│     ├─ system.rs          # doctor e setup
│     └─ agent.rs           # agente desktop (Windows)
├─ frontend/                # painel em React
├─ packaging/               # .deb e .msi
├─ scripts/                 # instalador e units do systemd
├─ docs/                    # arquitetura, decisões, MVP e changelog
└─ .github/workflows/       # CI e publicação de versões
```

</details>

### Gerar os instaladores

Uma tag `vX.Y.Z` publica a versão pelo [workflow de release](.github/workflows/release.yml); o passo a passo está em [Como contribuir](CONTRIBUTING.md#publicar-uma-versão). Para gerar na sua máquina, compile o painel antes e rode:

- **`.deb`**, no Linux: `cargo install cargo-deb && cargo deb -p rustberth`
- **`.msi`**, no Windows: `cargo build --release` e `wix build` com o [`packaging/wix/main.wxs`](packaging/wix/main.wxs), que explica as variáveis no início

## Estado atual

O projeto está na versão 0.3.1 e ainda não foi validado em produção.

| Parte | Situação |
|-------|----------|
| Painel, assistente, API e CLI | Testado no Linux, em desktop e celular |
| Deploy, previews, proxy e domínios | Testado no Linux com GitHub, Cloudflare e motor de containers simulados |
| Processos nativos | Testado no Linux; falta no Windows |
| Atualização, volta automática e remoção | Testado no Linux com `apt` e `systemd` simulados; falta uma release real |
| Pacote `.deb` | Instalado e removido em máquina limpa (Ubuntu 22.04, amd64 e arm64) a cada release |
| Windows: `.msi` | Montado, instalado e removido no CI |
| Windows: serviço, agente e atualização | Os testes unitários passam no CI; falta testar em uso |

A lista do que falta validar está em [docs/MVP.md](docs/MVP.md#o-que-falta-validar).

## Documentação

| Documento | Conteúdo |
|-----------|----------|
| [Arquitetura](docs/ARQUITETURA.md) | Componentes, fluxo do push até a produção, Windows, segurança e API |
| [Decisões](docs/DECISOES.md) | O que foi escolhido e por quê |
| [MVP](docs/MVP.md) | Escopo, issues e o que falta validar |
| [Changelog](docs/CHANGELOG.md) | O que mudou em cada versão |
| [Como contribuir](CONTRIBUTING.md) | Commits, branches, PRs e publicação de versões |

## Licença

[MIT](LICENSE). O [forkrail](https://github.com/forkrail/forkrail) (Apache-2.0) é referência de produto; não há código dele aqui. As regras de reaproveitamento estão em [Decisões](docs/DECISOES.md#d2-forkrail-como-referência-de-produto).
