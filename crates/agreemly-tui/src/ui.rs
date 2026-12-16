//! Rendering of the intake interface (PT-BR user-facing text).

use agreemly_core::catalog::DOCUMENT_TYPES;
use agreemly_core::filing::safe_component;
use agreemly_core::intake::STATUS_APPROVED;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, List, ListItem, ListState, Paragraph, Wrap};

use crate::app::{
    App, FIRST_FIELD_ROW, FOCUS_PARCELA, FOCUS_SOURCE, FOCUS_TYPE, SOURCES, Screen, field_label,
};

const SPINNER: &[&str] = &["|", "/", "-", "\\"];

fn focus_style(focused: bool) -> Style {
    if focused {
        Style::default()
            .fg(Color::Black)
            .bg(Color::Cyan)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default()
    }
}

fn source_label(source: &str) -> &str {
    match source {
        "user" => "operador",
        "ocr" => "OCR",
        "" => "-",
        other => other,
    }
}

fn input_line<'a>(label: &str, value: &str, focused: bool, required: bool) -> Line<'a> {
    let marker = if required { "*" } else { " " };
    let cursor = if focused { "_" } else { "" };
    Line::from(vec![
        Span::raw(format!("{marker} {label:<18} ")),
        Span::styled(format!("{value}{cursor}"), focus_style(focused)),
    ])
}

/// Draws the whole interface for the current state.
pub fn draw(frame: &mut Frame, app: &App) {
    let [header, body, footer] = Layout::vertical([
        Constraint::Length(3),
        Constraint::Min(5),
        Constraint::Length(3),
    ])
    .areas(frame.area());

    let convenio = app
        .convenio
        .as_ref()
        .map_or_else(|| "nenhum".to_owned(), |item| item.numero.clone());
    let title = Paragraph::new(Line::from(vec![
        Span::styled(
            "Agreemly",
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(format!(
            " | {} | Convênio: {convenio}",
            screen_title(app.screen)
        )),
    ]))
    .block(Block::default().borders(Borders::ALL));
    frame.render_widget(title, header);

    match app.screen {
        Screen::Convenios => draw_convenios(frame, app, body),
        Screen::NewConvenio => draw_new_convenio(frame, app, body),
        Screen::Form => draw_form(frame, app, body),
        Screen::Scanning => draw_scanning(frame, app, body),
        Screen::Review => draw_review(frame, app, body),
        Screen::Done => draw_done(frame, app, body),
        Screen::Error => draw_error(frame, app, body),
    }

    let mut footer_line = vec![Span::styled(
        key_help(app.screen),
        Style::default().fg(Color::DarkGray),
    )];
    if let Some(notice) = &app.notice {
        footer_line.push(Span::raw("  "));
        footer_line.push(Span::styled(
            notice.clone(),
            Style::default().fg(Color::Yellow),
        ));
    }
    frame.render_widget(
        Paragraph::new(Line::from(footer_line)).block(Block::default().borders(Borders::ALL)),
        footer,
    );
}

fn screen_title(screen: Screen) -> &'static str {
    match screen {
        Screen::Convenios => "Convênios",
        Screen::NewConvenio => "Novo convênio",
        Screen::Form => "Novo documento",
        Screen::Scanning => "Digitalizando",
        Screen::Review => "Revisão",
        Screen::Done => "Documento salvo",
        Screen::Error => "Erro",
    }
}

fn key_help(screen: Screen) -> &'static str {
    match screen {
        Screen::Convenios => "↑/↓ mover  Enter selecionar  n novo  r atualizar  q sair",
        Screen::NewConvenio => "Enter salvar  Esc voltar",
        Screen::Form => "Tab/↑/↓ campo  ←/→ alterar tipo/origem  Enter digitalizar  Esc voltar",
        Screen::Scanning => "Aguarde...  Ctrl+C encerra",
        Screen::Review => "Tab/↑/↓ campo  Enter confirmar e salvar  Esc descartar",
        Screen::Done => "Enter/n novo documento  Esc convênios  q sair",
        Screen::Error => "Enter/Esc voltar  q sair",
    }
}

