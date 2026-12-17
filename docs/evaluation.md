# Evaluation

The goal is not "OCR that looks right". The goal is a catalog with no silent critical errors and a short review queue.

## Ground truth

The review interface is also the labeling tool. Design goal: when a user accepts or corrects a proposal, the correction is stored in the local database and designated evaluation blocks keep these corrections as ground truth. (Not yet implemented as prior-value ground truth: the current store keeps final values with source/confidence plus document-level audit entries, not per-field prior values.)

Real evaluation data stays local and is never committed.

Note: block-level metrics (page type, segmentation, links) apply to the CLI block pipeline (`block ingest`): pages are classified and segmented from recognized text, fields extracted, and links computed deterministically. Calibration against real samples outside the repository is still pending; the pipeline is currently exercised on synthetic fixtures plus one real-layout OCR calibration (see `docs/STATUS.md`).

## Metrics

- **Page type accuracy**: correct document type per page.
- **Segmentation exact match**: correct page range for each document.
- **Field exact match**: critical fields (value, date, document number, CNPJ) match ground truth.
- **Link precision and recall**: proposed links against confirmed links.
- **Review rate**: percentage of documents that need human review.
- **Silent critical errors**: wrong critical values that were auto-approved. Target: zero.

## Targets

These are initial targets, not guarantees:

- 99% precision for page type and strong links on calibrated layouts.
- 99.5% precision for critical fields after validation.
- 100% of low-confidence or failed-validation results routed to review.
- Zero silent critical errors in the evaluation set.

## Review policy

- Auto-approve only when type confidence, required fields and validations pass.
- Send beta types, missing fields, failed checks and low-confidence results to review. (Undetected links do not flag review; they simply stay absent.)
- Design goal (not yet implemented): a correction must be auditable — who changed what, when and from which value. Today only final values with source/confidence and document-level audit entries are stored (a `saved` row carrying the file name and a `scanned` row carrying pages/engine).

## Reporting

Evaluation reports are generated locally. They contain document ids and page ranges, not document text. Reports are not committed.
