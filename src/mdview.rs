//! Markdown as it is read: blocks and inline styles parsed, wrapped into lines of styled
//! runs and cut into pages. Pure: the UI supplies the measuring and does the drawing.

use std::ops::Range;

/// What a piece of text is set in. The UI maps this to a font.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct Face {
    /// 0: body. 1..=4: heading of that level (deeper headings are 4).
    pub heading: u8,
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    pub strike: bool,
    /// Quoted text is drawn lighter.
    pub quote: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    pub face: Face,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Marker {
    Bullet,
    Number(String),
    Task(bool),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    Heading(u8, Vec<Span>),
    Paragraph(Vec<Span>),
    Item {
        level: u8,
        marker: Marker,
        spans: Vec<Span>,
    },
    Quote(Vec<Span>),
    Code(Vec<String>),
    Rule,
}

/// A block and the source line (from 0) it starts on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placed {
    pub block: Block,
    pub line: usize,
}

fn is_rule(t: &str) -> bool {
    let mut n = 0;
    let mut first = None;
    for c in t.chars() {
        if c == ' ' {
            continue;
        }
        if !matches!(c, '-' | '*' | '_') || first.is_some_and(|f| f != c) {
            return false;
        }
        first = Some(c);
        n += 1;
    }
    n >= 3
}

/// `(indent columns, marker, rest)` when the line starts a list item.
fn item_start(line: &str) -> Option<(usize, Marker, &str)> {
    let t = line.trim_start_matches([' ', '\t']);
    let indent: usize = line[..line.len() - t.len()]
        .chars()
        .map(|c| if c == '\t' { 4 } else { 1 })
        .sum();
    let (marker, rest) = if let Some(r) = ["- ", "* ", "+ "].iter().find_map(|b| t.strip_prefix(b))
    {
        (Marker::Bullet, r)
    } else {
        let digits = t.chars().take_while(char::is_ascii_digit).count();
        if digits == 0 || digits > 9 {
            return None;
        }
        let r = t[digits..]
            .strip_prefix(". ")
            .or_else(|| t[digits..].strip_prefix(") "))?;
        (Marker::Number(t[..digits].to_string()), r)
    };
    if marker == Marker::Bullet {
        for (box_, done) in [("[ ] ", false), ("[x] ", true), ("[X] ", true)] {
            if let Some(r) = rest.strip_prefix(box_) {
                return Some((indent, Marker::Task(done), r));
            }
        }
        if rest == "[ ]" || rest == "[x]" || rest == "[X]" {
            return Some((indent, Marker::Task(rest != "[ ]"), ""));
        }
    }
    Some((indent, marker, rest))
}

