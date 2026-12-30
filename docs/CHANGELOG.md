# CHANGELOG — RustBerth

Registro contínuo de entregas, decisões técnicas e ajustes.

---

## 2026-12-30
- **Visão, arquitetura e MVP definidos (Issue #1)**:
  - Criado [MVP.md](MVP.md) com a visão, o que já existe, o que falta, a lista fechada de issues (#2 a #6), a ordem sugerida e o que fica fora.
  - Criado [DECISOES.md](DECISOES.md): licença MIT, forkrail como referência, instalação como serviço, proxy reverso no `serve`, Docker como runtime padrão e um servidor por instalação.
  - [ARQUITETURA.md](ARQUITETURA.md) passa para a v0.3, com tabela de componentes, diagrama do push até a produção, modelo de instalação e proxy reverso. O que ainda não existe está marcado como **Alvo do MVP**.
  - Corrigidos na arquitetura pontos que não batiam com o código: `deploy --path` não existe, o container antigo sai antes de o novo subir, build substituído ainda não é cancelado e o log só rotaciona quando o processo reinicia.
  - README com visão, roadmap e licença. Removida a menção ao workflow `release.yml`, que não está no repositório.
  - Adicionados `CONTRIBUTING.md` e `LICENSE`.
