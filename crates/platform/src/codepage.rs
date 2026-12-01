//! Single-byte Cyrillic code pages: Windows-1251 (ANSI on Russian Windows,
//! old text files) and CP866 (the OEM / console code page `cmd.exe` writes to
//! pipes). Used where bytes are not UTF-8: text files (decoded and saved back
//! in their own encoding) and console output of external programs.

/// A supported code page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Codepage {
    /// Windows-1251.
    Windows1251,
    /// CP866 (DOS / OEM Cyrillic).
    Cp866,
}

/// Bytes 0x80..=0xFF of Windows-1251 (0x98 is unassigned: U+FFFD).
const CP1251_HIGH: [char; 128] = [
    '\u{0402}', '\u{0403}', '\u{201A}', '\u{0453}', '\u{201E}', '\u{2026}', '\u{2020}', '\u{2021}', '\u{20AC}',
    '\u{2030}', '\u{0409}', '\u{2039}', '\u{040A}', '\u{040C}', '\u{040B}', '\u{040F}', '\u{0452}', '\u{2018}',
    '\u{2019}', '\u{201C}', '\u{201D}', '\u{2022}', '\u{2013}', '\u{2014}', '\u{FFFD}', '\u{2122}', '\u{0459}',
    '\u{203A}', '\u{045A}', '\u{045C}', '\u{045B}', '\u{045F}', '\u{00A0}', '\u{040E}', '\u{045E}', '\u{0408}',
    '\u{00A4}', '\u{0490}', '\u{00A6}', '\u{00A7}', '\u{0401}', '\u{00A9}', '\u{0404}', '\u{00AB}', '\u{00AC}',
    '\u{00AD}', '\u{00AE}', '\u{0407}', '\u{00B0}', '\u{00B1}', '\u{0406}', '\u{0456}', '\u{0491}', '\u{00B5}',
    '\u{00B6}', '\u{00B7}', '\u{0451}', '\u{2116}', '\u{0454}', '\u{00BB}', '\u{0458}', '\u{0405}', '\u{0455}',
    '\u{0457}', '\u{0410}', '\u{0411}', '\u{0412}', '\u{0413}', '\u{0414}', '\u{0415}', '\u{0416}', '\u{0417}',
    '\u{0418}', '\u{0419}', '\u{041A}', '\u{041B}', '\u{041C}', '\u{041D}', '\u{041E}', '\u{041F}', '\u{0420}',
    '\u{0421}', '\u{0422}', '\u{0423}', '\u{0424}', '\u{0425}', '\u{0426}', '\u{0427}', '\u{0428}', '\u{0429}',
    '\u{042A}', '\u{042B}', '\u{042C}', '\u{042D}', '\u{042E}', '\u{042F}', '\u{0430}', '\u{0431}', '\u{0432}',
    '\u{0433}', '\u{0434}', '\u{0435}', '\u{0436}', '\u{0437}', '\u{0438}', '\u{0439}', '\u{043A}', '\u{043B}',
    '\u{043C}', '\u{043D}', '\u{043E}', '\u{043F}', '\u{0440}', '\u{0441}', '\u{0442}', '\u{0443}', '\u{0444}',
    '\u{0445}', '\u{0446}', '\u{0447}', '\u{0448}', '\u{0449}', '\u{044A}', '\u{044B}', '\u{044C}', '\u{044D}',
    '\u{044E}', '\u{044F}',
];

/// Bytes 0x80..=0xFF of CP866.
const CP866_HIGH: [char; 128] = [
    '\u{0410}', '\u{0411}', '\u{0412}', '\u{0413}', '\u{0414}', '\u{0415}', '\u{0416}', '\u{0417}', '\u{0418}',
    '\u{0419}', '\u{041A}', '\u{041B}', '\u{041C}', '\u{041D}', '\u{041E}', '\u{041F}', '\u{0420}', '\u{0421}',
    '\u{0422}', '\u{0423}', '\u{0424}', '\u{0425}', '\u{0426}', '\u{0427}', '\u{0428}', '\u{0429}', '\u{042A}',
    '\u{042B}', '\u{042C}', '\u{042D}', '\u{042E}', '\u{042F}', '\u{0430}', '\u{0431}', '\u{0432}', '\u{0433}',
    '\u{0434}', '\u{0435}', '\u{0436}', '\u{0437}', '\u{0438}', '\u{0439}', '\u{043A}', '\u{043B}', '\u{043C}',
    '\u{043D}', '\u{043E}', '\u{043F}', '\u{2591}', '\u{2592}', '\u{2593}', '\u{2502}', '\u{2524}', '\u{2561}',
    '\u{2562}', '\u{2556}', '\u{2555}', '\u{2563}', '\u{2551}', '\u{2557}', '\u{255D}', '\u{255C}', '\u{255B}',
    '\u{2510}', '\u{2514}', '\u{2534}', '\u{252C}', '\u{251C}', '\u{2500}', '\u{253C}', '\u{255E}', '\u{255F}',
    '\u{255A}', '\u{2554}', '\u{2569}', '\u{2566}', '\u{2560}', '\u{2550}', '\u{256C}', '\u{2567}', '\u{2568}',
    '\u{2564}', '\u{2565}', '\u{2559}', '\u{2558}', '\u{2552}', '\u{2553}', '\u{256B}', '\u{256A}', '\u{2518}',
    '\u{250C}', '\u{2588}', '\u{2584}', '\u{258C}', '\u{2590}', '\u{2580}', '\u{0440}', '\u{0441}', '\u{0442}',
    '\u{0443}', '\u{0444}', '\u{0445}', '\u{0446}', '\u{0447}', '\u{0448}', '\u{0449}', '\u{044A}', '\u{044B}',
    '\u{044C}', '\u{044D}', '\u{044E}', '\u{044F}', '\u{0401}', '\u{0451}', '\u{0404}', '\u{0454}', '\u{0407}',
    '\u{0457}', '\u{040E}', '\u{045E}', '\u{00B0}', '\u{2219}', '\u{00B7}', '\u{221A}', '\u{2116}', '\u{00A4}',
    '\u{25A0}', '\u{00A0}',
];

