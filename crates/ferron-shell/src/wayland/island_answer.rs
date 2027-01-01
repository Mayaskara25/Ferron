//! Ferron's answer below the input: text, lists and code cards in one scrolling view.
use super::*;
use ferron_ui::font::Face;

/// Space beside the answer. The input keeps its own margin for the blob.
const SIDE: f32 = 24.;
pub(super) const TEXT_WIDTH: i32 = (OPEN_WIDTH - 2. * SIDE) as i32;
/// The answer scrolls once it is taller than this.
pub(super) const MAX_VIEW: f32 = 320.;
const PAD: f32 = 12.;
const TEXT: u16 = 14;
const CODE: u16 = 13;
const LINE: f32 = 21.;
const CODE_LINE: f32 = 19.;
const CARD_HEADER: f32 = 30.;
const CARD_PAD: f32 = 12.;
const COPY_WIDTH: f32 = 78.;
/// Marks where inline code starts and ends. Private use, so no answer contains it.
const INLINE: char = '\u{f8ff}';
const COPY_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="white" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="9" y="9" width="12" height="12" rx="2.5"/><path d="M5.5 15H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h8a2 2 0 0 1 2 2v.5"/></svg>"#;
const DONE_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="white" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"><path d="M5 12.5l4.5 4.5L19 7.5"/></svg>"#;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Style {
    #[default]
    Plain,
    Bold,
    Inline,
    Code,
    Comment,
}

impl Style {
    fn face(self) -> Face {
        match self {
            Self::Plain => Face::Regular,
            Self::Bold => Face::Bold,
            Self::Inline | Self::Code | Self::Comment => Face::Mono,
        }
    }

    /// Room on each side, so the background of inline code keeps its distance.
    fn pad(self) -> i32 {
        if self == Self::Inline { 4 } else { 0 }
    }
}

#[derive(Debug, Default)]
pub(super) struct Row {
    /// Distance from the top of the answer.
    y: f32,
    height: f32,
    px: u16,
    /// Shown in front of the first line of a list item.
    marker: Option<String>,
    indent: i32,
    runs: Vec<(Style, String)>,
}

impl Row {
    fn push(&mut self, style: Style, ch: char) {
        match self.runs.last_mut().filter(|(last, _)| *last == style) {
            Some((_, text)) => text.push(ch),
            None => self.runs.push((style, ch.into())),
        }
    }

    #[cfg(test)]
    pub fn text(&self) -> String {
        self.runs.iter().map(|(_, text)| text.as_str()).collect()
    }
}

#[derive(Debug)]
pub(super) struct Card {
    top: f32,
    bottom: f32,
    label: String,
    pub code: String,
}

#[derive(Default)]
pub(super) struct Layout {
    pub rows: Vec<Row>,
    pub cards: Vec<Card>,
    height: f32,
}

impl Layout {
    /// The height of the visible part.
    pub fn view(&self) -> f32 {
        self.height.min(MAX_VIEW)
    }

    pub fn hidden(&self) -> f32 {
        self.height - self.view()
    }

    /// The header stays in view while its code scrolls, so Copy is always reachable.
    fn header(&self, card: &Card, scroll: f32) -> f32 {
        card.top.max(scroll).min(card.bottom - CARD_HEADER)
    }

    /// Returns the card whose Copy button is at this point of the surface.
    pub fn copy_at(&self, scroll: f32, (x, y): (f64, f64)) -> Option<usize> {
        let right = (WIDTH as f32 + OPEN_WIDTH) / 2. - SIDE;
        let (x, y) = (x as f32, y as f32 - INPUT_HEIGHT);
        if !(right - COPY_WIDTH..right).contains(&x) || !(0.0..self.view()).contains(&y) {
            return None;
        }
        self.cards.iter().position(|card| {
            let top = self.header(card, scroll);
            (top..top + CARD_HEADER).contains(&(y + scroll))
        })
    }

    fn gap(&mut self, size: f32) {
        if self.height > PAD {
            self.height += size;
        }
    }

    fn add(&mut self, mut row: Row, height: f32) {
        row.y = self.height;
        row.height = height;
        self.height += height;
        self.rows.push(row);
    }

