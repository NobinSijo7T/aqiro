use crate::fonts::{
    broad_sans_family, mono_bold_family, mono_bold_italic_family, mono_family, mono_italic_family,
    mono_medium_family, serif_family,
};
use crate::theme::ThemePalette;
use egui::{CornerRadius, FontId, Margin, Pos2, RichText, Stroke, Vec2};

pub enum MarkdownAction {
    OpenUrl(String),
    CopyCode(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct InlineStyle {
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InlineSpan {
    pub text: String,
    pub style: InlineStyle,
    pub link_url: Option<String>,
}

pub fn render_markdown(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    raw: &str,
    max_width: f32,
) -> Option<MarkdownAction> {
    let mut action = None;
    let content_w = max_width.max(180.0);
    let blocks = parse_blocks(raw);

    ui.allocate_ui_with_layout(
        Vec2::new(content_w, 0.0),
        egui::Layout::top_down(egui::Align::LEFT),
        |ui| {
            ui.set_width(content_w);
            ui.set_max_width(content_w);

            for (block_idx, block) in blocks.into_iter().enumerate() {
                match block {
                    Block::Heading { level, text } => {
                        let size = match level {
                            1 => 21.0,
                            2 => 18.0,
                            3 => 15.5,
                            _ => 14.0,
                        };
                        ui.add_space(6.0);
                        let spans = parse_inline(&text);
                        if let Some(url) =
                            render_inline_job(ui, palette, &spans, content_w, Some(size))
                        {
                            action = Some(MarkdownAction::OpenUrl(url));
                        }
                        ui.add_space(3.0);
                    }
                    Block::Rule => {
                        ui.add_space(6.0);
                        let rect = ui.available_rect_before_wrap();
                        ui.painter().line_segment(
                            [
                                Pos2::new(rect.left(), rect.top()),
                                Pos2::new(rect.left() + content_w, rect.top()),
                            ],
                            Stroke::new(1.0, palette.rule),
                        );
                        ui.add_space(8.0);
                    }
                    Block::Blockquote(text) => {
                        ui.add_space(4.0);
                        let spans = parse_inline(&text);
                        let quote_w = (content_w - 18.0).max(120.0);
                        egui::Frame::new()
                            .fill(palette.parchment)
                            .stroke(Stroke::new(1.0, palette.rule))
                            .corner_radius(CornerRadius::ZERO)
                            .inner_margin(Margin::symmetric(12, 8))
                            .show(ui, |ui| {
                                ui.set_width(quote_w);
                                ui.set_max_width(quote_w);
                                if let Some(url) =
                                    render_inline_job(ui, palette, &spans, quote_w, None)
                                {
                                    action = Some(MarkdownAction::OpenUrl(url));
                                }
                            });
                        ui.add_space(4.0);
                    }
                    Block::Code { lang, code } => {
                        ui.add_space(4.0);
                        let inner_code_w = (content_w - 22.0).max(140.0);
                        egui::Frame::new()
                            .fill(palette.parchment)
                            .stroke(palette.hairline_stroke())
                            .corner_radius(CornerRadius::ZERO)
                            .inner_margin(Margin::same(10))
                            .show(ui, |ui| {
                                ui.set_width(inner_code_w);
                                ui.set_max_width(inner_code_w);
                                ui.horizontal(|ui| {
                                    let label = if lang.is_empty() {
                                        "CODE"
                                    } else {
                                        lang.as_str()
                                    };
                                    ui.label(
                                        RichText::new(label.to_ascii_uppercase())
                                            .font(FontId::new(10.5, broad_sans_family()))
                                            .color(palette.accent_ink),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            let btn = egui::Button::new(
                                                RichText::new("COPY")
                                                    .font(FontId::new(10.5, mono_medium_family()))
                                                    .color(palette.capsule_alt_ink),
                                            )
                                            .fill(palette.capsule_alt_bg)
                                            .stroke(palette.hairline_stroke())
                                            .corner_radius(palette.capsule_radius)
                                            .min_size(Vec2::new(48.0, 20.0));
                                            if ui.add(btn).clicked() {
                                                action =
                                                    Some(MarkdownAction::CopyCode(code.clone()));
                                            }
                                        },
                                    );
                                });
                                ui.add_space(4.0);
                                egui::ScrollArea::horizontal()
                                    .id_salt(("md_code_hscroll", block_idx, code.len()))
                                    .max_width(inner_code_w)
                                    .auto_shrink([false, true])
                                    .show(ui, |ui| {
                                        render_code_lines(ui, palette, &code);
                                    });
                            });
                        ui.add_space(4.0);
                    }
                    Block::ListItem {
                        indent,
                        bullet,
                        text,
                    } => {
                        let indent_px = (indent as f32).min(3.0) * 14.0;
                        let bullet_w = (bullet.chars().count() as f32 * 8.0 + 10.0).max(20.0);
                        let body_w = (content_w - indent_px - bullet_w - 6.0).max(120.0);

                        ui.horizontal(|ui| {
                            ui.set_max_width(content_w);
                            if indent_px > 0.0 {
                                ui.add_space(indent_px);
                            }
                            ui.allocate_ui_with_layout(
                                Vec2::new(bullet_w, 18.0),
                                egui::Layout::left_to_right(egui::Align::TOP),
                                |ui| {
                                    ui.label(
                                        RichText::new(&bullet)
                                            .font(FontId::new(12.5, mono_bold_family()))
                                            .color(palette.accent_ink),
                                    );
                                },
                            );
                            ui.allocate_ui_with_layout(
                                Vec2::new(body_w, 0.0),
                                egui::Layout::top_down(egui::Align::LEFT),
                                |ui| {
                                    ui.set_width(body_w);
                                    ui.set_max_width(body_w);
                                    let spans = parse_inline(&text);
                                    if let Some(url) =
                                        render_inline_job(ui, palette, &spans, body_w, None)
                                    {
                                        action = Some(MarkdownAction::OpenUrl(url));
                                    }
                                },
                            );
                        });
                        ui.add_space(3.0);
                    }
                    Block::Table { headers, rows } => {
                        ui.add_space(4.0);
                        let inner_table_w = (content_w - 20.0).max(160.0);
                        egui::Frame::new()
                            .fill(palette.parchment)
                            .stroke(palette.hairline_stroke())
                            .corner_radius(CornerRadius::ZERO)
                            .inner_margin(Margin::same(8))
                            .show(ui, |ui| {
                                ui.set_width(inner_table_w);
                                ui.set_max_width(inner_table_w);
                                egui::ScrollArea::horizontal()
                                    .id_salt(("md_table_scroll", block_idx))
                                    .max_width(inner_table_w)
                                    .auto_shrink([false, true])
                                    .show(ui, |ui| {
                                        egui::Grid::new(("md_table_grid", block_idx))
                                            .striped(true)
                                            .spacing([14.0, 6.0])
                                            .show(ui, |ui| {
                                                for h in &headers {
                                                    ui.label(
                                                        RichText::new(strip_markdown_markers(h))
                                                            .font(FontId::new(
                                                                11.5,
                                                                mono_bold_family(),
                                                            ))
                                                            .color(palette.ink),
                                                    );
                                                }
                                                ui.end_row();
                                                for row in &rows {
                                                    for cell in row {
                                                        ui.label(
                                                            RichText::new(strip_markdown_markers(
                                                                cell,
                                                            ))
                                                            .font(FontId::new(11.5, mono_family()))
                                                            .color(palette.ink),
                                                        );
                                                    }
                                                    ui.end_row();
                                                }
                                            });
                                    });
                            });
                        ui.add_space(4.0);
                    }
                    Block::Paragraph(text) => {
                        let spans = parse_inline(&text);
                        if let Some(url) = render_inline_job(ui, palette, &spans, content_w, None) {
                            action = Some(MarkdownAction::OpenUrl(url));
                        }
                        ui.add_space(5.0);
                    }
                }
            }
        },
    );

    action
}

fn render_inline_job(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    spans: &[InlineSpan],
    max_width: f32,
    heading_size: Option<f32>,
) -> Option<String> {
    let mut job = egui::text::LayoutJob {
        wrap: egui::text::TextWrapping {
            max_width: max_width.max(120.0),
            break_anywhere: false,
            ..Default::default()
        },
        ..Default::default()
    };

    let base_size = heading_size.unwrap_or(12.5);
    let mut links: Vec<(String, String)> = Vec::new();

    for span in spans {
        if span.text.is_empty() {
            continue;
        }
        let family = if let Some(url) = &span.link_url {
            if !links.iter().any(|(_, u)| u == url) {
                links.push((span.text.clone(), url.clone()));
            }
            if span.style.bold {
                mono_bold_family()
            } else {
                mono_medium_family()
            }
        } else if heading_size.is_some() {
            if span.style.code {
                mono_medium_family()
            } else {
                serif_family()
            }
        } else {
            match (span.style.bold, span.style.italic, span.style.code) {
                (_, _, true) => mono_medium_family(),
                (true, true, false) => mono_bold_italic_family(),
                (true, false, false) => mono_bold_family(),
                (false, true, false) => mono_italic_family(),
                (false, false, false) => mono_family(),
            }
        };

        let mut fmt = egui::TextFormat {
            font_id: FontId::new(
                if span.style.code && heading_size.is_none() {
                    11.5
                } else {
                    base_size
                },
                family,
            ),
            color: if span.link_url.is_some() || span.style.code {
                palette.terracotta
            } else {
                palette.ink
            },
            ..Default::default()
        };
        if span.style.code {
            fmt.background = palette.parchment;
        }
        if span.link_url.is_some() {
            fmt.underline = Stroke::new(1.0, palette.terracotta);
        }

        job.append(&span.text, 0.0, fmt);
    }

    if job.is_empty() {
        return None;
    }

    ui.add(egui::Label::new(job).selectable(true));

    let mut clicked = None;
    if !links.is_empty() {
        ui.add_space(2.0);
        ui.allocate_ui_with_layout(
            Vec2::new(max_width.max(120.0), 0.0),
            egui::Layout::left_to_right(egui::Align::Center).with_main_wrap(true),
            |ui| {
                ui.set_max_width(max_width.max(120.0));
                for (label, url) in links {
                    let short = truncate_label(&label, 38);
                    let resp = ui
                        .add(
                            egui::Button::new(
                                RichText::new(format!("↗ {short}"))
                                    .font(FontId::new(10.5, mono_medium_family()))
                                    .color(palette.accent_ink),
                            )
                            .fill(palette.capsule_alt_bg)
                            .stroke(palette.hairline_stroke())
                            .corner_radius(palette.capsule_radius)
                            .min_size(Vec2::new(0.0, 22.0)),
                        )
                        .on_hover_text(&url);
                    if resp.clicked() {
                        clicked = Some(url);
                    }
                }
            },
        );
    }
    clicked
}

#[derive(Debug, PartialEq, Eq)]
pub enum Block {
    Heading {
        level: u8,
        text: String,
    },
    Rule,
    Blockquote(String),
    Code {
        lang: String,
        code: String,
    },
    ListItem {
        indent: usize,
        bullet: String,
        text: String,
    },
    Table {
        headers: Vec<String>,
        rows: Vec<Vec<String>>,
    },
    Paragraph(String),
}

pub fn parse_blocks(raw: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut in_code = false;
    let mut code_lang = String::new();
    let mut code_lines = Vec::new();
    let mut para_lines: Vec<String> = Vec::new();
    let lines: Vec<&str> = raw.lines().collect();
    let mut idx = 0;

    let flush_para = |para_lines: &mut Vec<String>, blocks: &mut Vec<Block>| {
        if !para_lines.is_empty() {
            blocks.push(Block::Paragraph(para_lines.join(" ")));
            para_lines.clear();
        }
    };

    while idx < lines.len() {
        let line = lines[idx];
        let trimmed_end = line.trim_end();

        if let Some(rest) = trimmed_end.trim_start().strip_prefix("```") {
            if in_code {
                blocks.push(Block::Code {
                    lang: std::mem::take(&mut code_lang),
                    code: code_lines.join("\n"),
                });
                code_lines.clear();
                in_code = false;
            } else {
                flush_para(&mut para_lines, &mut blocks);
                code_lang = rest.trim().to_string();
                in_code = true;
            }
            idx += 1;
            continue;
        }

        if in_code {
            code_lines.push(line.to_string());
            idx += 1;
            continue;
        }

        let leading_spaces = line.chars().take_while(|c| *c == ' ').count();
        let t = trimmed_end.trim();

        if t.is_empty() {
            flush_para(&mut para_lines, &mut blocks);
            idx += 1;
            continue;
        }

        // Markdown table detection: header row + |---| separator row
        if t.starts_with('|') && idx + 1 < lines.len() && is_table_separator(lines[idx + 1].trim())
        {
            flush_para(&mut para_lines, &mut blocks);
            let headers = split_table_row(t);
            idx += 2;
            let mut rows = Vec::new();
            while idx < lines.len() {
                let row_t = lines[idx].trim();
                if !row_t.starts_with('|') {
                    break;
                }
                rows.push(split_table_row(row_t));
                idx += 1;
            }
            blocks.push(Block::Table { headers, rows });
            continue;
        }

        if is_horizontal_rule(t) {
            flush_para(&mut para_lines, &mut blocks);
            blocks.push(Block::Rule);
            idx += 1;
            continue;
        }

        if let Some((level, htext)) = parse_heading(t) {
            flush_para(&mut para_lines, &mut blocks);
            blocks.push(Block::Heading {
                level,
                text: htext.to_string(),
            });
            idx += 1;
            continue;
        }

        if let Some(q) = t.strip_prefix("> ") {
            flush_para(&mut para_lines, &mut blocks);
            let mut q_parts = vec![q.trim().to_string()];
            while idx + 1 < lines.len() {
                let next_t = lines[idx + 1].trim();
                if let Some(nq) = next_t.strip_prefix("> ") {
                    q_parts.push(nq.trim().to_string());
                    idx += 1;
                } else {
                    break;
                }
            }
            blocks.push(Block::Blockquote(q_parts.join(" ")));
            idx += 1;
            continue;
        }

        if let Some((bullet, item_start)) = parse_list_prefix(t) {
            flush_para(&mut para_lines, &mut blocks);
            let mut item_parts = vec![item_start.to_string()];
            while idx + 1 < lines.len() {
                let next_line = lines[idx + 1];
                let next_t = next_line.trim();
                if next_t.is_empty()
                    || next_t.starts_with("```")
                    || parse_heading(next_t).is_some()
                    || parse_list_prefix(next_t).is_some()
                    || next_t.starts_with("> ")
                    || is_horizontal_rule(next_t)
                {
                    break;
                }
                // Join indented continuation lines belonging to this list item
                if next_line.starts_with(' ') || next_line.starts_with('\t') {
                    item_parts.push(next_t.to_string());
                    idx += 1;
                } else {
                    break;
                }
            }
            blocks.push(Block::ListItem {
                indent: leading_spaces / 2,
                bullet,
                text: item_parts.join(" "),
            });
            idx += 1;
            continue;
        }

        para_lines.push(t.to_string());
        idx += 1;
    }

    if in_code && !code_lines.is_empty() {
        blocks.push(Block::Code {
            lang: code_lang,
            code: code_lines.join("\n"),
        });
    } else {
        flush_para(&mut para_lines, &mut blocks);
    }

    blocks
}

fn is_horizontal_rule(line: &str) -> bool {
    let stripped: String = line.chars().filter(|c| !c.is_whitespace()).collect();
    if stripped.len() < 3 {
        return false;
    }
    stripped.chars().all(|c| c == '-')
        || stripped.chars().all(|c| c == '*')
        || stripped.chars().all(|c| c == '_')
}

fn parse_heading(line: &str) -> Option<(u8, &str)> {
    let hashes = line.chars().take_while(|c| *c == '#').count();
    if (1..=6).contains(&hashes) {
        let rest = &line[hashes..];
        if let Some(after) = rest.strip_prefix(' ') {
            let text = after.trim();
            if !text.is_empty() {
                return Some((hashes as u8, text));
            }
        }
    }
    None
}

fn parse_list_prefix(line: &str) -> Option<(String, &str)> {
    if let Some(rest) = line
        .strip_prefix("- ")
        .or_else(|| line.strip_prefix("* "))
        .or_else(|| line.strip_prefix("+ "))
    {
        return Some(("•".to_string(), rest.trim()));
    }
    if let Some(dot) = line.find(". ") {
        let num = &line[..dot];
        if !num.is_empty() && num.len() <= 4 && num.chars().all(|c| c.is_ascii_digit()) {
            return Some((format!("{num}."), line[dot + 2..].trim()));
        }
    }
    if let Some(paren) = line.find(") ") {
        let num = &line[..paren];
        if !num.is_empty() && num.len() <= 4 && num.chars().all(|c| c.is_ascii_digit()) {
            return Some((format!("{num}."), line[paren + 2..].trim()));
        }
    }
    None
}

fn is_table_separator(line: &str) -> bool {
    line.starts_with('|')
        && line.contains('-')
        && line
            .chars()
            .all(|c| matches!(c, '|' | '-' | ':' | ' ' | '\t'))
}

fn split_table_row(line: &str) -> Vec<String> {
    let trimmed = line.trim().trim_matches('|');
    trimmed
        .split('|')
        .map(|cell| cell.trim().to_string())
        .collect()
}

fn render_code_lines(ui: &mut egui::Ui, palette: &ThemePalette, code: &str) {
    let mut job = egui::text::LayoutJob::default();
    let base_fmt = egui::TextFormat {
        font_id: FontId::new(11.5, mono_family()),
        color: palette.ink,
        ..Default::default()
    };
    let comment_fmt = egui::TextFormat {
        font_id: FontId::new(11.5, mono_italic_family()),
        color: palette.ink_muted,
        ..Default::default()
    };
    let kw_fmt = egui::TextFormat {
        font_id: FontId::new(11.5, mono_bold_family()),
        color: palette.terracotta,
        ..Default::default()
    };

    for (idx, line) in code.lines().enumerate() {
        if idx > 0 {
            job.append("\n", 0.0, base_fmt.clone());
        }
        let trimmed = line.trim_start();
        if trimmed.starts_with("//") || trimmed.starts_with('#') {
            job.append(line, 0.0, comment_fmt.clone());
            continue;
        }
        for token in line.split_inclusive(' ') {
            let word = token.trim();
            let fmt = if matches!(
                word,
                "fn" | "let"
                    | "mut"
                    | "pub"
                    | "struct"
                    | "enum"
                    | "impl"
                    | "match"
                    | "if"
                    | "else"
                    | "for"
                    | "while"
                    | "return"
                    | "use"
                    | "mod"
                    | "async"
                    | "await"
                    | "def"
                    | "class"
                    | "import"
                    | "from"
                    | "const"
                    | "function"
            ) {
                kw_fmt.clone()
            } else {
                base_fmt.clone()
            };
            job.append(token, 0.0, fmt);
        }
    }
    ui.add(egui::Label::new(job).selectable(true));
}

pub fn parse_inline(input: &str) -> Vec<InlineSpan> {
    let mut out = Vec::new();
    parse_inline_with_style(input, InlineStyle::default(), None, &mut out);
    merge_adjacent_spans(&mut out);
    out
}

fn push_span(
    out: &mut Vec<InlineSpan>,
    text: String,
    style: InlineStyle,
    link_url: Option<String>,
) {
    if text.is_empty() {
        return;
    }
    out.push(InlineSpan {
        text,
        style,
        link_url,
    });
}

fn merge_adjacent_spans(spans: &mut Vec<InlineSpan>) {
    let mut merged: Vec<InlineSpan> = Vec::with_capacity(spans.len());
    for s in spans.drain(..) {
        if let Some(prev) = merged.last_mut()
            && prev.style == s.style
            && prev.link_url == s.link_url
        {
            prev.text.push_str(&s.text);
        } else {
            merged.push(s);
        }
    }
    *spans = merged;
}

fn parse_inline_with_style(
    mut rest: &str,
    style: InlineStyle,
    link_url: Option<&str>,
    out: &mut Vec<InlineSpan>,
) {
    while !rest.is_empty() {
        let next_special = [
            rest.find('\\').map(|i| (i, '\\')),
            rest.find('`').map(|i| (i, '`')),
            rest.find("***").map(|i| (i, '3')),
            rest.find("___").map(|i| (i, '4')),
            rest.find("**").map(|i| (i, 'B')),
            rest.find("__").map(|i| (i, 'U')),
            find_single_emphasis(rest, '*').map(|i| (i, '*')),
            find_single_emphasis(rest, '_').map(|i| (i, '_')),
            (link_url.is_none())
                .then(|| rest.find('['))
                .flatten()
                .map(|i| (i, '[')),
            (link_url.is_none())
                .then(|| rest.find("https://").or_else(|| rest.find("http://")))
                .flatten()
                .map(|i| (i, 'h')),
        ]
        .into_iter()
        .flatten()
        .min_by_key(|(i, _)| *i);

        let Some((idx, kind)) = next_special else {
            push_span(out, rest.to_string(), style, link_url.map(str::to_string));
            break;
        };

        if idx > 0 {
            push_span(
                out,
                rest[..idx].to_string(),
                style,
                link_url.map(str::to_string),
            );
            rest = &rest[idx..];
            continue;
        }

        match kind {
            '\\' => {
                let mut chars = rest[1..].chars();
                if let Some(ch) = chars.next() {
                    push_span(out, ch.to_string(), style, link_url.map(str::to_string));
                    rest = &rest[1 + ch.len_utf8()..];
                    continue;
                }
            }
            '`' => {
                if let Some(end) = rest[1..].find('`') {
                    let code_txt = &rest[1..1 + end];
                    if !code_txt.trim().is_empty() {
                        push_span(
                            out,
                            code_txt.to_string(),
                            InlineStyle {
                                code: true,
                                ..style
                            },
                            link_url.map(str::to_string),
                        );
                    }
                    rest = &rest[1 + end + 1..];
                    continue;
                }
            }
            '3' => {
                if let Some(end) = find_closing_marker(&rest[3..], "***") {
                    let inner = &rest[3..3 + end];
                    parse_delimited_inner(
                        inner,
                        InlineStyle {
                            bold: true,
                            italic: true,
                            ..style
                        },
                        link_url,
                        out,
                    );
                    rest = &rest[3 + end + 3..];
                    continue;
                }
            }
            '4' => {
                if let Some(end) = find_closing_marker(&rest[3..], "___") {
                    let inner = &rest[3..3 + end];
                    parse_delimited_inner(
                        inner,
                        InlineStyle {
                            bold: true,
                            italic: true,
                            ..style
                        },
                        link_url,
                        out,
                    );
                    rest = &rest[3 + end + 3..];
                    continue;
                }
            }
            'B' => {
                if let Some(end) = find_closing_marker(&rest[2..], "**") {
                    let inner = &rest[2..2 + end];
                    parse_delimited_inner(
                        inner,
                        InlineStyle {
                            bold: true,
                            ..style
                        },
                        link_url,
                        out,
                    );
                    rest = &rest[2 + end + 2..];
                    continue;
                }
                // Unclosed trailing `**`: omit stray empty `**` (or whitespace `** **`),
                // or bold streaming tail if non-empty text follows it.
                let tail = &rest[2..];
                if tail.trim().is_empty() {
                    if !tail.is_empty() {
                        push_span(out, tail.to_string(), style, link_url.map(str::to_string));
                    }
                    break;
                }
                parse_delimited_inner(
                    tail,
                    InlineStyle {
                        bold: true,
                        ..style
                    },
                    link_url,
                    out,
                );
                break;
            }
            'U' => {
                if let Some(end) = find_closing_marker(&rest[2..], "__") {
                    let inner = &rest[2..2 + end];
                    parse_delimited_inner(
                        inner,
                        InlineStyle {
                            bold: true,
                            ..style
                        },
                        link_url,
                        out,
                    );
                    rest = &rest[2 + end + 2..];
                    continue;
                }
            }
            '*' => {
                if let Some(end) = find_closing_single(rest, '*') {
                    let inner = &rest[1..1 + end];
                    parse_delimited_inner(
                        inner,
                        InlineStyle {
                            italic: true,
                            ..style
                        },
                        link_url,
                        out,
                    );
                    rest = &rest[1 + end + 1..];
                    continue;
                }
            }
            '_' => {
                if let Some(end) = find_closing_single(rest, '_') {
                    let inner = &rest[1..1 + end];
                    parse_delimited_inner(
                        inner,
                        InlineStyle {
                            italic: true,
                            ..style
                        },
                        link_url,
                        out,
                    );
                    rest = &rest[1 + end + 1..];
                    continue;
                }
            }
            '[' => {
                if let Some((label, url, consumed)) = parse_markdown_link(rest) {
                    parse_inline_with_style(label, style, Some(url), out);
                    rest = &rest[consumed..];
                    continue;
                }
            }
            'h' => {
                let end = rest
                    .find(|c: char| c.is_whitespace() || matches!(c, ')' | ']' | ',' | '>' | '"'))
                    .unwrap_or(rest.len());
                let url = rest[..end].trim_end_matches(['.', ';', ':']);
                if !url.is_empty() {
                    let actual_end = url.len();
                    push_span(out, url.to_string(), style, Some(url.to_string()));
                    rest = &rest[actual_end..];
                    continue;
                }
            }
            _ => {}
        }

        let mut chars = rest.chars();
        if let Some(ch) = chars.next() {
            push_span(out, ch.to_string(), style, link_url.map(str::to_string));
            rest = &rest[ch.len_utf8()..];
        } else {
            break;
        }
    }
}

fn parse_delimited_inner(
    inner: &str,
    emph_style: InlineStyle,
    link_url: Option<&str>,
    out: &mut Vec<InlineSpan>,
) {
    if inner.trim().is_empty() {
        // Avoid blank/invisible bold boxes when LLM emits `** **` or trailing spaces
        if !inner.is_empty() {
            push_span(
                out,
                " ".to_string(),
                InlineStyle {
                    bold: false,
                    italic: false,
                    code: emph_style.code,
                },
                link_url.map(str::to_string),
            );
        }
        return;
    }
    parse_inline_with_style(inner, emph_style, link_url, out);
}

fn find_closing_marker(haystack: &str, marker: &str) -> Option<usize> {
    haystack.find(marker)
}

fn find_single_emphasis(haystack: &str, marker: char) -> Option<usize> {
    let bytes = haystack.as_bytes();
    let m = marker as u8;
    for i in 0..bytes.len() {
        if bytes[i] != m {
            continue;
        }
        let prev_same = i > 0 && bytes[i - 1] == m;
        let next_same = i + 1 < bytes.len() && bytes[i + 1] == m;
        if prev_same || next_same {
            continue;
        }
        // For `_`, skip intra-word snake_case underscores
        if marker == '_' && i > 0 && (bytes[i - 1] as char).is_ascii_alphanumeric() {
            continue;
        }
        // Opening marker cannot be followed immediately by whitespace
        if i + 1 < bytes.len() && !(bytes[i + 1] as char).is_whitespace() {
            return Some(i);
        }
    }
    None
}

fn find_closing_single(rest: &str, marker: char) -> Option<usize> {
    let inner = &rest[1..];
    let bytes = inner.as_bytes();
    let m = marker as u8;
    for i in 0..bytes.len() {
        if bytes[i] != m {
            continue;
        }
        let prev_same = i > 0 && bytes[i - 1] == m;
        let next_same = i + 1 < bytes.len() && bytes[i + 1] == m;
        if prev_same || next_same {
            continue;
        }
        // Closing marker cannot be preceded by whitespace
        if i > 0 && !(bytes[i - 1] as char).is_whitespace() {
            if marker == '_'
                && i + 1 < bytes.len()
                && (bytes[i + 1] as char).is_ascii_alphanumeric()
            {
                continue;
            }
            return Some(i);
        }
    }
    None
}

fn parse_markdown_link(rest: &str) -> Option<(&str, &str, usize)> {
    if !rest.starts_with('[') {
        return None;
    }
    // Find matching closing `]` allowing nested `[...]` if balanced
    let bytes = rest.as_bytes();
    let mut depth = 0usize;
    let mut bracket_close = None;
    for (i, &b) in bytes.iter().enumerate() {
        match b {
            b'[' => depth += 1,
            b']' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    bracket_close = Some(i);
                    break;
                }
            }
            _ => {}
        }
    }
    let close_b = bracket_close?;
    if !rest[close_b + 1..].starts_with('(') {
        return None;
    }
    let url_start = close_b + 2;
    let mut paren_depth = 1usize;
    let mut close_p = None;
    for (offset, &b) in bytes[url_start..].iter().enumerate() {
        match b {
            b'(' => paren_depth += 1,
            b')' => {
                paren_depth -= 1;
                if paren_depth == 0 {
                    close_p = Some(url_start + offset);
                    break;
                }
            }
            b'\n' | b'\r' => return None,
            _ => {}
        }
    }
    let close_p = close_p?;
    let label = &rest[1..close_b];
    let url = rest[url_start..close_p].trim();
    if url.starts_with("https://") || url.starts_with("http://") {
        Some((label, url, close_p + 1))
    } else {
        None
    }
}

