//! Pure state model of the intake interface.
//!
//! Every transition is a plain method call so the flow can be tested
//! without a terminal. Side effects that must not block the event loop
//! (scanning) are returned as a [`ScanJob`] for the runner to execute;
//! quick local operations (listing/creating convenios, filing a confirmed
//! scan) go straight through the core services.

use agreemly_core::catalog::{DOCUMENT_TYPES, DocumentType};
use agreemly_core::filing::{ensure_convenio_tree, safe_component};
use agreemly_core::intake::{IntakeRequest, IntakeResult, PreparedScan, confirm_scan};
use agreemly_core::scan::{ScanOptions, ScanSourceChoice};
use agreemly_core::store::{Convenio, Store};
use agreemly_core::{CoreError, FieldInput, Paths, ScannerConfig};
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

/// Scan sources offered in the form: core value and PT-BR label.
pub const SOURCES: &[(ScanSourceChoice, &str, &str)] = &[
    (
        ScanSourceChoice::Auto,
        "auto",
        "Automático (ADF se houver papel)",
    ),
    (ScanSourceChoice::Platen, "platen", "Vidro (mesa)"),
    (ScanSourceChoice::Adf, "adf", "Alimentador (ADF)"),
    (
        ScanSourceChoice::AdfDuplex,
        "adf-duplex",
        "Alimentador frente e verso",
    ),
];

/// Form rows before the per-type fields.
pub const FOCUS_TYPE: usize = 0;
pub const FOCUS_SOURCE: usize = 1;
pub const FOCUS_PARCELA: usize = 2;
pub const FIRST_FIELD_ROW: usize = 3;

/// Modality used for convenios created from the interface.
const DEFAULT_MODALITY: &str = "outro";

/// Current screen of the flow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Convenios,
    NewConvenio,
    Form,
    Scanning,
    Review,
    Done,
    Error,
}

/// Scan to run outside the event loop.
#[derive(Debug, Clone)]
pub struct ScanJob {
    pub device_url: String,
    pub request: IntakeRequest,
}

/// PT-BR label for a field name; unknown names fall back to the raw name.
pub fn field_label(name: &str) -> String {
    let label = match name {
        "numero" => "Número",
        "data" => "Data",
        "valor" => "Valor",
        "valor_liquido" => "Valor líquido",
        "valor_total" => "Valor total",
        "empenho" => "Empenho",
        "chave_acesso" => "Chave de acesso",
        "data_emissao" => "Data de emissão",
        "cnpj" => "CNPJ",
        "contrato" => "Contrato",
        "referencia" => "Referência",
        "codigo" => "Código",
        other => return other.replace('_', " "),
    };
    label.to_owned()
}

/// Field names edited for a type: required fields first, then the
/// identifier field when it is not already required.
pub fn form_field_names(doc_type: &DocumentType) -> Vec<(String, bool)> {
    let mut names: Vec<(String, bool)> = doc_type
        .required_fields
        .iter()
        .map(|name| ((*name).to_owned(), true))
        .collect();
    if let Some(identifier) = doc_type.identifier_field
        && !names.iter().any(|(name, _)| name == identifier)
    {
        names.push((identifier.to_owned(), false));
    }
    names
}

/// Translates a core error into a PT-BR message for the operator.
pub fn describe_error(error: &CoreError) -> String {
    match error {
        CoreError::Scanner(detail) => format!(
            "Falha ao comunicar com o scanner. Verifique se ele está ligado e na mesma rede. Detalhe: {detail}"
        ),
        CoreError::EmptyScan => {
            "O scanner não retornou nenhuma página. Verifique se há papel no alimentador ou no vidro."
                .to_owned()
        }
        CoreError::InvalidScannerSettings(detail) => {
            format!("Configuração de digitalização inválida: {detail}")
        }
        CoreError::UnsupportedPageFormat(detail) => {
            format!("Formato de página não suportado: {detail}")
        }
        CoreError::PdfAssembly(detail) => format!("Falha ao montar o PDF digitalizado: {detail}"),
        CoreError::PdfText(detail) => format!("Falha ao ler o texto do PDF: {detail}"),
        CoreError::Ocr(detail) => format!("Falha no OCR: {detail}"),
        CoreError::ConvenioNotFound(_) => "Convênio não encontrado no catálogo.".to_owned(),
        CoreError::UnknownDocumentType(id) => format!("Tipo de documento desconhecido: {id}"),
        CoreError::Io(detail) => format!("Erro ao acessar arquivos: {detail}"),
        CoreError::Database(detail) => format!("Erro no banco de dados: {detail}"),
        CoreError::InvalidField { name, reason } => {
            format!("Campo inválido ({}): {reason}", field_label(name))
        }
    }
}

