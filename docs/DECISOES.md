# RustBerth — Decisões

Registro das decisões que orientam o projeto. Para mudar uma delas, abra um PR alterando este arquivo e explicando o motivo.

## D1. Licença MIT

**Data:** 2026-12-30

O RustBerth é distribuído sob a licença [MIT](../LICENSE), que já estava declarada no `backend/Cargo.toml`.

- **Por quê:** é curta, conhecida e permite uso comercial, inclusive em servidores de clientes.
- **Consequência:** qualquer pessoa pode usar, modificar e vender, desde que mantenha o aviso de copyright. Diferente da Apache-2.0, a MIT não traz concessão explícita de patentes.
- **Contribuições:** entram sob a mesma licença.

## D2. forkrail como referência de produto

**Data:** 2026-12-30

O [forkrail](https://github.com/forkrail/forkrail) é uma alternativa open source ao Vercel e ao Netlify, em Rust, sob Apache-2.0. Serve de referência de produto e de ideia: conectar repositório, push, preview por branch e PR, promover para produção e rollback rápido.

**Hoje não há código do forkrail no RustBerth.**

O que é diferente:

| | forkrail | RustBerth |
|---|---|---|
| **Onde roda** | Servidor Linux ou conta AWS; no Windows, só a CLI | Windows Server, Windows e Linux |
| **Isolamento no servidor** | systemd e kernel, sem Docker | Docker |
| **Toolchains** | Próprias da instalação | Instaladas na máquina pelo `rustberth setup` |

Regras para reaproveitar código:

1. Prefira escrever do zero a partir do comportamento observado.
2. Se copiar ou adaptar, diga isso no PR, com o link do arquivo e o commit de origem.
3. O trecho continua sob Apache-2.0: mantenha os avisos de copyright, marque o arquivo como modificado e inclua o texto da licença em `LICENSES/Apache-2.0.txt`.
4. Crie o arquivo `NOTICE` na raiz com a atribuição e as partes aplicáveis do `NOTICE` do forkrail. Ele também traz código adaptado de terceiros, como Vercel e Next.js: confira a origem do trecho.
5. Não use o nome nem o logo do forkrail; a licença dele não os cobre.

## D3. Instalação como serviço do sistema

**Data:** 2026-12-30

O `rustberth serve` roda como unit do **systemd** no Linux e como **serviço do Windows** no Windows, subindo com a máquina. O `rustberth agent` continua como tarefa agendada no logon.

- **Por quê:** o serviço tem reinício automático, estado visível nas ferramentas do sistema e não depende de sessão aberta. O agente não pode ser serviço, porque a Session 0 não tem desktop.
- **Situação:** o Linux já funciona assim. No Windows, o `serve` ainda é uma tarefa agendada; a troca está na [#2](https://github.com/juca-soft/rustberth/issues/2).
- **Risco:** as distros do WSL são por usuário, então o serviço precisa rodar com o usuário dedicado, não com `LocalSystem`. Se o Docker no WSL não funcionar a partir de um serviço, a tarefa agendada continua como alternativa.
- **Atualização e desinstalação:** pelo próprio pacote (`.deb` ou `.msi`), sem apagar projetos nem dados, salvo pedido explícito (`apt purge`). Detalhes na [arquitetura](ARQUITETURA.md#71-modelo-de-instalação).

## D4. Proxy reverso dentro do `serve`

**Data:** 2026-12-30

O tráfego dos projetos com domínio passa por um proxy no próprio `rustberth serve`, que escolhe a porta pelo hostname. O Cloudflare Tunnel aponta para o proxy, não para cada projeto.

- **Por quê:** trocar o destino em memória permite subir a versão nova em outra porta, esperar o healthcheck e só então virar o tráfego. Sem isso não há troca sem downtime nem URL de preview.
- **Por que não nginx, Caddy ou Traefik:** seria mais um programa para instalar, configurar e atualizar no Windows e no Linux.
- **HTTPS:** termina na Cloudflare. Certificado próprio fica fora do MVP, porque exige as portas 80 e 443 abertas.
- **Risco:** se o `serve` cair, os sites saem do ar juntos. Já é assim para os sites estáticos; passa a valer também para containers.

## D5. Docker como runtime padrão

**Data:** 2026-12-30

O caminho principal do MVP é Docker: o repositório vira uma imagem, com Dockerfile próprio ou gerado. Os outros dois drivers continuam:

- **`static`**, para sites sem servidor: não precisa de container.
- **`native`**, para bots, RPA e Office no Windows, que precisam do desktop.

No Linux é o Docker Engine; no Windows, o Docker Engine dentro do WSL2, sem Docker Desktop. A [#2](https://github.com/juca-soft/rustberth/issues/2) avalia as alternativas por edição do Windows.

## D6. Um servidor por instalação

**Data:** 2026-12-30

Cada instalação cuida só da própria máquina, com SQLite e arquivos locais. Multi-servidor, clusters, billing e marketplace ficam [fora do MVP](MVP.md#o-que-fica-fora-do-mvp).