/// Parse `text`. `plain`: no Markdown at all, every line a paragraph (a .txt note).
pub fn parse(text: &str, plain: bool) -> Vec<Placed> {
    let mut out: Vec<Placed> = Vec::new();
    if plain {
        for (i, l) in text.split('\n').enumerate() {
            if !l.trim().is_empty() {
                let spans = vec![Span {
                    text: l.trim_end().to_string(),
                    face: Face::default(),
                }];
                out.push(Placed {
                    block: Block::Paragraph(spans),
                    line: i,
                });
            }
        }
        return out;
    }
    // Text gathered for the block being built, and what it will be.
    enum Open {
        None,
        Para(usize, String),
        Item(usize, u8, Marker, String),
        Quote(usize, String),
        Code(usize, char, Vec<String>),
    }
    let mut open = Open::None;
    fn close(open: &mut Open, out: &mut Vec<Placed>) {
        match std::mem::replace(open, Open::None) {
            Open::None => {}
            Open::Para(line, t) => out.push(Placed {
                block: Block::Paragraph(inline(&t, Face::default())),
                line,
            }),
            Open::Item(line, level, marker, t) => out.push(Placed {
                block: Block::Item {
                    level,
                    marker,
                    spans: inline(&t, Face::default()),
                },
                line,
            }),
            Open::Quote(line, t) => out.push(Placed {
                block: Block::Quote(inline(
                    &t,
                    Face {
                        quote: true,
                        ..Face::default()
                    },
                )),
                line,
            }),
            Open::Code(line, _, lines) => out.push(Placed {
                block: Block::Code(lines),
                line,
            }),
        }
    }
    // Indent columns of the open list's levels, so that nesting is by what is written.
    let mut levels: Vec<usize> = Vec::new();
    for (i, raw) in text.split('\n').enumerate() {
        let raw = raw.trim_end_matches('\r');
        let t = raw.trim();
        if let Open::Code(_, fence, lines) = &mut open {
            if t.starts_with(&fence.to_string().repeat(3)) {
                close(&mut open, &mut out);
            } else {
                lines.push(raw.to_string());
            }
            continue;
        }
        if t.starts_with("```") || t.starts_with("~~~") {
            close(&mut open, &mut out);
            open = Open::Code(i, t.chars().next().unwrap_or('`'), Vec::new());
            continue;
        }
        if t.is_empty() {
            close(&mut open, &mut out);
            continue;
        }
        let indent = raw.len() - raw.trim_start().len();
        let hashes = t.chars().take_while(|c| *c == '#').count();
        if (1..=6).contains(&hashes)
            && indent < 4
            && (t.len() == hashes || t[hashes..].starts_with(' '))
        {
            close(&mut open, &mut out);
            levels.clear();
            let body = t[hashes..].trim().trim_end_matches('#').trim_end();
            let face = Face {
                heading: (hashes as u8).min(4),
                ..Face::default()
            };
            out.push(Placed {
                block: Block::Heading(hashes as u8, inline(body, face)),
                line: i,
            });
            continue;
        }
        if is_rule(t) && !matches!(open, Open::Para(..)) || (is_rule(t) && !t.starts_with('-')) {
            close(&mut open, &mut out);
            out.push(Placed {
                block: Block::Rule,
                line: i,
            });
            continue;
        }
        if let Some(rest) = t.strip_prefix('>') {
            let rest = rest.trim_start();
            match &mut open {
                Open::Quote(_, s) => {
                    s.push(' ');
                    s.push_str(rest);
                }
                _ => {
                    close(&mut open, &mut out);
                    open = Open::Quote(i, rest.to_string());
                }
            }
            continue;
        }
        if let Some((ind, marker, rest)) = item_start(raw) {
            close(&mut open, &mut out);
            while levels.last().is_some_and(|l| *l > ind) {
                levels.pop();
            }
            if levels.last().is_none_or(|l| ind >= *l + 2) {
                levels.push(ind);
            }
            let level = (levels.len() - 1).min(5) as u8;
            open = Open::Item(i, level, marker, rest.trim().to_string());
            continue;
        }
        match &mut open {
            Open::Para(_, s) | Open::Item(_, _, _, s) | Open::Quote(_, s) => {
                s.push(' ');
                s.push_str(t);
            }
            _ => {
                levels.clear();
                open = Open::Para(i, t.to_string());
            }
        }
    }
    close(&mut open, &mut out);
    out
}

