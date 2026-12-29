//! Shared, executable-free representation of the bundled help projects.
#[derive(Clone, Debug, Default)]
pub struct Book {
    pub id: String,
    pub title: String,
    pub contents: usize,
    pub topics: Vec<Topic>,
}

#[derive(Clone, Debug, Default)]
pub struct Topic {
    pub id: String,
    pub title: String,
    pub keywords: Vec<String>,
    pub paragraphs: Vec<Paragraph>,
}

/// Measurements are VGA pixels. The first-line offset is relative to left.
#[derive(Clone, Debug, Default)]
pub struct Paragraph {
    pub runs: Vec<Run>,
    pub left: i32,
    pub right: i32,
    pub first: i32,
    pub before: i32,
    pub after: i32,
    pub rule: bool,
    pub tabs: Vec<i32>,
}

#[derive(Clone, Debug, Default)]
pub struct Run {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub large: bool,
    pub small: bool,
    pub bitmap: Option<String>,
    pub link: Option<Target>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub book: String,
    pub topic: usize,
    pub popup: bool,
}

pub const MAGIC: &[u8] = b"RHL1";
pub const BOLD: u8 = 1;
pub const ITALIC: u8 = 2;
pub const LARGE: u8 = 4;
pub const SMALL: u8 = 8;
pub const BMP: u8 = 16;
pub const LINK: u8 = 32;
pub const POPUP: u8 = 64;
