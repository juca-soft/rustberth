# CHANGELOG — RustBerth

Registro contínuo de entregas, decisões técnicas e ajustes.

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
