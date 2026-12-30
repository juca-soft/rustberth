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
- **Situação:** implementado nos dois. O `setup` do Windows pede a senha do usuário, que o gerenciador de serviços guarda, e troca a tarefa agendada antiga pelo serviço. Falta testar num Windows.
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

No Linux é o Docker Engine. No Windows, em todas as edições, é o Docker Engine dentro do WSL2:

| Opção no Windows | Por que não |
|------------------|-------------|
| Docker Desktop | Exige licença paga em empresas maiores, não é suportado no Windows Server e depende de sessão aberta |
| Containers do Windows Server | Não rodam as imagens Linux que os projetos usam |

O `docker` é só o cliente. Quem roda os containers é o engine, e é ele que o `doctor` confere.

## D6. Um servidor por instalação

**Data:** 2026-12-30

Cada instalação cuida só da própria máquina, com SQLite e arquivos locais. Multi-servidor, clusters, billing e marketplace ficam [fora do MVP](MVP.md#o-que-fica-fora-do-mvp).

## D7. GitHub App criado pelo painel, no lugar de OAuth

**Data:** 2026-12-30

Conectar o GitHub cria um App exclusivo da instalação, pelo fluxo de manifesto.

- **Por quê:** o OAuth puro dá acesso a todos os repositórios da pessoa, com token que não expira, e exige criar cada webhook à parte. Com o App, a pessoa escolhe os repositórios, os tokens duram 1 hora e o webhook já vem configurado.
- **Por que um App por instalação:** um App único do RustBerth exigiria um servidor central para guardar a chave dele.
- **Permissões:** ler código e metadados, escrever status de commit e comentar em pull requests. Nada além.
- **Consequência:** o App nasce com o endereço público daquele momento. Mudou o endereço, desconecte e conecte de novo.
- O `token` no `rustberth.toml` continua valendo como alternativa.

## D8. Regra de porta

**Data:** 2026-12-30

- **Porta fixa:** cada projeto e cada preview recebe a menor livre de `port_range` (29110 a 29199), fora do banco e sem uso no sistema. Ela não muda e só escuta em `127.0.0.1`.
- **Porta da versão:** cada versão nova de um container sobe em outra porta livre da mesma faixa. A porta fixa e os domínios passam a apontar para ela depois do healthcheck.
- **Dentro do container:** a porta é a configurada no projeto e chega ao app em `PORT`. Como cada container tem a própria rede, não há conflito entre projetos.
- **Processo e Compose:** usam direto a porta fixa. A versão antiga sai antes de a nova entrar, porque um bot não pode rodar em dobro.
- **Conflito:** a porta fica reservada desde a escolha até ir para o banco, então dois deploys ao mesmo tempo não recebem a mesma. Sem vaga na faixa, o deploy falha com a explicação.

## D9. Preview por branch

**Data:** 2026-12-30

O preview é da branch, não do pull request: o mesmo endereço vale antes, durante e depois de abrir o PR, e um PR não gera build repetido do mesmo commit.

- **Endereço:** `<projeto>-<branch>.<domínio dos previews>`. Fica um nível abaixo do domínio porque o certificado gratuito da Cloudflare só cobre isso.
- **Encerramento:** ao fechar o PR, apagar a branch ou pelo painel.
- **Fork:** pull request de fork nunca gera build, porque rodaria código de terceiros com as variáveis do projeto.
- **Processos (`native`):** os previews vêm desligados, porque o preview rodaria junto com a produção.
- **Promover:** faz um build novo do mesmo commit, já que as variáveis de produção são outras.

## D10. Compose só quando escolhido

**Data:** 2026-12-30

Um Compose no repositório costuma ser para desenvolvimento, então ele é oferecido na criação do projeto e só vale se for escolhido. O RustBerth publica apenas a porta do serviço web, em `127.0.0.1`, e ignora as portas que os outros serviços pedem. A troca de versão do Compose tem alguns segundos fora do ar.

## D11. Ajudante com root só para atualizar e remover

**Data:** 2026-12-30

O serviço roda com o usuário `rustberth`. Para trocar o próprio pacote, ele deixa um pedido em `/run/rustberth`, e uma unit do systemd inicia o `rustberth helper` como root, que faz o trabalho e termina.

- **Por que não `sudo` ou serviço como root:** o `serve` executa builds de terceiros. Com root nele, um build malicioso teria a máquina inteira.
- **O que o pedido pode dizer:** atualizar, ou remover e o que manter. Nunca um endereço, um arquivo ou uma versão.
- **Limite conhecido:** no Linux o usuário `rustberth` está no grupo `docker`, que já equivale a root. O ajudante não piora isso e continua certo para quem usa Podman ou só sites estáticos.

## D12. Atualização pelas releases do GitHub

**Data:** 2026-12-30

As versões vêm da última release do repositório, com a soma SHA-256 que o GitHub calcula para cada arquivo.

- **Por que não um repositório apt:** seria mais uma infraestrutura e uma chave para cuidar, e não serve ao Windows.
- **Confiança:** quem publica no repositório publica para os servidores. A soma protege o download, não uma conta comprometida. Assinar os pacotes com chave fora do GitHub fica para depois.
- **Instalar sozinho:** vem desligado. O assistente sugere ligar e a pessoa confirma. Desde a 0.4.0 a volta automática vale também no Windows.
- **Fork:** troque `repo` em `[update]`.

## D13. Primeiro acesso pelo navegador

**Data:** 2026-12-30

A configuração é um assistente no painel, no modelo dos controladores de rede: administrador, nome, ambiente, GitHub, domínios e atualizações. O `setup` do terminal fica só com o que precisa de root.

- **Código:** sem ele, quem alcançasse o painel antes do dono criaria o administrador.
- **Retomada:** fechar o navegador no meio não perde nada; o assistente volta até ser concluído. Servidores que já tinham projetos não passam por ele.

## D14. A remoção pergunta o que manter

**Data:** 2026-12-30

`rustberth uninstall` e o painel oferecem manter projetos, configuração, logs e ferramentas, tudo marcado por padrão. Apagar é sempre uma escolha explícita. Programas do sistema, como Docker e Git, nunca são removidos, porque outros podem depender deles.

## D15. O aplicativo é uma janela para a CLI

**Data:** 2026-12-30

O aplicativo não tem regra própria: cada botão é um comando do `rustberth`, pedido pela ponte (`rustberth bridge`). Assim, app, CLI e painel não divergem, e o que funciona no terminal com o painel fora do ar funciona na janela.

- **Por que stdin/stdout e não uma porta ou socket:** quem inicia o processo já é quem conversa com ele. Não há nada novo escutando, nem token para guardar.
- **Por que iced e não uma janela com navegador embutido:** o Windows Server pode não ter o WebView2, e no Linux a versão do WebKit muda com a distribuição. O desenho é por software, então funciona em máquina virtual e em acesso remoto sem placa de vídeo.
- **Custo aceito:** a janela é redesenhada no estilo do painel, em vez de reaproveitar o React. Por isso ela cobre a administração do servidor, e o resto continua no painel.

## D16. Instaladores oficiais no lugar do winget

**Data:** 2026-12-30

O setup baixa os instaladores do site de cada projeto, numa versão fixada com SHA-256 em cada release do RustBerth, e roda em modo silencioso.

- **Por quê:** o winget não existe em todo Windows Server, depende da Microsoft Store e às vezes pede aceite na tela. A versão também mudava de um dia para o outro.
- **Consequência:** subir a versão de uma dependência é uma mudança no RustBerth. Quem já tem versão compatível instalada continua com ela.

## D17. O setup é o aplicativo com o pacote dentro

**Data:** 2026-12-30

O `rustberth-setup-<versão>-x64.exe` é o mesmo `rustberth-app`, com o `.msi` embutido. Ele instala o pacote sem telas do Windows Installer e segue na própria janela, que depois vira a de verificar e reparar.

- **O `.msi` continua publicado:** a atualização usa ele, e serve para instalar em lote.
- **Sem assinatura de código:** o Windows SmartScreen avisa na primeira execução. Assinar exige um certificado e fica para depois.
