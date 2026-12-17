//! Agreemly command line (Rust rewrite, beta branch).
//!
//! `scan add` is the non-interactive form of the manual intake flow: the
//! flags are the values the operator confirms/edits before saving.

use std::path::PathBuf;
use std::time::Duration;

use agreemly_core::FieldInput;
use agreemly_core::block::{confirm_block, prepare_block};
use agreemly_core::catalog::{DOCUMENT_TYPES, get_type};
use agreemly_core::filing::{ensure_convenio_tree, safe_component};
use agreemly_core::intake::{IntakeRequest, PdfIntakeRequest, save_pdf_document, scan_and_save};
use agreemly_core::ocr::UnavailableOcr;
use agreemly_core::paths::Paths;
use agreemly_core::scan::{ScanOptions, ScanSourceChoice, StepBrotherScanner, discover_scanners};
use agreemly_core::store::Store;
use agreemly_core::{OcrEngine, TextLayerOcr};
use anyhow::{Context, bail};
use clap::{Args, Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(
    name = "agreemly",
    version,
    about = "Local organizer for Brazilian public agreement documents"
)]
struct Cli {
    /// Workspace directory (database, scan cache, logs).
    #[arg(long, global = true)]
    workspace: Option<PathBuf>,
    /// Root under which convenio folders are created (default: Documents/Convênios).
    #[arg(long, global = true)]
    convenios_dir: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Check paths, database, scanner configuration and network discovery.
    Doctor,
    /// List the document types of the catalog.
    Types,
    /// Manage convenios and their folder trees.
    Convenio(ConvenioArgs),
    /// Scan and file a single document.
    Scan(ScanArgs),
    /// Ingest a payment-block PDF (classify, segment, split, file).
    Block(BlockArgs),
    /// Open the interactive terminal interface for the intake flow.
    Tui,
}

#[derive(Debug, Args)]
struct ConvenioArgs {
    #[command(subcommand)]
    action: ConvenioAction,
}

#[derive(Debug, Subcommand)]
enum ConvenioAction {
    /// Register a convenio and create its standard folder tree.
    Add {
        numero: String,
        /// Folder name inside the convenios root (default: sanitized numero).
        #[arg(long)]
        folder_name: Option<String>,
        #[arg(long, default_value = "outro")]
        modalidade: String,
        #[arg(long, default_value = "")]
        entidade: String,
    },
    /// List registered convenios.
    List,
}

#[derive(Debug, Args)]
struct ScanArgs {
    #[command(subcommand)]
    action: ScanAction,
}

#[derive(Debug, Subcommand)]
enum ScanAction {
    /// Scan one document (ADF or flatbed) or ingest a PDF file (`--pdf`), apply confirmed fields and file it.
    Add {
        /// Convenio id or numero.
        #[arg(long)]
        convenio: String,
        /// Catalog document type id (see `agreemly types`).
        #[arg(long = "type")]
        doc_type: String,
        /// `auto`, `platen`, `adf` or `adf-duplex` (default: config).
        #[arg(long)]
        source: Option<String>,
        /// Scanner base URL (default: config/env `AGREEMLY_SCANNER_URL`).
        #[arg(long)]
        device: Option<String>,
        /// Ingest an existing PDF file instead of scanning; field
        /// proposals come from its text layer.
        #[arg(long, conflicts_with_all = ["source", "device", "dpi", "color"])]
        pdf: Option<PathBuf>,
        #[arg(long)]
        dpi: Option<u32>,
        /// `color`, `grayscale` or `black-and-white`.
        #[arg(long)]
        color: Option<String>,
        /// Optional parcela label inside the convenio.
        #[arg(long)]
        parcela: Option<String>,
        /// Convenience for `--field numero=...`.
        #[arg(long)]
        numero: Option<String>,
        /// Confirmed field as `name=value`; repeatable (overrides OCR).
        #[arg(long = "field")]
        fields: Vec<String>,
    },
}

#[derive(Debug, Args)]
struct BlockArgs {
    #[command(subcommand)]
    action: BlockAction,
}

#[derive(Debug, Subcommand)]
enum BlockAction {
    /// Classify/segment a block PDF and file every segment document.
    Ingest {
        /// Existing block PDF file.
        #[arg(long)]
        pdf: PathBuf,
        /// Convenio id or numero.
        #[arg(long)]
        convenio: String,
        /// Optional parcela label applied to every segment.
        #[arg(long)]
        parcela: Option<String>,
    },
    /// List ingested blocks (content hash prefix, pages, status).
    List,
}