    fn prose(&mut self, fonts: &mut Fonts, prose: &str, width: i32) {
        let mut blank = false;
        for line in prose.trim().lines() {
            let line = line.trim();
            if line.is_empty() {
                blank = true;
                continue;
            }
            let body = line.trim_start_matches('#');
            let title = body.len() != line.len() && body.starts_with(' ');
            let (marker, body) = if title { (None, body.trim_start()) } else { list_item(line) };
            let chars = styled(body, title);
            if chars.is_empty() {
                continue;
            }
            if title {
                self.gap(10.);
            } else if std::mem::take(&mut blank) {
                self.gap(9.);
            } else if marker.is_some() {
                self.gap(3.);
            }
            blank = false;
            let px = if title { TEXT + 1 } else { TEXT };
            let indent = marker.as_ref().map_or(0, |m| (fonts.measure(TEXT, m).0 + 8).max(16));
            self.wrap(fonts, &chars, Row { px, marker, indent, ..Row::default() }, width);
            if title {
                self.gap(2.);
            }
        }
    }

    fn wrap(&mut self, fonts: &mut Fonts, chars: &[(Style, char)], mut row: Row, width: i32) {
        let px = row.px;
        let next = |row: &Row| Row { px, indent: row.indent, ..Row::default() };
        let mut used = row.indent;
        let mut space = None;
        for word in chars.split_inclusive(|(_, ch)| ch.is_whitespace()) {
            let (word, after) = match word.split_last() {
                Some((last, word)) if last.1.is_whitespace() => (word, Some(last.0)),
                _ => (word, None),
            };
            let size = word.chunk_by(|a, b| a.0 == b.0).map(|run| {
                let text: String = run.iter().map(|(_, ch)| ch).collect();
                fonts.measure_styled(run[0].0.face(), px, &text).0 + 2 * run[0].0.pad()
            }).sum::<i32>();
            if let Some(style) = space.take().filter(|_| !row.runs.is_empty() && !word.is_empty()) {
                let gap = fonts.measure_styled(Style::face(style), px, " ").0;
                if used + gap + size > width {
                    let fresh = next(&row);
                    self.add(std::mem::replace(&mut row, fresh), LINE);
                    used = row.indent;
                } else {
                    // A space belongs to inline code only between two parts of it.
                    let style = if word[0].0 == style { style } else { Style::Plain };
                    row.push(style, ' ');
                    used += gap;
                }
            }
            if used + size <= width {
                word.iter().for_each(|(style, ch)| row.push(*style, *ch));
                used += size;
            } else {
                // Long links and words without spaces break anywhere.
                for (style, ch) in word {
                    let size = fonts.measure_styled(style.face(), px, ch.encode_utf8(&mut [0; 4])).0;
                    if used + size > width && !row.runs.is_empty() {
                        let fresh = next(&row);
                        self.add(std::mem::replace(&mut row, fresh), LINE);
                        used = row.indent;
                    }
                    row.push(*style, *ch);
                    used += size;
                }
            }
            space = after.or(space);
        }
        self.add(row, LINE);
    }

    fn card(&mut self, fonts: &mut Fonts, language: &str, code: &str, width: i32) {
        self.gap(8.);
        let top = self.height;
        self.height += CARD_HEADER;
        let room = width - 2 * CARD_PAD as i32;
        let step = fonts.measure_styled(Face::Mono, CODE, &"0".repeat(64)).0 as f32 / 64.;
        let columns = ((room as f32 / step) as usize).max(1);
        for line in code.split('\n') {
            let line = line.trim_end().replace('\t', "    ");
            let start = line.trim_start();
            let comment = ["# ", "//", "-- "].iter().any(|m| start.starts_with(m));
            let style = if comment { Style::Comment } else { Style::Code };
            let chars: Vec<char> = line.chars().collect();
            let mut rest = &chars[..];
            loop {
                let (now, later) = rest.split_at(rest.len().min(columns));
                let runs = if now.is_empty() { Vec::new() } else { vec![(style, now.iter().collect())] };
                self.add(Row { px: CODE, indent: CARD_PAD as i32, runs, ..Row::default() }, CODE_LINE);
                rest = later;
                if rest.is_empty() {
                    break;
                }
            }
        }
        self.height += CARD_PAD;
        self.cards.push(Card {
            top,
            bottom: self.height,
            label: if language.is_empty() { "code".into() } else { language.to_lowercase() },
            code: code.into(),
        });
        self.height += 8.;
    }
}

