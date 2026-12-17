//! State model and rendering tests. No terminal, scanner or real data:
//! every value is fictitious and generated for the test.

use std::fs;
use std::path::PathBuf;

use agreemly_core::intake::{PreparedScan, STATUS_APPROVED, STATUS_REVIEW};
use agreemly_core::scan::ScanSourceChoice;
use agreemly_core::store::Store;
use agreemly_core::{CoreError, FieldInput, Paths, ScannerConfig};
use agreemly_tui::app::{
    App, FIRST_FIELD_ROW, FOCUS_PARCELA, FOCUS_SOURCE, FOCUS_TYPE, ScanJob, Screen,
};
use agreemly_tui::ui;
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::Terminal;
use ratatui::backend::TestBackend;

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn press(app: &mut App, code: KeyCode) -> Option<ScanJob> {
    app.handle_key(key(code))
}

fn type_text(app: &mut App, text: &str) {
    for ch in text.chars() {
        press(app, KeyCode::Char(ch));
    }
}

fn scanner_config(device_url: Option<&str>) -> ScannerConfig {
    ScannerConfig {
        device_url: device_url.map(ToOwned::to_owned),
        source: "adf".to_owned(),
        dpi: 200,
        color: "color".to_owned(),
        page_size: "a4".to_owned(),
    }
}

struct Fixture {
    _dir: tempfile::TempDir,
    paths: Paths,
    app: App,
}

fn fixture(device_url: Option<&str>) -> Fixture {
    let dir = tempfile::tempdir().expect("tempdir");
    let paths = Paths::with_roots(dir.path().join("ws"), dir.path().join("Convenios"));
    paths.ensure_workspace_dirs().expect("dirs");
    let store = Store::new(&paths.db_path());
    store.initialize().expect("init");
    let app = App::new(paths.clone(), store, scanner_config(device_url)).expect("app");
    Fixture {
        _dir: dir,
        paths,
        app,
    }
}

/// Registers the synthetic convenio "0001/2099" through the interface.
fn add_convenio(app: &mut App) {
    press(app, KeyCode::Char('n'));
    assert_eq!(app.screen, Screen::NewConvenio);
    type_text(app, "0001/2099");
    press(app, KeyCode::Enter);
    assert_eq!(app.screen, Screen::Form);
}

fn select_type(app: &mut App, id: &str) {
    app.form.focus = FOCUS_TYPE;
    for _ in 0..agreemly_core::catalog::DOCUMENT_TYPES.len() {
        if app.form.doc_type().id == id {
            return;
        }
        press(app, KeyCode::Right);
    }
    panic!("type {id} not found");
}

/// Writes a synthetic scanned PDF and returns a prepared scan for it.
fn prepared_scan(paths: &Paths, job: &ScanJob, proposals: Vec<FieldInput>) -> PreparedScan {
    let dir = paths.scans_dir().join("synthetic");
    fs::create_dir_all(&dir).expect("scan dir");
    let source_path: PathBuf = dir.join("source.pdf");
    fs::write(&source_path, b"%PDF-1.4\n% synthetic test document\n").expect("pdf");
    PreparedScan {
        convenio_id: job.request.convenio_id,
        parcela: job.request.parcela.clone(),
        doc_type: job.request.doc_type.clone(),
        source_path,
        page_count: 2,
        proposals,
        ocr_name: "fake".to_owned(),
        proposal_confidence: 1.0,
        block_page_ids: Vec::new(),
    }
}

fn render(app: &App) -> String {
    let mut terminal = Terminal::new(TestBackend::new(110, 30)).expect("terminal");
    terminal.draw(|frame| ui::draw(frame, app)).expect("draw");
    let buffer = terminal.backend().buffer();
    let mut text = String::new();
    for y in 0..buffer.area.height {
        for x in 0..buffer.area.width {
            text.push_str(buffer[(x, y)].symbol());
        }
        text.push('\n');
    }
    text
}

