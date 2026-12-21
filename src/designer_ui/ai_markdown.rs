//! The Markdown that AI replies are written in, drawn as formatted text: bold, italics,
//! headings, lists, quotes, code, links and tables, instead of the raw `**` and `#` marks.
//! Text stays selectable, and Copy gives the reply without the marks.
use eframe::egui::{self, Color32, FontFamily, FontId, Stroke, TextFormat, text::LayoutJob};

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Style {
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
    pub link: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Span {
    pub text: String,
    pub style: Style,
}

#[derive(Debug, PartialEq)]
pub(crate) enum Block {
    Paragraph(Vec<Span>),
    Heading(u8, Vec<Span>),
    /// A list item: how deep it is nested, and its bullet or number.
    Item {
        depth: usize,
        marker: String,
        spans: Vec<Span>,
    },
    Quote(Vec<Span>),
    Code(String),
    /// Rows of cells; the first row is the header.
    Table(Vec<Vec<Vec<Span>>>),
    Rule,
}

/// Splits Markdown into blocks. Single line breaks inside a paragraph are kept, as chats do.
pub(crate) fn parse(text: &str) -> Vec<Block> {
    let lines: Vec<&str> = text.lines().collect();
    let mut blocks = Vec::new();
    let mut paragraph: Vec<&str> = Vec::new();
    let flush = |paragraph: &mut Vec<&str>, blocks: &mut Vec<Block>| {
        if !paragraph.is_empty() {
            blocks.push(Block::Paragraph(inline(&paragraph.join("\n"))));
            paragraph.clear();
        }
    };
    let mut index = 0;
    while index < lines.len() {
        let line = lines[index];
        let trimmed = line.trim();
        index += 1;
        if let Some(fence) = ["```", "~~~"].into_iter().find(|f| trimmed.starts_with(f)) {
            flush(&mut paragraph, &mut blocks);
            let mut code = Vec::new();
            while index < lines.len() && !lines[index].trim().starts_with(fence) {
                code.push(lines[index]);
                index += 1;
            }
            index += 1; // the closing fence, if there is one
            blocks.push(Block::Code(code.join("\n")));
            continue;
        }
        if trimmed.is_empty() {
            flush(&mut paragraph, &mut blocks);
            continue;
        }
        if let Some((level, rest)) = heading(trimmed) {
            flush(&mut paragraph, &mut blocks);
            blocks.push(Block::Heading(level, inline(rest)));
            continue;
        }
        if is_rule(trimmed) {
            flush(&mut paragraph, &mut blocks);
            blocks.push(Block::Rule);
            continue;
        }
        if let Some((depth, marker, rest)) = list_item(line) {
            flush(&mut paragraph, &mut blocks);
            // Lines indented under an item continue it.
            let mut text = rest.to_owned();
            while index < lines.len()
                && lines[index].starts_with([' ', '\t'])
                && !lines[index].trim().is_empty()
                && list_item(lines[index]).is_none()
            {
                text.push('\n');
                text.push_str(lines[index].trim());
                index += 1;
            }
            blocks.push(Block::Item {
                depth,
                marker,
                spans: inline(&text),
            });
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix('>') {
            flush(&mut paragraph, &mut blocks);
            let mut quote = vec![rest.trim()];
            while index < lines.len() {
                match lines[index].trim().strip_prefix('>') {
                    Some(more) => quote.push(more.trim()),
                    None => break,
                }
                index += 1;
            }
            blocks.push(Block::Quote(inline(&quote.join("\n"))));
            continue;
        }
        if trimmed.starts_with('|')
            && lines
                .get(index)
                .is_some_and(|next| is_table_separator(next.trim()))
        {
            flush(&mut paragraph, &mut blocks);
            let mut rows = vec![cells(trimmed)];
            index += 1; // the separator
            while index < lines.len() && lines[index].trim().starts_with('|') {
                rows.push(cells(lines[index].trim()));
                index += 1;
            }
            blocks.push(Block::Table(rows));
            continue;
        }
        paragraph.push(trimmed);
    }
    flush(&mut paragraph, &mut blocks);
    blocks
}

fn heading(line: &str) -> Option<(u8, &str)> {
    let level = line.chars().take_while(|c| *c == '#').count();
    let rest = &line[level..];
    ((1..=6).contains(&level) && (rest.is_empty() || rest.starts_with(' ')))
        .then(|| (level as u8, rest.trim().trim_end_matches('#').trim_end()))
}

fn is_rule(line: &str) -> bool {
    let marks: String = line.chars().filter(|c| !c.is_whitespace()).collect();
    marks.len() >= 3
        && ['-', '*', '_']
            .iter()
            .any(|mark| marks.chars().all(|c| c == *mark))
}

fn list_item(line: &str) -> Option<(usize, String, &str)> {
    let indent: usize = line
        .chars()
        .take_while(|c| c.is_whitespace())
        .map(|c| if c == '\t' { 4 } else { 1 })
        .sum();
    let depth = (indent / 2).min(4);
    let body = line.trim_start();
    for bullet in ["- ", "* ", "+ "] {
        if let Some(rest) = body.strip_prefix(bullet) {
            let rest = rest.trim_start();
            for (box_mark, shown) in [("[ ] ", "☐"), ("[x] ", "☑"), ("[X] ", "☑")] {
                if let Some(task) = rest.strip_prefix(box_mark) {
                    return Some((depth, shown.to_owned(), task));
                }
            }
            let bullet = if depth.is_multiple_of(2) {
                "•"
            } else {
                "◦"
            };
            return Some((depth, bullet.to_owned(), rest));
        }
    }
    let digits = body.chars().take_while(char::is_ascii_digit).count();
    if (1..=4).contains(&digits) {
        let rest = &body[digits..];
        if let Some(rest) = rest.strip_prefix(". ").or_else(|| rest.strip_prefix(") ")) {
            return Some((depth, format!("{}.", &body[..digits]), rest.trim_start()));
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

fn cells(line: &str) -> Vec<Vec<Span>> {
    let inner = line.trim().trim_start_matches('|');
    let inner = inner.strip_suffix('|').unwrap_or(inner);
    inner.split('|').map(|cell| inline(cell.trim())).collect()
}

/// Splits one block's text into styled spans: `**bold**`, `*italic*`, `~~struck~~`,
/// `` `code` ``, `[links](https://…)` and bare https:// addresses.
pub(crate) fn inline(text: &str) -> Vec<Span> {
    let mut spans: Vec<Span> = Vec::new();
    let mut style = Style::default();
    let mut buffer = String::new();
    let chars: Vec<char> = text.chars().collect();
    let rest = |at: usize| -> String { chars[at..].iter().collect() };
    let push = |spans: &mut Vec<Span>, buffer: &mut String, style: &Style| {
        if buffer.is_empty() {
            return;
        }
        match spans.last_mut() {
            Some(last) if last.style == *style => last.text.push_str(buffer),
            _ => spans.push(Span {
                text: buffer.clone(),
                style: style.clone(),
            }),
        }
        buffer.clear();
    };
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let before = i.checked_sub(1).map(|p| chars[p]);
        let after = chars.get(i + 1).copied();
        // An escaped mark is just the character.
        if c == '\\' && after.is_some_and(|a| a.is_ascii_punctuation()) {
            buffer.push(chars[i + 1]);
            i += 2;
            continue;
        }
        if c == '`' {
            let ticks = chars[i..].iter().take_while(|t| **t == '`').count();
            let fence: String = "`".repeat(ticks);
            if let Some(end) = rest(i + ticks).find(&fence) {
                push(&mut spans, &mut buffer, &style);
                let code: String = chars[i + ticks..].iter().collect::<String>()[..end].to_owned();
                let code_style = Style {
                    code: true,
                    ..style.clone()
                };
                let mut code_text = code.trim().to_owned();
                push(&mut spans, &mut code_text, &code_style);
                i += ticks + code.chars().count() + ticks;
                continue;
            }
        }
        if c == '['
            && style.link.is_none()
            && let Some((label, url, used)) = link(&rest(i))
        {
            push(&mut spans, &mut buffer, &style);
            for mut span in inline(&label) {
                span.style.link = Some(url.clone());
                span.style.bold |= style.bold;
                span.style.italic |= style.italic;
                let mut text = std::mem::take(&mut span.text);
                push(&mut spans, &mut text, &span.style);
            }
            i += used;
            continue;
        }
        if style.link.is_none()
            && !before.is_some_and(char::is_alphanumeric)
            && (rest(i).starts_with("https://") || rest(i).starts_with("http://"))
        {
            let url: String = chars[i..]
                .iter()
                .take_while(|c| !c.is_whitespace() && **c != '<' && **c != '>')
                .collect();
            let url =
                url.trim_end_matches(['.', ',', ';', ':', '!', '?', ')', '"', '\'', '*', '_']);
            push(&mut spans, &mut buffer, &style);
            let link_style = Style {
                link: Some(url.to_owned()),
                ..style.clone()
            };
            let mut text = url.to_owned();
            push(&mut spans, &mut text, &link_style);
            i += url.chars().count();
            continue;
        }
        // `<https://…>` is an address written to be a link.
        if c == '<' {
            let tail = rest(i + 1);
            if (tail.starts_with("https://") || tail.starts_with("http://"))
                && let Some(end) = tail.find('>')
                && !tail[..end].contains(char::is_whitespace)
            {
                push(&mut spans, &mut buffer, &style);
                let url = tail[..end].to_owned();
                let link_style = Style {
                    link: Some(url.clone()),
                    ..style.clone()
                };
                let mut text = url.clone();
                push(&mut spans, &mut text, &link_style);
                i += 1 + url.chars().count() + 1;
                continue;
            }
        }
        let mut toggled = false;
        for mark in ["**", "__", "~~"] {
            if rest(i).starts_with(mark) {
                let on = if mark == "~~" {
                    style.strike
                } else {
                    style.bold
                };
                let word_mark = mark == "__";
                let opens = !on
                    && chars.get(i + 2).is_some_and(|n| !n.is_whitespace())
                    && (!word_mark || !before.is_some_and(char::is_alphanumeric))
                    && rest(i + 2).contains(mark);
                let closes = on
                    && before.is_some_and(|b| !b.is_whitespace())
                    && (!word_mark || !chars.get(i + 2).is_some_and(|n| n.is_alphanumeric()));
                if opens || closes {
                    push(&mut spans, &mut buffer, &style);
                    if mark == "~~" {
                        style.strike = !style.strike;
                    } else {
                        style.bold = !style.bold;
                    }
                    i += 2;
                    toggled = true;
                    break;
                }
            }
        }
        if toggled {
            continue;
        }
        if matches!(c, '*' | '_') && !rest(i).starts_with(if c == '*' { "**" } else { "__" }) {
            let word_mark = c == '_';
            let opens = !style.italic
                && after.is_some_and(|n| !n.is_whitespace())
                && (!word_mark || !before.is_some_and(char::is_alphanumeric))
                && closing_single(&chars[i + 1..], c, word_mark);
            let closes = style.italic
                && before.is_some_and(|b| !b.is_whitespace())
                && (!word_mark || !after.is_some_and(char::is_alphanumeric));
            if opens || closes {
                push(&mut spans, &mut buffer, &style);
                style.italic = !style.italic;
                i += 1;
                continue;
            }
        }
        buffer.push(c);
        i += 1;
    }
    push(&mut spans, &mut buffer, &style);
    spans
}

/// Whether a lone `*` or `_` later in the text can close an italic run.
fn closing_single(chars: &[char], mark: char, word_mark: bool) -> bool {
    (0..chars.len()).any(|at| {
        chars[at] == mark
            && at > 0
            && !chars[at - 1].is_whitespace()
            && chars.get(at + 1) != Some(&mark)
            && (at == 0 || chars[at - 1] != mark)
            && (!word_mark || !chars.get(at + 1).is_some_and(|n| n.is_alphanumeric()))
    })
}

/// `[label](url)` at the start of `text`: the label, the address, and the characters used.
fn link(text: &str) -> Option<(String, String, usize)> {
    let close = text.find("](")?;
    let label = &text[1..close];
    if label.contains('\n') {
        return None;
    }
    let after = &text[close + 2..];
    let end = after.find(')')?;
    let url = after[..end].trim();
    let url = url.split_whitespace().next().unwrap_or_default();
    if url.is_empty() || url.contains('\n') {
        return None;
    }
    let used = text[..close + 2 + end + 1].chars().count();
    Some((label.to_owned(), url.to_owned(), used))
}

/// The reply as plain text, without Markdown marks, for Copy.
pub(crate) fn plain(text: &str) -> String {
    let spans_text = |spans: &[Span]| spans.iter().map(|s| s.text.as_str()).collect::<String>();
    let mut lines: Vec<String> = Vec::new();
    for block in parse(text) {
        let line = match block {
            Block::Paragraph(spans) | Block::Heading(_, spans) => spans_text(&spans),
            Block::Item {
                depth,
                marker,
                spans,
            } => format!("{}{marker} {}", "  ".repeat(depth), spans_text(&spans)),
            Block::Quote(spans) => spans_text(&spans)
                .lines()
                .map(|l| format!("> {l}"))
                .collect::<Vec<_>>()
                .join("\n"),
            Block::Code(code) => code,
            Block::Table(rows) => rows
                .iter()
                .map(|row| {
                    row.iter()
                        .map(|cell| spans_text(cell))
                        .collect::<Vec<_>>()
                        .join("\t")
                })
                .collect::<Vec<_>>()
                .join("\n"),
            Block::Rule => "———".to_owned(),
        };
        lines.push(line);
    }
    // Items of one list stay together; other blocks are a paragraph apart.
    let blocks = parse(text);
    let mut out = String::new();
    for (index, line) in lines.iter().enumerate() {
        if index > 0 {
            let both_items = matches!(blocks[index - 1], Block::Item { .. })
                && matches!(blocks[index], Block::Item { .. });
            out.push_str(if both_items { "\n" } else { "\n\n" });
        }
        out.push_str(line);
    }
    out
}

/// Colors for one bubble: its text, and links (which on the green bubble stay white,
/// underlined, to keep the contrast).
#[derive(Clone, Copy)]
pub(crate) struct Colors {
    pub text: Color32,
    pub link: Color32,
    pub code_background: Color32,
}

/// Draws the reply. Links open in the browser when clicked.
pub(crate) fn show(ui: &mut egui::Ui, text: &str, colors: Colors) {
    let blocks = parse(text);
    let body = egui::TextStyle::Body.resolve(ui.style()).size;
    let mut first = true;
    let mut previous_item = false;
    for block in &blocks {
        let is_item = matches!(block, Block::Item { .. });
        if !first {
            ui.add_space(if is_item && previous_item { 3. } else { 6. });
        }
        first = false;
        previous_item = is_item;
        match block {
            Block::Paragraph(spans) => {
                label(ui, spans, body, false, colors);
            }
            Block::Heading(level, spans) => {
                let size = match level {
                    1 => body + 5.,
                    2 => body + 3.,
                    3 => body + 1.5,
                    _ => body,
                };
                label(ui, spans, size, true, colors);
            }
            Block::Item {
                depth,
                marker,
                spans,
            } => {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.;
                    ui.add_space(4. + *depth as f32 * 16.);
                    let marker = egui::RichText::new(marker).color(colors.text);
                    ui.add(egui::Label::new(marker).selectable(false));
                    label(ui, spans, body, false, colors);
                });
            }
            Block::Quote(spans) => {
                let response = egui::Frame::new()
                    .inner_margin(egui::Margin {
                        left: 10,
                        ..Default::default()
                    })
                    .show(ui, |ui| {
                        let faded = Colors {
                            text: colors.text.gamma_multiply(0.8),
                            ..colors
                        };
                        label(ui, spans, body, false, faded);
                    })
                    .response;
                let rect = response.rect;
                ui.painter().line_segment(
                    [
                        rect.left_top() + egui::vec2(2., 0.),
                        rect.left_bottom() + egui::vec2(2., 0.),
                    ],
                    Stroke::new(3., colors.text.gamma_multiply(0.35)),
                );
            }
            Block::Code(code) => {
                egui::Frame::new()
                    .fill(colors.code_background)
                    .corner_radius(6.)
                    .inner_margin(egui::Margin::symmetric(8, 6))
                    .show(ui, |ui| {
                        egui::ScrollArea::horizontal().id_salt(code).show(ui, |ui| {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(code).monospace().color(colors.text),
                                )
                                .selectable(true)
                                .extend(),
                            );
                        });
                    });
            }
            Block::Table(rows) => {
                egui::ScrollArea::horizontal()
                    .id_salt(("table", rows.len(), text.len()))
                    .show(ui, |ui| {
                        egui::Grid::new(ui.next_auto_id())
                            .striped(true)
                            .spacing(egui::vec2(14., 4.))
                            .show(ui, |ui| {
                                for (row_index, row) in rows.iter().enumerate() {
                                    for spans in row {
                                        cell(ui, spans, body, row_index == 0, colors);
                                    }
                                    ui.end_row();
                                }
                            });
                    });
            }
            Block::Rule => {
                ui.separator();
            }
        }
    }
}