/// One editable field of the document form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormField {
    pub name: String,
    pub value: String,
    pub required: bool,
}

/// Document type, scan source, parcela and per-type field values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentForm {
    pub type_index: usize,
    pub source_index: usize,
    pub parcela: String,
    pub fields: Vec<FormField>,
    pub focus: usize,
}

impl DocumentForm {
    /// Starts on the first catalog type with the configured scan source.
    pub fn new(configured_source: &str) -> Self {
        let source_index = ScanSourceChoice::parse(configured_source)
            .ok()
            .and_then(|choice| SOURCES.iter().position(|(item, _, _)| *item == choice))
            .unwrap_or(0);
        let mut form = Self {
            type_index: 0,
            source_index,
            parcela: String::new(),
            fields: Vec::new(),
            focus: FOCUS_TYPE,
        };
        form.set_type(0);
        form
    }

    pub fn doc_type(&self) -> &'static DocumentType {
        &DOCUMENT_TYPES[self.type_index]
    }

    pub fn source(&self) -> ScanSourceChoice {
        SOURCES[self.source_index].0
    }

    /// Selects a type and rebuilds the field list, keeping values typed
    /// for fields with the same name.
    pub fn set_type(&mut self, index: usize) {
        self.type_index = index % DOCUMENT_TYPES.len();
        let previous = std::mem::take(&mut self.fields);
        self.fields = form_field_names(self.doc_type())
            .into_iter()
            .map(|(name, required)| {
                let value = previous
                    .iter()
                    .find(|field| field.name == name)
                    .map(|field| field.value.clone())
                    .unwrap_or_default();
                FormField {
                    name,
                    value,
                    required,
                }
            })
            .collect();
        self.focus = self.focus.min(self.row_count() - 1);
    }

    pub fn cycle_type(&mut self, forward: bool) {
        let count = DOCUMENT_TYPES.len();
        let next = if forward {
            (self.type_index + 1) % count
        } else {
            (self.type_index + count - 1) % count
        };
        self.set_type(next);
    }

    pub fn cycle_source(&mut self, forward: bool) {
        let count = SOURCES.len();
        self.source_index = if forward {
            (self.source_index + 1) % count
        } else {
            (self.source_index + count - 1) % count
        };
    }

    pub fn row_count(&self) -> usize {
        FIRST_FIELD_ROW + self.fields.len()
    }

    pub fn focus_next(&mut self) {
        self.focus = (self.focus + 1) % self.row_count();
    }

    pub fn focus_prev(&mut self) {
        let count = self.row_count();
        self.focus = (self.focus + count - 1) % count;
    }

    /// Text buffer under focus, if the focused row is a text input.
    pub fn focused_text_mut(&mut self) -> Option<&mut String> {
        match self.focus {
            FOCUS_TYPE | FOCUS_SOURCE => None,
            FOCUS_PARCELA => Some(&mut self.parcela),
            row => self
                .fields
                .get_mut(row - FIRST_FIELD_ROW)
                .map(|field| &mut field.value),
        }
    }

    /// Non-empty values typed by the operator, as authoritative inputs.
    pub fn user_fields(&self) -> Vec<FieldInput> {
        self.fields
            .iter()
            .filter(|field| !field.value.trim().is_empty())
            .map(|field| FieldInput::user(field.name.clone(), field.value.trim()))
            .collect()
    }

    pub fn parcela(&self) -> Option<String> {
        let parcela = self.parcela.trim();
        (!parcela.is_empty()).then(|| parcela.to_owned())
    }

    /// Clears per-document values, keeping type, source and parcela.
    pub fn clear_values(&mut self) {
        for field in &mut self.fields {
            field.value.clear();
        }
        self.focus = if self.fields.is_empty() {
            FOCUS_TYPE
        } else {
            FIRST_FIELD_ROW
        };
    }
}

/// One field in the review step: the proposal and the operator's value.
#[derive(Debug, Clone, PartialEq)]
pub struct ReviewField {
    pub name: String,
    pub value: String,
    /// Value proposed by the prepare phase (OCR merged under form input).
    pub proposed: String,
    /// Provenance of the proposal (`user`, `ocr`...); empty when none.
    pub source: String,
    pub confidence: f64,
    pub required: bool,
}

