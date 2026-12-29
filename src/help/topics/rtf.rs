//! Import the RTF dialect in WIN31/HELP. These projects have a shared style
//! sheet, explicit formatting controls, ASCII runs, and one context per page.
//! This intentionally rejects unknown input instead of implementing a general
//! RTF reader, a macro language, or loading any external help files.

use super::model::*;
use std::collections::BTreeMap;

pub type Contexts = BTreeMap<(String, String), usize>;

/// # is a context, $ the history title, K one or more keywords. A few
/// superscript footnote markers are repeated inside the footnote body.
pub fn pages(rtf: &str) -> Vec<(Topic, &str)> {
    assert!(rtf.is_ascii() && rtf.starts_with("{\\rtf1\\ansi"));
    let (_, body) = rtf
        .split_once("\\pard\\f2\\fs20")
        .expect("body after style sheet");
    body.trim_end()
        .strip_suffix('}')
        .unwrap()
        .split("\\page")
        .map(|page| {
            let mut page = page.trim_start();
            let mut topic = Topic::default();
            while let Some((line, remaining)) = page.split_once('\n') {
                let Some((mark, note)) = line.trim_end().split_once("{\\footnote ") else {
                    break;
                };
                let note = note.strip_suffix('}').unwrap().trim();
                match mark {
                    "#" => topic.id = note.to_owned(),
                    "$" => topic.title = note.to_owned(),
                    "K" => {
                        let keys = note.strip_prefix("{\\up6 K}").unwrap_or(note);
                        topic.keywords.extend(
                            keys.split(';')
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                                .map(String::from),
                        );
                    }
                    _ => panic!("unsupported footnote {mark}"),
                }
                page = remaining;
            }
            assert!(!topic.id.is_empty(), "page without a context");
            (topic, page)
        })
        .collect()
}

#[derive(Debug)]
enum Token<'a> {
    Open,
    Close,
    Command(&'a str, i32),
    Text(&'a str),
    Bitmap(&'a str),
}

/// WINHELP/HELP3.1/SRC/RTF/SCAN.C TokScanPbuf and PARSEARG.C ParseInt.
/// Delimiters, optional signed command arguments, folding CR/LF and isolating
/// escaped bitmap braces follow the source scanner. Strings borrow the RTF.
struct Scanner<'a>(&'a str);
impl<'a> Iterator for Scanner<'a> {
    type Item = Token<'a>;
    fn next(&mut self) -> Option<Self::Item> {
        use Token::*;
        self.0 = self.0.trim_start_matches(['\r', '\n']);
        let (&ch, _) = self.0.as_bytes().split_first()?;
        let s = self.0;
        self.0 = &s[1..];
        Some(match ch {
            b'{' => Open,
            b'}' => Close,
            b'\t' => Command("tab", 0),
            b'\\' if self.0.starts_with('\\') => {
                self.0 = &self.0[1..];
                Text("\\")
            }
            b'\\' if self.0.starts_with("{bmc ") => {
                let (stem, tail) = self.0[5..].split_once(".bmp\\}").unwrap();
                self.0 = tail;
                Bitmap(stem)
            }
            b'\\' => {
                let name_end = self.0.bytes().take_while(u8::is_ascii_alphabetic).count();
                assert_ne!(name_end, 0, "unsupported RTF escape");
                let (name, rest) = self.0.split_at(name_end);
                let digits = rest.strip_prefix('-').unwrap_or(rest);
                let end = rest.len() - digits.len()
                    + digits.bytes().take_while(u8::is_ascii_digit).count();
                let (arg, rest) = rest.split_at(end);
                self.0 = rest
                    .strip_prefix(|ch: char| ch.is_ascii_whitespace())
                    .unwrap_or(rest);
                Command(
                    name,
                    if arg.is_empty() {
                        1
                    } else {
                        arg.parse().unwrap()
                    },
                )
            }
            _ => {
                let end = s
                    .find(['{', '}', '\\', '\r', '\n', '\t'])
                    .unwrap_or(s.len());
                self.0 = &s[end..];
                Text(&s[..end])
            }
        })
    }
}

fn alt_text(stem: &str) -> &'static str {
    match stem {
        "doit" => "►",
        "bullet" => "•",
        "moreinfo" => "[?]",
        "super" => "^31",
        "dir" => "[directory]",
        "exe" => "[program]",
        "assoc" => "[associated file]",
        "system" => "[system file]",
        "file" => "[file]",
        "propon" => "[x]",
        "propoff" => "[ ]",
        "propmix" => "[-]",
        _ => panic!("unregistered help bitmap {stem}"),
    }
}

fn target(hidden: &str, book: &str, popup: bool, ids: &Contexts) -> Target {
    // A percent prefix denotes an invisible hotspot on the More Info bitmap.
    let hidden = hidden.trim().trim_start_matches('%');
    let (context, stem) = match hidden.split_once('@') {
        Some((id, "glossary.hlp")) => (id, "glossary"),
        None => (hidden, book),
        _ => panic!("external target {hidden}"),
    };
    let key = (stem.to_owned(), context.to_ascii_lowercase());
    let topic = *ids
        .get(&key)
        .unwrap_or_else(|| panic!("unknown help target {key:?}"));
    Target {
        book: key.0,
        topic,
        popup,
    }
}

