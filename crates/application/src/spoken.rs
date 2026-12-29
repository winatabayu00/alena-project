//! What is said aloud, derived from the visible reply. The text on screen stays authoritative:
//! this may drop markup and spell out figures, never change a fact, a status or a negation.
//! Anything it cannot read for certain is left as written.

/// Pieces handed to the voice are about one or two sentences: long enough to sound natural, short
/// enough to start soon and stop fast.
pub const MAX_SEGMENT: usize = 180;
const MIN_SEGMENT: usize = 60;
/// The first piece may be shorter, so the voice starts early.
const FIRST_SEGMENT: usize = 24;
/// A sentence already this long is handed over at its next clause boundary.
const CLAUSE_SEGMENT: usize = 120;
/// A blank line, carried through as one token. Control characters of the reply are dropped first.
const PARAGRAPH: &str = "\u{1}";

/// One piece to say and how long to stay quiet after it.
#[derive(Debug, Clone, PartialEq)]
pub struct Segment {
    pub text: String,
    pub pause: Pause,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pause {
    /// Cut inside a sentence.
    Clause,
    /// A colon: something follows.
    Lead,
    Sentence,
    Question,
    Paragraph,
}

impl Pause {
    /// The owner's pause setting is the sentence pause; the others follow it, by style.
    pub fn millis(self, base: u64, preset: &str) -> u64 {
        // Percent of the sentence pause: clause, lead, question, paragraph.
        let [clause, lead, question, paragraph] = match preset {
            "professional" => [45, 80, 110, 170],
            "calm" => [65, 100, 130, 200],
            "playful" => [30, 60, 120, 140],
            _ => [40, 75, 120, 160],
        };
        base * match self {
            Pause::Clause => clause,
            Pause::Lead => lead,
            Pause::Sentence => 100,
            Pause::Question => question,
            Pause::Paragraph => paragraph,
        } / 100
    }
}

/// `1. ` or `2) ` in front of a list item.
fn numbered(line: &str) -> Option<(&str, &str)> {
    let digits = line.len() - line.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let rest = line[digits..].strip_prefix(['.', ')'])?;
    ((1..=2).contains(&digits) && (rest.is_empty() || rest.starts_with(' ')))
        .then(|| (&line[..digits], rest.trim_start()))
}

/// Markdown to plain sentences. Code and tables are not read; the flag says something was left out.
fn plain(markdown: &str, indonesian: bool) -> (String, bool) {
    let mut out: Vec<String> = Vec::new();
    let mut fenced = false;
    let mut omitted = false;
    let mut gap = false;
    for raw in markdown.lines() {
        let line = raw.trim();
        if line.starts_with("```") {
            fenced = !fenced;
            omitted = true;
            continue;
        }
        if fenced || line.starts_with('|') {
            omitted = true;
            continue;
        }
        if line.is_empty() {
            gap = !out.is_empty();
            continue;
        }
        let line = line.trim_start_matches(['#', '>']).trim_start();
        // A tick box is a status, so it is said.
        let (done, open) = match indonesian {
            true => ("Selesai: ", "Belum: "),
            false => ("Done: ", "Not done: "),
        };
        let (lead, line) = [
            ("- [ ] ", open),
            ("- [x] ", done),
            ("- [X] ", done),
            ("- ", ""),
            ("* ", ""),
            ("• ", ""),
        ]
        .iter()
        .find_map(|(mark, said)| Some((said.to_string(), line.strip_prefix(mark)?)))
        // "1. Kirim" is one phrase, not the sentence "1".
        .or_else(|| {
            let (n, rest) = numbered(line)?;
            (!rest.is_empty()).then(|| (format!("{n}, "), rest))
        })
        .unwrap_or((String::new(), line));
        let line = inline(line, &mut omitted, indonesian);
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if std::mem::take(&mut gap) {
            out.push(PARAGRAPH.into());
        }
        // A heading or list item is its own sentence.
        if line.ends_with(['.', '!', '?', ':', ',', ';', '…']) {
            out.push(format!("{lead}{line}"));
        } else {
            out.push(format!("{lead}{line}."));
        }
    }
    (out.join(" "), omitted)
}

/// Pictures are not read, except the ones that carry a status.
fn picture(c: char, indonesian: bool) -> Option<&'static str> {
    Some(match (c, indonesian) {
        ('✅' | '✔' | '☑', true) => "tanda centang",
        ('✅' | '✔' | '☑', false) => "check mark",
        ('❌' | '✗' | '✘', true) => "tanda silang",
        ('❌' | '✗' | '✘', false) => "cross mark",
        ('⚠', true) => "peringatan",
        ('⚠', false) => "warning",
        ('\u{1F000}'..='\u{1FAFF}' | '\u{2600}'..='\u{27BF}' | '\u{FE0F}' | '\u{200D}', _) => "",
        _ => return None,
    })
}

