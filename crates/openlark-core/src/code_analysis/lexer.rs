//! Comment / string masking shared by every language extractor.
//!
//! Masked buffers keep the exact byte length and line structure of the source, so an offset
//! found in one buffer is valid in the others and in the original file.

/// A source file with its non-code regions blanked out.
#[derive(Debug, Clone)]
pub struct Masked {
    /// Comments and string contents blanked: only real code tokens remain.
    pub code: String,
    /// Comments blanked, string literals kept.
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Family {
    Rust,
    /// JavaScript, TypeScript, JSX/TSX, ArkTS.
    Script,
    Go,
    /// Java, Kotlin, Swift, C, C++.
    CLike,
    Python,
    Sql,
    /// `#` comments only (shell, YAML, TOML, Dockerfile).
    Hash,
    /// Prose and data: nothing is masked.
    Plain,
}

fn family(lang: &str) -> Family {
    match lang {
        "Rust" => Family::Rust,
        "TypeScript" | "TSX" | "JavaScript" | "JSX" | "ArkTS" => Family::Script,
        "Go" => Family::Go,
        "Java" | "Kotlin" | "Swift" | "C" | "C++" => Family::CLike,
        "Python" => Family::Python,
        "SQL" => Family::Sql,
        "Shell" | "YAML" | "TOML" | "Dockerfile" | "Makefile" => Family::Hash,
        _ => Family::Plain,
    }
}

struct Masker<'a> {
    src: &'a [u8],
    code: Vec<u8>,
    text: Vec<u8>,
}

impl Masker<'_> {
    fn blank(buf: &mut [u8], from: usize, to: usize) {
        for b in &mut buf[from..to] {
            if *b != b'\n' {
                *b = b' ';
            }
        }
    }

    fn comment(&mut self, from: usize, to: usize) {
        Self::blank(&mut self.code, from, to);
        Self::blank(&mut self.text, from, to);
    }

    fn string(&mut self, from: usize, to: usize) {
        Self::blank(&mut self.code, from, to);
    }

    fn at(&self, i: usize) -> u8 {
        self.src.get(i).copied().unwrap_or(0)
    }

    fn starts(&self, i: usize, pat: &[u8]) -> bool {
        self.src[i.min(self.src.len())..].starts_with(pat)
    }

    fn line_end(&self, mut i: usize) -> usize {
        while i < self.src.len() && self.src[i] != b'\n' {
            i += 1;
        }
        i
    }

    fn block_comment_end(&self, start: usize, nested: bool) -> usize {
        let mut depth = 1;
        let mut i = start + 2;
        while i < self.src.len() {
            if self.starts(i, b"*/") {
                depth -= 1;
                i += 2;
                if depth == 0 {
                    return i;
                }
            } else if nested && self.starts(i, b"/*") {
                depth += 1;
                i += 2;
            } else {
                i += 1;
            }
        }
        self.src.len()
    }

    /// End offset (exclusive, past the closing quote) of an escaped string starting at `start`.
    fn quoted_end(&self, start: usize, quote: u8, multiline: bool) -> usize {
        let mut i = start + 1;
        while i < self.src.len() {
            match self.src[i] {
                b'\\' => i += 2,
                b'\n' if !multiline => return i,
                b if b == quote => return i + 1,
                _ => i += 1,
            }
        }
        self.src.len()
    }

    fn until(&self, start: usize, pat: &[u8]) -> usize {
        let mut i = start;
        while i < self.src.len() {
            if self.starts(i, pat) {
                return i + pat.len();
            }
            i += 1;
        }
        self.src.len()
    }

    /// Masks a string's contents and leaves its delimiters visible in `code`.
    fn mask_string(&mut self, start: usize, end: usize, open: usize, close: usize) {
        let from = (start + open).min(end);
        let to = end.saturating_sub(close).max(from);
        self.string(from, to);
    }
}

fn is_ident(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b >= 0x80
}

/// Blanks comments and string contents of `src` for `lang`.
pub fn mask(lang: &str, src: &str) -> Masked {
    let fam = family(lang);
    let mut m = Masker {
        src: src.as_bytes(),
        code: src.as_bytes().to_vec(),
        text: src.as_bytes().to_vec(),
    };
    match fam {
        Family::Plain => {}
        Family::Hash => mask_hash(&mut m),
        Family::Python => mask_python(&mut m),
        Family::Sql => mask_sql(&mut m),
        Family::Script => {
            mask_script(&mut m, 0, false);
        }
        Family::Rust | Family::Go | Family::CLike => mask_c_like(&mut m, fam),
    }
    // Only whole characters are ever overwritten, with ASCII spaces.
    Masked {
        code: String::from_utf8(m.code).unwrap_or_default(),
        text: String::from_utf8(m.text).unwrap_or_default(),
    }
}

