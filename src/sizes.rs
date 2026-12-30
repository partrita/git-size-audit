//! Byte-size parsing and formatting helpers (binary units, 1 KiB = 1024 B),
//! plus small Python-compatibility helpers shared across the crate.

/// Python `str.isspace()`-compatible whitespace predicate.
pub fn py_is_space(ch: char) -> bool {
    ch.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&ch)
}

/// Python `str.strip()` (no arguments): strips Unicode whitespace from both ends.
pub fn py_strip(text: &str) -> &str {
    text.trim_matches(py_is_space)
}

/// Python `repr(str)`: single-quoted unless the text contains `'` and no `"`.
pub fn py_repr_str(text: &str) -> String {
    let quote = if text.contains('\'') && !text.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::with_capacity(text.len() + 2);
    out.push(quote);
    for ch in text.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c if (c as u32) < 0x20 || (c as u32) == 0x7f => {
                out.push_str(&format!("\\x{:02x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push(quote);
    out
}

/// Python `round(x)` with no digits: banker's rounding (round half to even).
pub fn py_round_int(value: f64) -> i64 {
    value.round_ties_even() as i64
}

/// Round to `digits` decimal places (Python `round(x, digits)` equivalent).
pub fn round_digits(value: f64, digits: usize) -> f64 {
    let text = format!("{:.*}", digits, value);
    text.parse::<f64>().unwrap_or(value)
}

const KIB: i64 = 1024;
const MIB: i64 = 1024 * 1024;
const GIB: i64 = 1024 * 1024 * 1024;
const TIB: i64 = 1024 * 1024 * 1024 * 1024;

const DISPLAY_UNITS: [&str; 6] = ["KiB", "MiB", "GiB", "TiB", "PiB", "EiB"];

fn unit_multiplier(unit_lower: &str) -> Option<i64> {
    match unit_lower {
        "" | "b" => Some(1),
        "k" | "kb" | "kib" => Some(KIB),
        "m" | "mb" | "mib" => Some(MIB),
        "g" | "gb" | "gib" => Some(GIB),
        "t" | "tb" | "tib" => Some(TIB),
        _ => None,
    }
}

/// Strip Python-style outer whitespace and split into (number, unit) if the text
/// matches `^\s*(\d+(?:\.\d+)?)\s*([a-zA-Z]*)\s*$`.
fn split_size(text: &str) -> Option<(&str, &str)> {
    let s = py_strip(text);
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i == 0 {
        return None;
    }
    // Optional fractional part: '.' followed by at least one digit.
    if i < bytes.len() && bytes[i] == b'.' {
        let frac_start = i + 1;
        let mut j = frac_start;
        while j < bytes.len() && bytes[j].is_ascii_digit() {
            j += 1;
        }
        if j == frac_start {
            return None;
        }
        i = j;
    }
    let number = &s[..i];
    let rest = &s[i..];
    // Optional whitespace between number and unit.
    let rest_trimmed = rest.trim_start_matches(py_is_space);
    let unit: String = rest_trimmed
        .chars()
        .take_while(|c| c.is_ascii_alphabetic())
        .collect();
    let after = &rest_trimmed[unit.len()..];
    if !py_strip(after).is_empty() {
        return None;
    }
    // `number` and `unit` are slices of `s`; `unit` may be an owned String, so
    // return the number and a string slice over the remaining text.
    let unit_len = unit.len();
    Some((number, &rest_trimmed[..unit_len]))
}

/// Parse ``1024``, ``512K``, ``1.5M``, ``2 GiB`` … into a byte count.
///
/// Units are binary (1 KiB = 1024 bytes), matching ``git filter-repo --strip-blobs-bigger-than``.
/// Returns an error message (ValueError equivalent) for anything that is not a non-negative
/// number with a known unit.
pub fn parse_size(text: &str) -> Result<i64, String> {
    let Some((number, unit)) = split_size(text) else {
        return Err(format!(
            "invalid size: {} (examples: 1024, 512K, 1.5M, 2GiB)",
            py_repr_str(text)
        ));
    };
    let unit_lower = unit.to_lowercase();
    let Some(multiplier) = unit_multiplier(&unit_lower) else {
        return Err(format!(
            "unknown size unit {} (use B, K/KiB, M/MiB, G/GiB, T/TiB)",
            py_repr_str(unit)
        ));
    };
    let number_value: f64 = number.parse().map_err(|_| {
        format!(
            "invalid size: {} (examples: 1024, 512K, 1.5M, 2GiB)",
            py_repr_str(text)
        )
    })?;
    let scaled = number_value * (multiplier as f64);
    Ok(py_round_int(scaled))
}

/// Format a byte count for humans: ``0 B``, ``512 B``, ``12.4 MiB``.
///
/// Panics on negative input; use [`try_format_size`] to get a `ValueError`-style error instead.
pub fn format_size(num_bytes: i64) -> String {
    debug_assert!(num_bytes >= 0);
    if num_bytes < 1024 {
        return format!("{} B", num_bytes);
    }
    let mut value = num_bytes as f64;
    let last = DISPLAY_UNITS.len() - 1;
    for (index, unit) in DISPLAY_UNITS.iter().enumerate() {
        value /= 1024.0;
        if index == last || round_digits(value, 1) < 1024.0 {
            return format!("{:.1} {}", value, unit);
        }
    }
    unreachable!()
}

/// `format_size` with Python's `ValueError("size must not be negative")` for negatives.
pub fn try_format_size(num_bytes: i64) -> Result<String, String> {
    if num_bytes < 0 {
        return Err("size must not be negative".to_string());
    }
    Ok(format_size(num_bytes))
}

/// Render a byte count the way git-filter-repo accepts it (``1M``, ``512K``, ``10G``, or raw bytes).
pub fn git_size_arg(num_bytes: i64) -> String {
    debug_assert!(num_bytes >= 0);
    if num_bytes == 0 {
        return "0".to_string();
    }
    for (suffix, multiplier) in [("T", TIB), ("G", GIB), ("M", MIB), ("K", KIB)] {
        if num_bytes % multiplier == 0 {
            return format!("{}{}", num_bytes / multiplier, suffix);
        }
    }
    num_bytes.to_string()
}

/// `git_size_arg` with Python's `ValueError("size must not be negative")` for negatives.
pub fn try_git_size_arg(num_bytes: i64) -> Result<String, String> {
    if num_bytes < 0 {
        return Err("size must not be negative".to_string());
    }
    Ok(git_size_arg(num_bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_size_accepts_units() {
        let cases: &[(&str, i64)] = &[
            ("0", 0),
            ("1024", 1024),
            ("512K", 512 * 1024),
            ("512k", 512 * 1024),
            ("512KB", 512 * 1024),
            ("512 KiB", 512 * 1024),
            ("1M", 1024 * 1024),
            ("1.5M", 1_572_864),
            ("2MiB", 2 * 1024 * 1024),
            ("2 MB", 2 * 1024 * 1024),
            ("1G", 1024 * 1024 * 1024),
            ("1.5GiB", (1.5 * (1024.0 * 1024.0 * 1024.0)) as i64),
            ("2T", 2 * 1024 * 1024 * 1024 * 1024),
            ("  10 M  ", 10 * 1024 * 1024),
            ("1b", 1),
            ("0.5K", 512),
        ];
        for (text, expected) in cases {
            assert_eq!(parse_size(text).unwrap(), *expected, "input {:?}", text);
        }
    }

    #[test]
    fn parse_size_rejects_invalid() {
        for text in [
            "",
            "abc",
            "10XB",
            "-5M",
            "1.2.3M",
            "M",
            "10 M extra",
            "1,000",
        ] {
            assert!(parse_size(text).is_err(), "input {:?} should fail", text);
        }
        assert_eq!(
            parse_size("10XB").unwrap_err(),
            "unknown size unit 'XB' (use B, K/KiB, M/MiB, G/GiB, T/TiB)"
        );
        assert_eq!(
            parse_size("bogus").unwrap_err(),
            "invalid size: 'bogus' (examples: 1024, 512K, 1.5M, 2GiB)"
        );
    }

    #[test]
    fn format_size_cases() {
        let cases: &[(i64, &str)] = &[
            (0, "0 B"),
            (1, "1 B"),
            (512, "512 B"),
            (1023, "1023 B"),
            (1024, "1.0 KiB"),
            (1536, "1.5 KiB"),
            (1024 * 1024, "1.0 MiB"),
            (6_291_456, "6.0 MiB"),
            (13_828_987, "13.2 MiB"),
            (1024i64.pow(3), "1.0 GiB"),
            (1024i64.pow(4), "1.0 TiB"),
            (1024i64.pow(5), "1.0 PiB"),
            (1024 * 1024 - 1, "1.0 MiB"),
        ];
        for (num, expected) in cases {
            assert_eq!(format_size(*num), *expected, "input {}", num);
        }
        assert_eq!(
            try_format_size(-1).unwrap_err(),
            "size must not be negative"
        );
    }

    #[test]
    fn git_size_arg_cases() {
        let cases: &[(i64, &str)] = &[
            (0, "0"),
            (1024, "1K"),
            (1024 * 1024, "1M"),
            (5 * 1024 * 1024, "5M"),
            (1024i64.pow(3), "1G"),
            (2 * 1024i64.pow(4), "2T"),
            (1_500_000, "1500000"),
        ];
        for (num, expected) in cases {
            assert_eq!(git_size_arg(*num), *expected, "input {}", num);
        }
        assert_eq!(
            try_git_size_arg(-1).unwrap_err(),
            "size must not be negative"
        );
    }

    #[test]
    fn python_rounding_and_strip() {
        assert_eq!(py_round_int(2.5), 2);
        assert_eq!(py_round_int(3.5), 4);
        assert_eq!(py_round_int(-2.5), -2);
        assert_eq!(py_round_int(1.5), 2);
        assert_eq!(py_strip("\u{a0} hi \t\n"), "hi");
        assert_eq!(py_repr_str("abc"), "'abc'");
        assert_eq!(py_repr_str("it's"), "\"it's\"");
    }
}