/// Links keep their label, addresses and command-like code are not read.
fn inline(line: &str, omitted: &mut bool, indonesian: bool) -> String {
    let mut text = String::new();
    for (i, part) in line.split('`').enumerate() {
        if i % 2 == 1 && part.contains(' ') {
            *omitted = true;
        } else {
            text.push_str(part);
        }
    }
    while let Some(mid) = text.find("](") {
        let Some(open) = text[..mid].rfind('[') else {
            break;
        };
        let Some(close) = text[mid..].find(')') else {
            break;
        };
        let label = text[open + 1..mid].to_string();
        text.replace_range(open..=mid + close, &label);
    }
    let text = text.replace("**", "").replace("__", "").replace('*', "");
    let mut said = String::new();
    for c in text.chars() {
        match picture(c, indonesian) {
            Some(name) => said.push_str(&format!(" {name} ")),
            None if c.is_control() => said.push(' '),
            None => said.push(c),
        }
    }
    let link = if indonesian { "tautan" } else { "link" };
    said.split_whitespace()
        .map(|w| {
            if w.starts_with("http://") || w.starts_with("https://") {
                let end = w.trim_end_matches(['.', ',', ')']).len();
                format!("{link}{}", &w[end..])
            } else {
                w.into()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn terbilang(n: u64) -> String {
    const UNIT: [&str; 12] = [
        "nol", "satu", "dua", "tiga", "empat", "lima", "enam", "tujuh", "delapan", "sembilan",
        "sepuluh", "sebelas",
    ];
    let join = |head: String, rest: u64| match rest {
        0 => head,
        _ => format!("{head} {}", terbilang(rest)),
    };
    match n {
        0..=11 => UNIT[n as usize].into(),
        12..=19 => format!("{} belas", UNIT[(n - 10) as usize]),
        20..=99 => join(format!("{} puluh", terbilang(n / 10)), n % 10),
        100..=199 => join("seratus".into(), n - 100),
        200..=999 => join(format!("{} ratus", terbilang(n / 100)), n % 100),
        1000..=1999 => join("seribu".into(), n - 1000),
        2000..=999_999 => join(format!("{} ribu", terbilang(n / 1000)), n % 1000),
        1_000_000..=999_999_999 => {
            join(format!("{} juta", terbilang(n / 1_000_000)), n % 1_000_000)
        }
        1_000_000_000..=999_999_999_999 => join(
            format!("{} miliar", terbilang(n / 1_000_000_000)),
            n % 1_000_000_000,
        ),
        _ => join(
            format!("{} triliun", terbilang(n / 1_000_000_000_000)),
            n % 1_000_000_000_000,
        ),
    }
}

fn digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

/// `1250`, `1.250.000`, `3,5` or `3.5` as words; `None` for anything else (versions, codes,
/// numbers with a leading zero).
fn number(s: &str) -> Option<String> {
    let whole = |s: &str| {
        (digits(s) && (s == "0" || !s.starts_with('0')) && s.len() <= 15)
            .then(|| s.parse().ok().map(terbilang))
            .flatten()
    };
    let grouped = |s: &str| {
        let mut groups = s.split('.');
        let first = groups.next()?;
        let rest: Vec<&str> = groups.collect();
        if first.len() > 3 || rest.is_empty() || rest.iter().any(|g| g.len() != 3 || !digits(g)) {
            return None;
        }
        whole(&format!("{first}{}", rest.concat()))
    };
    let decimal = |head: &str, tail: &str| {
        let head = grouped(head).or_else(|| whole(head))?;
        digits(tail).then(|| {
            let tail: Vec<String> = tail
                .bytes()
                .map(|b| terbilang(u64::from(b - b'0')))
                .collect();
            format!("{head} koma {}", tail.join(" "))
        })
    };
    if let Some((head, tail)) = s.split_once(',') {
        // "1,200" is a thousand to one writer and a fraction to another: left as written.
        return (tail.len() != 3).then(|| decimal(head, tail)).flatten();
    }
    whole(s).or_else(|| grouped(s)).or_else(|| {
        let (head, tail) = s.split_once('.')?;
        (tail.len() != 3).then(|| decimal(head, tail)).flatten()
    })
}

const MONTHS: [&str; 12] = [
    "Januari",
    "Februari",
    "Maret",
    "April",
    "Mei",
    "Juni",
    "Juli",
    "Agustus",
    "September",
    "Oktober",
    "November",
    "Desember",
];

/// `2026-12-28`, or `28/12/2026` when it cannot be read as month first.
fn date(w: &str) -> Option<String> {
    let parts = |sep| {
        let p: Vec<&str> = w.split(sep).collect();
        (p.len() == 3 && p.iter().all(|x| digits(x))).then_some(p)
    };
    let (y, m, d) = if let Some(p) = parts('-').filter(|p| p[0].len() == 4 && p[1].len() == 2) {
        (p[0], p[1], p[2])
    } else {
        let p = parts('/').filter(|p| p[2].len() == 4)?;
        (p[2], p[1], p[0])
    };
    let (year, m, d): (u64, usize, u64) = (y.parse().ok()?, m.parse().ok()?, d.parse().ok()?);
    if w.contains('/') && d <= 12 && d != m as u64 {
        return None;
    }
    let month = MONTHS.get(m.checked_sub(1)?)?;
    (1..=31)
        .contains(&d)
        .then(|| format!("{} {month} {}", terbilang(d), terbilang(year)))
}

fn clock(w: &str) -> Option<String> {
    let (h, m) = w.split_once(':')?;
    if !digits(h) || !digits(m) || h.len() > 2 || m.len() != 2 {
        return None;
    }
    let (h, m): (u64, u64) = (h.parse().ok()?, m.parse().ok()?);
    if h > 23 || m > 59 {
        return None;
    }
    let minutes = match m {
        0 => String::new(),
        1..=9 => format!(" nol {}", terbilang(m)),
        _ => format!(" {}", terbilang(m)),
    };
    Some(format!("{}{minutes}", terbilang(h)))
}

/// `1,250.75` as an amount written the English way.
fn english(s: &str) -> Option<String> {
    let (whole, cents) = s.split_once('.').map_or((s, None), |(w, c)| (w, Some(c)));
    if cents.is_some_and(|c| !digits(c) || c.len() > 2) {
        return None;
    }
    let whole = number(&whole.replace(',', "."))?;
    Some(match cents {
        Some(c) if c.bytes().any(|b| b != b'0') => {
            let tail: Vec<String> = c.bytes().map(|b| terbilang(u64::from(b - b'0'))).collect();
            format!("{whole} koma {}", tail.join(" "))
        }
        _ => whole,
    })
}

/// An amount and its currency: `Rp1.000`, `Rp5.000,-`, `$12.50`.
fn money(w: &str) -> Option<(String, &'static str)> {
    if let Some(amount) = w.strip_prefix("Rp") {
        let amount = amount.trim_start_matches('.');
        let amount = amount.strip_suffix(",-").unwrap_or(amount);
        let amount = amount.strip_suffix(",00").unwrap_or(amount);
        return Some((number(amount)?, "rupiah"));
    }
    for (sign, name) in [("US$", "dolar"), ("$", "dolar"), ("€", "euro")] {
        if let Some(amount) = w.strip_prefix(sign) {
            return Some((english(amount)?, name));
        }
    }
    None
}

/// Short forms with one meaning.
fn short(w: &str) -> Option<&'static str> {
    Some(match w {
        "dll" => "dan lain-lain",
        "dsb" => "dan sebagainya",
        "dst" => "dan seterusnya",
        "yg" => "yang",
        "dgn" => "dengan",
        "utk" => "untuk",
        "tdk" => "tidak",
        "blm" => "belum",
        "sdh" => "sudah",
        "krn" => "karena",
        "jgn" => "jangan",
        "tsb" => "tersebut",
        "sbb" => "sebagai berikut",
        "tgl" => "tanggal",
        _ => return None,
    })
}

fn word(w: &str) -> Option<String> {
    if let Some(full) = short(w) {
        return Some(full.into());
    }
    // "Yg" opens a sentence; "DLL" is a library.
    let mut letters = w.chars();
    if let Some(first) = letters.next().filter(|c| c.is_uppercase()) {
        let rest = letters.as_str();
        if let Some(full) = short(&format!("{}{rest}", first.to_lowercase())) {
            return Some(format!("{}{}", full[..1].to_uppercase(), &full[1..]));
        }
    }
    if let Some((amount, currency)) = money(w) {
        return Some(format!("{amount} {currency}"));
    }
    if let Some(said) = clock(w).or_else(|| date(w)) {
        return Some(said);
    }
    // "09:00-10:30" and "3–5". A plain hyphen between numbers may be a score or a code.
    if let Some((from, to)) = w.split_once(['-', '–']) {
        if let (Some(from), Some(to)) = (clock(from), clock(to)) {
            return Some(format!("{from} sampai {to}"));
        }
        if w.contains('–') {
            if let (Some(from), Some(to)) = (number(from), number(to)) {
                return Some(format!("{from} sampai {to}"));
            }
        }
    }
    if let Some(n) = w.strip_prefix("ke-") {
        return number(n).map(|n| format!("ke{n}"));
    }
    if let Some(n) = w.strip_suffix('%') {
        return number(n).map(|n| format!("{n} persen"));
    }
    if let Some(n) = w.strip_prefix('-') {
        return number(n).map(|n| format!("minus {n}"));
    }
    number(w)
}

fn unit(w: &str) -> Option<&'static str> {
    Some(match w {
        "km" => "kilometer",
        "cm" => "sentimeter",
        "mm" => "milimeter",
        "kg" => "kilogram",
        "ms" => "milidetik",
        _ => return None,
    })
}

const CLOSING: [char; 9] = ['.', ',', ';', ':', '!', '?', ')', '"', '…'];

/// Spell out figures and short forms. Indonesian only: other locales are left to the voice.
fn normalize(text: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    // The figure just said, so a unit after it can be named.
    let mut figure = false;
    let mut words = text.split(' ').filter(|w| !w.is_empty()).peekable();
    while let Some(token) = words.next() {
        let start = token.len() - token.trim_start_matches(['(', '"', '\'']).len();
        let end = token
            .trim_end_matches(|c| CLOSING.contains(&c) || c == '\'')
            .len()
            .max(start);
        let (head, core, tail) = (&token[..start], &token[start..end], &token[end..]);
        let after_figure = std::mem::take(&mut figure);
        // A title keeps its name in the same sentence.
        if let Some(rest) = tail.strip_prefix('.') {
            let title = match core {
                "dr" => "dokter",
                "Dr" => "Doktor",
                "Bpk" => "Bapak",
                "Jl" => "Jalan",
                _ => "",
            };
            if !title.is_empty() {
                out.push(format!("{head}{title}{rest}"));
                continue;
            }
            let numbered = words
                .peek()
                .is_some_and(|w| w.starts_with(|c: char| c.is_ascii_digit()));
            if numbered && matches!(core, "No" | "no") {
                out.push(format!("{head}{}omor{rest}", &core[..1]));
                continue;
            }
        }
        // "Rp 1.000" is one amount, and "Rp1,5 juta" puts the currency last.
        let joined = match (core, tail, words.peek()) {
            ("Rp", "" | ".", Some(next)) => {
                let amount = next.trim_end_matches(CLOSING);
                money(&format!("Rp{amount}")).map(|m| (m, next[amount.len()..].to_string()))
            }
            _ => None,
        };
        let (amount, tail) = match joined {
            Some((amount, rest)) => {
                words.next();
                (Some(amount), rest)
            }
            None => (money(core), tail.to_string()),
        };
        if let Some((amount, currency)) = amount {
            if let Some(next) = words.peek().filter(|_| tail.is_empty()) {
                let scale = next.trim_end_matches(CLOSING);
                if matches!(scale, "ribu" | "juta" | "miliar" | "triliun") {
                    out.push(format!(
                        "{head}{amount} {scale} {currency}{}",
                        &next[scale.len()..]
                    ));
                    words.next();
                    continue;
                }
            }
            out.push(format!("{head}{amount} {currency}{tail}"));
            continue;
        }
        if let Some(name) = unit(core).filter(|_| after_figure) {
            out.push(format!("{head}{name}{tail}"));
            continue;
        }
        if core == "&" {
            out.push("dan".into());
            continue;
        }
        let mut said = word(core).unwrap_or_else(|| core.into());
        figure = tail.is_empty() && number(core).is_some();
        // "jam 09:00" must not become "jam jam".
        let after_hour = out.last().is_some_and(|w| {
            let w = w.to_lowercase();
            w.ends_with("jam") || w.ends_with("pukul")
        });
        if core.contains(':') && said != core && !after_hour {
            said = format!("jam {said}");
        }
        out.push(format!("{head}{said}{tail}"));
    }
    out.join(" ")
}

/// A full stop that does not end a sentence: a title, an initial or a short form.
fn abbreviated(token: &str) -> bool {
    let Some(bare) = token.trim_start_matches(['(', '"', '\'']).strip_suffix('.') else {
        return false;
    };
    let mut letters = bare.chars();
    let initial = letters.next().is_some_and(char::is_uppercase) && letters.next().is_none();
    initial
        || matches!(
            bare.to_lowercase().as_str(),
            "no" | "dr"
                | "drs"
                | "ir"
                | "prof"
                | "bpk"
                | "ibu"
                | "sdr"
                | "jl"
                | "hal"
                | "pt"
                | "cv"
                | "mr"
                | "mrs"
                | "ms"
                | "vs"
                | "e.g"
                | "i.e"
                | "a.n"
                | "u.p"
                | "s.d"
        )
}

/// Where to cut a sentence that is too long: the last clause mark, else before a joining word,
/// else a space. Looks at the first `MAX_SEGMENT` characters only.
fn cut_at(sentence: &str) -> usize {
    let limit = sentence
        .char_indices()
        .nth(MAX_SEGMENT)
        .map_or(sentence.len(), |(i, _)| i);
    let head = &sentence[..limit];
    // A mark counts only at the end of a word: "3,5" and "09:30" stay whole.
    let mark = head
        .match_indices(' ')
        .map(|(i, _)| i)
        .rfind(|i| *i >= MIN_SEGMENT && head[..*i].ends_with([',', ';', ':']));
    let joint = || {
        [
            " dan ",
            " atau ",
            " tetapi ",
            " tapi ",
            " karena ",
            " sehingga ",
            " supaya ",
            " sedangkan ",
            " and ",
            " or ",
            " but ",
            " because ",
            " so ",
        ]
        .iter()
        .filter_map(|j| head.rfind(j))
        .filter(|i| *i >= MIN_SEGMENT)
        .max()
    };
    mark.or_else(joint)
        .or_else(|| head.rfind(' '))
        .filter(|i| *i > 0)
        .unwrap_or(limit)
}

/// The finished pieces, and the text that is still open. A piece depends only on the text before its
/// end, so the pieces of a reply still being written never change as it grows.
fn compose(text: &str) -> (Vec<Segment>, String) {
    let mut out: Vec<Segment> = Vec::new();
    let mut current = String::new();
    for token in text.split_whitespace() {
        if token == PARAGRAPH {
            let long_enough = current.chars().count() >= FIRST_SEGMENT;
            if long_enough {
                out.push(Segment {
                    text: std::mem::take(&mut current),
                    pause: Pause::Paragraph,
                });
            } else if let Some(last) = out.last_mut().filter(|_| current.is_empty()) {
                last.pause = Pause::Paragraph;
            }
            continue;
        }
        if !current.is_empty() {
            current.push(' ');
        }
        current.push_str(token);
        while current.chars().count() > MAX_SEGMENT {
            let rest = current.split_off(cut_at(&current));
            out.push(Segment {
                text: std::mem::replace(&mut current, rest.trim_start().into()),
                pause: Pause::Clause,
            });
        }
        let bare = token.trim_end_matches(['"', ')', '\'']);
        let length = current.chars().count();
        let least = if out.is_empty() {
            FIRST_SEGMENT
        } else {
            MIN_SEGMENT
        };
        let pause = if bare.ends_with(['!', '?']) {
            Pause::Question
        } else if bare.ends_with(['.', '…']) && !abbreviated(bare) {
            Pause::Sentence
        } else if length >= CLAUSE_SEGMENT && bare.ends_with(':') {
            Pause::Lead
        } else if length >= CLAUSE_SEGMENT && bare.ends_with([',', ';']) {
            Pause::Clause
        } else {
            continue;
        };
        if length >= least {
            out.push(Segment {
                text: std::mem::take(&mut current),
                pause,
            });
        }
    }
    (out, current)
}

fn prepared(markdown: &str, locale: &str) -> (String, bool) {
    let indonesian = locale == "id-ID";
    let (text, omitted) = plain(markdown, indonesian);
    match indonesian {
        true => (normalize(&text), omitted),
        false => (text, omitted),
    }
}

/// The visible reply as the pieces to speak, in order.
pub fn speech(markdown: &str, locale: &str) -> Vec<Segment> {
    let (text, omitted) = prepared(markdown, locale);
    let (mut out, rest) = compose(&text);
    if !rest.is_empty() {
        out.push(Segment {
            text: rest,
            pause: Pause::Sentence,
        });
    }
    if omitted {
        // Its own piece, so it never changes one that was already read.
        out.push(Segment {
            text: match locale {
                "id-ID" => "Detailnya ada di layar.",
                _ => "The details are on screen.",
            }
            .into(),
            pause: Pause::Sentence,
        });
    }
    out
}

/// The pieces of a reply still being written that no later text can change.
pub fn settled(markdown: &str, locale: &str) -> Vec<Segment> {
    let text = closed(markdown);
    compose(&prepared(text, locale).0).0
}

/// Everything before markup or a list mark that is still open on the last line.
fn closed(markdown: &str) -> &str {
    let start = markdown.rfind('\n').map_or(0, |i| i + 1);
    let line = &markdown[start..];
    let bare = line.trim();
    if matches!(bare, "-" | "*" | "•" | "- [ ]" | "- [x]" | "- [X]")
        || numbered(bare).is_some_and(|(_, rest)| rest.is_empty())
        || bare.trim_start_matches(['#', '>']).is_empty()
    {
        return &markdown[..start];
    }
    let tick = (line.matches('`').count() % 2 == 1)
        .then(|| line.rfind('`'))
        .flatten();
    let link = line.rfind('[').filter(|open| {
        let rest = &line[*open..];
        match rest.find(']') {
            None => true,
            Some(end) => rest[end..].starts_with("](") && !rest[end..].contains(')'),
        }
    });
    match tick.into_iter().chain(link).min() {
        Some(at) => &markdown[..start + at],
        None => markdown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(all: Vec<Segment>) -> Vec<String> {
        all.into_iter().map(|s| s.text).collect()
    }

    fn said(input: &str) -> String {
        texts(speech(input, "id-ID")).join(" ")
    }

    #[test]
    fn figures_keep_their_value() {
        for (input, expected) in [
            (
                "Totalnya Rp1.250.000.",
                "Totalnya satu juta dua ratus lima puluh ribu rupiah.",
            ),
            ("Rp 2.000 saja.", "dua ribu rupiah saja."),
            ("Rapat 09:30 WIB.", "Rapat jam sembilan tiga puluh WIB."),
            ("Mulai pukul 09:05.", "Mulai pukul sembilan nol lima."),
            ("Ukuran 3.5 GB.", "Ukuran tiga koma lima GB."),
            ("Naik 12% hari ini.", "Naik dua belas persen hari ini."),
            ("Ada 1.000 baris.", "Ada seribu baris."),
            ("Suhu -5 derajat.", "Suhu minus lima derajat."),
            (
                "Anggaran Rp1,5 juta saja.",
                "Anggaran satu koma lima juta rupiah saja.",
            ),
            (
                "Harga Rp5.000,- per hari.",
                "Harga lima ribu rupiah per hari.",
            ),
            (
                "Biaya $12.50 sebulan.",
                "Biaya dua belas koma lima nol dolar sebulan.",
            ),
            (
                "Biaya $1,250 setahun.",
                "Biaya seribu dua ratus lima puluh dolar setahun.",
            ),
            (
                "Rilis 2026-12-28.",
                "Rilis dua puluh delapan Desember dua ribu dua puluh enam.",
            ),
            (
                "Rilis 28/12/2026.",
                "Rilis dua puluh delapan Desember dua ribu dua puluh enam.",
            ),
            (
                "Rapat 09:00-10:30.",
                "Rapat jam sembilan sampai sepuluh tiga puluh.",
            ),
            ("Butuh 3–5 hari.", "Butuh tiga sampai lima hari."),
            ("Percobaan ke-2 gagal.", "Percobaan kedua gagal."),
            ("Jaraknya 10 km.", "Jaraknya sepuluh kilometer."),
            (
                "Temui dr. Budi di Jl. Merdeka.",
                "Temui dokter Budi di Jalan Merdeka.",
            ),
            ("Yg ini belum.", "Yang ini belum."),
        ] {
            assert_eq!(said(input), expected, "{input}");
        }
    }

    #[test]
    fn what_is_uncertain_stays_as_written() {
        for input in [
            "Versi 1.2.3 dipakai.",
            "Kode 0812 dan v3 serta M1.",
            "Pakai API, JSON, GitHub dan SQL.",
            "Approve request #123 masih pending.",
            // Either day or month first, a thousand or a fraction, a score or a range.
            "Tanggal 05/06/2026 belum pasti.",
            "Nilainya 1,200 kata laporan.",
            "Skor 3-5 dan DLL tetap.",
        ] {
            assert_eq!(said(input), input);
        }
    }

    #[test]
    fn negation_and_status_are_untouched() {
        assert_eq!(
            said("Deploy gagal; retry belum dilakukan."),
            "Deploy gagal; retry belum dilakukan."
        );
        assert_eq!(said("Email tdk terkirim."), "Email tidak terkirim.");
    }

    #[test]
    fn markup_code_tables_and_links_are_not_read() {
        let text = "# Hasil\n- **Selesai** [laporan](https://x.test/a)\n```\nrm -rf /\n```\n| a |\nJalankan `rm -rf build` di https://x.test.";
        let out = said(text);
        assert!(!out.contains("rm -rf") && !out.contains("http") && !out.contains('|'));
        assert!(
            out.contains("Selesai laporan") && out.contains("Detailnya ada di layar."),
            "{out}"
        );
    }

    #[test]
    fn a_status_in_a_mark_is_said() {
        assert_eq!(
            said("- [x] Build\n- [ ] Deploy"),
            "Selesai: Build. Belum: Deploy."
        );
        assert_eq!(said("❌ Deploy 🎉"), "tanda silang Deploy.");
        assert_eq!(
            said("1. Kirim laporan\n2. Tutup tiket"),
            "satu, Kirim laporan. dua, Tutup tiket."
        );
    }

    /// What is spoken early must be exactly how the finished reply starts, wherever the text stops.
    #[test]
    fn settled_segments_are_a_prefix_of_the_finished_reply() {
        let reply = "Oke, saya cek dulu agendanya. Ada rapat jam 9:00 dengan tim, lalu review `cargo test, lib` \
                     dan [laporan, versi akhir](https://x.test/a). Tugasnya:\n\n\
                     1. Kirim laporan 3,5 GB ke server\n2. Balas email dr. Budi, penting\n- [x] Rilis Rp 2.000, beres\n\n\
                     ```sh\nrm -rf, build. now\n```\n\n\
                     Setelah itu kita bahas rencana minggu depan, termasuk anggaran Rp1.250.000 dan pembagian \
                     kerja antara tim aplikasi, tim server dan tim desain yang sampai sekarang belum sempat \
                     dibicarakan sama sekali karena jadwalnya selalu bentrok, jadi perlu waktu khusus. Selesai.";
        let whole = texts(speech(reply, "id-ID"));
        let mut most = 0;
        for (end, _) in reply.char_indices() {
            let now = texts(settled(crate::partial::finished(&reply[..end]), "id-ID"));
            assert!(
                now.len() >= most && now[..] == whole[..now.len()],
                "{:?}: {now:?}",
                &reply[..end]
            );
            most = now.len();
        }
        assert!(most >= 4, "{most} of {}", whole.len());
        assert!(
            whole[0].starts_with("Oke, saya cek"),
            "starts early: {whole:?}"
        );
    }

    #[test]
    fn segments_are_bounded_ordered_and_complete() {
        let long = format!("Halo. {}selesai.", "kata, ".repeat(100));
        let parts = texts(speech(&long, "en-US"));
        assert!(parts.len() > 1);
        assert!(parts.iter().all(|p| p.chars().count() <= MAX_SEGMENT));
        assert_eq!(parts.join(" "), long);
        assert!(texts(speech(&"é".repeat(600), "en-US"))
            .iter()
            .all(|p| p.chars().count() <= MAX_SEGMENT));
    }

    #[test]
    fn names_titles_and_initials_do_not_end_a_sentence() {
        let text = "Laporan itu sudah diperiksa oleh Prof. M. Yusuf dari PT. Maju dan disetujui kemarin sore.";
        assert_eq!(texts(speech(text, "id-ID")), [text]);
    }

    #[test]
    fn pauses_follow_the_punctuation_and_the_style() {
        let all = speech(
            "Apakah laporannya sudah selesai?\n\nBelum, masih ada yang kurang di bagian akhir laporan keuangan itu.",
            "id-ID",
        );
        assert_eq!(all[0].pause, Pause::Paragraph);
        assert_eq!(all[1].pause, Pause::Sentence);
        assert_eq!(Pause::Sentence.millis(200, "calm"), 200);
        assert!(Pause::Clause.millis(200, "calm") > Pause::Clause.millis(200, "playful"));
        assert_eq!(Pause::Paragraph.millis(0, "friendly"), 0);
    }
}
