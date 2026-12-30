//! Command-line interface for git-size-audit.

use std::io::Write;

use crate::helptext::{
    SCAN_HELP, SCAN_USAGE, SUGGEST_HELP, SUGGEST_USAGE, TOP_HELP, TOP_USAGE, VERSION_HELP,
};
use crate::render::{render, FORMATS};
use crate::scanner::{scan_repo, DEFAULT_MIN_SIZE, DEFAULT_TOP};
use crate::sizes::{parse_size, py_is_space, py_repr_str};
use crate::suggest::suggest_cleanup;
use crate::{TOOL_NAME, VERSION};

pub const EXIT_OK: u8 = 0;
pub const EXIT_GATE_FAILED: u8 = 1;
pub const EXIT_ERROR: u8 = 2;

fn py_int_parse(text: &str) -> Option<i64> {
    let s = text.trim_matches(py_is_space);
    let (neg, mut rest) = match s.as_bytes().first() {
        Some(b'-') => (true, &s[1..]),
        Some(b'+') => (false, &s[1..]),
        _ => (false, s),
    };
    if rest.is_empty() {
        return None;
    }
    let mut digits = String::new();
    let mut prev_underscore = false;
    for ch in rest.chars() {
        if ch == '_' {
            if digits.is_empty() || prev_underscore {
                return None;
            }
            prev_underscore = true;
        } else if ch.is_ascii_digit() {
            digits.push(ch);
            prev_underscore = false;
        } else {
            return None;
        }
    }
    if digits.is_empty() || prev_underscore {
        return None;
    }
    rest = &digits;
    let value: i64 = rest.parse().ok()?;
    Some(if neg { -value } else { value })
}

fn looks_like_option(token: &str) -> bool {
    if !token.starts_with('-') || token == "-" {
        return false;
    }
    // Python argparse treats negative numbers like "-1" or "-1.5" as values, not options.
    let body = &token[1..];
    let negative_number = {
        if let Some(rest) = body.strip_prefix('.') {
            !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit())
        } else if let Some((int_part, frac)) = body.split_once('.') {
            !int_part.is_empty()
                && int_part.chars().all(|c| c.is_ascii_digit())
                && !frac.is_empty()
                && frac.chars().all(|c| c.is_ascii_digit())
        } else {
            !body.is_empty() && body.chars().all(|c| c.is_ascii_digit())
        }
    };
    !negative_number
}

fn strerror(err: &std::io::Error) -> String {
    match err.raw_os_error() {
        Some(1) => "Operation not permitted".to_string(),
        Some(2) => "No such file or directory".to_string(),
        Some(13) => "Permission denied".to_string(),
        Some(20) => "Not a directory".to_string(),
        Some(21) => "Is a directory".to_string(),
        Some(28) => "No space left on device".to_string(),
        Some(30) => "Read-only file system".to_string(),
        Some(36) => "File name too long".to_string(),
        _ => err.to_string(),
    }
}

fn emit(text: &str, output: Option<&str>) -> Result<(), String> {
    match output {
        Some(path) if !path.is_empty() => {
            std::fs::write(path, text.as_bytes())
                .map_err(|err| format!("cannot write {}: {}", path, strerror(&err)))?;
            eprintln!("wrote {}", path);
            Ok(())
        }
        _ => {
            let mut stdout = std::io::stdout().lock();
            let _ = stdout.write_all(text.as_bytes());
            Ok(())
        }
    }
}

fn top_error(msg: &str) -> u8 {
    eprintln!("{}", TOP_USAGE);
    eprintln!("{}: error: {}", TOOL_NAME, msg);
    EXIT_ERROR
}

fn scan_error(msg: &str) -> u8 {
    eprintln!("{}", SCAN_USAGE);
    eprintln!("{} scan: error: {}", TOOL_NAME, msg);
    EXIT_ERROR
}

fn suggest_error(msg: &str) -> u8 {
    eprintln!("{}", SUGGEST_USAGE);
    eprintln!("{} suggest: error: {}", TOOL_NAME, msg);
    EXIT_ERROR
}

/// Split `--name=value` into `(name, Some(value))`, else `(token, None)`.
fn split_opt(token: &str) -> (String, Option<String>) {
    if token.starts_with("--") {
        if let Some((name, value)) = token.split_once('=') {
            return (name.to_string(), Some(value.to_string()));
        }
    }
    (token.to_string(), None)
}

