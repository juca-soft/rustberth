# CHANGELOG — RustBerth

Registro contínuo de entregas, decisões técnicas e ajustes. As seções com número de versão viram as notas da release.

---

## [0.4.1] - 2026-12-30

Corrige a 0.4.0 no Windows, onde o RustBerth não iniciava, e um caso raro no backup.

### Correções
- **Windows:** o serviço, a CLI e o setup fechavam ao abrir quando o PATH do sistema tinha `%SystemRoot%`, o que é o normal. Projetos, banco e configuração não eram afetados.
- **Windows:** com o console em UTF-8, o setup não conseguia criar o serviço e dizia que a senha estava errada.
- **Backup:** restaurar um backup no mesmo segundo em que ele foi criado o substituía pela cópia de segurança.

### Atualizando da 0.4.0 no Windows
- Como a 0.4.0 não abre, a atualização pelo painel também não. Baixe e execute o `rustberth-setup-0.4.1-x64.exe` ou o `.msi`: o serviço volta com os dados que já estavam lá.
- Da 0.3.1, atualize normalmente pelo painel ou com `rustberth update`.

### Projeto
- O CI atualiza uma instalação da 0.3.1 com o serviço no ar, usa a CLI, abre o aplicativo e remove, num Windows Server.

---

## [0.4.0] - 2026-12-30

Setup em janela própria, aplicativo para a área de trabalho e linha de comando completa.

### Novidades
- **Setup de janela no Windows e no Linux:** verifica o sistema, mostra o que está instalado, o esperado e o que falta, e instala com progresso por etapa. Um item que falha não para os outros e pode ser tentado de novo sozinho. Aberto depois, vira a tela de verificar e reparar.
- **Sem winget, sem Store e sem conta Microsoft:** Git, Python, WSL2, Ubuntu e cloudflared vêm dos sites oficiais, em versões fixas e com a soma SHA-256 conferida. Cada download fica registrado.
- **Aplicativo RustBerth:** janela e ícone na bandeja com o estado do servidor, projetos, logs, configuração, dependências, backup e atualização. Avisa quando um deploy termina ou falha, há versão nova ou o serviço para, e abre o painel já conectado.
- **CLI completa:** `status`, `config`, `service`, `projects`, `promote`, `rollback`, `logs` e `backup`, com `--json`, códigos de saída, exemplos na ajuda e complemento para bash, zsh e PowerShell. Funciona com o painel fora do ar.
- **Backup:** cópia diária de configuração, chave e banco, com as 7 últimas guardadas. Restaure com `rustberth backup restore`.
- **Volta automática também no Windows:** se a versão nova não responder, a anterior é devolvida com o banco copiado.
- **Remoção em janela**, escolhendo o que manter.
- Logos oficiais dos frameworks no painel.

### Atualizando da 0.3.1
- Projetos, domínios, usuários e configuração continuam como estão. Atualize pelo painel ou com `rustberth update`.
- No Windows, baixe o `rustberth-setup-0.4.0-x64.exe` para instalar em máquinas novas. O `.msi` continua disponível.
- O backup diário vem ligado e usa espaço na pasta de dados. Desligue em **Configurações › Geral** ou com `rustberth config set auto_backup não`.
- Nesta primeira atualização no Windows quem troca a versão ainda é a 0.3.1, que não volta sozinha. A volta automática vale a partir da próxima.
- Scripts que leem a saída da CLI: `--json` agora sai em uma linha, e `status` e `doctor` saem com 3 quando falta algo essencial.

### Projeto
- Novo pacote `desktop/` e decisões D15 a D17 em `docs/DECISOES.md`.
- As issues #1 a #6 foram conferidas com o código; o que falta validar está em `docs/MVP.md`.

---

## [0.3.1] - 2026-12-30

Primeira versão publicada. A 0.3.0 não chegou a sair, porque o instalador do Windows não montava.