fn parse_fields(numero: Option<&str>, raw: &[String]) -> anyhow::Result<Vec<FieldInput>> {
    let mut fields = Vec::new();
    if let Some(numero) = numero {
        fields.push(FieldInput::user("numero", numero));
    }
    for item in raw {
        let Some((name, value)) = item.split_once('=') else {
            bail!("invalid --field '{item}': expected name=value");
        };
        let name = name.trim();
        if name.is_empty() {
            bail!("invalid --field '{item}': empty field name");
        }
        fields.push(FieldInput::user(name, value));
    }
    Ok(fields)
}

fn absolutize(path: &std::path::Path) -> anyhow::Result<PathBuf> {
    Ok(std::path::absolute(path)?)
}

fn setup(cli: &Cli) -> anyhow::Result<(Paths, Store)> {
    // With both roots explicit, skip platform discovery entirely
    // (it can fail on machines without a resolvable Documents dir).
    let paths = if let (Some(workspace), Some(convenios_dir)) = (&cli.workspace, &cli.convenios_dir)
    {
        Paths::with_roots(absolutize(workspace)?, absolutize(convenios_dir)?)
    } else {
        let mut paths = Paths::discover()?;
        if let Some(workspace) = &cli.workspace {
            paths.workspace = absolutize(workspace)?;
        }
        if let Some(convenios_dir) = &cli.convenios_dir {
            paths.convenios_root = absolutize(convenios_dir)?;
        }
        paths
    };
    paths.ensure_workspace_dirs()?;
    let store = Store::new(&paths.db_path());
    store.initialize()?;
    Ok((paths, store))
}

/// Resolves a convenio by numeric database id first, then by numero
/// (a purely numeric numero still resolves when no id matches).
fn resolve_convenio(
    store: &Store,
    convenio_ref: &str,
) -> anyhow::Result<agreemly_core::store::Convenio> {
    if let Ok(id) = convenio_ref.parse::<i64>()
        && let Some(convenio) = store.get_convenio(id)?
    {
        return Ok(convenio);
    }
    store
        .find_convenio_by_numero(convenio_ref)?
        .with_context(|| format!("convenio '{convenio_ref}' not found"))
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    let (paths, store) = setup(&cli)?;
    match &cli.command {
        Command::Doctor => doctor(&paths).await,
        Command::Types => {
            for doc_type in DOCUMENT_TYPES {
                let folder = doc_type.folder_modelo.unwrap_or("<raiz do convênio>");
                let required = if doc_type.required_fields.is_empty() {
                    "-".to_owned()
                } else {
                    doc_type.required_fields.join(",")
                };
                println!(
                    "{}\t{}\t{}\t{}\t{}",
                    doc_type.id,
                    doc_type.label_pt,
                    folder,
                    required,
                    if doc_type.beta { "beta" } else { "stable" }
                );
            }
            Ok(())
        }
        Command::Convenio(args) => match &args.action {
            ConvenioAction::Add {
                numero,
                folder_name,
                modalidade,
                entidade,
            } => convenio_add(
                &paths,
                &store,
                numero,
                folder_name.as_deref(),
                modalidade,
                entidade,
            ),
            ConvenioAction::List => {
                for convenio in store.list_convenios()? {
                    println!(
                        "{}\t{}\t{}\t{}",
                        convenio.id, convenio.numero, convenio.modalidade, convenio.folder_path
                    );
                }
                Ok(())
            }
        },
        Command::Scan(args) => match &args.action {
            ScanAction::Add {
                convenio,
                doc_type,
                source,
                device,
                pdf,
                dpi,
                color,
                parcela,
                numero,
                fields,
            } => {
                scan_add(
                    &paths,
                    &store,
                    convenio,
                    doc_type,
                    source.as_deref(),
                    device.as_deref(),
                    pdf.as_deref(),
                    *dpi,
                    color.as_deref(),
                    parcela.as_deref(),
                    numero.as_deref(),
                    fields,
                )
                .await
            }
        },
        Command::Block(args) => match &args.action {
            BlockAction::Ingest {
                pdf,
                convenio,
                parcela,
            } => block_ingest(&paths, &store, pdf, convenio, parcela.as_deref()).await,
            BlockAction::List => block_list(&store),
        },
        Command::Tui => {
            // The interface owns the terminal and blocks until the operator quits.
            tokio::task::block_in_place(|| agreemly_tui::run(paths, store))?;
            Ok(())
        }
    }
}

