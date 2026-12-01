//! Token estimation without a model tokenizer.
//!
//! Prose averages ≈ 4 characters per token for BPE tokenizers; source code
//! (punctuation, short identifiers, indentation) is denser, ≈ 3.2 chars per
//! token, hence the 1.25 code factor. Text outside ASCII is far denser:
//! Cyrillic, Greek and other 2-byte UTF-8 scripts average ≈ 2–2.5 chars per
//! token, CJK and emoji about one token per character. Every character is
//! therefore weighed in "units" (4 units ≈ 1 token): 1 for ASCII, 2 for a
//! 2-byte character, 4 for wider ones. Estimates are deliberately a little
//! pessimistic so packed bundles stay under the real limit.

/// Characters per token for ASCII prose (units per token).
pub const CHARS_PER_TOKEN: f64 = 4.0;
/// Multiplier applied to code.
pub const CODE_FACTOR: f64 = 1.25;

/// Weight of one character in units (see the module docs).
fn char_units(c: char) -> usize {
    match c.len_utf8() {
        1 => 1,
        2 => 2,
        _ => 4,
    }
}

/// Units of a text (ASCII characters count 1).
fn units(text: &str) -> usize {
    if text.is_ascii() {
        return text.len();
    }
    text.chars().map(char_units).sum()
}

#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn estimate(units: usize, factor: f64) -> u32 {
    if units == 0 {
        return 0;
    }
    let v = (units as f64 / CHARS_PER_TOKEN * factor).ceil();
    if v >= f64::from(u32::MAX) {
        u32::MAX
    } else {
        v as u32
    }
}

/// Estimated tokens of prose / markdown.
#[must_use]
pub fn estimate_tokens(text: &str) -> u32 {
    estimate(units(text), 1.0)
}

/// Estimated tokens of source code.
#[must_use]
pub fn estimate_code_tokens(text: &str) -> u32 {
    estimate(units(text), CODE_FACTOR)
}

/// Truncates `text` (on a char boundary, preferring a line end) so that its
/// prose estimate fits `max_tokens`; appends `…` when cut.
#[must_use]
pub fn truncate_to_tokens(text: &str, max_tokens: u32) -> String {
    if estimate_tokens(text) <= max_tokens {
        return text.to_owned();
    }
    // Room for the `…` (one wide character).
    let budget = (max_tokens as usize).saturating_mul(4).saturating_sub(4);
    let mut used = 0usize;
    let mut end = 0usize;
    for (i, c) in text.char_indices() {
        let u = char_units(c);
        if used + u > budget {
            break;
        }
        used += u;
        end = i + c.len_utf8();
    }
    let cut = &text[..end];
    let cut = match cut.rfind('\n') {
        Some(pos) if pos > cut.len() / 2 => &cut[..pos],
        _ => cut,
    };
    format!("{}…", cut.trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn estimates() {
        assert_eq!(estimate_tokens(""), 0);
        assert_eq!(estimate_tokens("abcd"), 1);
        assert_eq!(estimate_tokens("abcde"), 2);
        assert_eq!(estimate_code_tokens(&"x".repeat(400)), 125);
        assert!(estimate_code_tokens("fn main() {}") >= estimate_tokens("fn main() {}"));
    }

    #[test]
    fn non_latin_text_is_not_underestimated() {
        // Cyrillic: ≈ 2 chars per token (12 units → 3 tokens for 6 letters).
        assert_eq!(estimate_tokens("привет"), 3);
        let ru = "Добавь проверку прав доступа в обработчик. ".repeat(50);
        let en = "Add an access check to the request handler. ".repeat(50);
        assert!(
            estimate_tokens(&ru) > estimate_tokens(&en) * 3 / 2,
            "{} vs {}",
            estimate_tokens(&ru),
            estimate_tokens(&en)
        );
        // CJK / emoji: about one token per character.
        assert_eq!(estimate_tokens("漢字仮名"), 4);
    }

    #[test]
    fn truncation_fits() {
        let text = "line one\n".repeat(100);
        let t = truncate_to_tokens(&text, 20);
        assert!(estimate_tokens(&t) <= 20, "{}", estimate_tokens(&t));
        assert!(t.ends_with('…'));
        assert_eq!(truncate_to_tokens("short", 20), "short");
        let ru = "строка текста\n".repeat(100);
        let t = truncate_to_tokens(&ru, 20);
        assert!(estimate_tokens(&t) <= 20, "{}", estimate_tokens(&t));
    }
}
