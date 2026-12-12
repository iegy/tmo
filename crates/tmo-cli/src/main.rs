// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

//! `tmo`: command-line tool for TMO documents.

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use tmo_core::model::*;
use tmo_core::{Document, ReadOptions, TmoFile};

#[derive(Parser)]
#[command(
    name = "tmo",
    version,
    author = "Mohammed Hussein <https://iegy.net>",
    about = "Inspect, verify and create TMO (.tmo) documents",
    after_help = "TMO, Copyright (c) 2026 Mohammed Hussein (https://iegy.net). Apache-2.0."
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Build a .tmo document from Markdown: typeset into fixed pages with
    /// the given fonts embedded (or, with --reflow, content only).
    Build {
        /// Markdown input file.
        input: PathBuf,
        /// Output .tmo file.
        #[arg(short, long)]
        out: PathBuf,
        /// OpenType font file(s), in fallback order. Needed unless --reflow.
        #[arg(long = "font")]
        fonts: Vec<PathBuf>,
        /// Paper size: a4 or letter.
        #[arg(long, default_value = "a4")]
        paper: String,
        /// Document direction: auto, rtl or ltr.
        #[arg(long, default_value = "auto")]
        dir: String,
        /// Language tag; defaults to "ar" for RTL documents, else "en".
        #[arg(long)]
        lang: Option<String>,
        /// Title; defaults to the first heading.
        #[arg(long)]
        title: Option<String>,
        /// Store content only, without fixed pages.
        #[arg(long)]
        reflow: bool,
    },
    /// Render the fixed pages of a .tmo file to HTML (all pages) or SVG (one page).
    Render {
        file: PathBuf,
        /// Output file: .html for all pages, .svg for one page.
        #[arg(short, long)]
        out: PathBuf,
        /// Page number for SVG output (1-based).
        #[arg(long, default_value_t = 1)]
        page: usize,
    },
    /// Convert a fixed .tmo file to PDF with the same look and the real text.
    Convert {
        file: PathBuf,
        /// Output .pdf file.
        #[arg(short, long)]
        out: PathBuf,
        /// Do not attach the original .tmo file inside the PDF.
        #[arg(long)]
        no_attach: bool,
        /// Also mark each line with /ActualText (exact copy in Acrobat; some
        /// other readers then reverse Arabic).
        #[arg(long)]
        actual_text: bool,
    },
    /// Show the header, revisions and chunks of a file.
    Inspect { file: PathBuf },
    /// Verify every checksum and the document rules. Exit code 1 on failure.
    Validate { file: PathBuf },
    /// Print the document's text, in logical order.
    Text { file: PathBuf },
    /// Write a small Arabic/English sample document.
    Sample { out: PathBuf },
    /// Shape and break a paragraph with the text engine; print the lines, and
    /// optionally write an SVG preview.
    Shape {
        /// The text to shape.
        text: String,
        /// OpenType font file(s), in fallback order.
        #[arg(long = "font", required = true)]
        fonts: Vec<PathBuf>,
        /// Font size in points.
        #[arg(long, default_value_t = 14.0)]
        size: f64,
        /// Line width in points.
        #[arg(long, default_value_t = 300.0)]
        width: f64,
        /// Base direction: auto, rtl or ltr.
        #[arg(long, default_value = "auto")]
        dir: String,
        /// Write an SVG preview to this file.
        #[arg(long)]
        svg: Option<PathBuf>,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let result = match cli.command {
        Command::Inspect { file } => inspect(file),
        Command::Validate { file } => validate(file),
        Command::Text { file } => text(file),
        Command::Sample { out } => sample(out),
        Command::Build {
            input,
            out,
            fonts,
            paper,
            dir,
            lang,
            title,
            reflow,
        } => build(input, out, fonts, paper, dir, lang, title, reflow),
        Command::Render { file, out, page } => render(file, out, page),
        Command::Convert {
            file,
            out,
            no_attach,
            actual_text,
        } => convert(file, out, no_attach, actual_text),
        Command::Shape {
            text,
            fonts,
            size,
            width,
            dir,
            svg,
        } => shape(text, fonts, size, width, dir, svg),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

type Res = Result<(), Box<dyn std::error::Error>>;

fn inspect(path: PathBuf) -> Res {
    let opts = ReadOptions {
        allow_unknown_critical: true,
        ..Default::default()
    };
    let file = TmoFile::parse_with(std::fs::read(&path)?, opts)?;
    let (major, minor) = file.version();
    println!("{}", path.display());
    println!("  format version : {major}.{minor}");
    println!("  file size      : {} bytes", file.bytes().len());

    let revisions = file.revisions()?;
    println!("  revisions      : {}", revisions.len());
    for rev in &revisions {
        println!(
            "\n  revision {} (table at offset {}, {} chunks)",
            rev.number,
            rev.table_offset,
            rev.entries.len()
        );
        println!(
            "    {:<6} {:>4}  {:<9} {:>10} {:>10}  {:<10}  kind",
            "type", "id", "encoding", "stored", "raw", "crc"
        );
        for e in &rev.entries {
            let kind = match (e.ty.is_critical(), e.ty.is_known()) {
                (true, true) => "critical",
                (false, true) => "ancillary",
                (true, false) => "critical, UNKNOWN",
                (false, false) => "ancillary, unknown",
            };
            println!(
                "    {:<6} {:>4}  {:<9} {:>10} {:>10}  {:#010x}  {kind}{}",
                e.ty.as_str(),
                e.id,
                e.encoding.name(),
                e.stored_len,
                e.raw_len,
                e.crc,
                if e.is_encrypted() { ", encrypted" } else { "" }
            );
        }
    }
    Ok(())
}

fn validate(path: PathBuf) -> Res {
    let file = TmoFile::open(&path)?;
    file.verify_all()?;
    let doc = Document::from_file(&file)?;
    println!(
        "OK: {} is a valid TMO {}.{} document ({} revision(s), profile {:?}, {} top-level blocks)",
        path.display(),
        file.version().0,
        file.version().1,
        file.latest().number,
        doc.manifest.profile,
        doc.content.blocks.len()
    );
    Ok(())
}

fn text(path: PathBuf) -> Res {
    let file = TmoFile::open(&path)?;
    let doc = Document::from_file(&file)?;
    print!("{}", doc.content.plain_text());
    Ok(())
}

fn sample(out: PathBuf) -> Res {
    let p = |id: &str, spans: Vec<Span>| Block::Paragraph {
        id: id.into(),
        content: spans,
    };
    let doc = Document {
        manifest: Manifest::new("ar", Direction::Rtl),
        content: Content {
            blocks: vec![
                Block::Heading {
                    id: "h1".into(),
                    level: 1,
                    content: vec![Span::plain("مرحبا بك في صيغة TMO")],
                },
                p(
                    "p1",
                    vec![
                        Span::plain("هذا مستند "),
                        Span::with("تجريبي", Mark::Simple(SimpleMark::Bold)),
                        Span::plain(
                            " يجمع العربية و English في سطر واحد، والنص محفوظ بترتيبه الحقيقي.",
                        ),
                    ],
                ),
                Block::List {
                    id: "l1".into(),
                    ordered: false,
                    items: vec![
                        vec![p("li1", vec![Span::plain("نسخ وبحث سليم للنص العربي")])],
                        vec![p("li2", vec![Span::plain("لا يوجد أي كود قابل للتنفيذ")])],
                        vec![p("li3", vec![Span::plain("بنية المستند إجبارية")])],
                    ],
                },
            ],
        },
        meta: Some(Metadata {
            title: Some("مستند تجريبي".into()),
            keywords: vec!["tmo".into(), "sample".into()],
            ..Default::default()
        }),
        layout: None,
        fonts: Default::default(),
    };
    std::fs::write(&out, doc.to_bytes()?)?;
    println!("wrote {}", out.display());
    Ok(())
}

fn shape(
    text: String,
    font_paths: Vec<PathBuf>,
    size_pt: f64,
    width_pt: f64,
    dir: String,
    svg: Option<PathBuf>,
) -> Res {
    use tmo_text::{BaseDirection, Font, FontStack, Paragraph, ParagraphStyle};

    let fonts = font_paths
        .iter()
        .map(Font::from_file)
        .collect::<Result<Vec<_>, _>>()?;
    let fonts = FontStack::new(fonts)?;
    let base = match dir.as_str() {
        "rtl" => BaseDirection::Rtl,
        "ltr" => BaseDirection::Ltr,
        "auto" => BaseDirection::Auto,
        other => return Err(format!("unknown direction `{other}`").into()),
    };
    let size = (size_pt * 100.0).round() as i32;
    let width = (width_pt * 100.0).round() as i32;
    let style = ParagraphStyle {
        size,
        base,
        language: None,
    };
    let para = Paragraph::shape(&fonts, &text, &style)?;
    let lines = para.break_lines(width);

    println!(
        "{} line(s), base direction {}",
        lines.len(),
        if para.is_rtl() { "RTL" } else { "LTR" }
    );
    if !para.missing_chars().is_empty() {
        println!("missing glyphs for: {:?}", para.missing_chars());
    }
    for (n, line) in lines.iter().enumerate() {
        println!(
            "\nline {}: {:?}  ({:.2} pt wide, {} glyphs)",
            n + 1,
            &text[line.content.clone()],
            line.width as f64 / 100.0,
            line.glyphs.len()
        );
        for run in para.glyph_runs(line) {
            let glyphs: Vec<String> = run
                .glyphs
                .iter()
                .map(|(id, x, y)| {
                    if *y == 0 {
                        format!("{id}@{x}")
                    } else {
                        format!("{id}@{x},{y}")
                    }
                })
                .collect();
            println!("  font {} at x={}: {}", run.font, run.x, glyphs.join(" "));
            let clusters: Vec<String> = run
                .clusters
                .iter()
                .map(|(g, c)| format!("{g}->{c}"))
                .collect();
            println!("    clusters (glyph->char): {}", clusters.join(" "));
        }
    }
    if let Some(path) = svg {
        let doc =
            tmo_text::svg::preview_svg(&para, &lines, width, size, tmo_text::svg::Align::Start);
        std::fs::write(&path, doc)?;
        println!("\nwrote {}", path.display());
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn build(
    input: PathBuf,
    out: PathBuf,
    font_paths: Vec<PathBuf>,
    paper: String,
    dir: String,
    lang: Option<String>,
    title: Option<String>,
    reflow: bool,
) -> Res {
    let markdown = std::fs::read_to_string(&input)?;
    let content = tmo_convert::markdown::to_content(&markdown);
    let text = content.plain_text();

    let direction = match dir.as_str() {
        "rtl" => Direction::Rtl,
        "ltr" => Direction::Ltr,
        "auto" => {
            let rtl = text.chars().find_map(|c| match c {
                'a'..='z' | 'A'..='Z' => Some(false),
                '\u{0590}'..='\u{08FF}' | '\u{FB1D}'..='\u{FEFC}' => Some(true),
                _ => None,
            });
            if rtl.unwrap_or(false) {
                Direction::Rtl
            } else {
                Direction::Ltr
            }
        }
        other => return Err(format!("unknown direction `{other}`").into()),
    };
    let lang = lang.unwrap_or_else(|| {
        if direction == Direction::Rtl {
            "ar"
        } else {
            "en"
        }
        .to_string()
    });
    let title = title.or_else(|| {
        content.blocks.iter().find_map(|b| match b {
            Block::Heading { .. } => b.own_text(),
            _ => None,
        })
    });

    let mut doc = Document::new(Manifest::new(lang, direction), content);
    doc.meta = Some(Metadata {
        title,
        ..Default::default()
    });

    if !reflow {
        if font_paths.is_empty() {
            return Err("give at least one --font, or use --reflow".into());
        }
        let fonts = font_paths
            .iter()
            .map(tmo_text::Font::from_file)
            .collect::<Result<Vec<_>, _>>()?;
        let fonts = tmo_text::FontStack::new(fonts)?;
        let opts = match paper.as_str() {
            "a4" => tmo_layout::LayoutOptions::a4(),
            "letter" => tmo_layout::LayoutOptions::letter(),
            other => return Err(format!("unknown paper `{other}`").into()),
        };
        doc = tmo_layout::typeset(&doc, &fonts, &opts)?;
    }

    let bytes = doc.to_bytes()?;
    std::fs::write(&out, &bytes)?;
    let font_bytes: usize = doc.fonts.values().map(Vec::len).sum();
    println!(
        "wrote {} ({} bytes, {} page(s), {} embedded font(s), {} bytes of font data)",
        out.display(),
        bytes.len(),
        tmo_render::page_count(&doc),
        doc.fonts.len(),
        font_bytes
    );
    Ok(())
}

fn convert(file: PathBuf, out: PathBuf, no_attach: bool, actual_text: bool) -> Res {
    if !out
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
    {
        return Err("the output file must end in .pdf".into());
    }
    let tmo = TmoFile::open(&file)?;
    tmo.verify_all()?;
    let doc = Document::from_file(&tmo)?;
    doc.validate()?;
    let name = file
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "document.tmo".into());
    let opts = tmo_pdf::PdfOptions {
        attach: (!no_attach).then_some((name.as_str(), tmo.bytes())),
        actual_text,
    };
    let pdf = tmo_pdf::to_pdf(&doc, &opts)?;
    std::fs::write(&out, &pdf)?;
    println!(
        "wrote {} ({} pages, {} KB)",
        out.display(),
        tmo_render::page_count(&doc),
        pdf.len().div_ceil(1024)
    );
    Ok(())
}

fn render(file: PathBuf, out: PathBuf, page: usize) -> Res {
    let tmo = TmoFile::open(&file)?;
    tmo.verify_all()?;
    let doc = Document::from_file(&tmo)?;
    let is_svg = out
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("svg"));
    let output = if is_svg {
        if page == 0 {
            return Err("pages are numbered from 1".into());
        }
        tmo_render::page_to_svg(&doc, page - 1)?
    } else {
        tmo_render::document_to_html(&doc)?
    };
    std::fs::write(&out, output)?;
    println!("wrote {}", out.display());
    Ok(())
}