fn draw_convenios(frame: &mut Frame, app: &App, area: Rect) {
    let block = Block::default()
        .borders(Borders::ALL)
        .title(" Selecione o convênio ");
    if app.convenios.is_empty() {
        let text = Paragraph::new("Nenhum convênio cadastrado. Pressione n para adicionar.")
            .block(block)
            .wrap(Wrap { trim: true });
        frame.render_widget(text, area);
        return;
    }
    let items: Vec<ListItem> = app
        .convenios
        .iter()
        .map(|item| ListItem::new(format!("{}  ({})", item.numero, item.folder_path)))
        .collect();
    let list = List::new(items)
        .block(block)
        .highlight_style(focus_style(true))
        .highlight_symbol("> ");
    let mut state = ListState::default().with_selected(Some(app.convenio_cursor));
    frame.render_stateful_widget(list, area, &mut state);
}

fn draw_new_convenio(frame: &mut Frame, app: &App, area: Rect) {
    let numero = app.new_numero.trim();
    let folder = if numero.is_empty() {
        "-".to_owned()
    } else {
        app_folder_preview(app, numero)
    };
    let lines = vec![
        input_line("Número", &app.new_numero, true, true),
        Line::raw(""),
        Line::raw(format!("  Pasta: {folder}")),
        Line::raw("  Modalidade: Outra modalidade (pode ser ajustada depois)"),
    ];
    let paragraph = Paragraph::new(lines).block(
        Block::default()
            .borders(Borders::ALL)
            .title(" Cadastrar convênio "),
    );
    frame.render_widget(paragraph, area);
}

fn app_folder_preview(app: &App, numero: &str) -> String {
    app.convenios_root()
        .join(safe_component(numero, 60))
        .display()
        .to_string()
}

fn draw_form(frame: &mut Frame, app: &App, area: Rect) {
    let [types_area, form_area] =
        Layout::horizontal([Constraint::Length(40), Constraint::Min(30)]).areas(area);

    let items: Vec<ListItem> = DOCUMENT_TYPES
        .iter()
        .map(|item| {
            let beta = if item.beta { " (beta)" } else { "" };
            ListItem::new(format!("{}{beta}", item.label_pt))
        })
        .collect();
    let list = List::new(items)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(" Tipo de documento "),
        )
        .highlight_style(focus_style(app.form.focus == FOCUS_TYPE))
        .highlight_symbol("> ");
    let mut state = ListState::default().with_selected(Some(app.form.type_index));
    frame.render_stateful_widget(list, types_area, &mut state);

    let form = &app.form;
    let doc_type = form.doc_type();
    let mut lines = vec![
        Line::from(vec![
            Span::raw(format!("  {:<18} ", "Tipo")),
            Span::styled(
                format!("< {} >", doc_type.label_pt),
                focus_style(form.focus == FOCUS_TYPE),
            ),
        ]),
        Line::from(vec![
            Span::raw(format!("  {:<18} ", "Origem")),
            Span::styled(
                format!("< {} >", SOURCES[form.source_index].2),
                focus_style(form.focus == FOCUS_SOURCE),
            ),
        ]),
        input_line(
            "Parcela (opcional)",
            &form.parcela,
            form.focus == FOCUS_PARCELA,
            false,
        ),
    ];
    for (index, field) in form.fields.iter().enumerate() {
        lines.push(input_line(
            &field_label(&field.name),
            &field.value,
            form.focus == FIRST_FIELD_ROW + index,
            field.required,
        ));
    }
    let required = if doc_type.required_fields.is_empty() {
        "nenhum".to_owned()
    } else {
        doc_type
            .required_fields
            .iter()
            .map(|name| field_label(name))
            .collect::<Vec<_>>()
            .join(", ")
    };
    lines.push(Line::raw(""));
    lines.push(Line::raw(format!(
        "  Pasta: {}",
        doc_type.folder_modelo.unwrap_or("raiz do convênio")
    )));
    lines.push(Line::raw(format!("  Obrigatórios: {required}")));
    if doc_type.beta {
        lines.push(Line::styled(
            "  Tipo em beta: o documento será salvo para revisão.",
            Style::default().fg(Color::Yellow),
        ));
    }
    lines.push(Line::raw(""));
    lines.push(Line::raw(format!(
        "  Scanner: {}",
        app.scanner
            .device_url
            .as_deref()
            .unwrap_or("não configurado")
    )));
    lines.push(Line::raw(format!(
        "  DPI: {}  Cor: {}  Papel: {}",
        app.scanner.dpi, app.scanner.color, app.scanner.page_size
    )));
    lines.push(Line::raw("  * campo obrigatório"));
    let paragraph = Paragraph::new(lines).block(
        Block::default()
            .borders(Borders::ALL)
            .title(" Dados do documento "),
    );
    frame.render_widget(paragraph, form_area);
}