async fn doctor(paths: &Paths) -> anyhow::Result<()> {
    let scanner = paths.load_scanner_config()?;
    println!("workspace: {}", paths.workspace.display());
    println!("convenios root: {}", paths.convenios_root.display());
    println!("database: {}", paths.db_path().display());
    let ocr_config = paths.load_ocr_config()?;
    #[cfg(feature = "ocr")]
    let ppocr_status = match &ocr_config.model_dir {
        Some(dir) => format!("ppocr (model_dir={})", dir.display()),
        None => "ppocr not configured (set [ocr] model_dir)".to_owned(),
    };
    #[cfg(not(feature = "ocr"))]
    let ppocr_status = if ocr_config.model_dir.is_some() {
        "ppocr configured but this build lacks the ocr feature (rebuild with --features ocr)"
            .to_owned()
    } else {
        "ppocr not configured".to_owned()
    };
    println!("ocr: pdf text-layer + {ppocr_status}");
    println!(
        "scanner: device={} source={} dpi={} color={} page_size={}",
        scanner.device_url.as_deref().unwrap_or("<not configured>"),
        scanner.source,
        scanner.dpi,
        scanner.color,
        scanner.page_size
    );
    println!("discovering scanners on the network (mDNS, 5s)...");
    let found = tokio::task::spawn_blocking(|| discover_scanners(Duration::from_secs(5))).await;
    match found {
        Ok(Ok(scanners)) if scanners.is_empty() => println!("scanners found: none"),
        Ok(Ok(scanners)) => {
            for scanner in &scanners {
                println!("scanner: {} -> {}", scanner.name, scanner.base_url());
            }
        }
        Ok(Err(error)) => println!("scanner discovery failed: {error}"),
        Err(error) => println!("scanner discovery failed: {error}"),
    }
    Ok(())
}

fn convenio_add(
    paths: &Paths,
    store: &Store,
    numero: &str,
    folder_name: Option<&str>,
    modalidade: &str,
    entidade: &str,
) -> anyhow::Result<()> {
    let folder_name = folder_name.map_or_else(
        || safe_component(numero, 60),
        |name| safe_component(name, 80),
    );
    let folder_path = paths.convenios_root.join(&folder_name);
    let created = ensure_convenio_tree(&folder_path)?;
    let id = store.upsert_convenio(
        numero,
        modalidade,
        entidade,
        &folder_name,
        &folder_path.to_string_lossy(),
    )?;
    store.add_audit("convenio", id, "created", &folder_path.to_string_lossy())?;
    println!("convenio {id} registered");
    println!("folder: {}", folder_path.display());
    println!("subfolders ensured: {}", created.len() - 1);
    Ok(())
}

/// Picks the scanned-page OCR engine: PP-OCR when the `ocr` feature is
/// enabled and `[ocr] model_dir` is configured, otherwise the
/// placeholder (no proposals). A configured-but-broken model directory
/// is an error, never a silent fallback.
fn scan_ocr_engine(paths: &Paths) -> anyhow::Result<Box<dyn OcrEngine>> {
    if let Some(model_dir) = paths.load_ocr_config()?.model_dir {
        #[cfg(feature = "ocr")]
        {
            let engine = agreemly_core::PpOcrEngine::new(&model_dir).with_context(|| {
                format!("failed to load OCR models from {}", model_dir.display())
            })?;
            return Ok(Box::new(engine));
        }
        #[cfg(not(feature = "ocr"))]
        {
            let _ = &model_dir;
            anyhow::bail!(
                "OCR model_dir is configured but this build lacks the ocr feature (rebuild with --features ocr)"
            );
        }
    }
    Ok(Box::new(UnavailableOcr))
}

/// OCR engine for embedded block page images: PP-OCR only when the
/// `ocr` feature is enabled and `[ocr] model_dir` is configured.
fn block_ocr_engine(paths: &Paths) -> anyhow::Result<Option<Box<dyn OcrEngine>>> {
    if let Some(model_dir) = paths.load_ocr_config()?.model_dir {
        #[cfg(feature = "ocr")]
        {
            let engine = agreemly_core::PpOcrEngine::new(&model_dir).with_context(|| {
                format!("failed to load OCR models from {}", model_dir.display())
            })?;
            return Ok(Some(Box::new(engine)));
        }
        #[cfg(not(feature = "ocr"))]
        {
            let _ = &model_dir;
            anyhow::bail!(
                "OCR model_dir is configured but this build lacks the ocr feature (rebuild with --features ocr)"
            );
        }
    }
    Ok(None)
}

