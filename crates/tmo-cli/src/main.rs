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
    about = "Inspect, verify and create TMO (.tmo) documents"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Show the header, revisions and chunks of a file.
    Inspect { file: PathBuf },
    /// Verify every checksum and the document rules. Exit code 1 on failure.
    Validate { file: PathBuf },
    /// Print the document's text, in logical order.
    Text { file: PathBuf },
    /// Write a small Arabic/English sample document.
    Sample { out: PathBuf },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let result = match cli.command {
        Command::Inspect { file } => inspect(file),
        Command::Validate { file } => validate(file),
        Command::Text { file } => text(file),
        Command::Sample { out } => sample(out),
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
    };
    std::fs::write(&out, doc.to_bytes()?)?;
    println!("wrote {}", out.display());
    Ok(())
}