impl ReviewField {
    pub fn is_edited(&self) -> bool {
        self.value != self.proposed
    }
}

/// Review state for a prepared (not yet filed) scan.
#[derive(Debug, Clone, PartialEq)]
pub struct Review {
    pub prepared: PreparedScan,
    pub fields: Vec<ReviewField>,
    pub cursor: usize,
}

impl Review {
    /// Lists the type's form fields first, then any extra proposals.
    pub fn new(prepared: PreparedScan, doc_type: &DocumentType) -> Self {
        let mut names = form_field_names(doc_type);
        for proposal in &prepared.proposals {
            if !names.iter().any(|(name, _)| *name == proposal.name) {
                names.push((proposal.name.clone(), false));
            }
        }
        let fields = names
            .into_iter()
            .map(|(name, required)| {
                let proposal = prepared.proposals.iter().find(|field| field.name == name);
                let value = proposal
                    .map(|field| field.value.clone())
                    .unwrap_or_default();
                ReviewField {
                    proposed: value.clone(),
                    value,
                    source: proposal
                        .map(|field| field.source.clone())
                        .unwrap_or_default(),
                    confidence: proposal.map_or(0.0, |field| field.confidence),
                    required,
                    name,
                }
            })
            .collect();
        Self {
            prepared,
            fields,
            cursor: 0,
        }
    }

    /// Values changed by the operator in this step; they override the
    /// proposals when the scan is confirmed.
    pub fn edits(&self) -> Vec<FieldInput> {
        self.fields
            .iter()
            .filter(|field| field.is_edited())
            .map(|field| FieldInput::user(field.name.clone(), field.value.trim()))
            .collect()
    }

    pub fn cursor_next(&mut self) {
        if !self.fields.is_empty() {
            self.cursor = (self.cursor + 1) % self.fields.len();
        }
    }

    pub fn cursor_prev(&mut self) {
        if !self.fields.is_empty() {
            let count = self.fields.len();
            self.cursor = (self.cursor + count - 1) % count;
        }
    }

    pub fn focused_text_mut(&mut self) -> Option<&mut String> {
        self.fields
            .get_mut(self.cursor)
            .map(|field| &mut field.value)
    }
}

/// Error shown to the operator and the screen to return to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErrorState {
    pub message: String,
    pub back: Screen,
}

/// Whole interface state.
pub struct App {
    paths: Paths,
    store: Store,
    pub scanner: ScannerConfig,
    pub screen: Screen,
    pub convenios: Vec<Convenio>,
    pub convenio_cursor: usize,
    pub new_numero: String,
    pub convenio: Option<Convenio>,
    pub form: DocumentForm,
    pub review: Option<Review>,
    pub result: Option<IntakeResult>,
    pub error: Option<ErrorState>,
    /// Short informational message shown in the footer.
    pub notice: Option<String>,
    /// Animation counter advanced by the runner while scanning.
    pub tick: usize,
    pub should_quit: bool,
}

impl App {
    pub fn new(paths: Paths, store: Store, scanner: ScannerConfig) -> agreemly_core::Result<Self> {
        let convenios = store.list_convenios()?;
        let form = DocumentForm::new(&scanner.source);
        Ok(Self {
            paths,
            store,
            scanner,
            screen: Screen::Convenios,
            convenios,
            convenio_cursor: 0,
            new_numero: String::new(),
            convenio: None,
            form,
            review: None,
            result: None,
            error: None,
            notice: None,
            tick: 0,
            should_quit: false,
        })
    }

    /// Root under which new convenio folders are created.
    pub fn convenios_root(&self) -> &std::path::Path {
        &self.paths.convenios_root
    }

    /// Workspace locations used by this session.
    pub fn paths(&self) -> &Paths {
        &self.paths
    }

    /// Catalog store used by this session.
    pub fn store(&self) -> &Store {
        &self.store
    }

    fn show_error(&mut self, message: String, back: Screen) {
        self.error = Some(ErrorState { message, back });
        self.screen = Screen::Error;
    }

    /// Quits, dropping any scan still waiting for review.
    pub fn quit(&mut self) {
        if let Some(review) = self.review.take() {
            let _ = review.prepared.discard();
        }
        self.should_quit = true;
    }