fn high(cp: Codepage) -> &'static [char; 128] {
    match cp {
        Codepage::Windows1251 => &CP1251_HIGH,
        Codepage::Cp866 => &CP866_HIGH,
    }
}

/// Decodes `bytes` (every byte maps to one char).
#[must_use]
pub fn decode(bytes: &[u8], cp: Codepage) -> String {
    let t = high(cp);
    bytes.iter().map(|&b| if b < 0x80 { char::from(b) } else { t[usize::from(b - 0x80)] }).collect()
}

/// Encodes `text`; `None` when a char has no byte in `cp`.
#[must_use]
pub fn encode(text: &str, cp: Codepage) -> Option<Vec<u8>> {
    let t = high(cp);
    text.chars()
        .map(|c| {
            if c.is_ascii() {
                u8::try_from(u32::from(c)).ok()
            } else if c == char::REPLACEMENT_CHARACTER {
                None
            } else {
                t.iter().position(|&x| x == c).and_then(|i| u8::try_from(i + 0x80).ok())
            }
        })
        .collect()
}

fn is_cyrillic_letter(c: char) -> bool {
    matches!(c, '\u{0400}'..='\u{045F}')
}

/// Guesses the Cyrillic code page of non-UTF-8 `bytes`: the one that turns
/// most of the non-ASCII bytes into Cyrillic letters (in the wrong code page
/// about half of them become box drawing or symbols). `None` when neither
/// decodes them into mostly letters, or when the non-ASCII bytes are mostly
/// isolated between ASCII letters (Latin-1 text such as `café`, whose bytes
/// would also map to Cyrillic letters; Cyrillic words are whole runs).
#[must_use]
pub fn guess_cyrillic(bytes: &[u8]) -> Option<Codepage> {
    let non_ascii = bytes.iter().filter(|b| !b.is_ascii()).count();
    if non_ascii == 0 {
        return None;
    }
    let in_runs = (0..bytes.len())
        .filter(|&i| {
            !bytes[i].is_ascii()
                && (i > 0 && !bytes[i - 1].is_ascii() || bytes.get(i + 1).is_some_and(|b| !b.is_ascii()))
        })
        .count();
    if in_runs * 10 < non_ascii * 7 {
        return None;
    }
    let letters = |cp: Codepage| {
        let t = high(cp);
        bytes.iter().filter(|b| !b.is_ascii()).filter(|&&b| is_cyrillic_letter(t[usize::from(b - 0x80)])).count()
    };
    let (w, d) = (letters(Codepage::Windows1251), letters(Codepage::Cp866));
    let (cp, best) = if d > w { (Codepage::Cp866, d) } else { (Codepage::Windows1251, w) };
    (best * 10 >= non_ascii * 8).then_some(cp)
}

/// Console output of an external program as text: UTF-8 when it is, else
/// (Windows consoles write the OEM code page to pipes) a Cyrillic code page
/// when the bytes look like one, else lossy UTF-8. A tail cut out of a longer
/// output (a split character at either end) still counts as UTF-8.
#[must_use]
pub fn decode_console(bytes: &[u8]) -> String {
    let lead = bytes.iter().take(3).take_while(|b| (0x80..0xC0).contains(*b)).count();
    match std::str::from_utf8(&bytes[lead..]) {
        Ok(_) => String::from_utf8_lossy(bytes).into_owned(),
        Err(e) if e.error_len().is_none() => String::from_utf8_lossy(bytes).into_owned(),
        Err(_) => match guess_cyrillic(bytes) {
            Some(cp) => decode(bytes, cp),
            None => String::from_utf8_lossy(bytes).into_owned(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrips_and_guesses() {
        let text = "Привет, мир! Ошибка: файл не найден.";
        for cp in [Codepage::Windows1251, Codepage::Cp866] {
            let bytes = encode(text, cp).unwrap();
            assert_eq!(decode(&bytes, cp), text);
            assert_eq!(guess_cyrillic(&bytes), Some(cp), "{cp:?}");
            assert_eq!(decode_console(&bytes), text);
        }
        assert_eq!(encode("€", Codepage::Cp866), None);
        assert_eq!(encode("€", Codepage::Windows1251), Some(vec![0x88]));
        assert_eq!(guess_cyrillic(b"caf\xE9 cr\xE8me br\xFBl\xE9e"), None, "Latin-1, not Cyrillic");
        assert_eq!(decode_console("ok ✓".as_bytes()), "ok ✓");
        // A UTF-8 tail cut mid-character is still UTF-8, not a code page.
        let utf8 = "ошибка доступа".as_bytes();
        assert_eq!(decode_console(&utf8[1..utf8.len() - 1]), "\u{FFFD}шибка доступ\u{FFFD}");
    }
}