/// Inline styles: `**bold**`, `*italic*`, `_italic_`, `` `code` ``, `~~struck~~`,
/// `[text](link)` (shown as its text) and backslash escapes.
pub fn inline(text: &str, base: Face) -> Vec<Span> {
    let chars: Vec<char> = text.chars().collect();
    let mut out: Vec<Span> = Vec::new();
    let mut face = base;
    let mut cur = String::new();
    fn flush(cur: &mut String, face: Face, out: &mut Vec<Span>) {
        if !cur.is_empty() {
            out.push(Span {
                text: std::mem::take(cur),
                face,
            });
        }
    }
    // A run of `mark` can open here only if it is closed later, so a lone * stays a star.
    let closes_later = |from: usize, mark: &[char]| -> bool {
        let mut i = from;
        while i + mark.len() <= chars.len() {
            if chars[i] == '\\' {
                i += 2;
                continue;
            }
            if chars[i..i + mark.len()] == *mark && i > from && !chars[i - 1].is_whitespace() {
                return true;
            }
            i += 1;
        }
        false
    };
    let word_char = |i: Option<usize>| {
        i.and_then(|i| chars.get(i))
            .is_some_and(|c| c.is_alphanumeric())
    };
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        if c == '\\' && next.is_some_and(|n| n.is_ascii_punctuation()) {
            cur.push(next.unwrap());
            i += 2;
            continue;
        }
        if c == '`' {
            if face.code {
                flush(&mut cur, face, &mut out);
                face.code = false;
                i += 1;
                continue;
            }
            if chars[i + 1..].contains(&'`') {
                flush(&mut cur, face, &mut out);
                face.code = true;
                i += 1;
                continue;
            }
        }
        if face.code {
            cur.push(c);
            i += 1;
            continue;
        }
        let two = next == Some(c);
        if (c == '*' || c == '_') && two {
            let opens = !face.bold
                && chars.get(i + 2).is_some_and(|n| !n.is_whitespace())
                && closes_later(i + 2, &[c, c]);
            if face.bold || opens {
                flush(&mut cur, face, &mut out);
                face.bold = !face.bold;
                i += 2;
                continue;
            }
        }
        if c == '~' && two {
            let opens = !face.strike && closes_later(i + 2, &['~', '~']);
            if face.strike || opens {
                flush(&mut cur, face, &mut out);
                face.strike = !face.strike;
                i += 2;
                continue;
            }
        }
        if c == '*' || c == '_' {
            // snake_case stays as it is: an underscore inside a word is no emphasis
            let inside = c == '_' && word_char(i.checked_sub(1)) && word_char(Some(i + 1));
            let opens = !face.italic
                && !inside
                && next.is_some_and(|n| !n.is_whitespace())
                && closes_later(i + 1, &[c]);
            let closes = face.italic && !inside && i > 0 && !chars[i - 1].is_whitespace();
            if opens || closes {
                flush(&mut cur, face, &mut out);
                face.italic = !face.italic;
                i += 1;
                continue;
            }
        }
        if c == '[' {
            // [text](link)
            if let Some(close) = chars[i + 1..]
                .iter()
                .position(|c| *c == ']')
                .map(|p| p + i + 1)
            {
                if chars.get(close + 1) == Some(&'(') {
                    if let Some(end) = chars[close + 2..]
                        .iter()
                        .position(|c| *c == ')')
                        .map(|p| p + close + 2)
                    {
                        flush(&mut cur, face, &mut out);
                        let label: String = chars[i + 1..close].iter().collect();
                        out.extend(inline(&label, face));
                        i = end + 1;
                        continue;
                    }
                }
            }
        }
        cur.push(c);
        i += 1;
    }
    flush(&mut cur, face, &mut out);
    out
}