fn list_item(line: &str) -> (Option<String>, &str) {
    if let Some(body) = ["- ", "* ", "+ "].iter().find_map(|m| line.strip_prefix(m)) {
        return (Some("•".into()), body);
    }
    let digits = line.len() - line.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    match line[digits..].strip_prefix(". ").or(line[digits..].strip_prefix(") ")) {
        Some(body) if (1..=3).contains(&digits) => (Some(format!("{}.", &line[..digits])), body),
        _ => (None, line),
    }
}

/// Removes the Markdown marks and keeps what they mean.
fn styled(text: &str, title: bool) -> Vec<(Style, char)> {
    let (mut bold, mut inline) = (false, false);
    let mut chars = Vec::new();
    let mut rest = text.trim();
    while let Some(ch) = rest.chars().next() {
        if ch == INLINE {
            inline = !inline;
        } else if !inline && rest.starts_with("**") && (bold || rest[2..].contains("**")) {
            bold = !bold;
            rest = &rest[2..];
            continue;
        } else {
            let style = match (inline, bold || title) {
                (true, _) => Style::Inline,
                (_, true) => Style::Bold,
                _ => Style::Plain,
            };
            chars.push((style, ch));
        }
        rest = &rest[ch.len_utf8()..];
    }
    chars
}

pub(super) fn layout(fonts: &mut Fonts, text: &str, width: i32) -> Layout {
    let mut out = Layout { height: PAD, ..Layout::default() };
    let text = text.replace(INLINE, "");
    let mut prose = String::new();
    let mut rest = text.trim();
    while !rest.is_empty() {
        let (plain, tail) = rest.split_at(rest.find('`').unwrap_or(rest.len()));
        prose.push_str(plain);
        let fence = tail.starts_with("```");
        let marker = if fence { "```" } else { "`" };
        let Some(body) = tail.strip_prefix(marker) else { break };
        let (raw, after) = match body.split_once(marker) {
            Some(pair) => pair,
            // The answer was cut off inside a code block.
            None if fence => (body, ""),
            None => {
                prose.push_str(tail);
                break;
            }
        };
        rest = after;
        let (language, raw) = match raw.split_once('\n') {
            Some((language, body)) if fence => (language.trim(), body),
            _ => ("", raw),
        };
        let raw = raw.trim_end();
        if raw.trim().is_empty() {
            continue;
        }
        let line = prose.rsplit('\n').next().unwrap_or_default().trim();
        let before = prose.trim_end().to_lowercase();
        // Names and list items stay in their sentence. Commands to run get a card.
        if !fence
            && !before.is_empty()
            && (list_item(&format!("{line} ")).0.is_some()
                || line.starts_with('#')
                || !raw.contains(char::is_whitespace)
                    && !raw.contains(['(', '=', ';'])
                    && !before.ends_with(':')
                    && !before.ends_with("run"))
        {
            prose.extend([INLINE]);
            prose.push_str(raw);
            prose.push(INLINE);
            continue;
        }
        out.prose(fonts, &prose, width);
        prose.clear();
        if !fence {
            rest = after.strip_prefix('.').unwrap_or(after);
        }
        out.card(fonts, language, raw, width);
    }
    out.prose(fonts, &prose, width);
    if out.rows.is_empty() {
        return Layout::default();
    }
    out.height += 16.;
    out
}

/// What the answer shows right now.
#[derive(Clone, Copy, Default)]
pub(super) struct State {
    pub scroll: f32,
    pub copied: Option<usize>,
    pub hover: Option<usize>,
}