async fn block_ingest(
    paths: &Paths,
    store: &Store,
    pdf_path: &std::path::Path,
    convenio_ref: &str,
    parcela: Option<&str>,
) -> anyhow::Result<()> {
    let convenio = resolve_convenio(store, convenio_ref)?;

    let ocr = block_ocr_engine(paths)?;
    let prepared = prepare_block(paths, store, ocr.as_deref(), pdf_path).await?;
    println!(
        "block {}: {} page(s), {} proposed document(s), {} link(s) [engine: {}]",
        prepared.block_id,
        prepared.page_count,
        prepared.proposals.len(),
        prepared.links.len(),
        prepared.engine_name
    );
    for (index, proposal) in prepared.proposals.iter().enumerate() {
        let pages = proposal
            .page_numbers
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(", ");
        println!(
            "doc {}: [{type}] pages {pages} status={status} confidence={conf:.2}",
            index + 1,
            type = proposal.type_id,
            status = proposal.status,
            conf = proposal.confidence,
        );
        for field in &proposal.fields {
            println!("  {} = {} [{}]", field.name, field.value, field.source);
        }
        if !proposal.missing_required.is_empty() {
            eprintln!(
                "warning: doc {} missing required fields: {}",
                index + 1,
                proposal.missing_required.join(", ")
            );
        }
        if !proposal.invalid_fields.is_empty() {
            eprintln!(
                "warning: doc {} invalid fields: {}",
                index + 1,
                proposal.invalid_fields.join(", ")
            );
        }
    }

    let results = confirm_block(
        paths,
        store,
        &prepared,
        convenio.id,
        parcela.map(ToOwned::to_owned),
    )?;
    for result in &results {
        println!(
            "document {} saved: {}",
            result.document_id,
            result.file_path.display()
        );
        println!("status: {} ({} page(s))", result.status, result.page_count);
    }
    Ok(())
}

fn block_list(store: &Store) -> anyhow::Result<()> {
    let blocks = store.list_blocks()?;
    for block in &blocks {
        let prefix: String = block.sha256.chars().take(12).collect();
        println!(
            "{}\t{}\t{} page(s)\t{}",
            block.id, prefix, block.page_count, block.status
        );
    }
    println!("links: {}", store.list_links()?.len());
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn scan_add(
    paths: &Paths,
    store: &Store,
    convenio_ref: &str,
    doc_type: &str,
    source: Option<&str>,
    device: Option<&str>,
    pdf_path: Option<&std::path::Path>,
    dpi: Option<u32>,
    color: Option<&str>,
    parcela: Option<&str>,
    numero: Option<&str>,
    raw_fields: &[String],
) -> anyhow::Result<()> {
    let doc_type_info = get_type(doc_type)
        .with_context(|| format!("unknown --type '{doc_type}' (see `agreemly types`)"))?;
    let convenio = resolve_convenio(store, convenio_ref)?;

    let user_fields = parse_fields(numero, raw_fields)?;
    let result = if let Some(pdf_path) = pdf_path {
        save_pdf_document(
            paths,
            store,
            &TextLayerOcr,
            PdfIntakeRequest {
                convenio_id: convenio.id,
                parcela: parcela.map(ToOwned::to_owned),
                doc_type: doc_type_info.id.to_owned(),
                pdf_path: pdf_path.to_path_buf(),
                user_fields,
            },
        )
        .await?
    } else {
        let config = paths.load_scanner_config()?;
        let device_url = device.map(ToOwned::to_owned).or(config.device_url.clone()).context(
            "no scanner configured: set [scanner] device_url in config.toml, AGREEMLY_SCANNER_URL, or pass --device (or pass --pdf to ingest a PDF file)",
        )?;
        let source_choice = ScanSourceChoice::parse(source.unwrap_or(&config.source))?;
        let options = ScanOptions {
            source: source_choice,
            dpi: dpi.unwrap_or(config.dpi),
            color: color.unwrap_or(&config.color).to_owned(),
            page_size: config.page_size.clone(),
        };
        let scanner = StepBrotherScanner::new(device_url);
        let ocr = scan_ocr_engine(paths)?;
        scan_and_save(
            paths,
            store,
            &scanner,
            ocr.as_ref(),
            IntakeRequest {
                convenio_id: convenio.id,
                parcela: parcela.map(ToOwned::to_owned),
                doc_type: doc_type_info.id.to_owned(),
                scan: options,
                user_fields,
            },
        )
        .await?
    };
    println!("document {} saved", result.document_id);
    println!("file: {}", result.file_path.display());
    println!("status: {} ({} page(s))", result.status, result.page_count);
    for field in &result.fields {
        println!("{} = {} [{}]", field.name, field.value, field.source);
    }
    if !result.missing_required.is_empty() {
        eprintln!(
            "warning: missing required fields: {}",
            result.missing_required.join(", ")
        );
    }
    if !result.invalid_fields.is_empty() {
        eprintln!(
            "warning: invalid fields: {}",
            result.invalid_fields.join(", ")
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_numero_and_repeated_fields() {
        let raw = vec!["data=05/01/2099".to_owned(), "valor=1.000,00".to_owned()];
        let fields = parse_fields(Some("0007-1-2099"), &raw).expect("fields");
        assert_eq!(fields.len(), 3);
        assert_eq!(fields[0].name, "numero");
        assert_eq!(fields[0].source, "user");
        assert_eq!(fields[2].value, "1.000,00");
    }

    #[test]
    fn rejects_malformed_fields() {
        assert!(parse_fields(None, &["sem-igual".to_owned()]).is_err());
        assert!(parse_fields(None, &["=valor".to_owned()]).is_err());
    }
}
