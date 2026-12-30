# RustBerth — Visão e MVP

## Visão

O RustBerth é um projeto open source, em Rust, para publicar aplicações na infraestrutura do próprio usuário com a experiência de Vercel, Netlify, Cloudflare e AWS Amplify: conectar o repositório, fazer push e ver o projeto no ar.

Ele é instalado direto no Windows Server, no Windows ou no Linux. Usa Docker como runtime das aplicações e instala as toolchains sozinho.

**Para quem:** quem já tem um servidor, inclusive Windows, e quer deploy por push sem montar CI, proxy e serviço à mão.

## O que entra no MVP

O MVP está pronto quando uma pessoa instala o RustBerth numa máquina limpa e publica um repositório do GitHub sem usar terminal depois da instalação.

| Capacidade | Já existe | Falta | Issue |
|------------|-----------|-------|-------|
| **Instalar** | `.deb`, `.msi`, `setup` e `doctor`; Git, Node.js, Python, Docker e cloudflared | pnpm, Rust e Go; serviço do Windows; versões fixadas; teste em Windows limpo; gerar os pacotes por CI | [#2](https://github.com/juca-soft/rustberth/issues/2) |
| **Conectar GitHub** | Token (PAT) no `rustberth.toml` | Conexão pelo painel, com token cifrado, revogação e reconexão | [#3](https://github.com/juca-soft/rustberth/issues/3) |
| **Importar repositório** | Lista de repos, detecção de framework, tela de configuração | Indicar os já importados e tratar organização sem acesso | [#3](https://github.com/juca-soft/rustberth/issues/3) |
| **Deploy automático** | Webhook de push com HMAC, fila por projeto, rollback | Preview por PR, status e comentário no GitHub, cancelar build substituído, ignorar entrega repetida | [#4](https://github.com/juca-soft/rustberth/issues/4) |
| **Build com Docker** | Repositório com Dockerfile próprio | Imagem gerada para Node.js com pnpm, Python, Rust e Go; limites de CPU e memória; troca sem downtime | [#5](https://github.com/juca-soft/rustberth/issues/5) |
| **Domínio** | Hostname por projeto no Cloudflare Tunnel, com HTTPS na Cloudflare | Proxy reverso no `serve` e gestão de domínios no painel | [#6](https://github.com/juca-soft/rustberth/issues/6) |
| **Logs** | Build e runtime ao vivo | Busca e retenção configurável | [#5](https://github.com/juca-soft/rustberth/issues/5) |
| **Painel** | Projetos, deploys, variáveis, logs, temas claro e escuro | Login com usuário administrador, previews e promoção para produção | [#6](https://github.com/juca-soft/rustberth/issues/6) |

## Issues do MVP

A lista está fechada. Item novo só entra se for necessário para uma das capacidades acima; o resto vai para depois do MVP.

- [ ] [#2](https://github.com/juca-soft/rustberth/issues/2) — instalar Docker e toolchains no Windows e no Linux
- [ ] [#3](https://github.com/juca-soft/rustberth/issues/3) — conectar o GitHub e importar repositórios
- [ ] [#4](https://github.com/juca-soft/rustberth/issues/4) — deploy automático por commit e preview por pull request
- [ ] [#5](https://github.com/juca-soft/rustberth/issues/5) — imagens Docker por linguagem com a regra de porta dos projetos
- [ ] [#6](https://github.com/juca-soft/rustberth/issues/6) — painel de projetos e deploys

### Ordem sugerida

1. **#2 e #3**, em paralelo: não dependem uma da outra.
2. **#5**, começando pelo proxy reverso. A troca sem downtime e a URL de preview dependem dele, então ele vem antes dos domínios da #6.
3. **#4**, que usa a conexão da #3 e as portas e o proxy da #5.
4. **#6**, que junta tudo no painel. O login pode ser adiantado.

## O que fica fora do MVP

| Fora | Motivo |
|------|--------|
| Multi-servidor (modo hub) | Cada servidor roda sua instância; o hub vem depois |
| Clusters e alta disponibilidade | O alvo é uma máquina só |
| Billing | É para a infraestrutura do próprio usuário |
| Marketplace de apps e integrações | Não ajuda no caminho do push até a produção |
| HTTPS próprio, sem Cloudflare | O túnel já entrega HTTPS sem abrir portas; veja [D4](DECISOES.md#d4-proxy-reverso-dentro-do-serve) |
| Linguagens além de Node.js, Python, Rust e Go sem Dockerfile | Continuam possíveis com Dockerfile próprio |

O que já existe além do MVP, como o driver `native` e o agente desktop para RPA, continua funcionando.
