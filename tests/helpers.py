"""Synthetic fixtures. Every value here is fictitious."""

from __future__ import annotations

from pathlib import Path

from reportlab.lib.pagesizes import A4
from reportlab.pdfgen import canvas


def cnpj_from_base(base12: str) -> str:
    weights_one = [5, 4, 3, 2, 9, 8, 7, 6, 5, 4, 3, 2]
    total = sum(int(digit) * weight for digit, weight in zip(base12, weights_one, strict=True))
    remainder = total % 11
    digit_one = 0 if remainder < 2 else 11 - remainder
    base13 = base12 + str(digit_one)
    weights_two = [6] + weights_one
    total = sum(int(digit) * weight for digit, weight in zip(base13, weights_two, strict=True))
    remainder = total % 11
    digit_two = 0 if remainder < 2 else 11 - remainder
    return f"{base12[:2]}.{base12[2:5]}.{base12[5:8]}/{base12[8:12]}-{digit_one}{digit_two}"


def nfe_key(cnpj_digits: str, number: str = "55", series: str = "1") -> str:
    base = "42" + "2601" + cnpj_digits + "55" + series.zfill(3) + number.zfill(9) + "1" + "00000001"
    total = 0
    weight = 2
    for digit in reversed(base):
        total += int(digit) * weight
        weight = 2 if weight == 9 else weight + 1
    remainder = total % 11
    check = 0 if remainder < 2 else 11 - remainder
    return base + str(check)


def write_pdf(path: Path, pages: list[list[str]]) -> Path:
    pdf = canvas.Canvas(str(path), pagesize=A4)
    width, height = A4
    for lines in pages:
        y = height - 60
        for line in lines:
            pdf.drawString(45, y, line)
            y -= 14
        pdf.showPage()
    pdf.save()
    return path


def synthetic_pages() -> list[list[str]]:
    supplier_cnpj = cnpj_from_base("112223330001")
    municipality_cnpj = cnpj_from_base("445556660001")
    key = nfe_key(supplier_cnpj.replace(".", "").replace("/", "").replace("-", ""))
    return [
        [
            "FUNDO MUNICIPAL DE TESTE",
            f"CNPJ: {municipality_cnpj}",
            "Nota de Liquidacao",
            "Numero:",
            "Ano:",
            "Data:",
            "Vencimento:",
            "Empenho:",
            "1234/2026",
            "2026",
            "10/01/2026",
            "20/01/2026",
            "100-1/2026",
            "Vinculo: TESTE",
            "Credor: 999 - FORNECEDOR TESTE LTDA",
            f"CNPJ/CPF: {supplier_cnpj}",
            "Processo Licitacao:",
            "1/2026",
            "Numero do Contrato:",
            "CT01/2026",
            "Numero do Processo:",
            "10",
            "DOCUMENTOS FISCAIS",
            "Tipo de Documento",
            "Numero",
            "Serie",
            "Emissao",
            "Valor",
            "001 - Nota Fiscal de Prestacao de Servico - Eletronica",
            "55",
            "15/01/2026",
            "1.000,00",
            "Total",
            "1.000,00",
            "RETENCOES",
            "INSS Retencao Notas Fiscais",
            "0,00",
            "IRRF Retencao Notas Fiscais",
            "10,00",
            "ISS",
            "0,00",
            "VALOR LIQUIDADO:",
            "1.000,00",
            "VALOR RETIDO:",
            "10,00",
            "VALOR LIQUIDO:",
            "990,00",
            "Valor do Empenho:",
            "1.000,00",
            "Historico",
            "TESTE SINTETICO DE LIQUIDACAO",
        ],
        [
            "MUNICIPIO DE TESTE",
            f"CNPJ: {municipality_cnpj}",
            "NOTA DE EMPENHO",
            "100-1/2026",
            "Data de Emissao:",
            "05/01/2026",
            "Data Vencimento:",
            "20/01/2026",
            "CODIGO VINCULO:",
            "TESTE",
            "CREDOR:",
            "FORNECEDOR TESTE LTDA",
            f"CNPJ/CPF: {supplier_cnpj}",
            "VALOR DESTE EMPENHO:",
            "1.000,00",
        ],
        [
            "NFSe",
            "DANFSe v2.0",
            "Nota Fiscal de Servico eletronica",
            "NUMERO DA NFS-e",
            "COMPETENCIA DA NFS-e",
            "DATA E HORA DA EMISSAO DA NFS-e",
            "55",
            "01/2026",
            "15/01/2026 10:00:00",
            "PRESTADOR/FORNECEDOR",
            "CNPJ/CPF /NIF",
            supplier_cnpj,
            "TOMADOR /ADQUIRENTE",
            "CNPJ/ CPF /NIF",
            municipality_cnpj,
            "VALOR TOTAL DA NFS-e",
            "VALOR DA OPERACAO / SERVICO",
            "R$ 1.000,00",
        ],
        [
            "MUNICIPIO DE TESTE",
            f"CNPJ: {municipality_cnpj}",
            "NOTA DE DESPESA",
            "Data Emissao: 15/01/2026",
            "N. / ANO:",
            "10/2026",
            "EXTRA ORCAMENTARIA",
            "Data Vencto: 20/01/2026",
            "Conta: 2188101040000000000",
            "Valor Nota:",
            "10,00",
            "Credor: MUNICIPIO DE TESTE",
            f"CPF/CNPJ: {municipality_cnpj}",
            "HISTORICO",
            "Retencao referente a Nota Fiscal de Prestacao de Servico - Eletronica n 55",
            "gerada pela liquidacao 1234/2026 do Empenho 100 - 1 / 2026",
            "IRRF",
            "Total Liquido:",
            "10,00",
        ],
        [
            "COMPROVANTE DE PAGAMENTO",
            "Banco do Brasil",
            "DATA DO PAGAMENTO",
            "20/01/2026",
            "VALOR DO DOCUMENTO",
            "990,00",
            "BENEFICIARIO:",
            "FORNECEDOR TESTE LTDA",
            f"CNPJ: {supplier_cnpj}",
            "PAGADOR:",
            "MUNICIPIO DE TESTE",
        ],
        [
            "DANFE",
            "CHAVE DE ACESSO",
            " ".join(key[index : index + 4] for index in range(0, 44, 4)),
            "Numero NF-e",
            "55",
            "Data de Emissao",
            "15/01/2026",
            "Valor Total da Nota Fiscal",
            "1.000,00",
            "Emitente",
            supplier_cnpj,
            "Destinatario",
            municipality_cnpj,
        ],
    ]