fn mask_hash(m: &mut Masker) {
    let mut i = 0;
    while i < m.src.len() {
        if m.src[i] == b'#' && (i == 0 || m.src[i - 1].is_ascii_whitespace()) {
            let end = m.line_end(i);
            m.comment(i, end);
            i = end;
        } else {
            i += 1;
        }
    }
}

fn mask_python(m: &mut Masker) {
    let mut i = 0;
    while i < m.src.len() {
        let b = m.src[i];
        if b == b'#' {
            let end = m.line_end(i);
            m.comment(i, end);
            i = end;
        } else if b == b'"' || b == b'\'' {
            let triple = [b, b, b];
            if m.starts(i, &triple) {
                let end = m.until(i + 3, &triple);
                m.mask_string(i, end, 3, 3);
                i = end;
            } else {
                let end = m.quoted_end(i, b, false);
                m.mask_string(i, end, 1, 1);
                i = end;
            }
        } else {
            i += 1;
        }
    }
}

fn mask_sql(m: &mut Masker) {
    let mut i = 0;
    while i < m.src.len() {
        if m.starts(i, b"--") {
            let end = m.line_end(i);
            m.comment(i, end);
            i = end;
        } else if m.starts(i, b"/*") {
            let end = m.block_comment_end(i, false);
            m.comment(i, end);
            i = end;
        } else if m.src[i] == b'\'' {
            let end = m.quoted_end(i, b'\'', true);
            m.mask_string(i, end, 1, 1);
            i = end;
        } else {
            i += 1;
        }
    }
}

fn mask_c_like(m: &mut Masker, fam: Family) {
    let mut i = 0;
    while i < m.src.len() {
        let b = m.src[i];
        if m.starts(i, b"//") {
            let end = m.line_end(i);
            m.comment(i, end);
            i = end;
            continue;
        }
        if m.starts(i, b"/*") {
            let end = m.block_comment_end(i, fam != Family::Go);
            m.comment(i, end);
            i = end;
            continue;
        }
        if fam == Family::Rust && (b == b'r' || b == b'b' || b == b'c') {
            let prev_ident = i > 0 && is_ident(m.src[i - 1]);
            if !prev_ident {
                if let Some(end) = rust_raw_string(m, i) {
                    i = end;
                    continue;
                }
            }
        }
        match b {
            b'"' if fam == Family::CLike && m.starts(i, b"\"\"\"") => {
                let end = m.until(i + 3, b"\"\"\"");
                m.mask_string(i, end, 3, 3);
                i = end;
            }
            b'"' => {
                let end = m.quoted_end(i, b'"', fam == Family::Rust);
                m.mask_string(i, end, 1, 1);
                i = end;
            }
            b'`' if fam == Family::Go => {
                let end = m.until(i + 1, b"`");
                m.mask_string(i, end, 1, 1);
                i = end;
            }
            b'\'' if fam == Family::Rust => i = rust_char_or_lifetime(m, i),
            b'\'' => {
                let end = m.quoted_end(i, b'\'', false);
                m.mask_string(i, end, 1, 1);
                i = end;
            }
            _ => i += 1,
        }
    }
}

/// `r"…"`, `r#"…"#`, `br#"…"#`. Returns the end offset when one starts at `i`.
fn rust_raw_string(m: &mut Masker, i: usize) -> Option<usize> {
    let mut j = i;
    if matches!(m.at(j), b'b' | b'c') {
        j += 1;
    }
    if m.at(j) != b'r' {
        return None;
    }
    j += 1;
    let mut hashes = 0;
    while m.at(j) == b'#' {
        hashes += 1;
        j += 1;
    }
    if m.at(j) != b'"' {
        return None;
    }
    let mut close = vec![b'"'];
    close.extend(std::iter::repeat_n(b'#', hashes));
    let end = m.until(j + 1, &close);
    m.mask_string(j, end, 1, close.len());
    Some(end)
}

fn rust_char_or_lifetime(m: &mut Masker, i: usize) -> usize {
    if m.at(i + 1) == b'\\' {
        let end = m.quoted_end(i, b'\'', false);
        m.mask_string(i, end, 1, 1);
        return end;
    }
    // A char literal closes right after one character; anything else is a lifetime.
    let width = match m.at(i + 1) {
        b if b < 0x80 => 1,
        b if b >= 0xF0 => 4,
        b if b >= 0xE0 => 3,
        _ => 2,
    };
    if m.at(i + 1 + width) == b'\'' {
        let end = i + width + 2;
        m.mask_string(i, end, 1, 1);
        end
    } else {
        i + 1
    }
}

