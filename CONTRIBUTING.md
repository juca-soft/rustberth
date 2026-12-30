# Contribuindo — Conventional Commits

Este repositório usa o padrão [Conventional Commits](https://www.conventionalcommits.org/) para as mensagens de commit. O objetivo é deixar o histórico legível, facilitar a revisão e permitir gerar o CHANGELOG a partir dos commits.

## Fluxo de trabalho

1. Toda mudança parte de uma issue. Para algo maior que uma correção, combine a abordagem nela antes de escrever código.
2. Crie a branch a partir da `main`: `<tipo>/issue-<número>-<resumo>`, por exemplo `feat/issue-3-conectar-github`.
3. Atualize a documentação afetada em `docs/` e registre a entrega em [docs/CHANGELOG.md](docs/CHANGELOG.md).
4. Rode as verificações abaixo.
5. Abra o PR com título no formato do commit e as seções **Resumo**, **O que muda** e **Validação**, terminando com `Closes #<número>`.

O escopo do MVP está em [docs/MVP.md](docs/MVP.md) e as decisões do projeto em [docs/DECISOES.md](docs/DECISOES.md).

## Verificações

```bash
cd frontend && npm ci && npm run build && cd ..
cargo test --workspace
```

## Formato

```
<tipo>(<escopo>): <descrição>
```

- `<tipo>`: obrigatório, em minúsculas.
- `<escopo>`: opcional, indica a parte do sistema afetada.
- `<descrição>`: obrigatória, curta, no imperativo e sem ponto final.

## Tipos

| Tipo | Quando usar |
| --- | --- |
| `feat` | Nova funcionalidade |
| `fix` | Correção de bug |
| `docs` | Mudança só na documentação |
| `style` | Formatação, sem mudança de comportamento |
| `refactor` | Refatoração, sem nova funcionalidade nem correção |
| `perf` | Melhoria de desempenho |
| `test` | Adição ou correção de testes |
| `build` | Mudança no build ou nas dependências |
| `ci` | Mudança na configuração de CI |
| `chore` | Manutenção, sem mudança no código de produção |
| `revert` | Reversão de um commit anterior |

## Escopos usados neste projeto

Use o escopo conforme a parte afetada, seguindo a estrutura do repositório:

- `api`: rotas REST, SSE e webhook (`backend/src/api/`)
- `deploy`: fila, pipeline, preview e rollback (`deploy.rs`, `source.rs`)
- `build`: detecção de stack e imagens Docker (`frameworks.rs`, `inspect.rs`)
- `drivers`: `static`, `container` e `native` (`backend/src/drivers/`)
- `agente`: agente desktop do Windows (`agent.rs`)
- `github`: conexão e importação de repositórios
- `proxy`: proxy reverso, domínios e Cloudflare
- `db`: SQLite e migrações (`backend/migrations/`)
- `cli`: comandos do binário
- `instalador`: `setup`, `doctor`, `packaging/` e `scripts/`
- `painel`: interface em React (`frontend/`)

Se a mudança for geral, omita o escopo: `docs: atualizar README`.

## Regras

- Escreva a descrição no imperativo: `adicionar`, `corrigir`, `migrar` — e não `adicionado`, `corrige` ou `migração`.
- Comece com letra minúscula e não termine com ponto final.
- Prefira até 72 caracteres na primeira linha.
- Faça um commit por mudança lógica; não misture refatoração com nova funcionalidade no mesmo commit.
- Se precisar de contexto, adicione um corpo após uma linha em branco, explicando o porquê da mudança.
- A autoria é de quem faz o commit. Não inclua assinatura, crédito ou menção a ferramentas usadas para escrever a mudança, em commits, PRs, issues, comentários, código ou documentação.
- Migração já publicada não se edita: crie uma nova em `backend/migrations/`.

## Mudanças que quebram compatibilidade

Indique com `!` após o tipo/escopo, ou com o rodapé `BREAKING CHANGE:`:

```
feat(api)!: trocar o formato da resposta de deploys

BREAKING CHANGE: o campo `status` passa a se chamar `state`.
```

## Referência a issues

Quando um commit resolve uma issue, adicione o rodapé:

```
Closes #1
```

## Código de terceiros

Ao copiar ou adaptar código de outro projeto, diga isso no PR e siga as regras da [decisão D2](docs/DECISOES.md#d2-forkrail-como-referência-de-produto). Contribuições entram sob a licença [MIT](LICENSE) do projeto.

## Exemplos

```
feat(github): conectar conta pelo painel
feat(deploy): publicar preview por pull request
fix(drivers): corrigir parada do container antigo
feat(instalador): registrar o servidor como serviço do Windows
docs: atualizar README com o roadmap
test(api): cobrir webhook com entrega repetida
chore: atualizar dependências do projeto
```