/// Sizes the layout works with, in dots.
#[derive(Clone, Copy, Debug)]
pub struct Metrics {
    pub width: i32,
    /// Line heights: body, then headings 1 to 4, then code.
    pub body_h: i32,
    pub heading_h: [i32; 4],
    pub code_h: i32,
    /// Room a list level takes, and that a marker is drawn in.
    pub indent: i32,
    /// Between blocks.
    pub gap: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub x: i32,
    pub text: String,
    pub face: Face,
    pub w: i32,
    /// A space stands between this run and the one before it.
    pub spaced: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Deco {
    None,
    /// The first line of a list item: its marker, drawn left of `x`.
    Marker(u8, Marker),
    /// A quoted line: a bar at the left.
    Quote,
    /// A line of a code block: a shaded band.
    Code,
    /// A horizontal rule.
    Rule,
    /// The last line of a heading of level 1 or 2: a line under it.
    Underline(u8),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// Where its text starts.
    pub x: i32,
    pub h: i32,
    /// Room above it (not used at the top of a page).
    pub gap: i32,
    pub runs: Vec<Run>,
    pub deco: Deco,
    /// The source line of its block.
    pub src: usize,
}

fn face_h(m: &Metrics, f: Face) -> i32 {
    match f.heading {
        0 => m.body_h,
        n => m.heading_h[(n as usize - 1).min(3)],
    }
}

/// Wrap `spans` to `width`: lines of runs, each run's `x` from the line's start.
fn wrap(spans: &[Span], width: i32, measure: &mut dyn FnMut(&str, Face) -> f32) -> Vec<Vec<Run>> {
    // Words with the face they are in and whether a space came before them.
    let mut words: Vec<(String, Face, bool)> = Vec::new();
    let mut glue = false;
    for s in spans {
        let mut first = true;
        for (k, w) in s.text.split(' ').enumerate() {
            if k > 0 {
                glue = true;
            }
            if w.is_empty() {
                continue;
            }
            // A span that starts in the middle of a word stays joined to it.
            let spaced = if first && k == 0 { glue } else { true };
            words.push((w.to_string(), s.face, spaced && !words.is_empty()));
            glue = false;
            first = false;
        }
        if s.text.ends_with(' ') {
            glue = true;
        }
    }
    let mut lines: Vec<Vec<Run>> = vec![Vec::new()];
    let mut x = 0f32;
    for (word, face, spaced) in words {
        let space = if spaced { measure(" ", face) } else { 0.0 };
        let mut w = measure(&word, face);
        let fits = x + space + w <= width as f32;
        let line = lines.last_mut().unwrap();
        if !line.is_empty() && fits {
            // Words in one face are one run, so they are shaped together.
            match line.last_mut() {
                Some(r) if r.face == face && spaced => {
                    r.text.push(' ');
                    r.text.push_str(&word);
                    r.w = (x + space + w).ceil() as i32 - r.x;
                }
                _ => line.push(Run {
                    x: (x + space).round() as i32,
                    text: word,
                    face,
                    w: w.ceil() as i32,
                    spaced,
                }),
            }
            x += space + w;
            continue;
        }
        if !line.is_empty() {
            lines.push(Vec::new());
        }
        // A word wider than the line is cut where it stops fitting.
        let mut rest = word;
        while w > width as f32 && rest.chars().count() > 1 {
            let mut cut = 1;
            let cs: Vec<char> = rest.chars().collect();
            while cut < cs.len()
                && measure(&cs[..cut + 1].iter().collect::<String>(), face) <= width as f32
            {
                cut += 1;
            }
            let head: String = cs[..cut].iter().collect();
            let hw = measure(&head, face).ceil() as i32;
            lines.last_mut().unwrap().push(Run {
                x: 0,
                text: head,
                face,
                w: hw,
                spaced: false,
            });
            lines.push(Vec::new());
            rest = cs[cut..].iter().collect();
            w = measure(&rest, face);
        }
        lines.last_mut().unwrap().push(Run {
            x: 0,
            text: rest,
            face,
            w: w.ceil() as i32,
            spaced: false,
        });
        x = w;
    }
    if lines.last().is_some_and(Vec::is_empty) && lines.len() > 1 {
        lines.pop();
    }
    // Words measured one by one add up to a little more than the run they make when
    // it is set as one piece: each run is measured whole and the runs closed up, so
    // the gap between two faces is one space.
    for line in &mut lines {
        let mut x = 0f32;
        for run in line.iter_mut() {
            if run.spaced {
                x += measure(" ", run.face);
            }
            let w = measure(&run.text, run.face);
            run.x = x.round() as i32;
            run.w = w.ceil() as i32;
            x += w;
        }
    }
    lines
}

/// Lay the blocks out as lines. `measure` gives the width of a piece of text in a face.
pub fn layout(
    blocks: &[Placed],
    m: &Metrics,
    measure: &mut dyn FnMut(&str, Face) -> f32,
) -> Vec<Line> {
    let mut out: Vec<Line> = Vec::new();
    let mut prev_item = false;
    for p in blocks {
        let first = out.len();
        let src = p.line;
        let is_item = matches!(p.block, Block::Item { .. });
        // Items of one list stand close together.
        let gap = if out.is_empty() {
            0
        } else if is_item && prev_item {
            m.gap / 3
        } else {
            m.gap
        };
        let push = |x: i32, h: i32, runs: Vec<Run>, deco: Deco, out: &mut Vec<Line>| {
            out.push(Line {
                x,
                h,
                gap: 0,
                runs,
                deco,
                src,
            })
        };
        match &p.block {
            Block::Heading(level, spans) => {
                let h = face_h(
                    m,
                    Face {
                        heading: (*level).min(4),
                        ..Face::default()
                    },
                );
                let lines = wrap(spans, m.width, measure);
                let n = lines.len();
                for (i, runs) in lines.into_iter().enumerate() {
                    let deco = if i + 1 == n && *level <= 2 {
                        Deco::Underline(*level)
                    } else {
                        Deco::None
                    };
                    push(0, h, runs, deco, &mut out);
                }
            }
            Block::Paragraph(spans) => {
                for runs in wrap(spans, m.width, measure) {
                    push(0, m.body_h, runs, Deco::None, &mut out);
                }
            }
            Block::Quote(spans) => {
                let x = m.indent;
                for runs in wrap(spans, m.width - x, measure) {
                    push(x, m.body_h, runs, Deco::Quote, &mut out);
                }
            }
            Block::Item {
                level,
                marker,
                spans,
            } => {
                let x = m.indent * (*level as i32 + 1);
                let lines = wrap(spans, (m.width - x).max(m.indent), measure);
                for (i, runs) in lines.into_iter().enumerate() {
                    let deco = if i == 0 {
                        Deco::Marker(*level, marker.clone())
                    } else {
                        Deco::None
                    };
                    push(x, m.body_h, runs, deco, &mut out);
                }
            }
            Block::Code(lines) => {
                let face = Face {
                    code: true,
                    ..Face::default()
                };
                let pad = m.indent / 3;
                for l in lines {
                    let spans = [Span {
                        text: l.replace('\t', "    "),
                        face,
                    }];
                    // Leading spaces matter in code: they are kept as an offset.
                    let lead = l.chars().take_while(|c| *c == ' ').count();
                    let off = (measure(" ", face) * lead as f32).round() as i32;
                    let wrapped = wrap(&spans, (m.width - 2 * pad - off).max(m.indent), measure);
                    if wrapped.iter().all(Vec::is_empty) {
                        push(pad, m.code_h, Vec::new(), Deco::Code, &mut out);
                    }
                    for runs in wrapped.into_iter().filter(|r| !r.is_empty()) {
                        push(pad + off, m.code_h, runs, Deco::Code, &mut out);
                    }
                }
                if lines.is_empty() {
                    push(pad, m.code_h, Vec::new(), Deco::Code, &mut out);
                }
            }
            Block::Rule => push(0, m.body_h / 2, Vec::new(), Deco::Rule, &mut out),
        }
        if let Some(l) = out.get_mut(first) {
            l.gap = gap;
        }
        prev_item = is_item;
    }
    out
}

/// Cut `lines` into pages `height` dots high. A heading is not left alone at the foot
/// of a page. Always at least one page.
pub fn paginate(lines: &[Line], height: i32) -> Vec<Range<usize>> {
    let mut pages = Vec::new();
    let mut start = 0;
    let mut y = 0;
    let heading = |l: &Line| l.runs.first().is_some_and(|r| r.face.heading > 0);
    let mut i = 0;
    while i < lines.len() {
        let l = &lines[i];
        let need = if i == start { l.h } else { l.gap + l.h };
        if y + need > height && i > start {
            // Take a heading that would be the last thing on the page along.
            let mut cut = i;
            while cut > start + 1 && heading(&lines[cut - 1]) {
                cut -= 1;
            }
            pages.push(start..cut);
            start = cut;
            i = cut;
            y = 0;
            continue;
        }
        y += need;
        i += 1;
    }
    pages.push(start..lines.len());
    pages
}

/// Tick or untick the task on source line `line` of `text`. `None` when there is none.
pub fn toggle_task(text: &str, line: usize) -> Option<String> {
    let mut lines: Vec<String> = text.split('\n').map(str::to_string).collect();
    let l = lines.get_mut(line)?;
    let (from, to) = if let Some(p) = l.find("[ ]") {
        (p, "[x]")
    } else {
        (l.find("[x]").or_else(|| l.find("[X]"))?, "[ ]")
    };
    // Only the box right after the item's marker counts.
    if !matches!(item_start(l), Some((_, Marker::Task(_), _))) || l[..from].trim_start().len() > 2 {
        return None;
    }
    l.replace_range(from..from + 3, to);
    Some(lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(spans: &[Span]) -> String {
        spans.iter().map(|s| s.text.as_str()).collect()
    }

    #[test]
    fn blocks() {
        let doc = "# Title\n\nFirst line\nsecond line.\n\n- one\n  - two\n    more\n- [ ] todo\n- [x] done\n1. first\n\n> quoted\n> text\n\n---\n```\ncode  here\n```\n## Sub ##";
        let b = parse(doc, false);
        let kinds: Vec<String> = b
            .iter()
            .map(|p| match &p.block {
                Block::Heading(n, s) => format!("h{n}:{}", plain(s)),
                Block::Paragraph(s) => format!("p:{}", plain(s)),
                Block::Item {
                    level,
                    marker,
                    spans,
                } => format!("i{level}{marker:?}:{}", plain(spans)),
                Block::Quote(s) => format!("q:{}", plain(s)),
                Block::Code(l) => format!("c:{}", l.join("|")),
                Block::Rule => "r".into(),
            })
            .collect();
        assert_eq!(
            kinds,
            vec![
                "h1:Title",
                "p:First line second line.",
                "i0Bullet:one",
                "i1Bullet:two more",
                "i0Task(false):todo",
                "i0Task(true):done",
                "i0Number(\"1\"):first",
                "q:quoted text",
                "r",
                "c:code  here",
                "h2:Sub",
            ]
        );
        assert_eq!(b[0].line, 0);
        assert_eq!(b[4].line, 8);
    }

    #[test]
    fn inline_styles() {
        let s = inline(
            "a **bold** and *it* `co*de` ~~gone~~ [link](http://x) 2 * 3 snake_case_x \\*",
            Face::default(),
        );
        let got: Vec<(String, String)> = s
            .iter()
            .map(|s| {
                let f = s.face;
                let mut k = String::new();
                for (on, c) in [
                    (f.bold, 'b'),
                    (f.italic, 'i'),
                    (f.code, 'c'),
                    (f.strike, 's'),
                ] {
                    if on {
                        k.push(c);
                    }
                }
                (s.text.clone(), k)
            })
            .collect();
        let want = [
            ("a ", ""),
            ("bold", "b"),
            (" and ", ""),
            ("it", "i"),
            (" ", ""),
            ("co*de", "c"),
            (" ", ""),
            ("gone", "s"),
            (" ", ""),
            ("link", ""),
            (" 2 * 3 snake_case_x *", ""),
        ];
        let want: Vec<(String, String)> = want
            .iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect();
        assert_eq!(got, want);
    }

    fn metrics(width: i32) -> Metrics {
        Metrics {
            width,
            body_h: 30,
            heading_h: [60, 50, 40, 34],
            code_h: 28,
            indent: 40,
            gap: 12,
        }
    }

    /// Every character 10 dots wide, bold 12.
    fn measure(s: &str, f: Face) -> f32 {
        s.chars().count() as f32 * if f.bold { 12.0 } else { 10.0 }
    }

    #[test]
    fn wraps_and_keeps_faces_as_runs() {
        let b = parse("one two **three four** five", false);
        let lines = layout(&b, &metrics(150), &mut measure);
        let text: Vec<Vec<(&str, i32)>> = lines
            .iter()
            .map(|l| l.runs.iter().map(|r| (r.text.as_str(), r.x)).collect())
            .collect();
        // "one two" = 70; " three" in bold ends at 142; " four" does not fit
        assert_eq!(
            text,
            vec![
                vec![("one two", 0), ("three", 82)],
                vec![("four", 0), ("five", 58)]
            ]
        );
        assert!(lines[0].runs[1].face.bold && !lines[1].runs[1].face.bold);
    }

    #[test]
    fn style_change_inside_a_word_does_not_add_a_space() {
        let b = parse("un**bold**ed x", false);
        let lines = layout(&b, &metrics(400), &mut measure);
        let xs: Vec<(&str, i32)> = lines[0]
            .runs
            .iter()
            .map(|r| (r.text.as_str(), r.x))
            .collect();
        assert_eq!(xs, vec![("un", 0), ("bold", 20), ("ed x", 68)]);
    }

    #[test]
    fn items_are_indented_and_marked_once() {
        let b = parse("- a long item that wraps\n  - inner\n\ntext", false);
        let lines = layout(&b, &metrics(200), &mut measure);
        assert_eq!(lines[0].deco, Deco::Marker(0, Marker::Bullet));
        assert_eq!(lines[0].x, 40);
        assert_eq!(lines[1].deco, Deco::None);
        assert_eq!(lines[1].x, 40);
        let inner = lines
            .iter()
            .find(|l| l.deco == Deco::Marker(1, Marker::Bullet))
            .unwrap();
        assert_eq!((inner.x, inner.gap), (80, 4));
        assert_eq!(lines.last().unwrap().gap, 12);
    }

    #[test]
    fn long_word_is_cut() {
        let b = parse("abcdefghijklmnopqrstuvwxyz", false);
        let lines = layout(&b, &metrics(100), &mut measure);
        let t: Vec<&str> = lines.iter().map(|l| l.runs[0].text.as_str()).collect();
        assert_eq!(t, vec!["abcdefghij", "klmnopqrst", "uvwxyz"]);
    }

    #[test]
    fn pages_keep_a_heading_with_its_text() {
        let b = parse("para one\n\npara two\n\n## Head\n\nbody text", false);
        let lines = layout(&b, &metrics(400), &mut measure);
        // 30 + (12+30) = 72; the heading (12+50) would fit in 140 but not its text
        let pages = paginate(&lines, 140);
        assert_eq!(pages, vec![0..2, 2..4]);
        assert_eq!(paginate(&[], 100), vec![0..0]);
    }

    #[test]
    fn code_keeps_its_spaces_and_plain_text_its_lines() {
        let b = parse("```\n  x = 1\n\n```", false);
        let lines = layout(&b, &metrics(400), &mut measure);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].x, 13 + 20);
        assert_eq!(lines[0].deco, Deco::Code);
        assert!(lines[1].runs.is_empty());
        let p = parse("# not a heading\n- nor a list", true);
        assert!(matches!(&p[0].block, Block::Paragraph(s) if s[0].text == "# not a heading"));
        assert_eq!(p.len(), 2);
    }

    #[test]
    fn tasks_toggle() {
        let doc = "x\n- [ ] milk\n  - [x] eggs\nplain [ ] box";
        assert_eq!(
            toggle_task(doc, 1).unwrap(),
            "x\n- [x] milk\n  - [x] eggs\nplain [ ] box"
        );
        assert_eq!(
            toggle_task(doc, 2).unwrap(),
            "x\n- [ ] milk\n  - [ ] eggs\nplain [ ] box"
        );
        assert!(toggle_task(doc, 0).is_none());
        assert!(toggle_task(doc, 3).is_none());
    }
}