    /// Handles one key press. Returns a scan to start, if any.
    pub fn handle_key(&mut self, key: KeyEvent) -> Option<ScanJob> {
        if key.kind != KeyEventKind::Press {
            return None;
        }
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            self.quit();
            return None;
        }
        match self.screen {
            Screen::Convenios => self.convenios_key(key),
            Screen::NewConvenio => self.new_convenio_key(key),
            Screen::Form => return self.form_key(key),
            Screen::Scanning => {}
            Screen::Review => self.review_key(key),
            Screen::Done => self.done_key(key),
            Screen::Error => self.error_key(key),
        }
        None
    }

    fn convenios_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Char('q') | KeyCode::Esc => self.quit(),
            KeyCode::Up | KeyCode::Char('k') => {
                self.convenio_cursor = self.convenio_cursor.saturating_sub(1);
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if self.convenio_cursor + 1 < self.convenios.len() {
                    self.convenio_cursor += 1;
                }
            }
            KeyCode::Char('n') | KeyCode::Char('a') => {
                self.new_numero.clear();
                self.notice = None;
                self.screen = Screen::NewConvenio;
            }
            KeyCode::Char('r') => {
                let _ = self.reload_convenios();
            }
            KeyCode::Enter => self.select_convenio(),
            _ => {}
        }
    }

    /// Reloads the convenio list; returns `false` (after showing the error
    /// screen) when the catalog could not be read.
    pub fn reload_convenios(&mut self) -> bool {
        match self.store.list_convenios() {
            Ok(convenios) => {
                self.convenios = convenios;
                self.convenio_cursor = self
                    .convenio_cursor
                    .min(self.convenios.len().saturating_sub(1));
                true
            }
            Err(error) => {
                self.show_error(describe_error(&error), Screen::Convenios);
                false
            }
        }
    }

    pub fn select_convenio(&mut self) {
        let Some(convenio) = self.convenios.get(self.convenio_cursor) else {
            self.notice =
                Some("Nenhum convênio cadastrado. Pressione n para adicionar.".to_owned());
            return;
        };
        self.convenio = Some(convenio.clone());
        self.notice = None;
        self.screen = Screen::Form;
    }

    fn new_convenio_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => {
                self.notice = None;
                self.screen = Screen::Convenios;
            }
            KeyCode::Enter => self.create_convenio(),
            KeyCode::Backspace => {
                self.new_numero.pop();
            }
            KeyCode::Char(ch) => self.new_numero.push(ch),
            _ => {}
        }
    }

    /// Registers the typed convenio number, creates its folder tree and
    /// moves on to the document form.
    pub fn create_convenio(&mut self) {
        let numero = self.new_numero.trim().to_owned();
        if numero.is_empty() {
            self.notice = Some("Informe o número do convênio.".to_owned());
            return;
        }
        let folder_name = safe_component(&numero, 60);
        let folder_path = self.paths.convenios_root.join(&folder_name);
        let created = ensure_convenio_tree(&folder_path).and_then(|_| {
            let folder_text = folder_path.to_string_lossy();
            let id = self.store.upsert_convenio(
                &numero,
                DEFAULT_MODALITY,
                "",
                &folder_name,
                &folder_text,
            )?;
            self.store
                .add_audit("convenio", id, "created", &folder_text)?;
            Ok(id)
        });
        match created {
            Ok(id) => {
                if !self.reload_convenios() {
                    return;
                }
                if let Some(index) = self.convenios.iter().position(|item| item.id == id) {
                    self.convenio_cursor = index;
                }
                self.new_numero.clear();
                self.select_convenio();
                self.notice = Some(format!("Convênio {numero} registrado."));
            }
            Err(error) => self.show_error(describe_error(&error), Screen::NewConvenio),
        }
    }

    fn form_key(&mut self, key: KeyEvent) -> Option<ScanJob> {
        match key.code {
            KeyCode::Esc => {
                self.notice = None;
                self.convenio = None;
                self.screen = Screen::Convenios;
            }
            KeyCode::Enter => return self.start_scan(),
            KeyCode::Tab | KeyCode::Down => self.form.focus_next(),
            KeyCode::BackTab | KeyCode::Up => self.form.focus_prev(),
            KeyCode::Left | KeyCode::Right => {
                let forward = key.code == KeyCode::Right;
                match self.form.focus {
                    FOCUS_TYPE => self.form.cycle_type(forward),
                    FOCUS_SOURCE => self.form.cycle_source(forward),
                    _ => {}
                }
            }
            KeyCode::Backspace => {
                if let Some(text) = self.form.focused_text_mut() {
                    text.pop();
                }
            }
            KeyCode::Char(ch) => match self.form.focus {
                FOCUS_TYPE if ch == ' ' => self.form.cycle_type(true),
                FOCUS_SOURCE if ch == ' ' => self.form.cycle_source(true),
                _ => {
                    if let Some(text) = self.form.focused_text_mut() {
                        text.push(ch);
                    }
                }
            },
            _ => {}
        }
        None
    }

    /// Validates the preconditions and builds the scan job.
    pub fn start_scan(&mut self) -> Option<ScanJob> {
        let Some(convenio) = self.convenio.clone() else {
            self.screen = Screen::Convenios;
            return None;
        };
        let Some(device_url) = self
            .scanner
            .device_url
            .clone()
            .filter(|url| !url.trim().is_empty())
        else {
            self.show_error(
                "Nenhum scanner configurado. Defina [scanner] device_url no config.toml do workspace ou a variável AGREEMLY_SCANNER_URL."
                    .to_owned(),
                Screen::Form,
            );
            return None;
        };
        let request = IntakeRequest {
            convenio_id: convenio.id,
            parcela: self.form.parcela(),
            doc_type: self.form.doc_type().id.to_owned(),
            scan: ScanOptions {
                source: self.form.source(),
                dpi: self.scanner.dpi,
                color: self.scanner.color.clone(),
                page_size: self.scanner.page_size.clone(),
            },
            user_fields: self.form.user_fields(),
        };
        self.notice = None;
        self.tick = 0;
        self.screen = Screen::Scanning;
        Some(ScanJob {
            device_url,
            request,
        })
    }

    /// Receives the outcome of the scan worker.
    pub fn on_scan_finished(&mut self, outcome: agreemly_core::Result<PreparedScan>) {
        match outcome {
            Ok(prepared) => {
                let doc_type = self.form.doc_type();
                self.review = Some(Review::new(prepared, doc_type));
                self.screen = Screen::Review;
            }
            Err(error) => self.show_error(describe_error(&error), Screen::Form),
        }
    }

    /// The scan worker stopped without reporting a result.
    pub fn on_scan_lost(&mut self) {
        self.show_error(
            "A digitalização foi interrompida inesperadamente. Tente novamente.".to_owned(),
            Screen::Form,
        );
    }

    fn review_key(&mut self, key: KeyEvent) {
        let Some(review) = self.review.as_mut() else {
            self.screen = Screen::Form;
            return;
        };
        match key.code {
            KeyCode::Esc => self.discard_review(),
            KeyCode::Enter => self.confirm_review(),
            KeyCode::Tab | KeyCode::Down => review.cursor_next(),
            KeyCode::BackTab | KeyCode::Up => review.cursor_prev(),
            KeyCode::Backspace => {
                if let Some(text) = review.focused_text_mut() {
                    text.pop();
                }
            }
            KeyCode::Char(ch) => {
                if let Some(text) = review.focused_text_mut() {
                    text.push(ch);
                }
            }
            _ => {}
        }
    }

    /// Drops the pending scan and returns to the form.
    pub fn discard_review(&mut self) {
        if let Some(review) = self.review.take() {
            let _ = review.prepared.discard();
        }
        self.notice = Some("Digitalização descartada.".to_owned());
        self.screen = Screen::Form;
    }

    /// Files and catalogs the reviewed scan.
    pub fn confirm_review(&mut self) {
        let Some(review) = self.review.as_ref() else {
            return;
        };
        match confirm_scan(&self.store, &review.prepared, review.edits()) {
            Ok(result) => {
                self.review = None;
                self.result = Some(result);
                self.notice = None;
                self.screen = Screen::Done;
            }
            Err(error) => self.show_error(describe_error(&error), Screen::Review),
        }
    }

    fn done_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Char('q') => self.quit(),
            KeyCode::Enter | KeyCode::Char('n') => {
                self.form.clear_values();
                self.result = None;
                self.screen = Screen::Form;
            }
            KeyCode::Esc => {
                self.form.clear_values();
                self.result = None;
                self.convenio = None;
                self.screen = Screen::Convenios;
            }
            _ => {}
        }
    }

    fn error_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Char('q') => self.quit(),
            KeyCode::Enter | KeyCode::Esc => {
                let back = self
                    .error
                    .take()
                    .map_or(Screen::Convenios, |error| error.back);
                self.screen = back;
            }
            _ => {}
        }
    }
}