/// Draws into the island's visible part below the input. `left` is the island's edge.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw(
    cv: &mut Canvas<'_>,
    fonts: &mut Fonts,
    svgs: &mut SvgCache,
    layout: &Layout,
    state: State,
    left: f32,
    height: f32,
    shown: f32,
    s: f32,
) {
    let offset = (INPUT_HEIGHT * s).round() as i32;
    let end = ((INPUT_HEIGHT + height) * s).floor().min(cv.h as f32) as i32;
    if layout.rows.is_empty() || end <= offset || shown <= 0. {
        return;
    }
    // A canvas of its own cuts off everything that is scrolled away.
    let stride = cv.w;
    let scale = cv.scale;
    let pixels = &mut cv.buf[(offset * stride) as usize..(end * stride) as usize];
    let mut cv = Canvas::with_scale(pixels, stride, end - offset, scale);
    let cv = &mut cv;
    let at = |v: f32| (v * s).round() as i32;
    let x0 = (left + SIDE * s).round() as i32;
    let width = at(TEXT_WIDTH as f32);
    let top = |y: f32| ((y - state.scroll) * s).round() as i32;
    let white = |alpha: f32| Color::rgba(255, 255, 255, (255. * alpha * shown) as u8);
    let card_color = Color::rgba(24, 25, 30, (255. * shown) as u8);

    for card in &layout.cards {
        let rect = Rect::new(x0, top(card.top), width, top(card.bottom) - top(card.top));
        if rect.y < cv.h && rect.y + rect.h > 0 {
            cv.fill_rounded_rect(rect, 12. * s, card_color);
            cv.stroke_rounded_rect(rect, 12. * s, s.max(1.), white(0.08));
        }
    }
    for row in &layout.rows {
        let y = top(row.y);
        if y >= cv.h || y + at(row.height) <= 0 {
            continue;
        }
        let px = (row.px as f32 * s).round().clamp(8., 256.) as u16;
        let baseline = y + ((row.height * s + fonts.cap_height(px)) / 2.).round() as i32;
        if let Some(marker) = &row.marker {
            fonts.draw(cv, x0 + at(2.), baseline, px, white(0.5), marker);
        }
        let mut pen = x0 + at(row.indent as f32);
        for (style, text) in &row.runs {
            let size = fonts.measure_styled(style.face(), px, text).0;
            let pad = at(style.pad() as f32);
            let color = match style {
                Style::Plain => white(0.86),
                Style::Bold => white(1.),
                Style::Code => white(0.92),
                Style::Comment => white(0.45),
                Style::Inline => {
                    let pill = Rect::new(pen, y + at(2.), size + 2 * pad, at(row.height - 4.));
                    cv.fill_rounded_rect(pill, 5. * s, white(0.13));
                    white(0.95)
                }
            };
            fonts.draw_styled(cv, pen + pad, baseline, style.face(), px, color, text);
            pen += size + 2 * pad;
        }
    }

    // Text melts into the island at both ends instead of being cut.
    fade(cv, 0, (state.scroll * s).min(14. * s), false);
    fade(cv, cv.h, 16. * s, true);

    for (index, card) in layout.cards.iter().enumerate() {
        let header = layout.header(card, state.scroll);
        let y = top(header);
        if y >= cv.h || y + at(CARD_HEADER) <= 0 {
            continue;
        }
        if header > card.top {
            // Code scrolls away softly below the pinned header.
            let (head, soft, line) = (at(CARD_HEADER), at(10.), s.ceil() as i32);
            cv.fill_rounded_rect(Rect::new(x0, y, width, head), 12. * s, card_color);
            let below = Rect::new(x0 + line, y + head / 2, width - 2 * line, 1);
            for i in 0..head - head / 2 + soft {
                let left = 1. - (i - (head - head / 2)).max(0) as f32 / soft as f32;
                let color = card_color.alpha((255. * shown * left) as u8);
                cv.fill_rect(Rect::new(below.x, below.y + i, below.w, 1), color);
            }
        }
        // New headers fade in with the rest at the lower edge.
        let seen = ((cv.h - y) as f32 / (CARD_HEADER * s) - 0.5).clamp(0., 1.);
        let px = (12. * s).round().clamp(8., 256.) as u16;
        let baseline = y + ((CARD_HEADER * s + fonts.cap_height(px)) / 2.).round() as i32;
        let done = state.copied == Some(index);
        let (label, icon) = if done { ("Copied", DONE_ICON) } else { ("Copy", COPY_ICON) };
        let hover = state.hover == Some(index);
        let label_size = fonts.measure(px, label).0;
        let button = at(26.) + label_size + at(8.);
        let bx = x0 + width - at(5.) - button;
        if hover {
            cv.fill_rounded_rect(Rect::new(bx, y + at(4.), button, at(22.)), 7. * s, white(0.12 * seen));
        }
        let light = seen * if hover || done { 1. } else { 0.62 };
        let tint = if done { Color::rgb(110, 231, 160) } else { Color::WHITE };
        let middle = y + at(CARD_HEADER / 2.);
        let size = at(13.);
        // Icons have no alpha of their own, so they are mixed with the card.
        settings::draw_tinted_svg(cv, svgs, icon, bx + at(8.), middle - size / 2, size,
            Color::rgb(24, 25, 30).lerp(tint, light * shown));
        fonts.draw(cv, bx + at(26.), baseline, px,
            Color::rgba(tint.r() as u8, tint.g() as u8, tint.b() as u8, (255. * light * shown) as u8), label);
        let language = shorten(fonts, &card.label, px, width - button - at(30.));
        fonts.draw(cv, x0 + at(CARD_PAD), baseline, px, white(0.45 * seen), &language);
    }

    // The bar waits until the island has its full height.
    if layout.hidden() > 0. && height > layout.view() - 10. {
        let view = layout.view();
        let track = view - 24.;
        let size = (track * view / layout.height).max(24.);
        let y = 8. + (track - size) * state.scroll / layout.hidden();
        let bar = Rect::new(x0 + width + at(10.), at(y), at(3.), at(size));
        cv.fill_rounded_rect(bar, 1.5 * s, white(0.28));
    }
    // Separates the question from the answer.
    cv.fill_rect(Rect::new(x0, 0, width, s.round().max(1.) as i32), white(0.09));
}