#[test]
fn creates_convenio_with_folder_tree_and_opens_form() {
    let mut fx = fixture(Some("http://192.0.2.10"));
    assert_eq!(fx.app.screen, Screen::Convenios);
    add_convenio(&mut fx.app);
    let convenio = fx.app.convenio.clone().expect("selected");
    assert_eq!(convenio.numero, "0001/2099");
    let folder = fx.paths.convenios_root.join("0001-2099");
    assert_eq!(PathBuf::from(&convenio.folder_path), folder);
    assert!(folder.join("Empenhos").is_dir());
    assert_eq!(fx.app.convenios.len(), 1);
}

#[test]
fn empty_convenio_number_is_rejected() {
    let mut fx = fixture(None);
    press(&mut fx.app, KeyCode::Char('n'));
    press(&mut fx.app, KeyCode::Enter);
    assert_eq!(fx.app.screen, Screen::NewConvenio);
    assert!(fx.app.notice.is_some());
    press(&mut fx.app, KeyCode::Esc);
    assert_eq!(fx.app.screen, Screen::Convenios);
}

#[test]
fn navigation_back_and_quit() {
    let mut fx = fixture(None);
    add_convenio(&mut fx.app);
    press(&mut fx.app, KeyCode::Esc);
    assert_eq!(fx.app.screen, Screen::Convenios);
    press(&mut fx.app, KeyCode::Enter);
    assert_eq!(fx.app.screen, Screen::Form);
    // 'q' is text inside the form, not quit.
    fx.app.form.focus = FOCUS_PARCELA;
    press(&mut fx.app, KeyCode::Char('q'));
    assert_eq!(fx.app.form.parcela, "q");
    assert!(!fx.app.should_quit);
    fx.app
        .handle_key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL));
    assert!(fx.app.should_quit);
}

#[test]
fn key_release_events_are_ignored() {
    let mut fx = fixture(None);
    let mut release = key(KeyCode::Char('n'));
    release.kind = KeyEventKind::Release;
    fx.app.handle_key(release);
    assert_eq!(fx.app.screen, Screen::Convenios);
}

#[test]
fn type_change_rebuilds_fields_and_keeps_shared_values() {
    let mut fx = fixture(None);
    add_convenio(&mut fx.app);
    select_type(&mut fx.app, "nota_empenho");
    let names: Vec<&str> = fx.app.form.fields.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, vec!["numero", "data", "valor"]);

    fx.app.form.focus = FIRST_FIELD_ROW;
    type_text(&mut fx.app, "0007-1-2099");
    fx.app.form.focus = FOCUS_TYPE;
    press(&mut fx.app, KeyCode::Left);
    assert_eq!(fx.app.form.doc_type().id, "nota_liquidacao");
    let names: Vec<&str> = fx.app.form.fields.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, vec!["numero", "data", "empenho", "valor_liquido"]);
    assert_eq!(fx.app.form.fields[0].value, "0007-1-2099");

    // Identifier field appended (not required) when it is not required.
    select_type(&mut fx.app, "guia_iss");
    let fields: Vec<(&str, bool)> = fx
        .app
        .form
        .fields
        .iter()
        .map(|f| (f.name.as_str(), f.required))
        .collect();
    assert_eq!(fields, vec![("valor", true), ("referencia", false)]);

    select_type(&mut fx.app, "fotos");
    assert!(fx.app.form.fields.is_empty());
    assert!(fx.app.form.focus < fx.app.form.row_count());
}

#[test]
fn source_cycles_from_configured_default() {
    let mut fx = fixture(None);
    add_convenio(&mut fx.app);
    assert_eq!(fx.app.form.source(), ScanSourceChoice::Adf);
    fx.app.form.focus = FOCUS_SOURCE;
    press(&mut fx.app, KeyCode::Right);
    assert_eq!(fx.app.form.source(), ScanSourceChoice::AdfDuplex);
    press(&mut fx.app, KeyCode::Right);
    assert_eq!(fx.app.form.source(), ScanSourceChoice::Auto);
    press(&mut fx.app, KeyCode::Left);
    assert_eq!(fx.app.form.source(), ScanSourceChoice::AdfDuplex);
}