/// Fetch the value for an option: either the inline `=value` or the next token.
/// Returns `Err` message ("expected one argument") when missing.
fn take_value(
    inline: Option<String>,
    args: &[String],
    index: &mut usize,
) -> Result<String, String> {
    if let Some(v) = inline {
        return Ok(v);
    }
    if *index + 1 >= args.len() {
        return Err("expected one argument".to_string());
    }
    let next = &args[*index + 1];
    if looks_like_option(next) {
        return Err("expected one argument".to_string());
    }
    *index += 1;
    Ok(next.clone())
}

struct ScanArgs {
    repo: String,
    top: usize,
    min_size: i64,
    format: String,
    fail_over: Option<i64>,
    output: Option<String>,
}

struct SuggestArgs {
    repo: String,
    min_size: i64,
    output: Option<String>,
}

enum Parsed {
    Exit(u8),
    Scan(ScanArgs),
    Suggest(SuggestArgs),
    Version,
}

fn parse_top_arg(text: &str) -> Result<usize, String> {
    let Some(value) = py_int_parse(text) else {
        return Err(format!("invalid count: {}", py_repr_str(text)));
    };
    if value < 0 {
        return Err("--top must be 0 (all) or a positive number".to_string());
    }
    usize::try_from(value).map_err(|_| "--top must be 0 (all) or a positive number".to_string())
}

fn parse_scan(args: &[String]) -> Parsed {
    let mut repo: Option<String> = None;
    let mut top: usize = DEFAULT_TOP;
    let mut min_size: i64 = DEFAULT_MIN_SIZE;
    let mut format = "text".to_string();
    let mut fail_over: Option<i64> = None;
    let mut output: Option<String> = None;
    let mut extras: Vec<String> = Vec::new();
    let mut i = 0usize;
    while i < args.len() {
        let token = &args[i];
        if token == "-h" || token == "--help" {
            print!("{}", SCAN_HELP);
            return Parsed::Exit(EXIT_OK);
        }
        let (name, inline) = split_opt(token);
        match name.as_str() {
            "--top" | "--min-size" | "--format" | "--fail-over" | "--output" => {
                let value = match take_value(inline, args, &mut i) {
                    Ok(v) => v,
                    Err(msg) => {
                        return Parsed::Exit(scan_error(&format!("argument {}: {}", name, msg)))
                    }
                };
                match name.as_str() {
                    "--top" => match parse_top_arg(&value) {
                        Ok(v) => top = v,
                        Err(msg) => {
                            return Parsed::Exit(scan_error(&format!("argument --top: {}", msg)))
                        }
                    },
                    "--min-size" | "--fail-over" => match parse_size(&value) {
                        Ok(v) => {
                            if name == "--min-size" {
                                min_size = v;
                            } else {
                                fail_over = Some(v);
                            }
                        }
                        Err(msg) => {
                            return Parsed::Exit(scan_error(&format!("argument {}: {}", name, msg)))
                        }
                    },
                    "--format" => {
                        if FORMATS.contains(&value.as_str()) {
                            format = value;
                        } else {
                            return Parsed::Exit(scan_error(&format!(
                                "argument --format: invalid choice: {} (choose from text, json, markdown)",
                                py_repr_str(&value)
                            )));
                        }
                    }
                    "--output" => output = Some(value),
                    _ => unreachable!(),
                }
            }
            _ if token.starts_with('-') && token != "-" => extras.push(token.clone()),
            _ => {
                if repo.is_none() {
                    repo = Some(token.clone());
                } else {
                    extras.push(token.clone());
                }
            }
        }
        i += 1;
    }
    if !extras.is_empty() {
        return Parsed::Exit(top_error(&format!(
            "unrecognized arguments: {}",
            extras.join(" ")
        )));
    }
    Parsed::Scan(ScanArgs {
        repo: repo.unwrap_or_else(|| ".".to_string()),
        top,
        min_size,
        format,
        fail_over,
        output,
    })
}

fn parse_suggest(args: &[String]) -> Parsed {
    let mut repo: Option<String> = None;
    let mut min_size: i64 = DEFAULT_MIN_SIZE;
    let mut output: Option<String> = None;
    let mut extras: Vec<String> = Vec::new();
    let mut i = 0usize;
    while i < args.len() {
        let token = &args[i];
        if token == "-h" || token == "--help" {
            print!("{}", SUGGEST_HELP);
            return Parsed::Exit(EXIT_OK);
        }
        let (name, inline) = split_opt(token);
        match name.as_str() {
            "--min-size" | "--output" => {
                let value = match take_value(inline, args, &mut i) {
                    Ok(v) => v,
                    Err(msg) => {
                        return Parsed::Exit(suggest_error(&format!("argument {}: {}", name, msg)))
                    }
                };
                if name == "--min-size" {
                    match parse_size(&value) {
                        Ok(v) => min_size = v,
                        Err(msg) => {
                            return Parsed::Exit(suggest_error(&format!(
                                "argument --min-size: {}",
                                msg
                            )))
                        }
                    }
                } else {
                    output = Some(value);
                }
            }
            _ if token.starts_with('-') && token != "-" => extras.push(token.clone()),
            _ => {
                if repo.is_none() {
                    repo = Some(token.clone());
                } else {
                    extras.push(token.clone());
                }
            }
        }
        i += 1;
    }
    if !extras.is_empty() {
        return Parsed::Exit(top_error(&format!(
            "unrecognized arguments: {}",
            extras.join(" ")
        )));
    }
    Parsed::Suggest(SuggestArgs {
        repo: repo.unwrap_or_else(|| ".".to_string()),
        min_size,
        output,
    })
}