fn draw_scanning(frame: &mut Frame, app: &App, area: Rect) {
    let spinner = SPINNER[app.tick % SPINNER.len()];
    let lines = vec![
        Line::raw(""),
        Line::raw(format!(
            "  {spinner} Digitalizando {}...",
            app.form.doc_type().label_pt
        )),
        Line::raw(""),
        Line::raw("  Aguarde o scanner terminar. O documento ainda não foi salvo."),
    ];
    frame.render_widget(
        Paragraph::new(lines).block(Block::default().borders(Borders::ALL)),
        area,
    );
}

fn draw_review(frame: &mut Frame, app: &App, area: Rect) {
    let Some(review) = &app.review else {
        return;
    };
    let mut lines = vec![
        Line::raw(format!(
            "  {} | {} página(s) digitalizada(s)",
            app.form.doc_type().label_pt,
            review.prepared.page_count
        )),
        Line::raw("  Confira e corrija os valores antes de salvar."),
        Line::raw(""),
    ];
    for (index, field) in review.fields.iter().enumerate() {
        let focused = index == review.cursor;
        let origin = if field.is_edited() {
            "editado".to_owned()
        } else if field.source.is_empty() {
            "-".to_owned()
        } else {
            format!(
                "{} {:.0}%",
                source_label(&field.source),
                field.confidence * 100.0
            )
        };
        let mut line = input_line(
            &field_label(&field.name),
            &field.value,
            focused,
            field.required,
        );
        line.spans.push(Span::styled(
            format!("  [{origin}]"),
            Style::default().fg(Color::DarkGray),
        ));
        lines.push(line);
    }
    if review.fields.is_empty() {
        lines.push(Line::raw("  Este tipo não possui campos a revisar."));
    }
    frame.render_widget(
        Paragraph::new(lines).block(
            Block::default()
                .borders(Borders::ALL)
                .title(" Revisão dos campos "),
        ),
        area,
    );
}

fn draw_done(frame: &mut Frame, app: &App, area: Rect) {
    let Some(result) = &app.result else {
        return;
    };
    let approved = result.status == STATUS_APPROVED;
    let status_style = if approved {
        Style::default().fg(Color::Green)
    } else {
        Style::default().fg(Color::Yellow)
    };
    let mut lines = vec![
        Line::raw(format!("  Documento {} salvo.", result.document_id)),
        Line::raw(format!("  Arquivo: {}", result.file_path.display())),
        Line::from(vec![
            Span::raw("  Status: "),
            Span::styled(result.status.clone(), status_style),
        ]),
        Line::raw(format!("  Páginas: {}", result.page_count)),
    ];
    let warning = Style::default().fg(Color::Yellow);
    if !result.missing_required.is_empty() {
        let names: Vec<String> = result
            .missing_required
            .iter()
            .map(|name| field_label(name))
            .collect();
        lines.push(Line::styled(
            format!(
                "  Atenção: campos obrigatórios ausentes: {}",
                names.join(", ")
            ),
            warning,
        ));
    }
    if !result.invalid_fields.is_empty() {
        let names: Vec<String> = result
            .invalid_fields
            .iter()
            .map(|name| field_label(name))
            .collect();
        lines.push(Line::styled(
            format!("  Atenção: campos inválidos: {}", names.join(", ")),
            warning,
        ));
    }
    if !approved {
        lines.push(Line::styled(
            "  O documento foi salvo e marcado para revisão.",
            warning,
        ));
    }
    frame.render_widget(
        Paragraph::new(lines)
            .block(Block::default().borders(Borders::ALL).title(" Resultado "))
            .wrap(Wrap { trim: false }),
        area,
    );
}

fn draw_error(frame: &mut Frame, app: &App, area: Rect) {
    let message = app
        .error
        .as_ref()
        .map_or("Erro desconhecido.", |error| error.message.as_str());
    frame.render_widget(
        Paragraph::new(message.to_owned())
            .style(Style::default().fg(Color::Red))
            .block(Block::default().borders(Borders::ALL).title(" Erro "))
            .wrap(Wrap { trim: true }),
        area,
    );
}
