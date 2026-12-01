"""End-to-end ingestion pipeline."""

from __future__ import annotations

import hashlib
import logging
import re
import shutil
from collections.abc import Callable
from pathlib import Path

from agreemly.config import Workspace, bundled_model_dir
from agreemly.core.catalog import classify_page, get_type
from agreemly.core.extract import extract_document
from agreemly.core.extract.common import nfe_key_digits
from agreemly.core.link import build_identifiers, build_links
from agreemly.core.models import (
    BlockResult,
    DocumentProposal,
    PageInfo,
)
from agreemly.core.ocr import OcrEngine, RapidOcrEngine
from agreemly.core.pdf import PdfSource, image_stats
from agreemly.core.segment import segment_pages
from agreemly.core.store import repositories as repo
from agreemly.core.store.db import Database
from agreemly.core.validate import has_errors, validate_document

LOGGER = logging.getLogger(__name__)
ProgressCallback = Callable[[str, int, int], None]


def _noop(_stage: str, _current: int, _total: int) -> None:
    return


def sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def _text_chars(text: str) -> int:
    return len(re.sub(r"\s+", "", text))


class IngestService:
    def __init__(
        self,
        workspace: Workspace,
        *,
        ocr_engine: OcrEngine | None = None,
        progress: ProgressCallback | None = None,
    ) -> None:
        self.workspace = workspace
        self.config = workspace.load_config()
        self.db = Database(workspace.db_path)
        self.progress = progress or _noop
        self._ocr = ocr_engine

    @property
    def ocr(self) -> OcrEngine:
        if self._ocr is None:
            if self.config.ocr.engine != "rapidocr":
                raise ValueError(f"unsupported OCR engine: {self.config.ocr.engine}")
            self._ocr = RapidOcrEngine(model_dir=self.config.ocr.model_dir or bundled_model_dir())
        return self._ocr

    def ingest(
        self,
        pdf_path: str | Path,
        *,
        convenio_id: int | None = None,
        payment_id: int | None = None,
    ) -> BlockResult:
        source = Path(pdf_path).expanduser().resolve()
        if not source.is_file():
            raise FileNotFoundError(f"PDF not found: {source}")
        digest = sha256_file(source)
        existing = repo.find_block_by_hash(self.db, digest)
        if existing:
            if existing["status"] == "processado":
                return self._existing_result(existing)
            repo.delete_block(self.db, int(existing["id"]))

        with PdfSource(source) as pdf:
            page_count = pdf.page_count
            if page_count == 0:
                raise ValueError("PDF has no pages")
            block_id = repo.create_block(
                self.db,
                sha256=digest,
                original_name=source.name,
                original_path="",
                page_count=page_count,
                status="processando",
            )
            destination = self.workspace.originals_dir / f"{digest}.pdf"
            if not destination.exists():
                shutil.copyfile(source, destination)
            with self.db.transaction() as connection:
                connection.execute(
                    "UPDATE block SET original_path = ? WHERE id = ?",
                    (str(destination), block_id),
                )

            pages: list[PageInfo] = []
            try:
                for index in range(page_count):
                    width, height, rotation = pdf.page_size(index)
                    text = pdf.text(index)
                    chars = _text_chars(text)
                    if chars >= self.config.ocr.min_text_chars:
                        page = PageInfo(
                            number=index + 1,
                            width_pt=width,
                            height_pt=height,
                            rotation=rotation,
                            text=text,
                            text_chars=chars,
                            has_text_layer=True,
                            ocr_confidence=1.0,
                            ocr_engine="text-layer",
                        )
                    else:
                        cache_key = hashlib.sha256(
                            (f"{digest}:{index + 1}:{self.config.ocr.dpi}:{self.config.ocr.engine}").encode()
                        ).hexdigest()
                        cached = repo.get_ocr_cache(self.db, cache_key)
                        if cached:
                            ocr_text = str(cached["text"])
                            confidence = float(cached["confidence"])
                            angle = int(cached["angle"])
                            engine = str(cached["engine"])
                            image_count = int(cached["image_count"])
                            blank = bool(cached["is_blank"])
                            stddev = float(cached["image_stddev"])
                            dark_ratio = float(cached["dark_ratio"])
                        else:
                            image = pdf.render(index, dpi=self.config.ocr.dpi)
                            stddev, dark_ratio, blank = image_stats(image)
                            image_count = pdf.image_count(index)
                            try:
                                result = self.ocr.recognize(image, retry_rotations=self.config.ocr.retry_rotations)
                                ocr_text = result.text
                                confidence = result.confidence
                                angle = result.angle
                                engine = result.engine
                            except Exception:
                                LOGGER.exception("OCR failed for block %s page %s", block_id, index + 1)
                                ocr_text, confidence, angle, engine = "", 0.0, 0, "error"
                            if engine != "error":
                                repo.put_ocr_cache(
                                    self.db,
                                    cache_key,
                                    engine=engine,
                                    version=self.ocr.version,
                                    text=ocr_text,
                                    confidence=confidence,
                                    angle=angle,
                                    is_blank=blank,
                                    image_stddev=stddev,
                                    dark_ratio=dark_ratio,
                                    image_count=image_count,
                                )
                        page = PageInfo(
                            number=index + 1,
                            width_pt=width,
                            height_pt=height,
                            rotation=rotation,
                            text=ocr_text,
                            text_chars=_text_chars(ocr_text),
                            has_text_layer=False,
                            ocr_angle=angle,
                            ocr_engine=engine,
                            ocr_confidence=confidence,
                            image_count=image_count,
                            is_blank=blank,
                            image_stddev=stddev,
                            dark_ratio=dark_ratio,
                        )
                    pages.append(page)
                    self.progress("ocr", index + 1, page_count)
            except Exception:
                repo.update_block_status(self.db, block_id, "erro")
                raise

            page_id_map = repo.create_pages(self.db, block_id, pages)
            classifications = [
                classify_page(
                    page.text,
                    page_number=page.number,
                    text_chars=page.text_chars,
                    image_count=page.image_count,
                    is_blank=page.is_blank,
                )
                for page in pages
            ]
            for page, classification in zip(pages, classifications, strict=True):
                if classification.type_id == "nfe" and nfe_key_digits(page.text):
                    classification.confidence = max(classification.confidence, 0.97)
            self.progress("segment", page_count, page_count)
            proposals = segment_pages(pages, classifications)
            page_by_number = {page.number: page for page in pages}
            for index, proposal in enumerate(proposals, 1):
                document_pages = [page_by_number[number] for number in proposal.page_numbers]
                fields, _identifiers = extract_document(proposal.type_id, document_pages)
                proposal.fields = fields
                proposal.identifiers = build_identifiers(proposal)
                proposal.validations = validate_document(proposal.type_id, fields)
                proposal.status = self._status_for(proposal)
                self.progress("extract", index, len(proposals))

            document_ids: list[int] = []
            for proposal in proposals:
                document_ids.append(
                    repo.save_document_proposal(
                        self.db,
                        block_id,
                        proposal,
                        page_id_map,
                        convenio_id=convenio_id,
                        payment_id=payment_id,
                    )
                )
            links = build_links(proposals)
            for link in links:
                repo.add_link(
                    self.db,
                    document_ids[link.source_index],
                    document_ids[link.target_index],
                    link,
                )
            repo.update_block_status(self.db, block_id, "processado")
            repo.add_audit(
                self.db,
                "block",
                block_id,
                "ingested",
                after={"pages": page_count, "documents": len(proposals), "links": len(links)},
            )
            self.progress("done", len(proposals), len(proposals))
            return BlockResult(
                block_id=block_id,
                page_count=page_count,
                document_count=len(proposals),
                review_count=sum(1 for proposal in proposals if proposal.status != "aprovado"),
                documents=proposals,
            )

    def _status_for(self, proposal: DocumentProposal) -> str:
        document_type = get_type(proposal.type_id)
        if document_type.beta:
            return "revisar"
        if proposal.confidence < self.config.review.auto_approve_threshold:
            return "revisar"
        if self.config.review.require_validations and has_errors(proposal.validations):
            return "revisar"
        return "aprovado"

    def _existing_result(self, block: dict[str, object]) -> BlockResult:
        block_id = int(str(block["id"]))
        documents = repo.list_documents(self.db, block_id=block_id)
        proposals = [
            DocumentProposal(
                type_id=str(document["type"]),
                page_numbers=list(range(int(document["page_start"] or 1), int(document["page_end"] or 1) + 1)),
                confidence=float(document["confidence"] or 0.0),
                status=str(document["status"]),
            )
            for document in documents
        ]
        return BlockResult(
            block_id=block_id,
            page_count=int(str(block["page_count"])),
            document_count=len(proposals),
            review_count=sum(1 for proposal in proposals if proposal.status != "aprovado"),
            documents=proposals,
        )
