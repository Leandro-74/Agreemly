<h1 align="center">Agreemly</h1>

<p align="center">
  Ferramenta local para criar a árvore de pastas do convênio, digitalizar, catalogar e arquivar documentos de convênios públicos brasileiros.
</p>

<p align="center">
  <img src="assets/logo.png" alt="Logo do Agreemly" width="160">
</p>

<p align="center">
  <a href="README.md">English</a> | <a href="README.pt-BR.md">Português</a>
</p>

> ⚠️ Em desenvolvimento. Não use a saída para prestação de contas oficial sem revisão humana.

> **Reescrita em Rust:** o Agreemly é implementado em Rust (biblioteca core, CLI e interface de terminal) usando diretamente as crates de escaneamento do StepBrother, criando a árvore padrão de pastas do convênio em `Documentos/Convênios` e arquivando documentos por tipo com os dados confirmados pelo usuário. A interface ratatui (`agreemly tui`) executa o fluxo de entrada de forma interativa, com uma etapa de revisão em que o usuário confirma ou edita os valores propostos antes de salvar. O antigo aplicativo Python foi substituído por esta reescrita quando a branch beta foi mergeada na `main` (veja a [issue #1](https://github.com/Leandro-74/Agreemly/issues/1) e `docs/STATUS.md`).

## Sobre

O Agreemly organiza documentos de convênios públicos brasileiros na máquina local. A entrada cobre um documento por vez (além de blocos de pagamento via `block ingest`): você cria um convênio (a árvore padrão de pastas é criada para você), escolhe um tipo de documento, escaneia o documento no alimentador ADF ou no vidro, confirma ou edita os valores propostos, e o software arquiva o PDF na árvore do convênio e o cataloga em um banco SQLite local com a proveniência completa dos campos.

A ferramenta foi pensada para o fluxo de contabilidade municipal brasileiro, incluindo transferências especiais, emendas impositivas, convênios simplificados e transferências fundo a fundo. Tudo roda na máquina local. Nenhum documento é enviado para um servidor; o escaneamento fala apenas com o scanner na rede local (eSCL/AirScan).

## Funcionalidades

- Criar um convênio e sua árvore padrão de pastas (11 subpastas por tipo) em `Documentos/Convênios` por padrão; a raiz é configurável.
- Digitalizar um único documento por tipo, pelo ADF (simplex ou duplex) ou pelo vidro, por meio das crates eSCL do StepBrother usadas como biblioteca.
- Confirmar ou editar os valores propostos antes de salvar na interface de terminal; na CLI, as flags são os valores já confirmados pelo operador e são arquivados imediatamente. Os valores do usuário sempre vencem as propostas do OCR.
- Arquivar seguindo o padrão do usuário: subpasta do tipo (ou a raiz do convênio) e nomes de arquivo `{identificador} - {rótulo do documento}.pdf`, sem colisões.
- Catalogar tudo em SQLite (WAL, chaves estrangeiras, consultas parametrizadas) com origem/confiança dos campos e trilha de auditoria.
- Enviar tipos beta e documentos com campos obrigatórios ausentes ou inválidos para revisão (`revisar`) em vez de aprová-los silenciosamente.
- Funcionar 100% offline em tempo de execução. Descartar um scan apaga a cópia em cache.

## Requisitos

- Toolchain Rust estável (edition 2024) para compilar
- Windows 10/11 ou Linux
- Um scanner de rede eSCL/AirScan na rede local (somente ao digitalizar)
- 4 GB de RAM ou mais
- Sem conexão com a internet em tempo de execução

## Instalação

```bash
git clone https://github.com/Leandro-74/Agreemly.git
cd Agreemly
cargo build --release
cargo run -p agreemly-cli -- doctor
```

A compilação gera os binários `agreemly` e `agreemly-tui` em `target/release/`. Copie-os para uma pasta local e execute diretamente; não é preciso permissão de administrador. Ainda não há instalador.

## Uso

```bash
cargo run -p agreemly-cli -- tui
# ou, após compilar:
./target/release/agreemly tui
```

A interface de terminal abre na lista de convênios. A pasta de trabalho (banco, cache de scans, logs) fica por padrão em `Documentos/Agreemly` e pode ser alterada com `--workspace` ou `AGREEMLY_WORKSPACE`. As pastas de convênios ficam por padrão em `Documentos/Convênios` (`--convenios-dir` ou `AGREEMLY_CONVENIOS_DIR`).

### Primeiro uso

1. Configure o scanner: defina `[scanner] device_url` no `config.toml` da pasta de trabalho, a variável `AGREEMLY_SCANNER_URL` ou a flag `--device`. O `agreemly doctor` descobre scanners pela rede (mDNS).
2. Cadastre um convênio (tecla `n` na interface ou `agreemly convenio add NUMERO`). A árvore de pastas é criada com as subpastas padrão.
3. Adicione um documento: escolha tipo, origem e campos, e escaneie.
4. Na etapa de revisão da interface de terminal, confirme ou corrija os valores propostos antes de salvar (os comandos da CLI arquivam imediatamente; veja abaixo).

### Equivalente pela CLI

```bash
cargo run -p agreemly-cli -- scan add \
  --convenio 0001/2099 --type nota_empenho --source adf \
  --numero 0002-1-2099 --field data=05/01/2099 --field valor=1.000,00
```

Um PDF digital existente pode ser incorporado sem escanear; as propostas de campos vêm então da camada de texto do PDF, e `--numero`/`--field` continuam prevalecendo sobre elas:

```bash
cargo run -p agreemly-cli -- scan add \
  --convenio 0001/2099 --type nfe --pdf ./documento.pdf
```

Páginas digitalizadas podem ser reconhecidas por OCR quando o Agreemly é compilado com a feature `ocr` (`cargo build -p agreemly-cli --features ocr`) e `[ocr] model_dir` no `config.toml` da pasta de trabalho aponta para os arquivos locais do modelo PP-OCRv6 (`pp-ocrv6_small_det.onnx`, `pp-ocrv6_small_rec.onnx`, `ppocrv6_dict.txt`). Os modelos nunca são baixados em tempo de execução. Quando nenhum `[ocr] model_dir` está configurado, as digitalizações dependem da entrada do usuário, como antes; uma configuração de OCR que não pode ser usada (build sem a feature `ocr`, ou arquivos de modelo ausentes/ilegíveis) é um erro, nunca um fallback silencioso. O `agreemly doctor` informa o estado do OCR.

### Comandos

- `agreemly doctor`: verifica caminhos, banco e configuração do scanner, e descobre scanners.
- `agreemly tui`: abre a interface de terminal interativa.
- `agreemly types`: lista o catálogo de tipos de documento.
- `agreemly convenio add NUMERO`: cadastra um convênio e cria sua árvore de pastas.
- `agreemly convenio list`: lista convênios.
- `agreemly scan add ...`: escaneia (ou incorpora com `--pdf`) e arquiva um único documento pela linha de comando.
- `agreemly block ingest --pdf ... --convenio ...`: incorpora um PDF de bloco de pagamento — as páginas são classificadas/segmentadas, os campos propostos, os vínculos calculados, e cada segmento é dividido e arquivado. `agreemly block list` mostra os blocos armazenados.

## Estrutura do projeto

```text
agreemly/
├── crates/
│   ├── agreemly-core/   # catálogo, banco, arquivamento, entrada por scan
│   ├── agreemly-cli/    # linha de comando (clap)
│   └── agreemly-tui/    # interface de terminal (ratatui)
├── docs/                # arquitetura, tipos, privacidade, avaliação, status
├── scripts/             # verificação de privacidade
├── README.md
└── README.pt-BR.md
```

## Como funciona

1. O cadastro de um convênio cria sua árvore de pastas sob a raiz de convênios.
2. As capacidades do scanner são lidas e os ajustes pedidos (origem, DPI, cor, papel, formato) são validados contra elas.
3. As páginas são transmitidas do scanner (no ADF, até o alimentador esvaziar; no vidro, uma página) e montadas em PDF embutindo as páginas JPEG sem recodificação.
4. O PDF-fonte (digitalizado, ou copiado do arquivo `--pdf`; o original nunca é modificado) fica no cache de scans da pasta de trabalho. As propostas de campos vêm do texto reconhecido — a camada de texto do PDF quando presente, ou PP-OCR nas páginas digitalizadas quando a feature `ocr` e `[ocr] model_dir` estão habilitados — e são mescladas sob os valores do usuário.
5. Na etapa de revisão da interface de terminal, o usuário confirma ou edita os campos; nada é arquivado antes da confirmação nela. Os comandos da CLI (`scan add`, `block ingest`) arquivam imediatamente com os valores do operador/propostos.
6. A validação (campos obrigatórios, dígitos verificadores do CNPJ e da chave de acesso da NFe) decide entre `aprovado` e `revisar`; tipos beta sempre vão para revisão.
7. O PDF arquivado é gravado atomicamente (arquivo temporário + rename) na subpasta do tipo ou na raiz do convênio, com o nome no padrão do usuário, e o documento, os campos e a auditoria são gravados no SQLite.

### Limitações conhecidas

- A incorporação de blocos é CLI-first (`block ingest`), ainda sem fila interativa de revisão; o arquivamento aplica as propostas diretamente. Páginas de PDF apenas-imagem só são reconhecidas por OCR a partir das imagens embutidas e apenas com a feature `ocr` configurada.
- O OCR de páginas digitalizadas exige a feature opcional `ocr` na compilação e os arquivos locais do modelo (veja acima). Sem nenhum `[ocr] model_dir` configurado, as digitalizações dependem da entrada do usuário; uma configuração de OCR inutilizável gera erro em vez de fallback silencioso. PDFs digitais propõem campos a partir da camada de texto (`scan add --pdf`).
- O escaneamento exige um scanner eSCL/AirScan na mesma rede local (ou uma URL de dispositivo configurada). TWAIN/WIA/SANE não são suportados.
- Ainda não há instalador ou pacote portátil; compile os binários com o Cargo.

## Privacidade

Este projeto é público. Documentos reais, dados pessoais, CNPJ, valores, nomes e capturas de tela nunca devem ser commitados. As amostras ficam fora do repositório. Os testes usam dados sintéticos gerados em tempo de execução.

A aplicação não envia documentos pela rede; o único destino é o scanner na rede local. Os modelos de OCR são arquivos locais fornecidos pelo operador; nunca são baixados em tempo de execução nem commitados.

## Documentação

- [Arquitetura](docs/architecture.md)
- [Tipos de documento](docs/document-types.md)
- [Privacidade](docs/privacy.md)
- [Avaliação](docs/evaluation.md)
- [Status](docs/STATUS.md)

## Solução de problemas

- **Scanner não configurado ou não encontrado**: rode `agreemly doctor` para descobrir scanners na rede, ou defina a URL do dispositivo no `config.toml` da pasta de trabalho (`[scanner]`), em `AGREEMLY_SCANNER_URL` ou com `--device`.
- **O terminal mostra caracteres quebrados**: use o Windows Terminal ou um terminal UTF-8.
- **Pasta de trabalho em unidade de rede**: mova para um disco local. O SQLite não é confiável em compartilhamentos de rede.

## Contribuição

Encontrou um problema ou tem uma ideia? Abra uma [issue](https://github.com/Leandro-74/Agreemly/issues) ou envie um pull request. Nunca anexe documentos reais a uma issue.

## Licença

Este projeto usa a licença MIT. Veja o arquivo [LICENSE](LICENSE) para os detalhes.
