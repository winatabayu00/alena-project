//! What is said aloud, derived from the visible reply. The text on screen stays authoritative:
//! this may drop markup and spell out figures, never change a fact, a status or a negation.
//! Anything it cannot read for certain is left as written.

/// Pieces handed to the voice are about one or two sentences: long enough to sound natural, short
/// enough to start soon and stop fast.
pub const MAX_SEGMENT: usize = 180;
const MIN_SEGMENT: usize = 60;
const ON_SCREEN: &str = "Detailnya ada di layar.";

/// Markdown to plain sentences. Code and tables are not read.
fn plain(markdown: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    let mut fenced = false;
    let mut omitted = false;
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
        let line = line.trim_start_matches(['#', '>']).trim_start();
        let line = ["- [ ] ", "- [x] ", "- ", "* ", "• "]
            .iter()
            .find_map(|p| line.strip_prefix(p))
            .unwrap_or(line);
        let line = inline(line, &mut omitted);
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        // A heading or list item is its own sentence.
        if line.ends_with(['.', '!', '?', ':', ',', ';', '…']) {
            lines.push(line.into());
        } else {
            lines.push(format!("{line}."));
        }
    }
    if omitted {
        lines.push(ON_SCREEN.into());
    }
    lines.join(" ")
}

/// Links keep their label, addresses and command-like code are not read.
fn inline(line: &str, omitted: &mut bool) -> String {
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
    text.split_whitespace()
        .map(|w| {
            if w.starts_with("http://") || w.starts_with("https://") {
                let end = w.trim_end_matches(['.', ',', ')']).len();
                format!("tautan{}", &w[end..])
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
        return decimal(head, tail);
    }
    whole(s).or_else(|| grouped(s)).or_else(|| {
        let (head, tail) = s.split_once('.')?;
        (tail.len() != 3).then(|| decimal(head, tail)).flatten()
    })
}

fn word(w: &str) -> Option<String> {
    let fixed = match w {
        "dll" => "dan lain-lain",
        "dsb" => "dan sebagainya",
        "yg" => "yang",
        "dgn" => "dengan",
        "utk" => "untuk",
        "tdk" => "tidak",
        "blm" => "belum",
        "tgl" => "tanggal",
        _ => "",
    };
    if !fixed.is_empty() {
        return Some(fixed.into());
    }
    if let Some(amount) = w.strip_prefix("Rp") {
        let amount = amount.trim_start_matches('.');
        return number(amount).map(|n| format!("{n} rupiah"));
    }
    if let Some((h, m)) = w.split_once(':') {
        if digits(h) && digits(m) && h.len() <= 2 && m.len() == 2 {
            let (h, m): (u64, u64) = (h.parse().ok()?, m.parse().ok()?);
            if h > 23 || m > 59 {
                return None;
            }
            let minutes = match m {
                0 => String::new(),
                1..=9 => format!(" nol {}", terbilang(m)),
                _ => format!(" {}", terbilang(m)),
            };
            return Some(format!("{}{minutes}", terbilang(h)));
        }
    }
    if let Some(n) = w.strip_suffix('%') {
        return number(n).map(|n| format!("{n} persen"));
    }
    if let Some(n) = w.strip_prefix('-') {
        return number(n).map(|n| format!("minus {n}"));
    }
    number(w)
}

/// Spell out figures and short forms. Indonesian only: other locales are left to the voice.
fn normalize(text: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut words = text.split_whitespace().peekable();
    while let Some(token) = words.next() {
        let start = token.len() - token.trim_start_matches(['(', '"', '\'']).len();
        let end = token
            .trim_end_matches(['.', ',', ';', ':', '!', '?', ')', '"', '\'', '…'])
            .len()
            .max(start);
        let (head, core, tail) = (&token[..start], &token[start..end], &token[end..]);
        // "Rp 1.000" is one amount; "jam 09:00" must not become "jam jam".
        if core == "Rp" && tail.is_empty() {
            if let Some(next) = words.peek() {
                let amount = next.trim_end_matches(['.', ',', ';', ':', '!', '?', ')']);
                if let Some(n) = number(amount) {
                    out.push(format!("{head}{n} rupiah{}", &next[amount.len()..]));
                    words.next();
                    continue;
                }
            }
        }
        let mut said = word(core).unwrap_or_else(|| core.into());
        let clock = core.contains(':') && said != core;
        let after_hour = out.last().is_some_and(|w| {
            let w = w.to_lowercase();
            w.ends_with("jam") || w.ends_with("pukul")
        });
        if clock && !after_hour {
            said = format!("jam {said}");
        }
        out.push(format!("{head}{said}{tail}"));
    }
    out.join(" ")
}

/// Sentences, joined when short and cut at a clause or word when long. A segment depends only on the
/// text before its end, so the segments of a reply still being written do not change as it grows.
pub fn segments(text: &str) -> Vec<String> {
    let mut sentences: Vec<String> = Vec::new();
    let mut current = String::new();
    for token in text.split_whitespace() {
        if !current.is_empty() {
            current.push(' ');
        }
        current.push_str(token);
        let bare = token.trim_end_matches('.').to_lowercase();
        let abbreviation = token.ends_with('.')
            && matches!(
                bare.as_str(),
                "no" | "dr" | "bpk" | "ibu" | "jl" | "hal" | "mr" | "ms"
            );
        let end = token
            .trim_end_matches(['"', ')', '\''])
            .ends_with(['.', '!', '?', '…']);
        if end && !abbreviation && current.chars().count() >= MIN_SEGMENT {
            sentences.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        sentences.push(current);
    }
    sentences.into_iter().flat_map(cut).collect()
}

fn cut(mut sentence: String) -> Vec<String> {
    let mut out = Vec::new();
    while let Some((limit, _)) = sentence.char_indices().nth(MAX_SEGMENT) {
        let head = &sentence[..limit];
        let at = head
            .rfind([',', ';', ':'])
            .map(|i| i + 1)
            .filter(|i| *i >= MIN_SEGMENT)
            .or_else(|| head.rfind(' '))
            .unwrap_or(limit);
        let rest = sentence.split_off(at);
        out.push(sentence.trim().to_string());
        sentence = rest.trim().to_string();
    }
    if !sentence.is_empty() {
        out.push(sentence);
    }
    out
}

/// The visible reply as the pieces to speak, in order.
pub fn speech(markdown: &str, locale: &str) -> Vec<String> {
    let text = plain(markdown);
    let text = if locale == "id-ID" {
        normalize(&text)
    } else {
        text
    };
    segments(&text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(input: &str) -> String {
        speech(input, "id-ID").join(" ")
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
            out.contains("Selesai laporan") && out.contains(ON_SCREEN),
            "{out}"
        );
    }

    /// Auto-read speaks all but the last segment of a reply being written, so those must not change.
    #[test]
    fn earlier_segments_stay_as_a_reply_grows() {
        let reply = "Oke, saya cek dulu agendanya. Ada rapat jam 9:00 dengan tim, lalu review.\n\n\
                     - Kirim laporan 3,5 GB ke server\n- Balas email dr. Budi, penting\n\n\
                     Setelah itu kita bahas rencana minggu depan, termasuk anggaran Rp1.250.000. Selesai.";
        let mut spoken: Vec<String> = Vec::new();
        for (end, _) in reply.char_indices().filter(|(_, c)| *c == ' ') {
            let mut now = speech(&reply[..end], "id-ID");
            now.pop();
            assert!(
                now.len() >= spoken.len() && now[..spoken.len()] == spoken[..],
                "{:?}: {spoken:?} then {now:?}",
                &reply[..end]
            );
            spoken = now;
        }
        assert!(!spoken.is_empty());
    }

    #[test]
    fn segments_are_bounded_ordered_and_complete() {
        let long = format!("Halo. {}selesai.", "kata, ".repeat(100));
        let parts = segments(&long);
        assert!(parts.len() > 1);
        assert!(parts.iter().all(|p| p.chars().count() <= MAX_SEGMENT));
        assert_eq!(
            parts.join(" ").split_whitespace().count(),
            long.split_whitespace().count()
        );
        assert!(segments(&"é".repeat(600))
            .iter()
            .all(|p| p.chars().count() <= MAX_SEGMENT));
    }
}
