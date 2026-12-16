# Document types

The catalog is defined in `crates/agreemly-core/src/catalog.rs`. Every type has a stable English id, Portuguese labels (display and file name), the standard convenio subfolder it is filed under (or the convenio root), required fields and an identifier field.

| Id | Label | Output folder | Required fields | Status |
| --- | --- | --- | --- | --- |
| `nota_liquidacao` | Nota de Liquidação | `nota-de-liquidacao` | numero, data, empenho, valor_liquido | stable |
| `nota_empenho` | Nota de Empenho | `nota-de-empenho` | numero, data, valor | stable |
| `nota_anulacao_empenho` | Nota de Anulação de Empenho | `nota-de-anulacao-de-empenho` | numero, data, empenho | stable |
| `nfe` | NFe | `nfe` | chave_acesso, numero, data_emissao, valor_total | stable |
| `nfse` | NFSe | `nfse` | numero, data_emissao, valor_total | stable |
| `cartao_cnpj` | Cartão CNPJ | `cartao-cnpj` | cnpj | stable |
| `ordem_compra_servico` | Ordem de Compra/Serviço | `ordem-de-compra-servico` | numero, data | stable |
| `solicitacao_compra_servico` | Solicitação de Compra/Serviço | `solicitacao-de-compra-servico` | none | stable |
| `nota_despesa_extra` | Nota de Despesa Extra Orçamentária | `nota-de-despesa-extra-orcamentaria` | numero, data, valor | stable |
| `guia_iss` | Guia de ISS | `guia-iss` | valor | beta |
| `guia_irrf` | Guia de IRRF | `guia-irrf` | valor | beta |
| `guia_inss` | Guia de INSS | `guia-inss` | valor | beta |
| `relatorio_medicao` | Relatório de Medição | `relatorio-de-medicao` | contrato | stable |
| `boletim_medicao` | Boletim de Medição | `boletim-de-medicao` | contrato, valor | stable |
| `comprovante_pagamento` | Comprovante de Pagamento | `comprovante-de-pagamento` | data, valor | stable |
| `contrato` | Contrato | `contrato` | numero, data | stable |
| `aditivo` | Aditivo/Reajuste | `aditivo` | numero, data | beta |
| `licitacao` | Licitação | `licitacao` | none | stable |
| `art_crt` | ART/CRT | `art-crt` | none | beta |
| `plano_trabalho` | Plano de Trabalho | `plano-de-trabalho` | none | beta |
| `fotos` | Fotos | `fotos` | none | stable |
| `outro` | Outro/Indefinido | `outro` | none | stable |

## Beta types

Beta types are cataloged, but always sent to review. They become stable after calibration on real sample blocks outside the repository.

## Adding a type

1. Add a `DocumentType` entry in `catalog.rs` with a stable id, Portuguese labels, standard subfolder (or convenio root), required fields and identifier field.
2. Check the fields flow through `intake.rs` (the operator form is catalog-driven; OCR extraction joins later behind the `OcrEngine` trait).
3. Add validation in `intake.rs` and identifier handling when the document carries values or identifiers.
4. Add synthetic tests in the core/TUI suites. Do not use a real document.
5. Update this table and the READMEs if the public behavior changes.
6. Mark the type `beta` until it has been calibrated on real sample blocks outside the repository.

Links never block cataloging. Missing or ambiguous links are flagged for review.

## Rust beta filing layout

On the `beta` branch, the Rust core files scanned documents into the
operator's physical convenio layout. Creating a convenio creates these
standard subfolders inside its folder (`Documents/Convênios` by default):

- Boletins de Medição
- Comprovantes de Transferência
- Empenhos
- Fotos
- Guias de INSS
- Guias de IRRF
- Guias de ISS
- NFe - NFSe
- Notas de Despesa Extra Orçamentária
- Notas de Liquidação
- Ordens de Compra

Types without a standard subfolder are filed at the convenio root. File
names follow `{identifier} - {document label}.pdf` (payment receipts
additionally include an optional description field). Operator-confirmed
fields override OCR proposals; beta types and documents with missing or
invalid required fields are filed but flagged for review. The terminal
interface (`agreemly tui`) exposes the same flow interactively, with a
review step in which the operator confirms or edits the proposed fields
before saving.
