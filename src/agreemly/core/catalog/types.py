"""Document type catalog. Patterns are generic and contain no real data."""

from __future__ import annotations

from dataclasses import dataclass


@dataclass(frozen=True)
class DocumentType:
    id: str
    label_pt: str
    folder_pt: str
    title_patterns: tuple[str, ...]
    body_patterns: tuple[str, ...] = ()
    required_fields: tuple[str, ...] = ()
    identifier_schemes: tuple[str, ...] = ()
    continuation_patterns: tuple[str, ...] = ()
    priority: int = 0
    beta: bool = False
    notes: str = ""


@dataclass(frozen=True)
class Modality:
    id: str
    label_pt: str


MODALITIES: tuple[Modality, ...] = (
    Modality("transferencia_especial", "Transferência Especial"),
    Modality("emenda_impositiva", "Emenda Impositiva"),
    Modality("convenio_simplificado", "Convênio Simplificado"),
    Modality("fundo_a_fundo", "Transferência Fundo a Fundo"),
    Modality("outro", "Outra modalidade"),
)


DOCUMENT_TYPES: tuple[DocumentType, ...] = (
    DocumentType(
        id="nota_liquidacao",
        label_pt="Nota de Liquidação",
        folder_pt="nota-de-liquidacao",
        title_patterns=(r"nota de liquidacao", r"liquidacao de despesa"),
        body_patterns=(r"valor liquidado", r"dados do empenho", r"documentos fiscais"),
        required_fields=("numero", "data", "empenho", "valor_liquido"),
        identifier_schemes=("liquidacao", "empenho", "processo", "contrato", "cnpj"),
        continuation_patterns=(r"valor liquidado", r"dados do empenho"),
        priority=20,
    ),
    DocumentType(
        id="nota_empenho",
        label_pt="Nota de Empenho",
        folder_pt="nota-de-empenho",
        title_patterns=(r"nota de empenho",),
        body_patterns=(r"valor do empenho", r"credor", r"dotacao"),
        required_fields=("numero", "data", "valor"),
        identifier_schemes=("empenho", "processo", "cnpj"),
        continuation_patterns=(r"valor do empenho",),
        priority=18,
    ),
    DocumentType(
        id="nota_anulacao_empenho",
        label_pt="Nota de Anulação de Empenho",
        folder_pt="nota-de-anulacao-de-empenho",
        title_patterns=(r"nota de anulacao de empenho", r"anulacao de empenho"),
        body_patterns=(r"numero do empenho", r"data do empenho", r"data estorno"),
        required_fields=("numero", "data", "empenho"),
        identifier_schemes=("empenho", "anulacao"),
        priority=17,
    ),
    DocumentType(
        id="nfe",
        label_pt="NFe",
        folder_pt="nfe",
        title_patterns=(
            r"documento auxiliar da nota fiscal eletronica",
            r"danfe",
        ),
        body_patterns=(r"valor total da nota fiscal", r"emitente", r"destinatario", r"chave de acesso"),
        required_fields=("chave_acesso", "numero", "data_emissao", "valor_total"),
        identifier_schemes=("nfe", "cnpj"),
        priority=16,
    ),
    DocumentType(
        id="nfse",
        label_pt="NFSe",
        folder_pt="nfse",
        title_patterns=(
            r"nota fiscal de servico eletronica",
            r"nota fiscal de servico",
            r"nfs-?e",
            r"danfse",
        ),
        body_patterns=(r"prestador de servicos", r"tomador de servicos", r"valor total"),
        required_fields=("numero", "data_emissao", "valor_total"),
        identifier_schemes=("nfse", "cnpj"),
        priority=16,
    ),
    DocumentType(
        id="cartao_cnpj",
        label_pt="Cartão CNPJ",
        folder_pt="cartao-cnpj",
        title_patterns=(
            r"comprovante de inscricao e de situacao cadastral",
            r"cadastro nacional da pessoa juridica",
        ),
        body_patterns=(r"numero de inscricao", r"situacao cadastral", r"nome empresarial"),
        required_fields=("cnpj",),
        identifier_schemes=("cnpj",),
        priority=19,
    ),
    DocumentType(
        id="ordem_compra_servico",
        label_pt="Ordem de Compra/Serviço",
        folder_pt="ordem-de-compra-servico",
        title_patterns=(
            r"ordem de compra\s+\d",
            r"ordem de servico\s+n?[º°]?\s*\d",
            r"ordem de servico\s+\d",
        ),
        body_patterns=(r"dotacao orcamentaria", r"informacoes do fornecedor", r"finalidade"),
        required_fields=("numero", "data"),
        identifier_schemes=("ordem", "contrato", "processo", "cnpj"),
        continuation_patterns=(r"dados da entrega", r"prazo entrega", r"cond\. pgto", r"autorizo"),
        priority=14,
    ),
    DocumentType(
        id="nota_despesa_extra",
        label_pt="Nota de Despesa Extra Orçamentária",
        folder_pt="nota-de-despesa-extra-orcamentaria",
        title_patterns=(r"nota de despesa", r"extra orcamentaria"),
        body_patterns=(r"destin\. recursos", r"retencao", r"valor nota"),
        required_fields=("numero", "data", "valor"),
        identifier_schemes=("nde", "empenho", "liquidacao", "cnpj"),
        priority=15,
    ),
    DocumentType(
        id="guia_iss",
        label_pt="Guia de ISS",
        folder_pt="guia-iss",
        title_patterns=(r"guia de iss", r"issqn", r"imposto sobre servicos"),
        body_patterns=(r"\biss\b", r"valor", r"competencia"),
        required_fields=("valor",),
        identifier_schemes=("guia", "cnpj"),
        priority=12,
        beta=True,
    ),
    DocumentType(
        id="guia_irrf",
        label_pt="Guia de IRRF",
        folder_pt="guia-irrf",
        title_patterns=(r"guia de irrf", r"imposto de renda retido", r"\birrf\b"),
        body_patterns=(r"rendimento", r"valor", r"competencia"),
        required_fields=("valor",),
        identifier_schemes=("guia", "cnpj"),
        priority=12,
        beta=True,
    ),
    DocumentType(
        id="guia_inss",
        label_pt="Guia de INSS",
        folder_pt="guia-inss",
        title_patterns=(r"guia de inss", r"previdencia social", r"\bgps\b"),
        body_patterns=(r"\binss\b", r"valor", r"competencia"),
        required_fields=("valor",),
        identifier_schemes=("guia", "cnpj"),
        priority=12,
        beta=True,
    ),
    DocumentType(
        id="relatorio_medicao",
        label_pt="Relatório de Medição",
        folder_pt="relatorio-de-medicao",
        title_patterns=(r"relatorio de medicao", r"relatorio medicao"),
        body_patterns=(r"medicao", r"contrato", r"relatorio fotografico"),
        required_fields=("contrato",),
        identifier_schemes=("medicao", "contrato"),
        continuation_patterns=(r"contratada", r"contrato n", r"relatorio fotografico"),
        priority=14,
    ),
    DocumentType(
        id="boletim_medicao",
        label_pt="Boletim de Medição",
        folder_pt="boletim-de-medicao",
        title_patterns=(r"boletim de medicao",),
        body_patterns=(r"valor da medicao", r"acumulado", r"saldo", r"contratada"),
        required_fields=("contrato", "valor"),
        identifier_schemes=("medicao", "contrato"),
        continuation_patterns=(r"contratada", r"contrato n", r"quant", r"preco unit"),
        priority=15,
    ),
    DocumentType(
        id="comprovante_pagamento",
        label_pt="Comprovante de Pagamento",
        folder_pt="comprovante-de-pagamento",
        title_patterns=(
            r"comprovante",
            r"recibo do pagador",
            r"recibo do pagad",
            r"comprovante de pagamento",
            r"pix",
            r"\bted\b",
            r"transferencia bancaria",
        ),
        body_patterns=(r"pagador", r"beneficiario", r"valor", r"autenticacao"),
        required_fields=("data", "valor"),
        identifier_schemes=("comprovante", "cnpj"),
        priority=10,
    ),
    DocumentType(
        id="contrato",
        label_pt="Contrato",
        folder_pt="contrato",
        title_patterns=(r"contrato administrativo", r"contrato n"),
        body_patterns=(r"contratante", r"contratada", r"objeto", r"clausula"),
        required_fields=("numero", "data"),
        identifier_schemes=("contrato", "processo", "cnpj"),
        continuation_patterns=(r"clausula", r"contratante", r"contratada"),
        priority=11,
    ),
    DocumentType(
        id="aditivo",
        label_pt="Aditivo/Reajuste",
        folder_pt="aditivo",
        title_patterns=(r"termo aditivo", r"aditivo contratual", r"reajuste"),
        body_patterns=(r"contrato", r"clausula", r"valor", r"paragrafo segundo"),
        required_fields=("numero", "data"),
        identifier_schemes=("contrato", "processo"),
        continuation_patterns=(r"clausula", r"contratante", r"contratada"),
        priority=11,
        beta=True,
    ),
    DocumentType(
        id="licitacao",
        label_pt="Licitação",
        folder_pt="licitacao",
        title_patterns=(r"licitacao", r"edital", r"pregao", r"concorrencia"),
        body_patterns=(r"processo", r"objeto", r"modalidade"),
        required_fields=(),
        identifier_schemes=("processo", "licitacao"),
        continuation_patterns=(r"processo", r"objeto", r"anexo"),
        priority=8,
    ),
    DocumentType(
        id="art_crt",
        label_pt="ART/CRT",
        folder_pt="art-crt",
        title_patterns=(r"\bart\b", r"\bcrt\b", r"crea", r"responsabilidade tecnica"),
        body_patterns=(r"responsavel tecnico", r"obra", r"contrato"),
        required_fields=(),
        identifier_schemes=("art", "crea", "cnpj"),
        priority=7,
        beta=True,
    ),
    DocumentType(
        id="plano_trabalho",
        label_pt="Plano de Trabalho",
        folder_pt="plano-de-trabalho",
        title_patterns=(r"plano de trabalho",),
        body_patterns=(r"meta", r"objetivo", r"cronograma"),
        required_fields=(),
        identifier_schemes=("processo", "convenio"),
        priority=7,
        beta=True,
    ),
    DocumentType(
        id="solicitacao_compra_servico",
        label_pt="Solicitação de Compra/Serviço",
        folder_pt="solicitacao-de-compra-servico",
        title_patterns=(
            r"solicitacao de fornecimento",
            r"solicitacao de compras",
            r"solicitacao de compra",
            r"solicitacao de servicos",
            r"requisicao",
        ),
        body_patterns=(r"fornecedor", r"quantidade", r"objeto"),
        required_fields=(),
        identifier_schemes=("solicitacao", "processo", "cnpj"),
        priority=9,
    ),
    DocumentType(
        id="fotos",
        label_pt="Fotos",
        folder_pt="fotos",
        title_patterns=(r"relatorio fotografico", r"fotografia", r"fotos"),
        body_patterns=(),
        required_fields=(),
        identifier_schemes=(),
        priority=5,
    ),
    DocumentType(
        id="outro",
        label_pt="Outro/Indefinido",
        folder_pt="outro",
        title_patterns=(),
        body_patterns=(),
        required_fields=(),
        identifier_schemes=(),
        priority=0,
    ),
)

TYPE_BY_ID = {document_type.id: document_type for document_type in DOCUMENT_TYPES}


def all_types() -> tuple[DocumentType, ...]:
    return DOCUMENT_TYPES


def get_type(type_id: str) -> DocumentType:
    return TYPE_BY_ID.get(type_id, TYPE_BY_ID["outro"])


def folder_for(type_id: str) -> str:
    return get_type(type_id).folder_pt


def label_for(type_id: str) -> str:
    return get_type(type_id).label_pt


def modality_label(modality_id: str) -> str:
    for modality in MODALITIES:
        if modality.id == modality_id:
            return modality.label_pt
    return MODALITIES[-1].label_pt
