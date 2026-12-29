# Write in PlausibleOS

The editor runs on the Rust USER, GDI and KERNEL interfaces. The file dialogs and system clipboard are desktop services. No Win16 executable runs inside Write.

## Source map

Paths in this table are relative to `WIN31/APPS/WRITE`.

| Rust | Windows 3.1 source | Behavior |
|---|---|---|
| `model.rs`, `edit.rs` | `PROPDEFS.H`, `DOPRM.C`, `SELECT.C`, `CURSKEYS.C`, `INSERT.C`, `UNDO.C` | Character and paragraph properties, selection, typing and undo |
| `wri.rs` | `OPEN.C`, `FETCH.C`, `INSERTCO.C`, `TRANS2.C`, `FKPDEFS.H` | File header, 128-byte format pages, section, page and font tables |
| `layout.rs`, `render.rs` | `FORM1.C`, `FORMAT2.C`, `DISP.C`, `PAGEINFO.C` | Line breaks, justification, page marks, text and selection |
| `ruler.rs` | `RULER.C`, `VGABTNS.BMP`, `VGAMARKS.BMP` | Inch ticks, spacing, alignment, indents and tab stops |
| `search.rs` | `SEARCH.C`, `CH.H` | Wildcards, special characters, find, replace and capitalization |
| `print.rs` | `PRINT.C`, `PRINT2.C`, `PRINT3.C`, `PRINTDLG.C` | Repagination, widow and orphan adjustment, page fields, running heads and bitmap bands |
| `running.rs` | `RUNNING.C`, `CREATEWW.C` | Header and footer editing, page fields and print-on-first-page flags |
| `picture.rs`, `render.rs` | `PICTURE.C`, `PICTURE2.C`, `PICTDRAG.C`, `WINDDEFS.H` | Embedded monochrome bitmaps, placement and resizing |
| `commands.rs`, `dialogs.rs` | `MENU.C`, `DIAPARA.C`, `FONTDLG.C`, `MESSAGES/USA/WRITE.RC` and `WRITE.DLG` | Menus, shortcuts and VGA dialogs |

The common font chooser uses `WIN31/SDK/COMMDLG/FONT.C` and its original `FONT.BMP`. Monochrome bitmap scaling uses the two integer stepping algorithms in `WIN31/CORE/GDI/STRETCHX.ASM`. The offline `repack.py` utility packs exported Win16 glyph masks and metrics for Arial, Times New Roman and Courier New. The application reads `strikes.bin` directly. Point sizes without a recorded strike use the nearest strike scaled to size. Unavailable typefaces use a family fallback.

## Document integrity

A Rust character position represents one character, one whole CR/LF pair or one complete bitmap record. The file reader converts Windows ANSI and byte offsets to these positions. The writer maps them back, including the hidden paragraph terminators of headers and footers. Original picture payloads and their character runs stay separate from ordinary text. Unchanged WRI files retain their original bytes on Save As.

Write rejects OLE streams, unsupported picture formats and malformed tables before replacing the current document. WRI save also rejects text outside Windows ANSI. Ctrl+Shift+T exports a separate UTF-8 text copy. Formatted documents require WRI for a normal save. Print and Repaginate share the same page layout. File → Print opens the Mac print panel. The Win16 OLE server is unavailable.

## Verification

Run `cargo test --lib write::`. The tests compare complete 600 × 340 client hashes for the initial page, typed text, ruler, a Rust-generated rich document and nine dialogs against the 640 × 480 VGA build. The original Write opened the Rust-generated WRI with the centered PlausibleOS heading. Its client hash was `c16f33de`. Other tests cover binary round trips, bitmap editing, page offsets, clipboard font mapping, search, undo and save failures.

For the source archive comparison, open `APPS/README/README.WRI` with the caret hidden and `APPS/WRITE/FILESPEC.WRI` with the caret shown. Using the same client hash as `tests.rs`, the original VGA values are `6849667c` and `8b1fad74` respectively. These two files remain in the source archive.
