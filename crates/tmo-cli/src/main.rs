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
    /// Build a .tmo document from Markdown, HTML, Word (.docx) or PDF: typeset
    /// into fixed pages with the given fonts embedded (or, with --reflow,
    /// content only). A PDF exported from TMO gives back its original file.
    Build {
        /// Input file: Markdown (.md), HTML (.html), Word (.docx) or PDF (.pdf).
        input: PathBuf,
        /// Output .tmo file.
        #[arg(short, long)]
        out: PathBuf,
        /// OpenType font file(s), in fallback order. The built-in Noto Naskh
        /// Arabic (Arabic and Latin) is always the last fallback.
        #[arg(long = "font")]
        fonts: Vec<PathBuf>,
        /// Paper size: a3, a4, a5, b5, letter or legal, optionally with
        /// `-landscape` (for example a4-landscape).
        #[arg(long, default_value = "a4")]
        paper: String,
        /// Document direction: auto, rtl or ltr.
        #[arg(long, default_value = "auto")]
        dir: String,
        /// Language tag; defaults to "ar" for RTL documents, else "en".
        #[arg(long)]
        lang: Option<String>,
        /// Title; defaults to the document's own title, else the first heading.
        #[arg(long)]
        title: Option<String>,
        /// Store content only, without fixed pages.
        #[arg(long)]
        reflow: bool,
        /// For a PDF that carries its original .tmo file, rebuild from the
        /// pages anyway.
        #[arg(long)]
        rebuild: bool,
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
    /// Create a signing key: a secret key file (keep it private) and a
    /// `.pub` file with the public key to share.
    Keygen {
        /// Secret key file to create.
        #[arg(short, long)]
        out: PathBuf,
    },
    /// Sign the latest revision. The signature is added as a new revision,
    /// so the signed bytes never change.
    Sign {
        file: PathBuf,
        /// Secret key file from `tmo keygen`.
        #[arg(long)]
        key: PathBuf,
        /// Signer name to record (anyone can write any name: readers trust
        /// the key's fingerprint, not the name).
        #[arg(long)]
        name: Option<String>,
        /// Output file; defaults to signing the file in place.
        #[arg(short, long)]
        out: Option<PathBuf>,
    },
    /// Check every signature. Exit code 1 unless all are valid and cover the
    /// document as it is now (and, with --key, were made by that key).
    Verify {
        file: PathBuf,
        /// Public key (a `.pub` file or the base64 text) you expect.
        #[arg(long)]
        key: Option<String>,
    },
    /// Encrypt with a password (AES-256-GCM, key from Argon2id).
    Encrypt {
        file: PathBuf,
        #[arg(short, long)]
        out: PathBuf,
        /// Read the password from the first line of standard input.
        #[arg(long)]
        password_stdin: bool,
    },
    /// Decrypt a password-encrypted file.
    Decrypt {
        file: PathBuf,
        #[arg(short, long)]
        out: PathBuf,
        /// Read the password from the first line of standard input.
        #[arg(long)]
        password_stdin: bool,
    },
    /// Attach files to a document, as a new revision (signatures over
    /// earlier revisions stay valid). Readers only ever offer attached files
    /// for saving; nothing is opened or run.
    Attach {
        file: PathBuf,
        /// Files to attach.
        #[arg(required = true)]
        attachments: Vec<PathBuf>,
        /// A note on what the files are.
        #[arg(long)]
        description: Option<String>,
        /// Write here instead of changing FILE.
        #[arg(short, long)]
        out: Option<PathBuf>,
    },
    /// List the attached files.
    Attachments { file: PathBuf },
    /// Save an attached file.
    Extract {
        file: PathBuf,
        /// The attached file's name.
        name: String,
        /// Where to save it (default: its own name, in this folder).
        #[arg(short, long)]
        out: Option<PathBuf>,
    },
    /// Remove an attached file. The document is rewritten without its
    /// earlier revisions, so the removed file is really gone. A signed
    /// document needs --purge or --keep-history to say which to give up.
    Detach {
        file: PathBuf,
        name: String,
        #[arg(short, long)]
        out: Option<PathBuf>,
        /// For a signed document: drop the earlier revisions, and with them
        /// every signature, so the removed file cannot be recovered.
        #[arg(long, conflicts_with = "keep_history")]
        purge: bool,
        /// For a signed document: remove the file as a new revision, so the
        /// signatures stay valid but the file can still be recovered from
        /// the earlier revisions.
        #[arg(long)]
        keep_history: bool,
    },
    /// List the comments and highlights readers added.
    Notes { file: PathBuf },
    /// List the form fields of a document and what is filled in.
    Fields { file: PathBuf },
    /// Fill in form fields, as a new revision (signatures over earlier
    /// revisions stay valid). Give each answer as `name=value`.
    Fill {
        file: PathBuf,
        /// `name=value`; a checkbox takes yes or no, and an empty value
        /// clears the field.
        #[arg(required = true)]
        answers: Vec<String>,
        /// Output file; defaults to filling the file in place.
        #[arg(short, long)]
        out: Option<PathBuf>,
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
    let args: Vec<std::ffi::OsString> = std::env::args_os().collect();
    let own_window = own_console_window();
    // Files dropped on the program (or "Open with"): convert or check them.
    if args.len() > 1
        && args[1..]
            .iter()
            .all(|a| !a.to_string_lossy().starts_with('-') && std::path::Path::new(a).is_file())
    {
        let code = dropped_files(&args[1..]);
        if own_window {
            more_files();
        }
        return code;
    }
    // Double-clicked: a window that would otherwise flash and close.
    if args.len() == 1 && own_window {
        println!("{WELCOME}");
        more_files();
        return ExitCode::SUCCESS;
    }
    let cli = Cli::parse();
    let result = match cli.command {
        Command::Attach {
            file,
            attachments,
            description,
            out,
        } => attach(file, attachments, description, out),
        Command::Attachments { file } => attachments(file),
        Command::Extract { file, name, out } => extract(file, name, out),
        Command::Detach {
            file,
            name,
            out,
            purge,
            keep_history,
        } => detach(file, name, out, purge, keep_history),
        Command::Notes { file } => notes(file),
        Command::Fields { file } => fields(file),
        Command::Fill { file, answers, out } => fill(file, answers, out),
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
            rebuild,
        } => build(input, out, fonts, paper, dir, lang, title, reflow, rebuild),
        Command::Render { file, out, page } => render(file, out, page),
        Command::Convert {
            file,
            out,
            no_attach,
            actual_text,
        } => convert(file, out, no_attach, actual_text),
        Command::Keygen { out } => keygen(out),
        Command::Sign {
            file,
            key,
            name,
            out,
        } => sign(file, key, name, out),
        Command::Verify { file, key } => verify(file, key),
        Command::Encrypt {
            file,
            out,
            password_stdin,
        } => encrypt(file, out, password_stdin),
        Command::Decrypt {
            file,
            out,
            password_stdin,
        } => decrypt(file, out, password_stdin),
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

const WELCOME: &str = "\
TMO - an open, Arabic-first replacement for PDF
https://iegy.net/tmo/

This is a command-line tool: it has no window of its own.

  * Drop a Word, PDF, HTML or Markdown file into this window and press
    Enter (or drop it on tmo.exe) to make a .tmo file next to it.
  * Drop a .tmo file the same way to check it and its signatures.
  * To read, print or write documents, use the viewer in your browser,
    https://iegy.net/tmo/view.html, and install it as an app from there.
  * For everything else, open a terminal in this folder (type cmd in the
    address bar of the folder) and run:  tmo help
";

/// Whether this process is alone in its console, as when Explorer starts
/// it by a double-click or a drop. Then the window closes the moment the
/// program ends, so it waits for Enter first.
#[cfg(windows)]
fn own_console_window() -> bool {
    let mut ids = [0u32; 2];
    // SAFETY: the buffer is valid for the two entries passed.
    let n =
        unsafe { windows_sys::Win32::System::Console::GetConsoleProcessList(ids.as_mut_ptr(), 2) };
    n == 1
}

#[cfg(not(windows))]
fn own_console_window() -> bool {
    false
}

/// Keeps the window open: a file dropped into a console window is typed
/// in as its path, so each line of paths is converted or checked in turn,
/// until an empty line closes the window.
fn more_files() {
    use std::io::Write;
    loop {
        print!("\nDrop a file into this window and press Enter, or press Enter to close: ");
        let _ = std::io::stdout().flush();
        let mut line = String::new();
        match std::io::stdin().read_line(&mut line) {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
        let paths = typed_paths(&line);
        if paths.is_empty() {
            return;
        }
        println!();
        let _ = dropped_files(&paths);
    }
}

/// The paths in a line typed by dropping files into a console: separated by
/// spaces, and quoted when they contain one.
fn typed_paths(line: &str) -> Vec<std::ffi::OsString> {
    let mut paths = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut any = false;
    for c in line.trim().chars() {
        match c {
            '"' => {
                quoted = !quoted;
                any = true;
            }
            c if c.is_whitespace() && !quoted => {
                if any {
                    paths.push(std::mem::take(&mut current).into());
                    any = false;
                }
            }
            c => {
                current.push(c);
                any = true;
            }
        }
    }
    if any && !current.is_empty() {
        paths.push(current.into());
    }
    paths.retain(|p: &std::ffi::OsString| !p.is_empty());
    paths
}

/// Converts dropped documents to `.tmo` next to them, and checks dropped
/// `.tmo` files.
fn dropped_files(files: &[std::ffi::OsString]) -> ExitCode {
    let mut failed = false;
    for f in files {
        let path = PathBuf::from(f);
        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        println!("{}", path.display());
        let result = match ext.as_str() {
            "tmo" => check_dropped(&path),
            "docx" | "pdf" | "html" | "htm" | "md" | "markdown" | "txt" => {
                let out = free_name(&path.with_extension("tmo"));
                build(
                    path.clone(),
                    out,
                    Vec::new(),
                    "a4".into(),
                    "auto".into(),
                    None,
                    None,
                    false,
                    false,
                )
            }
            _ => Err("not a file TMO can read (.docx, .pdf, .html, .md or .tmo)".into()),
        };
        if let Err(e) = result {
            println!("  error: {e}");
            failed = true;
        }
        println!();
    }
    if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

fn check_dropped(path: &std::path::Path) -> Res {
    validate(path.to_path_buf())?;
    let file = TmoFile::open(path)?;
    if tmo_sign::verify(&file)?.is_empty() {
        println!("  not signed");
        Ok(())
    } else {
        verify(path.to_path_buf(), None)
    }
}

/// `path`, or `name (2).ext`, `name (3).ext`... if it exists already.
fn free_name(path: &std::path::Path) -> PathBuf {
    if !path.exists() {
        return path.to_path_buf();
    }
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let ext = path.extension().unwrap_or_default().to_string_lossy();
    (2..)
        .map(|n| path.with_file_name(format!("{stem} ({n}).{ext}")))
        .find(|p| !p.exists())
        .unwrap()
}

/// Noto Naskh Arabic (SIL OFL 1.1, see fonts/OFL.txt): Arabic and Latin.
const DEFAULT_FONT: &[u8] = include_bytes!("../../../fonts/NotoNaskhArabic-Regular.ttf");
/// DejaVu Sans reduced to symbols and mathematical operators (see
/// crates/tmo-wasm/fonts/DEJAVU-LICENSE.txt): the last fallback.
const SYMBOLS_FONT: &[u8] = include_bytes!("../../tmo-wasm/fonts/DejaVuSansSymbols-subset.ttf");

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
    let file = open_plain(&path)?;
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

/// Opens a file, with a clear message for an encrypted one.
fn open_plain(path: &PathBuf) -> Result<TmoFile, Box<dyn std::error::Error>> {
    let file = TmoFile::open(path)?;
    if tmo_sign::is_encrypted(&file) {
        return Err(format!(
            "{} is encrypted: run `tmo decrypt` first (signatures can be checked with `tmo verify` without the password)",
            path.display()
        )
        .into());
    }
    Ok(file)
}

fn attach(
    path: PathBuf,
    files: Vec<PathBuf>,
    description: Option<String>,
    out: Option<PathBuf>,
) -> Res {
    let file = open_plain(&path)?;
    let mut doc = Document::from_file(&file)?;
    for f in files {
        let name = f
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .ok_or_else(|| format!("{} is not a file", f.display()))?;
        let mut a = tmo_core::Attachment::new(name.clone(), std::fs::read(&f)?);
        a.description = description.clone();
        // A file of the same name is replaced.
        let id = doc
            .attachments
            .iter()
            .find(|(_, a)| a.name.eq_ignore_ascii_case(&name))
            .map(|(&id, _)| id)
            .unwrap_or_else(|| doc.attachments.keys().last().map_or(1, |k| k + 1));
        println!("attached {name} ({} bytes, {})", a.data.len(), a.mime);
        doc.attachments.insert(id, a);
    }
    let bytes = doc.write_extras(file.into_bytes())?;
    let out = out.unwrap_or(path);
    std::fs::write(&out, bytes)?;
    println!("wrote {}", out.display());
    Ok(())
}

fn attachments(path: PathBuf) -> Res {
    let doc = Document::from_file(&open_plain(&path)?)?;
    if doc.attachments.is_empty() {
        println!("no attached files");
    }
    for a in doc.attachments.values() {
        print!("{}\t{} bytes\t{}", a.name, a.data.len(), a.mime);
        if let Some(d) = &a.description {
            print!("\t{d}");
        }
        println!();
    }
    Ok(())
}

fn extract(path: PathBuf, name: String, out: Option<PathBuf>) -> Res {
    let doc = Document::from_file(&open_plain(&path)?)?;
    let a = doc
        .attachments
        .values()
        .find(|a| a.name == name)
        .ok_or_else(|| format!("no attached file named {name} (see `tmo attachments`)"))?;
    // The name was checked to have no folders in it.
    let out = out.unwrap_or_else(|| PathBuf::from(&a.name));
    if out.exists() {
        return Err(format!(
            "{} exists already: choose another name with -o",
            out.display()
        )
        .into());
    }
    std::fs::write(&out, &a.data)?;
    println!("saved {}", out.display());
    Ok(())
}

fn detach(
    path: PathBuf,
    name: String,
    out: Option<PathBuf>,
    purge: bool,
    keep_history: bool,
) -> Res {
    let file = open_plain(&path)?;
    let mut doc = Document::from_file(&file)?;
    let before = doc.attachments.len();
    doc.attachments.retain(|_, a| a.name != name);
    if doc.attachments.len() == before {
        return Err(format!("no attached file named {name}").into());
    }
    // Removing is a new revision, and the earlier ones still hold the file,
    // so only the latest is kept. A signature needs the revision it covers:
    // the signer chooses which to keep.
    let signed = tmo_sign::has_signatures(&file);
    if signed && !purge && !keep_history {
        return Err(format!(
            "{} is signed. Its signatures need the earlier revisions, and those still hold {name}. \
             Use --purge to drop them and the signatures, so {name} is gone for good, \
             or --keep-history to keep the signatures and leave {name} recoverable",
            path.display()
        )
        .into());
    }
    let bytes = doc.write_extras(file.into_bytes())?;
    let bytes = if keep_history {
        bytes
    } else {
        tmo_core::Writer::compact(&TmoFile::parse(bytes)?)?
    };
    let out = out.unwrap_or(path);
    std::fs::write(&out, bytes)?;
    println!("removed {name}; wrote {}", out.display());
    if signed && purge {
        println!("earlier revisions and every signature were dropped");
    } else if keep_history {
        println!("earlier revisions were kept, and {name} can still be recovered from them");
    }
    Ok(())
}

fn fields(path: PathBuf) -> Res {
    let doc = Document::from_file(&open_plain(&path)?)?;
    let list = doc.fields();
    if list.is_empty() {
        println!("no form fields");
    }
    for b in list {
        if let Block::Field {
            name,
            field,
            label,
            options,
            required,
            ..
        } = b
        {
            let value = match doc.form.get(name) {
                Some(tmo_core::FormValue::Bool(v)) => v.to_string(),
                Some(tmo_core::FormValue::Text(t)) => format!("{t:?}"),
                None => "-".into(),
            };
            let opts = if options.is_empty() {
                String::new()
            } else {
                format!(" [{}]", options.join(" | "))
            };
            let req = if *required { " (required)" } else { "" };
            println!("{name}: {field:?}{opts}{req} «{label}» = {value}");
        }
    }
    Ok(())
}

fn fill(path: PathBuf, answers: Vec<String>, out: Option<PathBuf>) -> Res {
    let file = open_plain(&path)?;
    let mut doc = Document::from_file(&file)?;
    for a in answers {
        let (name, value) = a
            .split_once('=')
            .ok_or_else(|| format!("`{a}` is not name=value"))?;
        doc.set_field(name, value)?;
        println!("{name} set");
    }
    let bytes = doc.write_extras(file.into_bytes())?;
    let out = out.unwrap_or(path);
    std::fs::write(&out, bytes)?;
    println!("wrote {}", out.display());
    Ok(())
}

fn notes(path: PathBuf) -> Res {
    let doc = Document::from_file(&open_plain(&path)?)?;
    if doc.annotations.is_empty() {
        println!("no comments or highlights");
    }
    let mut texts = std::collections::HashMap::new();
    doc.content.for_each_block(|b| {
        if let Some(t) = b.own_text() {
            texts.insert(b.id().to_string(), t);
        }
    });
    for a in &doc.annotations {
        let quoted = match (a.range, texts.get(&a.block)) {
            (Some([s, e]), Some(t)) => {
                let q: String = t.chars().skip(s as usize).take((e - s) as usize).collect();
                format!(" «{q}»")
            }
            _ => String::new(),
        };
        let who = a.author.as_deref().unwrap_or("?");
        let reply = a
            .reply_to
            .as_deref()
            .map(|r| format!(" (reply to {r})"))
            .unwrap_or_default();
        println!(
            "[{}] {:?} on {}{quoted} by {who}{reply}: {}",
            a.id, a.kind, a.block, a.text
        );
    }
    Ok(())
}

fn text(path: PathBuf) -> Res {
    let file = open_plain(&path)?;
    let doc = Document::from_file(&file)?;
    print!("{}", doc.content.plain_text());
    Ok(())
}

fn sample(out: PathBuf) -> Res {
    let p = |id: &str, spans: Vec<Span>| Block::Paragraph {
        style: Default::default(),
        id: id.into(),
        content: spans,
    };
    let doc = Document {
        manifest: Manifest::new("ar", Direction::Rtl),
        content: Content {
            page: None,
            blocks: vec![
                Block::Heading {
                    style: Default::default(),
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
                    style: Default::default(),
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
        images: Default::default(),
        attachments: Default::default(),
        annotations: Default::default(),
        form: Default::default(),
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
        isolates: Vec::new(),
        spans: Vec::new(),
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
    rebuild: bool,
) -> Res {
    let source = std::fs::read(&input)?;
    let dir = match dir.as_str() {
        "rtl" => Some(Direction::Rtl),
        "ltr" => Some(Direction::Ltr),
        "auto" => None,
        other => return Err(format!("unknown direction `{other}`").into()),
    };
    let opts = tmo_convert::markdown::DocOptions {
        dir,
        lang,
        title,
        authors: Vec::new(),
    };
    let is_word = input
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("docx"))
        || tmo_convert::docx::sniff(&source);
    let is_pdf = input
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
        || tmo_convert::pdf::sniff(&source);
    if is_pdf && !rebuild {
        if let Some(original) = tmo_convert::pdf::embedded_tmo(&source) {
            // Checked like any .tmo file before it is written out.
            let file = TmoFile::parse(original.clone())?;
            file.verify_all()?;
            // What was filled into the PDF's form since it was exported is
            // added to the original as a new revision, which keeps its
            // signatures checkable.
            let answers = tmo_convert::pdf::form_answers(&source);
            let mut changed = Vec::new();
            let mut refused = Vec::new();
            let mut locked_answers = false;
            let bytes = if tmo_sign::is_encrypted(&file) {
                locked_answers = answers.values().any(|a| !a.is_empty() && a != "no");
                original
            } else {
                let mut doc = Document::from_file(&file)?;
                doc.validate()?;
                (changed, refused) = tmo_convert::pdf::take_answers(&mut doc, &answers);
                if changed.is_empty() {
                    original
                } else {
                    doc.write_extras(original)?
                }
            };
            std::fs::write(&out, &bytes)?;
            if changed.is_empty() {
                println!(
                    "wrote {} ({} bytes): the original .tmo file this PDF was exported from, as is \
                     (--rebuild rebuilds it from the pages instead)",
                    out.display(),
                    bytes.len()
                );
            } else {
                println!(
                    "wrote {} ({} bytes): the original .tmo file this PDF was exported from, \
                     with the answers filled into the PDF since then ({}) as a new revision \
                     (--rebuild rebuilds it from the pages instead)",
                    out.display(),
                    bytes.len(),
                    changed.join(", ")
                );
            }
            if !refused.is_empty() {
                println!(
                    "note: these answers in the PDF do not fit their fields and were left out: {}",
                    refused.join(", ")
                );
            }
            if locked_answers {
                println!(
                    "note: the original is locked with a password, so answers filled into the \
                     PDF after it was exported, if any, could not be added to it"
                );
            }
            return Ok(());
        }
    }
    let is_html = input.extension().is_some_and(|e| {
        ["html", "htm", "xhtml"]
            .iter()
            .any(|x| e.eq_ignore_ascii_case(x))
    }) || (!is_word && !is_pdf && tmo_convert::html::sniff(&source));
    // Pictures of Markdown and HTML files are files in the same folder or
    // below it: web addresses are not fetched, and a page cannot pull in
    // other files from the computer (an absolute path or `..`).
    let base = input.parent().map(PathBuf::from).unwrap_or_default();
    let mut skipped = Vec::new();
    let mut load_local = |src: &str| {
        let path = std::path::Path::new(src);
        let inside = !src.is_empty()
            && !src.contains(':')
            && !src.starts_with(['/', '\\'])
            && path.components().all(|c| {
                matches!(
                    c,
                    std::path::Component::Normal(_) | std::path::Component::CurDir
                )
            });
        let data = inside
            .then(|| std::fs::read(base.join(path)).ok())
            .flatten();
        if data.is_none() {
            skipped.push(src.to_string());
        }
        data.map(Into::into)
    };
    let mut doc = if is_word {
        tmo_convert::docx::to_document(&source, &opts)?
    } else if is_pdf {
        // The PDF reader may panic on damaged pages; those are caught and
        // reported below, so their messages are not printed.
        let hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(|_| {}));
        let imported = tmo_convert::pdf::import(&source, &opts);
        std::panic::set_hook(hook);
        let imported = imported?;
        if !imported.unreadable_pages.is_empty() {
            let pages: Vec<String> = imported
                .unreadable_pages
                .iter()
                .map(u32::to_string)
                .collect();
            eprintln!(
                "note: the text of page(s) {} could not be read and was left out",
                pages.join(", ")
            );
        }
        eprintln!(
            "note: a PDF does not say which text is a heading, a list or a table; \
             this was rebuilt from the pages, so check the result"
        );
        imported.document
    } else if is_html {
        tmo_convert::html::to_document_with_images(&source, &opts, &mut load_local)?
    } else {
        let markdown = String::from_utf8(source).map_err(|_| {
            format!(
                "{} is not UTF-8 text (Markdown), an HTML page, a .docx or a PDF file",
                input.display()
            )
        })?;
        tmo_convert::markdown::to_document_with_images(&markdown, &opts, &mut load_local)
    };
    for src in skipped {
        eprintln!(
            "note: image `{src}` was not found in the document's folder; its alt text is shown instead"
        );
    }

    if !reflow {
        // The given fonts first, then the built-in Arabic/Latin font as the
        // last fallback. Only glyphs actually used are embedded.
        let mut fonts = font_paths
            .iter()
            .map(tmo_text::Font::from_file)
            .collect::<Result<Vec<_>, _>>()?;
        fonts.push(tmo_text::Font::from_bytes(DEFAULT_FONT, 0)?);
        fonts.push(tmo_text::Font::from_bytes(SYMBOLS_FONT, 0)?);
        let fonts = tmo_text::FontStack::new(fonts)?;
        let opts = tmo_layout::LayoutOptions::paper(&paper).ok_or_else(|| {
            format!(
                "unknown paper `{paper}`: use one of {}, optionally with -landscape",
                tmo_layout::LayoutOptions::PAPERS.join(", ")
            )
        })?;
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
    let tmo = open_plain(&file)?;
    tmo.verify_all()?;
    let doc = Document::from_file(&tmo)?;
    doc.validate()?;
    let name = file
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "document.tmo".into());
    // The answers of a filled form are shaped here, with the built-in
    // fonts, and drawn into their fields.
    let fonts = tmo_text::FontStack::new(vec![
        tmo_text::Font::from_bytes(DEFAULT_FONT, 0)?,
        tmo_text::Font::from_bytes(SYMBOLS_FONT, 0)?,
    ])?;
    let answers = tmo_layout::shape_answers(&doc, &fonts);
    let looks = tmo_pdf::FieldLooks {
        fonts: answers.fonts,
        runs: answers.runs,
    };
    // Only the latest revision goes in, unless signatures need the rest:
    // what was removed from the document does not travel with the PDF.
    let shared = tmo_sign::for_sharing(&tmo)?;
    let opts = tmo_pdf::PdfOptions {
        attach: (!no_attach).then_some((name.as_str(), &shared[..])),
        actual_text,
        fields: Some(&looks),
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

fn keygen(out: PathBuf) -> Res {
    let pub_path = PathBuf::from(format!("{}.pub", out.display()));
    if out.exists() || pub_path.exists() {
        return Err(format!("{} or its .pub file already exists", out.display()).into());
    }
    let key = tmo_sign::SecretKey::generate()?;
    write_private(&out, key.to_text().as_bytes())?;
    let public = key.public();
    std::fs::write(&pub_path, format!("{}\n", public.to_base64()))?;
    println!("secret key : {} (keep it private)", out.display());
    println!("public key : {}", pub_path.display());
    println!("fingerprint: {}", public.fingerprint());
    Ok(())
}

/// Creates a file only its owner can read.
fn write_private(path: &PathBuf, data: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    opts.open(path)?.write_all(data)
}

fn sign(file: PathBuf, key: PathBuf, name: Option<String>, out: Option<PathBuf>) -> Res {
    let key = tmo_sign::SecretKey::from_text(&std::fs::read_to_string(&key)?)?;
    let time = tmo_sign::now_rfc3339();
    let signed = tmo_sign::sign(std::fs::read(&file)?, &key, name.as_deref(), Some(&time))?;
    let out = out.unwrap_or(file);
    std::fs::write(&out, signed)?;
    println!(
        "signed {} (fingerprint {})",
        out.display(),
        key.public().fingerprint()
    );
    Ok(())
}

fn verify(file: PathBuf, key: Option<String>) -> Res {
    let expected = match key {
        Some(k) => {
            let text = if std::path::Path::new(&k).is_file() {
                std::fs::read_to_string(&k)?
            } else {
                k
            };
            Some(tmo_sign::PublicKey::from_base64(&text)?)
        }
        None => None,
    };
    let tmo = TmoFile::open(&file)?;
    tmo.verify_all()?;
    let reports = tmo_sign::verify(&tmo)?;
    if reports.is_empty() {
        return Err("the document is not signed".into());
    }
    let mut ok = true;
    let mut key_seen = false;
    for r in &reports {
        let who = r.signer.as_deref().unwrap_or("(no name)");
        let fp = r.fingerprint.as_deref().unwrap_or("?");
        let state = match &r.status {
            tmo_sign::Status::Valid => "VALID".to_string(),
            tmo_sign::Status::ModifiedAfterSigning => "VALID, BUT CHANGED AFTER SIGNING".into(),
            tmo_sign::Status::Invalid(why) => format!("INVALID: {why}"),
        };
        println!("{state}");
        println!("  signer     : {who}");
        println!("  fingerprint: {fp}");
        if let Some(t) = &r.time {
            println!("  time       : {t} (claimed by the signer)");
        }
        println!("  revision   : {}", r.revision);
        if r.removed {
            println!("  note       : this signature was removed in a later revision");
        }
        for c in &r.changes {
            println!("  {:<7} {} #{}", c.kind, c.chunk, c.id);
        }
        if r.status != tmo_sign::Status::Valid || r.removed {
            ok = false;
        }
        if let Some(k) = &expected {
            if r.public_key.as_deref() == Some(k.to_base64().as_str())
                && r.status == tmo_sign::Status::Valid
            {
                key_seen = true;
            }
        }
    }
    if let Some(k) = &expected {
        if key_seen {
            println!("signed by the expected key ({})", k.fingerprint());
        } else {
            println!("NOT signed by the expected key ({})", k.fingerprint());
            ok = false;
        }
    }
    if ok {
        Ok(())
    } else {
        Err("verification failed".into())
    }
}

fn read_password(
    from_stdin: bool,
    confirm: bool,
) -> Result<zeroize::Zeroizing<String>, Box<dyn std::error::Error>> {
    let pw = if from_stdin {
        let mut line = String::new();
        std::io::stdin().read_line(&mut line)?;
        let pw = line.trim_end_matches(['\r', '\n']).to_string();
        zeroize::Zeroize::zeroize(&mut line);
        zeroize::Zeroizing::new(pw)
    } else {
        let pw = zeroize::Zeroizing::new(rpassword::prompt_password("password: ")?);
        if confirm {
            let again = zeroize::Zeroizing::new(rpassword::prompt_password("again: ")?);
            if *again != *pw {
                return Err("the passwords do not match".into());
            }
        }
        pw
    };
    if pw.is_empty() {
        return Err("empty password".into());
    }
    Ok(pw)
}

fn encrypt(file: PathBuf, out: PathBuf, password_stdin: bool) -> Res {
    let tmo = TmoFile::open(&file)?;
    let had_signatures = !tmo_sign::verify(&tmo)?.is_empty();
    let pw = read_password(password_stdin, true)?;
    let enc = tmo_sign::encrypt(&tmo, &pw, tmo_sign::KdfParams::default())?;
    std::fs::write(&out, enc)?;
    println!("encrypted {}", out.display());
    if had_signatures {
        println!("note: signatures were dropped; sign the encrypted file again");
    }
    Ok(())
}

fn decrypt(file: PathBuf, out: PathBuf, password_stdin: bool) -> Res {
    let tmo = TmoFile::open(&file)?;
    let pw = read_password(password_stdin, false)?;
    let plain = tmo_sign::decrypt(&tmo, &pw)?;
    std::fs::write(&out, plain)?;
    println!("decrypted {}", out.display());
    Ok(())
}

fn render(file: PathBuf, out: PathBuf, page: usize) -> Res {
    let tmo = open_plain(&file)?;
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

#[cfg(test)]
mod tests {
    use super::typed_paths;

    fn paths(line: &str) -> Vec<String> {
        typed_paths(line)
            .into_iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn reads_paths_dropped_into_a_console() {
        assert_eq!(
            paths("\"C:\\Users\\NooR\\Desktop\\New folder (2)\\1.docx\"\r\n"),
            ["C:\\Users\\NooR\\Desktop\\New folder (2)\\1.docx"]
        );
        assert_eq!(
            paths("C:\\a\\تقرير.pdf \"C:\\b c\\مستند.md\""),
            ["C:\\a\\تقرير.pdf", "C:\\b c\\مستند.md"]
        );
        assert!(paths("   \n").is_empty());
        assert!(paths("\"\"").is_empty());
    }
}
