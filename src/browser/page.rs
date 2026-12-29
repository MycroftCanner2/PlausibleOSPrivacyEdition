//! JPAGE.C: flow text into lines, arrange cells in rows and retain placed
//! items for painting and link hit-testing. HTML5 tokenization replaces the
//! original segment scanner. The rasterizer never executes page scripts.
use super::*;
use scraper::{ElementRef, Html};

#[derive(Default)]
pub(super) struct Page {
    pub title: String,
    pub height: i32,
    items: Vec<ItemBox>,
    links: Vec<Url>,
}
enum Ink {
    Text(String, Font),
    Image(&'static Canvas),
    Rule,
}
struct ItemBox {
    rect: Rect,
    ink: Ink,
    link: Option<usize>,
}
#[derive(Clone, Copy)]
struct Style {
    font: Font,
    link: Option<usize>,
    center: bool,
}
struct Flow {
    x: i32,
    y: i32,
    width: i32,
    used: i32,
    high: i32,
    first: usize,
}
impl Flow {
    fn new(x: i32, y: i32, width: i32) -> Self {
        Self {
            x,
            y,
            width,
            used: 0,
            high: 0,
            first: 0,
        }
    }
    fn flush(&mut self, page: &mut Page, center: bool) {
        if self.high == 0 {
            return;
        }
        for item in &mut page.items[self.first..] {
            if center {
                item.rect.x += (self.width - self.used).max(0) / 2;
            }
            item.rect.y += (self.high - item.rect.h) / 2;
        }
        self.y += self.high + 1;
        self.high = 0;
        self.used = 0;
    }
    fn add(&mut self, p: &mut Page, s: Style, w: i32, h: i32, ink: Ink) {
        let gap = if self.used == 0 {
            0
        } else {
            s.font.advance(' ')
        };
        if self.used + w + gap > self.width {
            self.flush(p, s.center);
        }
        if self.used == 0 {
            self.first = p.items.len();
        } else {
            self.used += gap;
        }
        p.items.push(ItemBox {
            ink,
            link: s.link,
            rect: Rect::new(self.x + self.used, self.y, w, h),
        });
        self.used += w;
        self.high = self.high.max(h);
    }
    fn words(&mut self, p: &mut Page, s: Style, text: &str) {
        for word in text.split_whitespace() {
            if p.items.len() >= 8192 {
                break;
            }
            let mut start = 0;
            let mut w = 0;
            for (i, ch) in word.char_indices() {
                let advance = s.font.advance(ch);
                if w > 0 && w + advance > self.width {
                    self.add(
                        p,
                        s,
                        w,
                        s.font.height(),
                        Ink::Text(word[start..i].into(), s.font),
                    );
                    start = i;
                    w = 0;
                }
                w += advance;
            }
            self.add(
                p,
                s,
                w,
                s.font.height(),
                Ink::Text(word[start..].into(), s.font),
            );
        }
    }
}
struct Reader<'a> {
    base: &'a Url,
    page: Page,
    budget: usize,
}
impl Reader<'_> {
    fn children(&mut self, el: ElementRef<'_>, f: &mut Flow, s: Style, depth: usize) {
        if depth >= 48 {
            return;
        }
        for child in el.children() {
            if self.budget == 0 || self.page.items.len() >= 8192 {
                return;
            }
            self.budget -= 1;
            if let Some(text) = child.value().as_text() {
                f.words(&mut self.page, s, text);
                continue;
            }
            let Some(e) = ElementRef::wrap(child) else {
                continue;
            };
            let tag = e.value().name();
            let mut style = s;
            let block = matches!(
                tag,
                "br" | "p"
                    | "li"
                    | "pre"
                    | "div"
                    | "section"
                    | "article"
                    | "main"
                    | "hr"
                    | "center"
                    | "table"
                    | "h1"
                    | "h2"
                    | "h3"
                    | "h4"
            );
            if block {
                f.flush(&mut self.page, s.center);
            }
            match tag {
                "head" | "script" | "style" | "template" | "noscript" | "svg" | "iframe"
                | "form" | "object" => continue,
                "p" => f.y += 8,
                "br" => continue,
                "hr" => {
                    f.y += 6;
                    f.add(&mut self.page, s, f.width, 2, Ink::Rule);
                }
                "li" => f.words(&mut self.page, s, "•"),
                "center" => style.center = true,
                "a" => {
                    if let Some(u) = e
                        .attr("href")
                        .filter(|raw| raw.len() <= 2048)
                        .and_then(|raw| self.base.join(raw).ok())
                        .filter(|u| u.as_str().len() <= 2048)
                    {
                        style.link = Some(self.page.links.len());
                        self.page.links.push(u);
                    }
                }
                "code" | "pre" => style.font = Font::Fixed,
                "h1" => style.font = Font::Times29,
                "h2" | "h3" | "h4" => style.font = Font::Times21,
                "b" | "strong" if style.font == Font::Times15 => style.font = Font::Arial15Bold,
                "font" => {
                    style.font = match e.attr("size") {
                        Some("1" | "2") => Font::Times13,
                        Some("4" | "5") => Font::Times21,
                        Some("6" | "7") => Font::Times29,
                        _ => s.font,
                    }
                }
                "img" => {
                    if let Some(image) = e
                        .attr("src")
                        .and_then(|src| self.base.join(src).ok())
                        .and_then(|u| super::assets::picture(&u))
                    {
                        f.add(&mut self.page, s, image.w, image.h, Ink::Image(image));
                    } else if let Some(alt) = e.attr("alt") {
                        f.words(&mut self.page, s, alt);
                    }
                    continue;
                }
                "table" if depth < 24 => {
                    self.table(e, f, s, depth);
                    continue;
                }
                _ => {}
            }
            self.children(e, f, style, depth + 1);
            if block {
                f.flush(&mut self.page, style.center);
            }
        }
    }
    fn table(&mut self, e: ElementRef<'_>, f: &mut Flow, s: Style, depth: usize) {
        let pad = e
            .attr("cellpadding")
            .and_then(|n| n.parse::<i32>().ok())
            .unwrap_or(2)
            .clamp(0, 10);
        let width = e
            .attr("width")
            .and_then(|w| w.parse::<i32>().ok())
            .unwrap_or(f.width)
            .clamp(1, f.width);
        let left = f.x + if s.center { (f.width - width) / 2 } else { 0 };
        for body in e.child_elements() {
            for tr in body.child_elements().filter(|n| n.value().name() == "tr") {
                if self.budget == 0 {
                    return;
                }
                self.budget -= 1;
                let cells: Vec<_> = tr.child_elements().take(12).collect();
                if cells.is_empty() {
                    continue;
                }
                let count = cells.len() as i32;
                let mut lengths: Vec<_> = cells
                    .iter()
                    .map(|td| {
                        td.attr("width")
                            .and_then(|v| v.parse::<i32>().ok())
                            .or_else(|| {
                                td.child_elements()
                                    .find(|n| n.value().name() == "img")
                                    .and_then(|n| n.attr("width")?.parse().ok())
                            })
                            .filter(|v| *v > 0 && *v <= 170)
                            .map_or(0, |v| v + 2 * pad)
                    })
                    .collect();
                let fixed = lengths.iter().sum::<i32>();
                let variable = lengths.iter().filter(|w| **w == 0).count() as i32;
                if fixed + variable * 48 > width {
                    lengths.fill(width / count);
                } else {
                    for w in &mut lengths {
                        if *w == 0 {
                            *w = (width - fixed) / variable;
                        }
                    }
                }
                let mut x = left;
                let mut bottom = f.y;
                let mut ranges = vec![];
                for (td, w) in cells.iter().zip(lengths) {
                    let mut cell = Flow::new(x + pad, f.y + pad, (w - 2 * pad).max(1));
                    let start = self.page.items.len();
                    let center = td
                        .attr("align")
                        .is_some_and(|v| v.eq_ignore_ascii_case("center"));
                    self.children(*td, &mut cell, Style { center, ..s }, depth + 1);
                    cell.flush(&mut self.page, center);
                    let end = cell.y + pad;
                    bottom = bottom.max(end);
                    if !td
                        .attr("valign")
                        .is_some_and(|v| v.eq_ignore_ascii_case("top"))
                    {
                        ranges.push((start..self.page.items.len(), end));
                    }
                    x += w;
                }
                for (range, end) in ranges {
                    for item in &mut self.page.items[range] {
                        item.rect.y += (bottom - end) / 2;
                    }
                }
                f.y = bottom;
            }
        }
    }
}
impl Page {
    pub fn parse(base: &Url, html: &str, width: i32) -> Self {
        let doc = Html::parse_document(html);
        let title = doc
            .root_element()
            .descendent_elements()
            .find(|e| e.value().name() == "title")
            .map(|el| {
                el.text()
                    .collect::<String>()
                    .trim()
                    .chars()
                    .take(80)
                    .collect()
            })
            .unwrap_or_default();
        let mut reader = Reader {
            base,
            page: Page {
                title,
                ..Default::default()
            },
            budget: 16384,
        };
        let mut flow = Flow::new(6, 5, (width - 12).max(1));
        reader.children(
            doc.root_element(),
            &mut flow,
            Style {
                font: Font::Times15,
                link: None,
                center: false,
            },
            0,
        );
        flow.flush(&mut reader.page, false);
        reader.page.height = flow.y + 6;
        reader.page
    }
    pub fn link(&self, x: i32, y: i32) -> Option<&Url> {
        self.items
            .iter()
            .find(|item| item.link.is_some() && item.rect.contains(x, y))
            .and_then(|it| self.links.get(it.link?))
    }
    pub fn draw(&self, c: &mut Canvas, r: Rect, scroll: i32) {
        c.push_clip(r);
        c.fill(r, WHITE);
        for item in &self.items {
            let a = item.rect.offset(r.x, r.y - scroll);
            if a.bottom() <= r.y || a.y >= r.bottom() {
                continue;
            }
            match &item.ink {
                Ink::Text(text, font) => {
                    let color = if item.link.is_some() { 0x0000ff } else { BLACK };
                    c.text(a.x, a.y, text, *font, color);
                    if item.link.is_some() {
                        c.line(a.x, a.bottom() - 1, a.right() - 1, a.bottom() - 1, color);
                    }
                }
                Ink::Image(i) => c.blit(a.x, a.y, i.w, i.h, &i.pixels),
                Ink::Rule => c.fill(a, DARK),
            }
        }
        if self.items.is_empty() {
            c.text(
                r.x + 10,
                r.y + 10,
                "No readable HTML. Use File > Open in Mac Browser.",
                Font::Normal,
                BLACK,
            );
        }
        c.preserve_rgb(r);
        c.pop_clip();
    }
}