### Novidades
- **Assistente do primeiro acesso:** depois de instalar, o navegador guia a criação do administrador, o nome do servidor, as ferramentas, o GitHub, a Cloudflare e as atualizações. `rustberth link` mostra o link com o código.
- **Atualização pelo painel:** avisa quando há versão nova, mostra o que muda e instala na hora ou sozinho no horário escolhido. Copia o banco antes e, no Linux, volta para a versão anterior se a nova não responder. Também em `rustberth update`.
- **Remoção:** pelo painel ou com `rustberth uninstall`, escolhendo manter projetos, configuração, logs e ferramentas.
- **Painel redesenhado:** visão geral com CPU, memória e disco, busca com Ctrl+K, menu recolhível e telas novas de configuração.
- **Cloudflare pelo painel:** cole o token e escolha o túnel, sem editar o `rustberth.toml`.
- **Instalação em um comando** no Debian e no Ubuntu, com conferência da soma.

### Muda na atualização
- O painel deixa de aceitar o token no login e em `?token=`. Quem vem da 0.2.0 cria o administrador com o código de `sudo rustberth link`. O cabeçalho `Bearer` continua valendo.
- O `setup` do terminal não cria mais o administrador: isso agora é no assistente.

### Projeto
- Workflows de CI e de publicação de versões por tag.
- README com prints e decisões D11 a D14 em `docs/DECISOES.md`.

---

## 2026-12-30
- **MVP implementado (Issues #2 a #6)**:
  - **Instalador (#2):** Node.js, pnpm, Go e Rust em versões fixas, com soma conferida e atualização pelo painel. `setup` que segue em frente quando um passo falha e lista as pendências, `doctor` com a correção de cada item, serviço do Windows no lugar da tarefa agendada e comando `rustberth user`.
  - **GitHub (#3):** conexão pelo painel com um GitHub App próprio da instalação, credenciais cifradas, lista de repositórios com os já importados e desconexão que mantém os projetos.
  - **Deploy (#4):** preview por branch com URL própria, status no commit, comentário único no pull request, cancelamento do build substituído, entrega repetida ignorada, refazer e promover para produção.
  - **Build (#5):** imagem gerada para Node.js, Python, Go e Rust, Compose, limites de CPU e memória, proxy reverso com troca sem downtime, variáveis por ambiente, busca e retenção de logs.
  - **Painel (#6):** login com usuário e senha, uso de recursos, previews, domínios, ferramentas, configurações e confirmação que explica o efeito das ações destrutivas. Funciona no celular.
  - **Muda na atualização:** o painel deixa de aceitar o token no login e em `?token=`. No primeiro acesso, o `admin_token` cria o administrador; o cabeçalho `Bearer` continua valendo. Domínios já publicados continuam funcionando pela porta fixa do projeto; os novos passam pelo proxy na porta 29102.
  - Decisões novas em [DECISOES.md](DECISOES.md): GitHub App, regra de porta, preview por branch e Compose.
- **Visão, arquitetura e MVP definidos (Issue #1)**:
  - Criado [MVP.md](MVP.md) com a visão, o que já existe, o que falta, a lista fechada de issues (#2 a #6), a ordem sugerida e o que fica fora.
  - Criado [DECISOES.md](DECISOES.md): licença MIT, forkrail como referência, instalação como serviço, proxy reverso no `serve`, Docker como runtime padrão e um servidor por instalação.
  - [ARQUITETURA.md](ARQUITETURA.md) passa para a v0.3, com tabela de componentes, diagrama do push até a produção, modelo de instalação e proxy reverso. O que ainda não existe está marcado como **Alvo do MVP**.
  - Corrigidos na arquitetura pontos que não batiam com o código: `deploy --path` não existe, o container antigo sai antes de o novo subir, build substituído ainda não é cancelado e o log só rotaciona quando o processo reinicia.
  - README com visão, roadmap e licença. Removida a menção ao workflow `release.yml`, que não está no repositório.
  - Adicionados `CONTRIBUTING.md` e `LICENSE`.