/// The supplied projects use inline style groups. Double underline means
/// a jump, single underline a popup. The immediately following hidden group
/// supplies a context for every run in the hotspot (including any bitmap).
pub fn paragraphs(src: &str, book: &str, ids: &Contexts) -> Vec<Paragraph> {
    use Token::*;
    let mut out = vec![];
    let mut p = Paragraph::default();
    let mut style = Run::default();
    let mut stack = vec![];
    let mut hotspot = None;
    let mut tokens = Scanner(src);
    let mut reset_tabs = true;
    while let Some(t) = tokens.next() {
        match t {
            Open => stack.push(style.clone()),
            Close => style = stack.pop().expect("unmatched closing brace"),
            Command(name, arg) => {
                // 1440 twips / 96 VGA pixels per inch.
                let px = arg / 15;
                match name {
                    "pard" => {
                        assert!(p.runs.is_empty());
                        p = Paragraph::default();
                    }
                    "par" => {
                        let runs = std::mem::take(&mut p.runs);
                        out.push(Paragraph { runs, ..p.clone() });
                        reset_tabs = true;
                    }
                    "li" => p.left = px,
                    "ri" => p.right = px,
                    // Convert the signed indent to half-points with
                    // the compiler's rounding bias before applying the
                    // FRCONV.H XPixelsFromPoints 96/144 aspect ratio.
                    "fi" => p.first = (arg + 5) / 10 * 2 / 3,
                    "sb" => p.before = px,
                    "sa" => p.after = px,
                    "brdrb" => p.rule = true,
                    "b" => style.bold = arg != 0,
                    "i" => style.italic = arg != 0,
                    "fs" => {
                        style.large = arg > 20;
                        style.small = arg < 20;
                    }
                    "tx" => {
                        if reset_tabs {
                            p.tabs.clear();
                            reset_tabs = false;
                        }
                        p.tabs.push(px);
                    }
                    "tab" => p.runs.push(Run {
                        text: "\t".into(),
                        ..style.clone()
                    }),
                    "ul" | "uldb" => {
                        assert!(hotspot.is_none());
                        hotspot = Some((p.runs.len(), name == "ul"));
                    }
                    "v" => {
                        let (start, popup) = hotspot.take().expect("unbound hidden destination");
                        let Some(Text(hidden)) = tokens.next() else {
                            panic!("invalid hidden group")
                        };
                        let dest = target(hidden, book, popup, ids);
                        assert!(p.runs.len() > start);
                        for r in &mut p.runs[start..] {
                            r.link = Some(dest.clone());
                        }
                    }
                    // Named styles, explicit line spacing and border type are
                    // represented by the explicit attributes used in this set.
                    "s" | "sl" | "brdrs" | "f" => {}
                    _ => panic!("unsupported control {name} in {book}"),
                }
            }
            Bitmap(stem) => p.runs.push(Run {
                bitmap: Some(stem.into()),
                text: alt_text(stem).into(),
                ..style.clone()
            }),
            Text(text) => {
                // Join source line wraps and escaped backslashes before the
                // viewer measures words. Do not merge into a previous link.
                let start = hotspot.map_or(0, |(start, _)| start);
                if let Some(r) = p.runs[start..].last_mut().filter(|r| {
                    r.bitmap.is_none()
                        && r.link.is_none()
                        && r.text != "\t"
                        && (r.bold, r.italic, r.large, r.small)
                            == (style.bold, style.italic, style.large, style.small)
                }) {
                    r.text.push_str(text);
                } else {
                    p.runs.push(Run {
                        text: text.into(),
                        ..style.clone()
                    });
                }
            }
        }
    }
    assert!(
        hotspot.is_none() && p.runs.is_empty() && stack.is_empty(),
        "unclosed group or paragraph in {book}"
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn import_metadata_inline_formats_and_pictures() {
        let sample = r"{\rtf1\ansi
\pard\f2\fs20
${\footnote A sample}
#{\footnote example}
K{\footnote {\up6 K}test; other;}
\s5\li400\fi-280\tx400\sa40
{\ul \{bmc moreinfo.bmp\} Details}{\v %FIELD}
\tab {\b C:\\files} \fs16 next
line\par
\page
#{\footnote field}
{\b Details}\par
}";
        let pages = pages(sample);
        assert_eq!(pages.len(), 2);
        let (topic, src) = &pages[0];
        assert_eq!(topic.keywords, ["test", "other"]);
        assert_eq!(topic.title, "A sample");
        let ids = Contexts::from([(("app".into(), "field".into()), 1)]);
        let body = paragraphs(src, "app", &ids);
        let p = &body[0];
        assert_eq!((p.left, p.first, p.after), (26, -18, 2));
        assert_eq!(p.tabs, [26]);
        assert_eq!(p.runs[0].bitmap.as_deref(), Some("moreinfo"));
        assert_eq!(p.runs[0].link, p.runs[1].link);
        assert!(p.runs[1].link.as_ref().unwrap().popup);
        assert_eq!(p.runs[2].text, "\t");
        assert!(p.runs[3].bold);
        assert_eq!(p.runs[3].text, r"C:\files");
        assert!(p.runs.last().unwrap().small);
        assert_eq!(p.runs.last().unwrap().text, "nextline");
    }

    #[test]
    #[should_panic(expected = "external target")]
    fn reject_links_outside_the_embedded_library() {
        target("info@unknown.hlp", "app", false, &Contexts::new());
    }
}