/// Darkens `size` rows towards black. The island is black, so this looks like fading out.
fn fade(cv: &mut Canvas<'_>, edge: i32, size: f32, up: bool) {
    for i in 0..(size.ceil() as i32).min(cv.h) {
        let keep = (i as f32 + 0.5) / size;
        let keep = (keep * keep * (3. - 2. * keep)).clamp(0., 1.);
        let y = if up { edge - 1 - i } else { edge + i };
        let start = (y * cv.w) as usize;
        for pixel in &mut cv.buf[start..start + cv.w as usize] {
            let [a, r, g, b] = pixel.to_be_bytes();
            let dim = |c: u8| (c as f32 * keep) as u8;
            *pixel = u32::from_be_bytes([a, dim(r), dim(g), dim(b)]);
        }
    }
}

pub(super) fn copy(text: String) -> std::sync::mpsc::Receiver<bool> {
    let (tx, rx) = std::sync::mpsc::channel();
    thread::spawn(move || {
        let result = (|| -> std::io::Result<bool> {
            let mut child = Command::new("wl-copy")
                .arg("--type")
                .arg("text/plain;charset=utf-8")
                .stdin(Stdio::piped())
                .spawn()?;
            let written = child.stdin.take().unwrap().write_all(text.as_bytes());
            Ok(child.wait()?.success() && written.is_ok())
        })();
        let _ = tx.send(result.unwrap_or(false));
    });
    rx
}

