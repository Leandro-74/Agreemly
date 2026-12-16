# Evaluation

The goal is not "OCR that looks right". The goal is a catalog with no silent critical errors and a short review queue.

## Ground truth

The review interface is also the labeling tool. When a user accepts or corrects a proposal, the correction is stored in the local database. Designated evaluation blocks keep these corrections as ground truth.

Real evaluation data stays local and is never committed.

Note: block-level metrics (page type, segmentation, links) describe the former Python pipeline and apply again once block ingestion is ported to Rust (issue #1). The current Rust intake covers single documents with operator confirmation in the review step.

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
- Send beta types, missing fields, failed checks and ambiguous links to review.
- A correction must be auditable: who changed what, when and from which value.

## Reporting

Evaluation reports are generated locally. They contain document ids and page ranges, not document text. Reports are not committed.