/// Masks script source from `i`. Inside a `${…}` hole it stops after the matching `}`.
fn mask_script(m: &mut Masker, mut i: usize, hole: bool) -> usize {
    let mut depth = 0usize;
    let mut prev = b';';
    let mut prev_word_start = 0usize;
    while i < m.src.len() {
        let b = m.src[i];
        if m.starts(i, b"//") {
            let end = m.line_end(i);
            m.comment(i, end);
            i = end;
            continue;
        }
        if m.starts(i, b"/*") {
            let end = m.block_comment_end(i, false);
            m.comment(i, end);
            i = end;
            continue;
        }
        match b {
            b'"' | b'\'' => {
                let end = m.quoted_end(i, b, false);
                m.mask_string(i, end, 1, 1);
                i = end;
                prev = b'"';
                continue;
            }
            b'`' => {
                i = mask_template(m, i);
                prev = b'"';
                continue;
            }
            b'/' if regex_can_start(m, prev, prev_word_start, i) => {
                let end = regex_end(m, i);
                m.mask_string(i, end, 1, 1);
                i = end;
                prev = b'"';
                continue;
            }
            b'{' => depth += 1,
            b'}' => {
                if hole && depth == 0 {
                    return i + 1;
                }
                depth = depth.saturating_sub(1);
            }
            _ => {}
        }
        if !b.is_ascii_whitespace() {
            if is_ident(b) && (i == 0 || !is_ident(m.src[i - 1])) {
                prev_word_start = i;
            }
            prev = b;
        }
        i += 1;
    }
    i
}

fn mask_template(m: &mut Masker, start: usize) -> usize {
    let mut i = start + 1;
    let mut chunk = i;
    while i < m.src.len() {
        if m.src[i] == b'\\' {
            i = (i + 2).min(m.src.len());
        } else if m.src[i] == b'`' {
            m.string(chunk, i);
            return i + 1;
        } else if m.starts(i, b"${") {
            m.string(chunk, i);
            i = mask_script(m, i + 2, true);
            chunk = i;
        } else {
            i += 1;
        }
    }
    let end = m.src.len();
    m.string(chunk.min(end), end);
    end
}

fn regex_can_start(m: &Masker, prev: u8, word: usize, i: usize) -> bool {
    if matches!(
        prev,
        b'(' | b',' | b'=' | b':' | b'[' | b'!' | b'&' | b'|' | b'?' | b'{' | b';'
    ) {
        // `</tag>` and `/>` in JSX never follow these characters on the same token.
        return true;
    }
    if is_ident(prev) {
        let w = std::str::from_utf8(&m.src[word..i]).unwrap_or("").trim();
        return matches!(w, "return" | "typeof" | "case" | "in" | "of");
    }
    false
}

fn regex_end(m: &Masker, start: usize) -> usize {
    let mut i = start + 1;
    let mut class = false;
    while i < m.src.len() {
        match m.src[i] {
            b'\\' => i += 1,
            b'[' => class = true,
            b']' => class = false,
            b'/' if !class => return i + 1,
            b'\n' => return i,
            _ => {}
        }
        i += 1;
    }
    m.src.len()
}

/// 1-based line number of a byte offset.
pub fn line_of(src: &str, offset: usize) -> usize {
    src.as_bytes()[..offset.min(src.len())]
        .iter()
        .filter(|b| **b == b'\n')
        .count()
        + 1
}

/// Offset just past the bracket matching the opener at `open` (`code` must be masked).
pub fn matching_close(code: &str, open: usize) -> usize {
    let bytes = code.as_bytes();
    let mut depth = 0usize;
    for (i, b) in bytes.iter().enumerate().skip(open) {
        match b {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return i + 1;
                }
            }
            _ => {}
        }
    }
    bytes.len()
}

/// Whether the byte at `offset` belongs to code rather than a string or comment.
pub fn is_code(masked: &Masked, offset: usize) -> bool {
    let (c, t) = (masked.code.as_bytes(), masked.text.as_bytes());
    offset < c.len() && c[offset] == t[offset] && !c[offset].is_ascii_whitespace()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rust_comments_strings_and_lifetimes() {
        let src = "// pub fn a() {}\nlet s = \"pub fn b() { }\"; /* x /* y */ z */ fn c<'a>(q: &'a str) { '{'; r#\"}\"#; }\n";
        let m = mask("Rust", src);
        assert_eq!(m.code.len(), src.len());
        assert!(!m.code.contains("fn a") && !m.code.contains("fn b"));
        assert!(m.text.contains("fn b") && !m.text.contains(" z "));
        assert!(m.code.contains("fn c<'a>(q: &'a str)"));
        let open = m.code.find('{').unwrap();
        assert_eq!(matching_close(&m.code, open), src.trim_end().len());
    }

    #[test]
    fn script_templates_and_regexes() {
        let src = "const u = `a${fn({ k: '}' })}b // no`; const r = /[/\"]+/g; export const z = 1;";
        let m = mask("TypeScript", src);
        assert!(m.code.contains("fn({ k:"));
        assert!(!m.code.contains("// no"));
        assert!(m.code.contains("export const z = 1;"));
    }

    #[test]
    fn multibyte_text_keeps_offsets() {
        let src = "// 注释：你好\npub fn x() { let c = '中'; }\n";
        let m = mask("Rust", src);
        assert_eq!(m.code.len(), src.len());
        assert_eq!(m.code.find("pub fn"), src.find("pub fn"));
    }
}