pub(super) fn compact(
    cv: &mut Canvas<'_>,
    fonts: &mut Fonts,
    view: &View,
    s: f32,
    label: &str,
    ready: bool,
) {
    let center = WIDTH as f32 * s / 2.;
    let w = view.width.value * s;
    let h = view.height.value * s;
    body(cv, center, w, h, 12. * s);
    let left = center - w / 2.;
    blob(cv, left + 19. * s, h / 2., 7. * s, 1., view, ready);
    let px = (13. * s).round() as u16;
    let baseline = (h / 2. + fonts.cap_height(px) / 2.).round() as i32;
    fonts.draw(
        cv,
        (left + 35. * s) as i32,
        baseline,
        px,
        if ready {
            Color::rgb(129, 239, 182)
        } else {
            Color::WHITE
        },
        label,
    );
    if !ready {
        for i in 0..3 {
            let a = 0.55 + 0.4 * (view.phase * 2.4 - i as f32).sin();
            cv.fill_rounded_rect(
                Rect::new(
                    (left + w - (28. - 6. * i as f32) * s) as i32,
                    (h / 2. - 1.5 * s) as i32,
                    (3. * s).round() as i32,
                    (3. * s).round() as i32,
                ),
                1.5 * s,
                Color::rgba(255, 255, 255, (255. * a) as u8),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn styled_text(row: &Row, style: Style) -> String {
        row.runs.iter().filter(|(s, _)| *s == style).map(|(_, t)| t.as_str()).collect()
    }

    #[test]
    fn markdown_becomes_rows_and_cards() {
        let mut fonts = Fonts::new();
        let out = layout(
            &mut fonts,
            "**Key characteristics:**\n- **Memory safety** without garbage collection via ownership\n2. Use `docker ps -a` and `x`\n```python\nx ** 2\n# note\n```",
            180,
        );
        let rows = &out.rows;
        assert_eq!(styled_text(&rows[0], Style::Bold), "Key characteristics:");
        assert_eq!(rows[1].marker.as_deref(), Some("•"));
        assert_eq!(styled_text(&rows[1], Style::Bold), "Memory safety");
        assert!(rows[2].indent > 0 && rows[2].marker.is_none());
        let item = rows.iter().position(|r| r.marker.as_deref() == Some("2.")).unwrap();
        let inline: String = rows[item..].iter().map(|r| styled_text(r, Style::Inline)).collect();
        assert_eq!(inline.replace(' ', ""), "dockerps-ax");
        assert_eq!(out.cards.len(), 1);
        assert_eq!((out.cards[0].label.as_str(), out.cards[0].code.as_str()), ("python", "x ** 2\n# note"));
        assert_eq!(styled_text(rows.last().unwrap(), Style::Comment), "# note");
        // Rows never overlap and everything fits the answer.
        assert!(rows.windows(2).all(|r| r[0].y + r[0].height <= r[1].y));
        assert!(out.cards[0].bottom < out.height);
    }

    #[test]
    fn unusual_answers_keep_their_text() {
        let mut fonts = Fonts::new();
        let mut text = |t: &str| {
            let out = layout(&mut fonts, t, 300);
            (out.rows.iter().map(Row::text).collect::<Vec<_>>().join("|"), out.cards.len())
        };
        assert_eq!(text("2 ** 3 is 8"), ("2 ** 3 is 8".into(), 0));
        assert_eq!(text("a ` b"), ("a ` b".into(), 0));
        // Cut off in the middle of a block.
        assert_eq!(text("Run:\n```bash\nls -l"), ("Run:|ls -l".into(), 1));
        assert_eq!(text("``````"), ("".into(), 0));
        assert_eq!(text("2027 is new"), ("2027 is new".into(), 0));
    }

    #[test]
    fn copy_stays_reachable_and_keeps_the_original_code() {
        let mut fonts = Fonts::new();
        let raw = format!("def hello():\n    print('héllo')\n\n{}", "x".repeat(900));
        let out = layout(
            &mut fonts,
            &format!("Example\n```python\n{raw}\n```\nDone\n```\nsecond\n```"),
            TEXT_WIDTH,
        );
        assert!(out.hidden() > 0. && out.view() == MAX_VIEW);
        let x = ((WIDTH as f32 + OPEN_WIDTH) / 2. - SIDE - 30.) as f64;
        let y = |y: f32| (INPUT_HEIGHT + y) as f64;
        let card = &out.cards[0];
        assert_eq!(out.copy_at(0., (x, y(card.top + 10.))), Some(0));
        // Pinned to the top while the code scrolls below it.
        assert_eq!(out.copy_at(card.top + 60., (x, y(10.))), Some(0));
        assert_eq!(out.copy_at(card.top + 60., (x, y(60.))), None);
        assert_eq!(out.copy_at(0., (200., y(card.top + 10.))), None);
        let end = out.hidden();
        assert_eq!(out.copy_at(end, (x, y(out.cards[1].top - end + 10.))), Some(1));
        assert_eq!(out.cards[0].code, raw);
        let limit = TEXT_WIDTH - CARD_PAD as i32;
        for row in &out.rows {
            let size = fonts.measure_styled(Face::Mono, CODE, &row.text()).0;
            assert!(row.indent + size <= limit + 1, "{size}");
        }
    }

    #[test]
    fn compact_states() {
        for (ready, label, w) in [(false, "Searching", 140.), (true, "Reply ready", 120.)] {
            let mut pixels = vec![0; 1120 * 60];
            let view = View::still((w, 28.));
            compact(
                &mut Canvas::with_scale(&mut pixels, 1120, 60, 2.),
                &mut Fonts::new(),
                &view,
                2.,
                label,
                ready,
            );
            assert!(pixels.iter().any(|&p| p == 0xff000000));
            if let Ok(dir) = std::env::var("FERRON_PANEL_PREVIEW") {
                image::RgbaImage::from_fn(320, 60, |x, y| {
                    let [a, r, g, b] = pixels[(y * 1120 + x + 400) as usize].to_be_bytes();
                    image::Rgba([r, g, b, a])
                })
                .save(PathBuf::from(dir).join(format!("{ready}.png")))
                .unwrap();
            }
        }
    }
}
