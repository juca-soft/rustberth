# RustBerth — Visão e MVP

## Visão

O RustBerth é um projeto open source, em Rust, para publicar aplicações na infraestrutura do próprio usuário com a experiência de Vercel, Netlify, Cloudflare e AWS Amplify: conectar o repositório, fazer push e ver o projeto no ar.

Ele é instalado direto no Windows Server, no Windows ou no Linux. Usa Docker como runtime das aplicações e instala as toolchains sozinho.

**Para quem:** quem já tem um servidor, inclusive Windows, e quer deploy por push sem montar CI, proxy e serviço à mão.

## O que entra no MVP

O MVP está pronto quando uma pessoa instala o RustBerth numa máquina limpa e publica um repositório do GitHub sem usar terminal depois da instalação.

| Capacidade | O que faz | Issue |
|------------|-----------|-------|
| **Instalar** | `.deb`, `.msi`, assistente do primeiro acesso no navegador, `setup` que pode ser repetido, `doctor` com a correção de cada item, ferramentas em versões fixas, systemd e serviço do Windows | [#2](https://github.com/juca-soft/rustberth/issues/2) |
| **Conectar GitHub** | GitHub App criado pelo painel, com credenciais cifradas, revogação e reconexão | [#3](https://github.com/juca-soft/rustberth/issues/3) |
| **Importar repositório** | Lista com busca e indicação dos já importados, detecção de framework, tela de configuração | [#3](https://github.com/juca-soft/rustberth/issues/3) |
| **Deploy automático** | Push e pull request com assinatura verificada, preview com URL própria, status e comentário no GitHub, build substituído cancelado, entrega repetida ignorada | [#4](https://github.com/juca-soft/rustberth/issues/4) |
| **Build com Docker** | Imagem gerada para Node.js com pnpm, Python, Rust e Go, Dockerfile ou Compose próprios, limites de CPU e memória, troca sem downtime | [#5](https://github.com/juca-soft/rustberth/issues/5) |
| **Domínio** | Proxy reverso no `serve` e domínios pelo painel, com HTTPS na Cloudflare | [#6](https://github.com/juca-soft/rustberth/issues/6) |
| **Logs** | Build e runtime ao vivo, busca e retenção configurável | [#5](https://github.com/juca-soft/rustberth/issues/5) |
| **Painel** | Login, projetos, previews, promoção, rollback, variáveis por ambiente e temas claro e escuro | [#6](https://github.com/juca-soft/rustberth/issues/6) |

## Issues do MVP

As issues foram encerradas com o código pronto; a validação em uso continua na lista [abaixo](#o-que-falta-validar). A lista está fechada. Item novo só entra se for necessário para uma das capacidades acima; o resto vai para depois do MVP.

- [x] [#2](https://github.com/juca-soft/rustberth/issues/2) — instalar Docker e toolchains no Windows e no Linux
- [x] [#3](https://github.com/juca-soft/rustberth/issues/3) — conectar o GitHub e importar repositórios
- [x] [#4](https://github.com/juca-soft/rustberth/issues/4) — deploy automático por commit e preview por pull request
- [x] [#5](https://github.com/juca-soft/rustberth/issues/5) — imagens Docker por linguagem com a regra de porta dos projetos
- [x] [#6](https://github.com/juca-soft/rustberth/issues/6) — painel de projetos e deploys

### Conferência com o código

Feita na 0.4.0, procurando no código onde cada item das issues está. "Pronto" quer dizer que existe e tem teste no Linux, não que foi validado em uso.

| Issue | No código | O que falta |
|-------|-----------|-------------|
| #2 instalar | Pronto. A 0.4.0 fixa também Git, Python, WSL, Ubuntu e cloudflared no Windows | Instalar em máquina limpa de cada sistema e reiniciar |
| #3 GitHub | Pronto, com GitHub App no lugar de OAuth ([D7](DECISOES.md#d7-github-app-criado-pelo-painel-no-lugar-de-oauth)) | Conectar uma conta e uma organização reais |
| #4 deploy automático | Pronto | Push, pull request e entrega repetida num repositório real |
| #5 build | Pronto. A regra de porta está em [D8](DECISOES.md#d8-regra-de-porta) | Um repositório de cada linguagem com Docker de verdade |
| #1 e #6 | Fechadas | Nada |

### O que falta validar

O código está pronto e testado no Linux, com um motor de containers e um GitHub simulados. Ainda falta conferir em uso real:

- instalação em Windows, Windows Server e Linux limpos, e a volta sozinha depois de reiniciar a máquina;
- `wsl docker` chamado pelo serviço do Windows, sem ninguém logado;
- um repositório de cada linguagem com Docker de verdade;
- conexão, push e pull request num repositório real do GitHub;
- domínio e preview pelo Cloudflare Tunnel;
- o setup de janela e o aplicativo no Windows 10, no 11 e no Server, com e sem winget;
- o workflow de release da 0.4.0, que passa a gerar também o setup de janela (a 0.3.1 já saiu por ele);
- uma atualização de verdade entre duas versões publicadas, com volta forçada, e a remoção pelo painel, no Linux e no Windows.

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