fn parse_version(args: &[String]) -> Parsed {
    let mut extras: Vec<String> = Vec::new();
    for token in args {
        if token == "-h" || token == "--help" {
            print!("{}", VERSION_HELP);
            return Parsed::Exit(EXIT_OK);
        }
        extras.push(token.clone());
    }
    if !extras.is_empty() {
        return Parsed::Exit(top_error(&format!(
            "unrecognized arguments: {}",
            extras.join(" ")
        )));
    }
    Parsed::Version
}

fn run_scan(args: &ScanArgs) -> u8 {
    let result = match scan_repo(&args.repo, args.min_size, args.top, args.fail_over) {
        Ok(r) => r,
        Err(err) => {
            eprintln!("{}: error: {}", TOOL_NAME, err);
            return EXIT_ERROR;
        }
    };
    let rendered = match render(&result, &args.format) {
        Ok(t) => t,
        Err(msg) => {
            eprintln!("{}: error: {}", TOOL_NAME, msg);
            return EXIT_ERROR;
        }
    };
    if let Err(msg) = emit(&rendered, args.output.as_deref()) {
        eprintln!("{}: error: {}", TOOL_NAME, msg);
        return EXIT_ERROR;
    }
    if let Some(gate) = &result.gate {
        if !gate.passed {
            let where_part = if gate.largest_path.is_empty() {
                String::new()
            } else {
                format!(" ({})", gate.largest_path)
            };
            eprintln!(
                "{}: fail-over exceeded: largest blob {} > {}{}",
                TOOL_NAME,
                gate.largest_size_human(),
                gate.fail_over_human(),
                where_part
            );
            return EXIT_GATE_FAILED;
        }
    }
    EXIT_OK
}

fn run_suggest(args: &SuggestArgs) -> u8 {
    let text = match suggest_cleanup(&args.repo, args.min_size) {
        Ok(t) => t,
        Err(err) => {
            eprintln!("{}: error: {}", TOOL_NAME, err);
            return EXIT_ERROR;
        }
    };
    if let Err(msg) = emit(&text, args.output.as_deref()) {
        eprintln!("{}: error: {}", TOOL_NAME, msg);
        return EXIT_ERROR;
    }
    EXIT_OK
}

/// Run the CLI with the argument vector (without argv[0]) and return the exit code.
pub fn main(args: &[String]) -> u8 {
    if args.is_empty() {
        eprintln!("{}", TOP_USAGE);
        eprintln!(
            "{}: error: the following arguments are required: command",
            TOOL_NAME
        );
        return EXIT_ERROR;
    }
    let token = &args[0];
    if token == "-h" || token == "--help" {
        print!("{}", TOP_HELP);
        return EXIT_OK;
    }
    if token == "--version" {
        println!("{} {}", TOOL_NAME, VERSION);
        return EXIT_OK;
    }
    if token.starts_with('-') && token != "-" {
        return top_error(&format!("unrecognized arguments: {}", token));
    }
    let command = token.clone();
    let rest = &args[1..];
    let parsed = match command.as_str() {
        "scan" => parse_scan(rest),
        "suggest" => parse_suggest(rest),
        "version" => parse_version(rest),
        other => {
            return top_error(&format!(
                "argument command: invalid choice: {} (choose from scan, suggest, version)",
                py_repr_str(other)
            ))
        }
    };
    match parsed {
        Parsed::Exit(code) => code,
        Parsed::Scan(a) => run_scan(&a),
        Parsed::Suggest(a) => run_suggest(&a),
        Parsed::Version => {
            println!("{} {}", TOOL_NAME, VERSION);
            EXIT_OK
        }
    }
}

// Keep the usage helper referenced for tests.
#[allow(dead_code)]
pub fn usage_texts() -> (&'static str, &'static str, &'static str) {
    (TOP_USAGE, SCAN_USAGE, SUGGEST_USAGE)
}