/// One run of formatted text as a selectable label; links in it can be clicked.
fn label(ui: &mut egui::Ui, spans: &[Span], size: f32, bold: bool, colors: Colors) {
    label_with(ui, spans, size, bold, colors, true);
}

/// A table cell keeps its text on one line; the table scrolls sideways when it is wide.
fn cell(ui: &mut egui::Ui, spans: &[Span], size: f32, bold: bool, colors: Colors) {
    label_with(ui, spans, size, bold, colors, false);
}

fn label_with(
    ui: &mut egui::Ui,
    spans: &[Span],
    size: f32,
    bold: bool,
    colors: Colors,
    wrap: bool,
) {
    let mut job = LayoutJob::default();
    let mut links: Vec<(std::ops::Range<usize>, String)> = Vec::new();
    for span in spans {
        let family = if span.style.code {
            FontFamily::Monospace
        } else if span.style.bold || bold {
            crate::ui::theme::bold_family()
        } else {
            FontFamily::Proportional
        };
        let color = if span.style.link.is_some() {
            colors.link
        } else {
            colors.text
        };
        let mut format = TextFormat {
            font_id: FontId::new(if span.style.code { size * 0.92 } else { size }, family),
            color,
            italics: span.style.italic,
            ..Default::default()
        };
        if span.style.strike {
            format.strikethrough = Stroke::new(1., color);
        }
        if span.style.code {
            format.background = colors.code_background;
        }
        if let Some(url) = &span.style.link {
            format.underline = Stroke::new(1., color);
            let start = job.text.chars().count();
            links.push((start..start + span.text.chars().count(), url.clone()));
        }
        job.append(&span.text, 0., format);
    }
    let widget = egui::Label::new(job).selectable(true);
    let widget = if wrap { widget.wrap() } else { widget.extend() };
    if links.is_empty() {
        ui.add(widget);
        return;
    }
    let (position, galley, response) = widget.sense(egui::Sense::click()).layout_in_ui(ui);
    let link_at = |pointer: egui::Pos2| {
        let index = galley.cursor_from_pos(pointer - position).index.0;
        links
            .iter()
            .find(|(range, _)| range.contains(&index))
            .map(|(_, url)| url.clone())
    };
    if let Some(pointer) = response.hover_pos()
        && let Some(url) = link_at(pointer)
    {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        if response.clicked() {
            ui.ctx().open_url(egui::OpenUrl::new_tab(url));
        }
    }
    if ui.is_rect_visible(response.rect) {
        egui::text_selection::LabelSelectionState::label_text_selection(
            ui,
            &response,
            position,
            galley,
            colors.text,
            Stroke::NONE,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(spans: &[Span]) -> Vec<(&str, bool, bool, bool)> {
        spans
            .iter()
            .map(|s| (s.text.as_str(), s.style.bold, s.style.italic, s.style.code))
            .collect()
    }

    #[test]
    fn bold_and_italic_marks_become_styles() {
        let spans = inline("You selected **Jacqueline Gómez Botello**, *Caguas*, PR");
        assert_eq!(
            texts(&spans),
            vec![
                ("You selected ", false, false, false),
                ("Jacqueline Gómez Botello", true, false, false),
                (", ", false, false, false),
                ("Caguas", false, true, false),
                (", PR", false, false, false),
            ]
        );
    }

    #[test]
    fn stray_marks_and_snake_case_stay_as_written() {
        assert_eq!(
            texts(&inline("2 * 3 = 6")),
            vec![("2 * 3 = 6", false, false, false)]
        );
        assert_eq!(
            texts(&inline("ship_to_name and **open")),
            vec![("ship_to_name and **open", false, false, false)]
        );
    }

    #[test]
    fn code_links_and_addresses() {
        let spans = inline(
            "Run `thermalprint --help` or see [the manual](https://example.com/m). Also https://example.com/x.",
        );
        assert!(
            spans
                .iter()
                .any(|s| s.style.code && s.text == "thermalprint --help")
        );
        assert!(
            spans.iter().any(|s| s.text == "the manual"
                && s.style.link.as_deref() == Some("https://example.com/m"))
        );
        assert!(spans.iter().any(|s| s.text == "https://example.com/x"
            && s.style.link.as_deref() == Some("https://example.com/x")));
        assert!(spans.last().unwrap().text == ".");
    }

    #[test]
    fn blocks_are_recognized() {
        let blocks = parse(
            "## Label ready\n\nIt has:\n- a **barcode**\n  - nested\n1. first\n2) second\n\n> note\n\n```\nzpl ^XA\n```\n\n| A | B |\n|---|:-:|\n| 1 | 2 |\n\n---",
        );
        assert!(matches!(&blocks[0], Block::Heading(2, _)));
        assert!(matches!(&blocks[1], Block::Paragraph(_)));
        assert!(matches!(&blocks[2], Block::Item { depth: 0, marker, .. } if marker == "•"));
        assert!(matches!(&blocks[3], Block::Item { depth: 1, .. }));
        assert!(matches!(&blocks[4], Block::Item { marker, .. } if marker == "1."));
        assert!(matches!(&blocks[5], Block::Item { marker, .. } if marker == "2."));
        assert!(matches!(&blocks[6], Block::Quote(_)));
        assert_eq!(blocks[7], Block::Code("zpl ^XA".into()));
        assert!(matches!(&blocks[8], Block::Table(rows) if rows.len() == 2 && rows[0].len() == 2));
        assert_eq!(blocks[9], Block::Rule);
        assert_eq!(blocks.len(), 10);
    }

    #[test]
    fn copy_leaves_out_the_marks() {
        assert_eq!(
            plain("Your label for **Ana** is ready.\n\n- Press **Open label**\n- Then *Print*"),
            "Your label for Ana is ready.\n\n• Press Open label\n• Then Print"
        );
    }
}
