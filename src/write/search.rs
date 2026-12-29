//! SEARCH.C DoSearch / CpSearchSz, FChMatch, WCaseCp and the replacement
//! loop. CP indexes refer to decoded characters. CR/LF is one CP here.
use super::*;

#[derive(Clone, Copy, PartialEq)]
enum Match {
    Any,
    White,
    Hyphen,
    Space,
    Char(char),
}

fn escape(c: char) -> char {
    match c {
        's' => '\u{a0}',
        't' => '\t',
        'n' => '\x0b',
        '-' => '\x1f',
        'd' => '\x0c',
        'p' => '\n',
        _ => c,
    }
}
fn pattern(text: &str, replace: bool) -> Vec<Match> {
    let mut out = Vec::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        let token = match c {
            '^' => match chars.next() {
                Some('w') if !replace => Match::White,
                other => Match::Char(escape(other.unwrap_or('^'))),
            },
            '?' if !replace => Match::Any,
            ' ' if !replace => Match::Space,
            '-' if !replace => Match::Hyphen,
            _ => Match::Char(c),
        };
        if token != Match::White || out.last() != Some(&Match::White) {
            out.push(token)
        }
    }
    out
}

fn word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}
fn match_at(
    units: &[Unit],
    tokens: &[Match],
    start: usize,
    case: bool,
    whole: bool,
) -> Option<usize> {
    let mut cp = start;
    if tokens.is_empty() {
        return None;
    }
    if whole && cp > 0 && word(units[cp - 1].ch) && word(units.get(cp)?.ch) {
        return None;
    }
    for &token in tokens {
        if units.get(cp)?.picture != 0 {
            return None;
        }
        let c = units[cp].ch;
        cp += 1;
        match token {
            Match::Any => {}
            Match::White if c.is_whitespace() => {
                while cp < units.len() && units[cp].ch.is_whitespace() {
                    cp += 1
                }
            }
            Match::Space if matches!(c, ' ' | '\u{a0}') => {}
            Match::Hyphen if matches!(c, '-' | '\x1f' | '\u{ad}') => {}
            Match::Char(ch) if c == ch || !case && c.to_lowercase().eq(ch.to_lowercase()) => {}
            _ => return None,
        }
    }
    if whole && cp < units.len() && word(units[cp].ch) && word(units[cp - 1].ch) {
        return None;
    }
    Some(cp)
}

impl Write {
    fn next_match(&self, tokens: &[Match], range: Range<usize>) -> Option<Range<usize>> {
        let units = &self.state.doc.units;
        for cp in range.clone() {
            if tokens.first() == Some(&Match::White)
                && cp > range.start
                && units[cp - 1].ch.is_whitespace()
            {
                continue;
            }
            if let Some(end) = match_at(units, tokens, cp, self.case, self.whole) {
                return Some(cp..end);
            }
        }
        None
    }
    pub(super) fn find_next(&mut self, repeat: bool) -> Action {
        let pat = pattern(&self.find, false);
        let sel = self.selection();
        let start = if repeat { sel.end } else { sel.start };
        if let Some(range) = self
            .next_match(&pat, start..self.state.doc.len())
            .or_else(|| self.next_match(&pat, 0..start))
        {
            if repeat && range == sel {
                return self.fail("Search operation complete.");
            }
            self.select(range.start, range.end);
            Action::None
        } else {
            self.fail("Text not found.")
        }
    }
    fn substitution(&self, range: Range<usize>, repl: &[Match]) -> Vec<Unit> {
        let units = &self.state.doc.units[range];
        let initial = !self.case && units[0].ch.is_uppercase();
        let upper = initial && !units[1..].iter().any(|u| u.ch.is_lowercase());
        let style = units[0].style;
        repl.iter()
            .enumerate()
            .filter_map(|(i, &t)| {
                let Match::Char(mut ch) = t else { return None };
                if upper || initial && i == 0 {
                    ch = ch.to_uppercase().next().unwrap_or(ch)
                }
                Some(Unit {
                    ch,
                    style,
                    picture: 0,
                })
            })
            .collect()
    }
    pub(super) fn replace_match(&mut self, all: bool) -> Action {
        let pat = pattern(&self.find, false);
        let repl = pattern(&self.replacement, true);
        let doc = &self.state.doc;
        if !all {
            let sel = self.selection();
            if match_at(&doc.units, &pat, sel.start, self.case, self.whole) != Some(sel.end) {
                return self.find_next(false);
            }
            let added = self.substitution(sel.clone(), &repl);
            let a = self.replace(sel, added, Change::Editing);
            if !matches!(a, Action::None) {
                return a;
            }
            return self.find_next(true);
        }
        // Stream edits into a single undoable document. Unchanged runs keep
        // their PAPs and every insertion inherits the first matched CHP.
        let mut first = 0;
        let mut units = Vec::new();
        let mut paras = vec![doc.paras[0]];
        let mut count = 0;
        let mut last = 0;
        while let Some(m) = self.next_match(&pat, first..doc.len()) {
            let added = self.substitution(m.clone(), &repl);
            if units.len() + m.start - first + added.len() > MAX_CHARS {
                return self.fail("Document too large for Write.");
            }
            for pos in first..m.start {
                let u = doc.units[pos];
                units.push(u);
                if para_end(u.ch) {
                    paras.push(Para {
                        start: units.len(),
                        pap: *doc.pap(pos + 1),
                    })
                }
            }
            for u in added {
                units.push(u);
                if para_end(u.ch) {
                    paras.push(Para {
                        start: units.len(),
                        pap: *doc.pap(m.start),
                    })
                }
            }
            if paras.len() > MAX_PARAS {
                return self.fail("Too many paragraphs.");
            }
            last = units.len();
            first = m.end;
            count += 1;
        }
        if count == 0 {
            return self.fail("Text not found.");
        }
        if units.len() + doc.len() - first > MAX_CHARS {
            return self.fail("Document too large for Write.");
        }
        for pos in first..doc.len() {
            let u = doc.units[pos];
            units.push(u);
            if para_end(u.ch) {
                paras.push(Para {
                    start: units.len(),
                    pap: *doc.pap(pos + 1),
                })
            }
        }
        if paras.len() > MAX_PARAS {
            return self.fail("Too many paragraphs.");
        }
        if units
            .windows(2)
            .any(|pair| pair[1].picture != 0 && !para_end(pair[0].ch))
        {
            return self.fail("Keep the picture on its own line.");
        }
        self.remember(Change::Editing);
        self.state.doc.pages.clear();
        self.state.doc.units = units;
        self.state.doc.paras = paras;
        self.state.doc.update_graphics();
        self.select(last, last);
        self.refresh();
        Action::None
    }
}
