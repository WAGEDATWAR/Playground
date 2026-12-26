//! `strings`: inspect and lint the string tables (suggestion S-026).

use crate::content::{load_content, pack_dirs, ContentTool};
use crate::Command;
use ob_content::strings::{pseudo, StringLint};
use ob_kernel::reason::Sentences;
use std::collections::BTreeSet;
use std::process::ExitCode;

const USAGE: &str = "usage: strings lint [pack-dir...] | show <key> [--locale L] [--param name=value]... | pseudo <text>";

/// `strings`. `sentences` are the reasons the game's code gives; each needs a string `reason.<code>`.
pub fn commands<T: ContentTool>(sentences: &'static Sentences) -> Vec<Command> {
    vec![Command::new(
        "strings",
        "\
    {tool} strings lint [pack-dir...]           Check string tables: missing, orphaned and mismatched keys, unused sentences.
    {tool} strings show <key> [--locale L] [--param name=value]...   Look up one string (pseudo locale supported).
    {tool} strings pseudo <text>                Show the pseudo-locale rendering of a text.
",
        move |args| strings_cmd::<T>(sentences, args),
    )]
}

fn dirs<T: ContentTool>(args: &[String]) -> Vec<String> {
    let named: Vec<String> = args
        .iter()
        .filter(|a| !a.starts_with("--"))
        .cloned()
        .collect();
    pack_dirs::<T>(&named)
}

fn strings_cmd<T: ContentTool>(sentences: &Sentences, args: &[String]) -> Result<ExitCode, String> {
    match args.split_first() {
        Some((c, rest)) if c == "lint" => lint::<T>(sentences, rest),
        Some((c, rest)) if c == "show" => show::<T>(rest),
        Some((c, rest)) if c == "pseudo" => {
            println!("{}", pseudo(&rest.join(" ")));
            Ok(ExitCode::SUCCESS)
        }
        _ => Err(USAGE.into()),
    }
}

fn lint<T: ContentTool>(sentences: &Sentences, args: &[String]) -> Result<ExitCode, String> {
    let set = load_content::<T>(&dirs::<T>(args))?;
    let strings = set.strings();
    // Keys the program refers to: every built-in reason sentence.
    let used: BTreeSet<String> = sentences.codes().map(|c| format!("reason.{c}")).collect();
    let mut report: StringLint = strings.lint(Some(&used));
    // Only reason.* keys can be judged "unused" from code; other keys belong to menus and packs.
    report.unused.retain(|k| k.starts_with("reason."));
    println!(
        "{} locale(s): {}",
        strings.locales().len(),
        strings
            .locales()
            .iter()
            .map(|l| format!("{l} ({} keys)", strings.len(l)))
            .collect::<Vec<_>>()
            .join(", ")
    );
    for (l, k) in &report.missing {
        println!("  missing in {l}: {k}");
    }
    for (l, k) in &report.orphaned {
        println!("  {l} has a key with no English original: {k}");
    }
    for (l, k) in &report.placeholder_mismatch {
        println!("  {l}: placeholders differ from English in {k}");
    }
    for k in &report.unused {
        println!("  English key nothing uses: {k}");
    }
    if strings.is_empty() {
        println!("  no strings are defined");
        return Ok(ExitCode::FAILURE);
    }
    if report.is_clean() {
        println!("strings OK");
        Ok(ExitCode::SUCCESS)
    } else {
        println!("strings have problems");
        Ok(ExitCode::FAILURE)
    }
}

fn show<T: ContentTool>(args: &[String]) -> Result<ExitCode, String> {
    let key = args.first().ok_or(USAGE)?;
    let mut locale = "en".to_owned();
    let mut params: Vec<(String, String)> = Vec::new();
    let mut it = args.iter().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--locale" => locale = it.next().ok_or("--locale needs a value")?.clone(),
            "--param" => {
                let kv = it.next().ok_or("--param needs name=value")?;
                let (k, v) = kv.split_once('=').ok_or("--param needs name=value")?;
                params.push((k.to_owned(), v.to_owned()));
            }
            other => return Err(format!("unknown option '{other}'\n{USAGE}")),
        }
    }
    let set = load_content::<T>(&pack_dirs::<T>(&[]))?;
    let p: Vec<(&str, &str)> = params
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    println!("{}", set.strings().text(&locale, key, &p));
    Ok(ExitCode::SUCCESS)
}
