<h1 align="center">Agreemly</h1>

<p align="center">
  Ferramenta desktop local para separar, classificar, extrair e catalogar documentos de convênios públicos brasileiros.
</p>

<p align="center">
  <a href="README.md">English</a> | <a href="README.pt-BR.md">Português</a>
</p>

> ⚠️ Em desenvolvimento. Não use a saída para prestação de contas oficial sem revisão humana.

> **Reescrita em Rust em andamento:** a branch `beta` contém uma reimplementação em Rust (biblioteca core + CLI) que usa diretamente as crates de escaneamento do StepBrother, cria a árvore padrão de pastas do convênio em `Documentos/Convênios` e arquiva documentos escaneados por tipo com os dados confirmados pelo usuário. A interface ratatui (`agreemly tui`) executa o mesmo fluxo de entrada de forma interativa, com uma etapa de revisão em que o usuário confirma ou edita os valores propostos antes de salvar. O aplicativo Python na `main` continua sendo a referência até a beta ser validada. Veja a [issue #1](https://github.com/Leandro-74/Agreemly/issues/1) e `docs/STATUS.md`.

## Sobre

O Agreemly recebe um PDF digitalizado único que representa um bloco de pagamento de um convênio público. Ele separa o bloco em documentos individuais, classifica cada documento, extrai os campos principais e registra os vínculos entre os documentos em um banco SQLite local. O resultado é uma árvore de pastas organizada e um catálogo pesquisável.

A ferramenta foi pensada para o fluxo de contabilidade municipal brasileiro, incluindo transferências especiais, emendas impositivas, convênios simplificados e transferências fundo a fundo. Tudo roda na máquina local. Nenhum documento é enviado para um servidor.

## Funcionalidades

- Manter o PDF original intacto e trabalhar com uma cópia local.
- Separar um bloco digitalizado em PDFs individuais sem recodificar as páginas.
- Classificar páginas e agrupá-las em documentos, incluindo páginas de continuação.
- Extrair valores, datas, números de documento, CNPJ e identificadores de processo.
- Detectar vínculos entre notas de liquidação, empenhos, notas fiscais, relatórios de medição, notas de retenção e comprovantes.
- Guardar o catálogo em SQLite com busca textual.
- Revisar resultados de baixa confiança em uma interface de terminal.
- Exportar uma árvore de pastas organizada para arquivamento e lançamento manual no portal da transparência.
- Reaproveitar o OCR por meio de um cache local por página.

## Requisitos

- Python 3.12
- Windows 10/11 ou Linux
- 4 GB de RAM ou mais
- Sem conexão com a internet em tempo de execução

## Instalação

```bash
git clone https://github.com/OWNER/agreemly.git
cd agreemly
uv sync --all-extras
uv run agreemly doctor
```

### Versão portátil para Windows

Execute a compilação no Windows:

```powershell
./scripts/build_windows.ps1
```

O resultado é `dist/agreemly-windows.zip`. Extraia em uma pasta local e execute `agreemly.exe`. Não é preciso permissão de administrador. Os modelos de OCR estão incluídos e a aplicação funciona offline.

## Uso

```bash
uv run agreemly
```

A interface de terminal abre. No primeiro uso, escolha uma pasta de trabalho. A pasta guarda o banco, os PDFs originais, os arquivos de revisão e as exportações.

### Primeiro uso

1. Crie ou escolha uma pasta de trabalho.
2. Cadastre um convênio.
3. Adicione o PDF do bloco de pagamento.
4. Aguarde o OCR e a classificação.
5. Revise os documentos e vínculos propostos.
6. Exporte os documentos aprovados.

### Opções

- `agreemly doctor`: verifica o ambiente, o banco e os modelos de OCR.
- `agreemly init CAMINHO`: cria uma pasta de trabalho em `CAMINHO`.
- `agreemly ingest ARQUIVO`: processa um bloco sem abrir a TUI.
- `agreemly list`: lista blocos e documentos.
- `agreemly export BLOCO`: exporta um bloco aprovado.
- `agreemly convenio add NUMERO`: cadastra um convênio.
- `agreemly convenio list`: lista convênios.

## Estrutura do projeto

```text
agreemly/
├── src/agreemly/      # código da aplicação
├── tests/             # testes sintéticos, sem documentos reais
├── docs/              # arquitetura, tipos, privacidade e avaliação
├── profiles/          # perfis de layout sem dados reais
├── scripts/           # manutenção e empacotamento
├── README.md
└── README.pt-BR.md
```

## Como funciona

1. O PDF é identificado por hash e copiado para a pasta de trabalho.
2. Cada página é verificada para camada de texto. Páginas digitalizadas passam por OCR local.
3. O texto e as características de layout alimentam o classificador de documentos.
4. Páginas sequenciais são agrupadas em documentos, incluindo páginas de continuação.
5. Campos e identificadores são extraídos e validados.
6. Um motor de vínculos compara identificadores, valores, datas e CNPJ.
7. Resultados de baixa confiança vão para revisão.
8. Documentos aprovados são exportados como PDFs individuais.

## Privacidade

Este projeto é público. Documentos reais, dados pessoais, CNPJ, valores, nomes e capturas de tela nunca devem ser commitados. As amostras ficam fora do repositório. Os testes usam dados sintéticos gerados em tempo de execução.

A aplicação não envia dados pela rede. Os modelos de OCR são arquivos locais incluídos na distribuição.

## Documentação

- [Arquitetura](docs/architecture.md)
- [Tipos de documento](docs/document-types.md)
- [Privacidade](docs/privacy.md)
- [Avaliação](docs/evaluation.md)

## Solução de problemas

- **Modelo de OCR não encontrado**: rode `agreemly doctor` e siga as instruções de instalação dos modelos.
- **O terminal mostra caracteres quebrados**: use o Windows Terminal ou um terminal UTF-8.
- **O PDF tem senha**: remova a senha em uma cópia local antes de importar.
- **Pasta de trabalho em unidade de rede**: mova para um disco local. O SQLite não é confiável em compartilhamentos de rede.

## Contribuição

Encontrou um problema ou tem uma ideia? Abra uma [issue](https://github.com/OWNER/agreemly/issues) ou envie um pull request. Nunca anexe documentos reais a uma issue.

## Licença

Este projeto usa a licença MIT. Veja o arquivo [LICENSE](LICENSE) para os detalhes.