#[test]
fn focus_wraps_and_backspace_edits() {
    let mut fx = fixture(None);
    add_convenio(&mut fx.app);
    select_type(&mut fx.app, "nota_empenho");
    press(&mut fx.app, KeyCode::BackTab);
    assert_eq!(fx.app.form.focus, fx.app.form.row_count() - 1);
    type_text(&mut fx.app, "1,00x");
    press(&mut fx.app, KeyCode::Backspace);
    assert_eq!(fx.app.form.fields[2].value, "1,00");
    press(&mut fx.app, KeyCode::Tab);
    assert_eq!(fx.app.form.focus, FOCUS_TYPE);
}

#[test]
fn scan_without_device_shows_error_and_returns_to_form() {
    let mut fx = fixture(None);
    add_convenio(&mut fx.app);
    assert!(press(&mut fx.app, KeyCode::Enter).is_none());
    assert_eq!(fx.app.screen, Screen::Error);
    let message = fx.app.error.clone().expect("error").message;
    assert!(message.contains("Nenhum scanner configurado"), "{message}");
    assert!(render(&fx.app).contains("Nenhum scanner configurado"));
    press(&mut fx.app, KeyCode::Esc);
    assert_eq!(fx.app.screen, Screen::Form);
}

#[test]
fn scanner_failures_land_in_error_state() {
    let mut fx = fixture(Some("http://192.0.2.10"));
    add_convenio(&mut fx.app);
    assert!(press(&mut fx.app, KeyCode::Enter).is_some());
    assert_eq!(fx.app.screen, Screen::Scanning);
    // Keys other than Ctrl+C do nothing while scanning.
    press(&mut fx.app, KeyCode::Esc);
    assert_eq!(fx.app.screen, Screen::Scanning);
    fx.app.on_scan_finished(Err(CoreError::EmptyScan));
    assert_eq!(fx.app.screen, Screen::Error);
    assert!(
        fx.app
            .error
            .as_ref()
            .expect("error")
            .message
            .contains("nenhuma página")
    );
    press(&mut fx.app, KeyCode::Enter);
    assert_eq!(fx.app.screen, Screen::Form);

    press(&mut fx.app, KeyCode::Enter);
    fx.app
        .on_scan_finished(Err(CoreError::Scanner("connection refused".to_owned())));
    assert!(
        fx.app
            .error
            .as_ref()
            .expect("error")
            .message
            .contains("Falha ao comunicar com o scanner")
    );
    press(&mut fx.app, KeyCode::Enter);
    press(&mut fx.app, KeyCode::Enter);
    fx.app.on_scan_lost();
    assert_eq!(fx.app.screen, Screen::Error);
}