fn strip_markdown_markers(raw: &str) -> String {
    parse_inline(raw)
        .into_iter()
        .map(|s| s.text)
        .collect::<String>()
}

fn truncate_label(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        return s.to_string();
    }
    let keep: String = s.chars().take(max_chars.saturating_sub(1)).collect();
    format!("{keep}…")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_bold_italic_and_never_leaves_empty_bold_markers() {
        let spans = parse_inline("Hello **World** and ** ** and __again__ and *soft* end.");
        let joined: String = spans.iter().map(|s| s.text.as_str()).collect();
        assert!(!joined.contains("**"), "raw ** leaked in: {joined:?}");
        assert!(!joined.contains("__"), "raw __ leaked in: {joined:?}");
        assert!(
            spans.iter().any(|s| s.style.bold && s.text == "World"),
            "missing bold World span: {spans:?}"
        );
        assert!(
            spans.iter().any(|s| s.style.italic && s.text == "soft"),
            "missing italic soft span: {spans:?}"
        );
    }

    #[test]
    fn parses_links_and_nested_bold_links_cleanly() {
        let raw = "1. **[Got Content (Markdown)](https://www.nbcnews.com/)** - [News](https://example.com/a_(b))";
        let blocks = parse_blocks(raw);
        assert_eq!(
            blocks,
            vec![Block::ListItem {
                indent: 0,
                bullet: "1.".to_string(),
                text: "**[Got Content (Markdown)](https://www.nbcnews.com/)** - [News](https://example.com/a_(b))"
                    .to_string(),
            }]
        );
        if let Block::ListItem { text, .. } = &blocks[0] {
            let spans = parse_inline(text);
            assert!(spans.iter().any(|s| {
                s.style.bold
                    && s.text == "Got Content (Markdown)"
                    && s.link_url.as_deref() == Some("https://www.nbcnews.com/")
            }));
            assert!(spans.iter().any(|s| {
                s.text == "News" && s.link_url.as_deref() == Some("https://example.com/a_(b)")
            }));
        }
    }

    #[test]
    fn handles_unclosed_streaming_bold_and_multiline_lists() {
        let raw = "- **Headline**\n  continuation line\n- **Streaming partial";
        let blocks = parse_blocks(raw);
        assert_eq!(blocks.len(), 2);
        if let Block::ListItem { text, .. } = &blocks[1] {
            let spans = parse_inline(text);
            assert!(
                spans
                    .iter()
                    .any(|s| s.style.bold && s.text == "Streaming partial")
            );
            let all_txt: String = spans.iter().map(|s| s.text.as_str()).collect();
            assert!(!all_txt.contains("**"));
        }
    }

    #[test]
    fn snake_case_identifiers_are_not_italicized() {
        let spans = parse_inline("call my_snake_case_fn now");
        assert_eq!(spans.len(), 1);
        assert!(!spans[0].style.italic);
        assert_eq!(spans[0].text, "call my_snake_case_fn now");
    }
}