#[test]
fn full_flow_with_review_edit_files_document() {
    let mut fx = fixture(Some("http://192.0.2.10"));
    add_convenio(&mut fx.app);
    select_type(&mut fx.app, "nota_empenho");
    fx.app.form.focus = FOCUS_PARCELA;
    type_text(&mut fx.app, "1");
    press(&mut fx.app, KeyCode::Tab);
    type_text(&mut fx.app, "0007-1-2099");
    press(&mut fx.app, KeyCode::Tab);
    type_text(&mut fx.app, "05/01/2099");

    let job = press(&mut fx.app, KeyCode::Enter).expect("scan job");
    assert_eq!(job.device_url, "http://192.0.2.10");
    assert_eq!(job.request.doc_type, "nota_empenho");
    assert_eq!(job.request.parcela.as_deref(), Some("1"));
    assert_eq!(job.request.scan.source, ScanSourceChoice::Adf);
    assert_eq!(job.request.scan.dpi, 200);
    // Empty values are not sent, so OCR proposals can fill them.
    let sent: Vec<&str> = job
        .request
        .user_fields
        .iter()
        .map(|f| f.name.as_str())
        .collect();
    assert_eq!(sent, vec!["numero", "data"]);
    assert!(render(&fx.app).contains("Digitalizando"));

    // Proposals as the core merges them: OCR under operator input.
    let mut proposals = job.request.user_fields.clone();
    proposals.push(FieldInput {
        name: "valor".to_owned(),
        value: "9.999,99".to_owned(),
        source: "ocr".to_owned(),
        confidence: 0.8,
    });
    let prepared = prepared_scan(&fx.paths, &job, proposals);
    fx.app.on_scan_finished(Ok(prepared));
    assert_eq!(fx.app.screen, Screen::Review);
    let screen = render(&fx.app);
    assert!(screen.contains("9.999,99"), "{screen}");
    assert!(screen.contains("OCR 80%"), "{screen}");

    // Operator corrects the OCR value.
    {
        let review = fx.app.review.as_ref().expect("review");
        assert_eq!(review.fields.len(), 3);
        assert_eq!(review.fields[2].name, "valor");
    }
    press(&mut fx.app, KeyCode::Up);
    for _ in 0.."9.999,99".len() {
        press(&mut fx.app, KeyCode::Backspace);
    }
    type_text(&mut fx.app, "1.000,00");
    let edits = fx.app.review.as_ref().expect("review").edits();
    assert_eq!(edits, vec![FieldInput::user("valor", "1.000,00")]);

    press(&mut fx.app, KeyCode::Enter);
    assert_eq!(fx.app.screen, Screen::Done);
    let result = fx.app.result.clone().expect("result");
    assert_eq!(result.status, STATUS_APPROVED);
    assert_eq!(result.page_count, 2);
    assert!(result.file_path.is_file());
    assert!(
        result
            .file_path
            .ends_with("Empenhos/0007-1-2099 - Nota de Empenho.pdf")
    );
    let valor = result
        .fields
        .iter()
        .find(|f| f.name == "valor")
        .expect("valor");
    assert_eq!(valor.value, "1.000,00");
    assert_eq!(valor.source, "user");
    assert!(render(&fx.app).contains("aprovado"));

    // Next document keeps type and parcela, clears values.
    press(&mut fx.app, KeyCode::Enter);
    assert_eq!(fx.app.screen, Screen::Form);
    assert_eq!(fx.app.form.doc_type().id, "nota_empenho");
    assert_eq!(fx.app.form.parcela, "1");
    assert!(fx.app.form.fields.iter().all(|f| f.value.is_empty()));
}

#[test]
fn missing_fields_are_saved_for_review_with_warning() {
    let mut fx = fixture(Some("http://192.0.2.10"));
    add_convenio(&mut fx.app);
    select_type(&mut fx.app, "nota_empenho");
    let job = press(&mut fx.app, KeyCode::Enter).expect("scan job");
    let prepared = prepared_scan(&fx.paths, &job, Vec::new());
    fx.app.on_scan_finished(Ok(prepared));
    press(&mut fx.app, KeyCode::Enter);
    assert_eq!(fx.app.screen, Screen::Done);
    let result = fx.app.result.clone().expect("result");
    assert_eq!(result.status, STATUS_REVIEW);
    assert_eq!(result.missing_required, vec!["numero", "data", "valor"]);
    let screen = render(&fx.app);
    assert!(screen.contains("revisar"), "{screen}");
    assert!(screen.contains("campos obrigatórios ausentes"), "{screen}");
}

#[test]
fn discarding_review_removes_cached_scan() {
    let mut fx = fixture(Some("http://192.0.2.10"));
    add_convenio(&mut fx.app);
    let job = press(&mut fx.app, KeyCode::Enter).expect("scan job");
    let prepared = prepared_scan(&fx.paths, &job, Vec::new());
    let source = prepared.source_path.clone();
    fx.app.on_scan_finished(Ok(prepared));
    press(&mut fx.app, KeyCode::Esc);
    assert_eq!(fx.app.screen, Screen::Form);
    assert!(fx.app.review.is_none());
    assert!(!source.exists());
}

#[test]
fn renders_every_screen_without_panicking() {
    let mut fx = fixture(Some("http://192.0.2.10"));
    assert!(render(&fx.app).contains("Nenhum convênio cadastrado"));
    press(&mut fx.app, KeyCode::Char('n'));
    type_text(&mut fx.app, "0001/2099");
    assert!(render(&fx.app).contains("0001-2099"));
    press(&mut fx.app, KeyCode::Enter);
    let form = render(&fx.app);
    assert!(form.contains("Tipo de documento"), "{form}");
    assert!(form.contains("http://192.0.2.10"), "{form}");
    press(&mut fx.app, KeyCode::Esc);
    let list = render(&fx.app);
    assert!(list.contains("0001/2099"), "{list}");
}
