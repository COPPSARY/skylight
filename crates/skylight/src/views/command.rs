//! Breaks a command into the rows that are drawn. A path or an option stays in
//! one piece, and each command begins at the left edge. Nothing is added to the
//! text: what is not in the command is drawn as a shape beside it.

use super::ai::BODY;
use crate::render::text::Text;
use std::borrow::Cow;
use unicode_segmentation::UnicodeSegmentation;
use windows::core::Result;

/// Room on the left of a row that goes on with a command.
pub const INDENT: f32 = 16.0;
/// Room on the right of a row that ends within a word.
pub const TORN: f32 = 18.0;
/// So wide that no row is ever broken again when it is drawn.
pub const WIDE: f32 = 4000.0;

const MOST: usize = 512;

/// Where a row may or must end. The later ones are the better places.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Break {
    /// A space within quotes.
    Quoted,
    Space,
    Pipe,
    /// The text has a new line here, but the command goes on.
    Line,
    /// The next command begins.
    Next,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// What the island itself says about the command.
    Notice,
    /// A command begins.
    Start,
    /// A new line of the text within a command.
    Line,
    /// Goes on with the row above, which was full.
    More,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub text: String,
    pub kind: Kind,
    /// Ends within a word, which goes on in the next row.
    pub torn: bool,
    pub top: f32,
    pub high: f32,
}

impl Row {
    /// How far from the left edge it begins.
    pub fn from(&self) -> f32 {
        indent(self.kind)
    }
}

fn indent(kind: Kind) -> f32 {
    if matches!(kind, Kind::Notice | Kind::Start) { 0.0 } else { INDENT }
}

/// The character that takes the meaning from the next one, or `None` when the
/// text is no command, such as the path of a file.
pub fn escape(shell: bool, tool: &str) -> Option<char> {
    let power = tool.to_ascii_lowercase().contains("powershell") || cfg!(windows) && tool != "Bash";
    shell.then_some(if power { '`' } else { '\\' })
}

/// The rows of `notice` and `text` at this width, each with its place, and the
/// height of them all.
pub fn lay(on: &Text, notice: &str, text: &str, escape: Option<char>, width: f32) -> Result<(Vec<Row>, f32)> {
    let wide = |part: &str| on.width(part, BODY);
    let mut rows = rows(notice, None, width, wide)?;
    for row in &mut rows {
        row.kind = Kind::Notice;
    }
    rows.extend(self::rows(text, escape, width, wide)?);
    let usual = on.height("x", BODY, WIDE)?;
    let mut top = 0.0;
    for row in &mut rows {
        // Other scripts can be taller.
        row.high = if row.text.is_ascii() { usual } else { on.height(&row.text, BODY, WIDE)? };
        row.top = top;
        top += row.high;
    }
    Ok((rows, top))
}

/// `part` as it is drawn: without what cannot be seen at its end, and with
/// tabs as spaces, as not every system has a picture for them.
fn shown(part: &str) -> Cow<'_, str> {
    let part = part.trim_end_matches([' ', '\t', '\n']);
    if part.contains('\t') { part.replace('\t', "    ").into() } else { part.into() }
}

fn rows(text: &str, escape: Option<char>, width: f32, wide: impl Fn(&str) -> Result<f32>) -> Result<Vec<Row>> {
    let (mut rows, mut from, mut kind) = (vec![], 0, Kind::Start);
    let breaks = breaks(text, escape);
    for part in breaks.split_inclusive(|b| b.1 >= Break::Line) {
        let (soft, end) = match part.split_last() {
            Some((last, soft)) if last.1 >= Break::Line => (soft, *last),
            _ => (part, (text.len(), Break::Next)),
        };
        fold(text, (from, end.0), soft, kind, width, &wide, &mut rows)?;
        from = end.0;
        kind = if end.1 == Break::Line { Kind::Line } else { Kind::Start };
    }
    if from < text.len() {
        fold(text, (from, text.len()), &[], kind, width, &wide, &mut rows)?;
    }
    Ok(rows)
}

/// Puts one stretch without a forced break into as many rows as it needs.
fn fold(
    text: &str, (mut from, to): (usize, usize), mut soft: &[(usize, Break)], mut kind: Kind, width: f32,
    wide: &impl Fn(&str) -> Result<f32>, rows: &mut Vec<Row>,
) -> Result<()> {
    loop {
        let room = width - indent(kind);
        let fits = |end: usize, room: f32| {
            let part = shown(&text[from..end]);
            Ok(part.len() <= MOST * 4 && wide(&part)? <= room)
        };
        let ends = |i: usize| soft.get(i).map_or(to, |b| b.0);
        let (end, torn) = match last(soft.len() + 1, |i| fits(ends(i), room))? {
            Some(i) if i == soft.len() => (to, false),
            Some(i) => {
                let best = soft[..=i].iter().map(|b| b.1).max();
                let i = soft[..=i].iter().rposition(|b| Some(b.1) == best).unwrap_or(i);
                let end = soft[i].0;
                soft = &soft[i + 1..];
                (end, false)
            }
            None => {
                // One word longer than a row breaks between letters. No row has
                // room for more of them than this.
                let word = ends(0);
                let letters: Vec<usize> = text[from..word].grapheme_indices(true).take(MOST).map(|(i, g)| from + i + g.len()).collect();
                let end = letters[last(letters.len(), |i| fits(letters[i], room - TORN))?.unwrap_or(0)];
                if end == word {
                    soft = soft.get(1..).unwrap_or(&[]);
                }
                (end, end != word)
            }
        };
        rows.push(Row { text: shown(&text[from..end]).into(), kind, torn, top: 0.0, high: 0.0 });
        if end >= to {
            return Ok(());
        }
        (from, kind) = (end, Kind::More);
    }
}

/// The last of `n` that fits, when all before one that fits do so too. Looks
/// near the first ones first, as only a few of a long text fit.
fn last(n: usize, fits: impl Fn(usize) -> Result<bool>) -> Result<Option<usize>> {
    let (mut good, mut bad, mut step) = (0, n + 1, 4);
    while good + 1 < bad {
        let mid = if bad > n { (good + step).min(n) } else { (good + bad) / 2 };
        if fits(mid - 1)? { good = mid } else { bad = mid }
        step *= 2;
    }
    Ok(good.checked_sub(1))
}

const BLANK: [u8; 2] = *b" \t";
/// Longer ones first.
const SPLIT: [&str; 9] = [";;&", "&&", "||", ";;", ";&", "|&", ";", "&", "|"];

/// Places where `text` can be broken, in order. Reads only as much of the
/// language of a shell as that takes. Where it is not sure, it rather shows one
/// command too many than hides one.
fn breaks(text: &str, escape: Option<char>) -> Vec<(usize, Break)> {
    let b = text.as_bytes();
    let mut all = vec![];
    let Some(escape) = escape else {
        inner(b, 0, b.len(), (Break::Space, Break::Next), &mut all);
        all.retain(|l| l.0 < b.len());
        return all;
    };
    let power = escape == '`';
    let escape = escape as u8;
    let mut i = 0;
    // Text that a command gets from the lines below it.
    let mut below: Option<(usize, usize)> = None;
    // Braces open in a table of names and values, which has `;` too.
    let mut table = 0;
    while i < b.len() {
        let before = i.checked_sub(1).map(|i| b[i]);
        let begins = before.is_none_or(|c| b" \t\n;&|(".contains(&c));
        match b[i] {
            b'\n' => {
                i += 1;
                all.push((i, Break::Next));
                if let Some((_, end)) = below.take().filter(|t| t.0 == i) {
                    all.pop();
                    all.push((i, Break::Line));
                    inner(b, i, end, (Break::Quoted, Break::Line), &mut all);
                    all.pop_if(|l| l.0 == end);
                    all.push((end, Break::Next));
                    i = end;
                }
            }
            c if BLANK.contains(&c) => {
                i = after_blanks(b, i);
                if b.get(i) != Some(&b'\n') {
                    all.push((i, Break::Space));
                }
            }
            c if c == escape => {
                i += match b.get(i + 1) {
                    // It is part of a path rather than meant for what follows.
                    Some(b';' | b'&' | b'|') if !begins && !power => 1,
                    Some(b'\n') => {
                        all.push((i + 2, Break::Line));
                        2
                    }
                    _ => 2,
                };
            }
            b'\'' | b'"' => match closing(text, i, escape) {
                Some(end) => {
                    inner(b, i, end, (Break::Quoted, Break::Line), &mut all);
                    i = end;
                }
                None => i += 1,
            },
            b'#' if begins => {
                let end = b[i..].iter().position(|c| *c == b'\n').map_or(b.len(), |n| i + n);
                inner(b, i, end, (Break::Space, Break::Next), &mut all);
                i = end;
            }
            b'<' if !power && b[i..].starts_with(b"<<<") => i += 3,
            b'<' if !power && b[i..].starts_with(b"<<") => match document(text, i, below.map(|t| t.1)) {
                Some((word, start, end)) => {
                    below = Some((below.map_or(start, |t| t.0), end));
                    i = word;
                }
                None => i += 2,
            },
            b'@' if power && b.get(i + 1) == Some(&b'{') => {
                table += 1;
                i += 2;
            }
            b'{' if table > 0 => {
                table += 1;
                i += 1;
            }
            b'}' if table > 0 => {
                table -= 1;
                i += 1;
            }
            b';' | b'&' | b'|' if table == 0 => {
                let sign = SPLIT.iter().find(|s| b[i..].starts_with(s.as_bytes())).map_or(1, |s| s.len());
                // `2>&1`, `&>log` and `>|log` say where output goes, and `& "a b"`
                // runs what has that name.
                let output = b[i] != b';' && matches!(before, Some(b'>' | b'<')) || b[i] == b'&' && b.get(i + 1) == Some(&b'>');
                let call = sign == 1 && b[i] == b'&' && first(b, i);
                if output || call {
                    i += 1;
                    continue;
                }
                let pipe = matches!(&b[i..i + sign], b"|" | b"|&");
                i = after_blanks(b, i + sign);
                if b.get(i) != Some(&b'\n') {
                    all.push((i, if pipe { Break::Pipe } else { Break::Next }));
                }
            }
            _ => i += 1,
        }
    }
    all.retain(|l| l.0 < b.len());
    all
}

fn after_blanks(b: &[u8], from: usize) -> usize {
    b[from..].iter().position(|c| !BLANK.contains(c)).map_or(b.len(), |n| from + n)
}

/// Nothing of the command stands before `at`.
fn first(b: &[u8], at: usize) -> bool {
    b[..at].iter().rfind(|c| !BLANK.contains(c)).is_none_or(|c| b"\n;&|({=".contains(c))
}

/// Breaks at the spaces and lines of a stretch that is no command itself.
fn inner(b: &[u8], from: usize, to: usize, (space, line): (Break, Break), all: &mut Vec<(usize, Break)>) {
    let mut i = from;
    while i < to {
        if b[i] == b'\n' {
            i += 1;
            all.push((i, line));
        } else if BLANK.contains(&b[i]) {
            i = after_blanks(b, i).min(to);
            if i < to && b[i] != b'\n' {
                all.push((i, space));
            }
        } else {
            i += 1;
        }
    }
}

/// The end of the quoted text that begins at `at`.
fn closing(text: &str, at: usize, escape: u8) -> Option<usize> {
    let b = text.as_bytes();
    let (quote, power) = (b[at], escape == b'`');
    let before = at.checked_sub(1).map(|i| b[i]);
    if power && before == Some(b'@') && b.get(at + 1) == Some(&b'\n') {
        let end = ['\n', quote as char, '@'].iter().collect::<String>();
        return text[at + 1..].find(&end).map(|n| at + 1 + n + end.len());
    }
    let escapes = quote == b'"' || !power && before == Some(b'$');
    let (mut i, mut command) = (at + 1, false);
    while i < b.len() {
        if b[i] == quote {
            return Some(i + 1);
        }
        if escapes && b[i] == escape {
            i += 2;
            continue;
        }
        if quote == b'"' && !power {
            command |= b[i..].starts_with(b"$(");
            if command && b[i..].starts_with(b"<<") && !b[i..].starts_with(b"<<<") && b[i - 1] != b'<' {
                if let Some((.., end)) = document(text, i, None) {
                    i = end;
                    continue;
                }
            }
        }
        i += 1;
    }
    None
}

/// Text for a command in the lines below, as `<<EOF` at `at` asks for: where its
/// name ends there, and where the text begins and ends. `from` is where it
/// begins if another one comes first.
fn document(text: &str, at: usize, from: Option<usize>) -> Option<(usize, usize, usize)> {
    let rest = &text[at + 2..];
    let tabs = rest.starts_with('-');
    let rest = rest.strip_prefix('-').unwrap_or(rest).trim_start_matches([' ', '\t']);
    let rest = rest.strip_prefix(['\'', '"', '\\']).unwrap_or(rest);
    let long = rest.find(|c: char| !c.is_ascii_alphanumeric() && c != '_').unwrap_or(rest.len());
    let name = &rest[..long];
    if name.is_empty() || name.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let rest = rest[long..].strip_prefix(['\'', '"']).unwrap_or(&rest[long..]);
    let word = text.len() - rest.len();
    let start = match from {
        Some(from) => from,
        None => word + rest.find('\n')? + 1,
    };
    let mut end = start;
    for line in text[start..].split_inclusive('\n') {
        end += line.len();
        let line = line.trim_end_matches('\n');
        if (if tabs { line.trim_start_matches('\t') } else { line }) == name {
            return Some((word, start, end));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The rows as text, with what is drawn beside them, when each letter is as
    /// wide as any other.
    fn put(text: &str, escape: Option<char>, letters: usize) -> Vec<String> {
        let wide = |s: &str| Ok(s.graphemes(true).count() as f32 * 8.0);
        let rows = rows(text, escape, letters as f32 * 8.0, wide).unwrap();
        rows.iter().map(|r| {
            let mark = match r.kind { Kind::Notice => "!", Kind::Start => "", Kind::Line => "| ", Kind::More => "> " };
            format!("{mark}{}{}", r.text, if r.torn { " <" } else { "" })
        }).collect()
    }

    fn bash(text: &str, letters: usize) -> Vec<String> {
        put(text, Some('\\'), letters)
    }

    #[test]
    fn a_path_is_never_mistaken_for_a_shorter_one() {
        let text = "cd ~/projects/my-site; rm -rf /tmp/old-build; npm run build";
        assert_eq!(bash(text, 34), ["cd ~/projects/my-site;", "rm -rf /tmp/old-build;", "npm run build"]);
        for letters in 20..70 {
            assert!(bash(text, letters).iter().all(|r| !r.ends_with("rm -rf /")), "{letters}");
        }
        assert_eq!(bash("rm -rf --verbose /tmp/old-build", 18), ["rm -rf --verbose", "> /tmp/old-build"]);
        // The same for the address of a page, which is no command.
        assert_eq!(put("https://a.b/?c=1&d=2;e", None, 40), ["https://a.b/?c=1&d=2;e"]);
    }

    #[test]
    fn a_word_longer_than_a_row_is_torn() {
        let rows = bash(&format!("cat /{} x", "a".repeat(40)), 20);
        assert_eq!(rows, ["cat", &format!("> /{} <", "a".repeat(14)), &format!("> {} <", "a".repeat(15)), "> aaaaaaaaaaa x"]);
        // Never within a letter.
        assert!(bash(&"e\u{301}".repeat(30), 10).iter().all(|r| !r.trim_start_matches("> ").starts_with('\u{301}')));
        // A row too narrow for anything still comes to an end.
        assert_eq!(bash("abc", 0).len(), 3);
    }

    #[test]
    fn each_command_begins_a_row() {
        assert_eq!(bash("a && b || c; d & e\nf", 80), ["a &&", "b ||", "c;", "d &", "e", "f"]);
        assert_eq!(bash("a;\nb &&\n\nc\n", 80), ["a;", "b &&", "", "c"]);
        // One line of pipes stays one, and breaks there if it has to.
        assert_eq!(bash("cat a.txt | sort -u | head -n 5", 80), ["cat a.txt | sort -u | head -n 5"]);
        assert_eq!(bash("cat a.txt | sort -u | head -n 5", 25), ["cat a.txt | sort -u |", "> head -n 5"]);
        // Where output goes is no command.
        assert_eq!(bash("a > b 2>&1 && c &> d; e >| f", 80), ["a > b 2>&1 &&", "c &> d;", "e >| f"]);
        assert_eq!(bash(r"find . -exec rm {} \; -print", 80), [r"find . -exec rm {} \; -print"]);
    }

    #[test]
    fn quoted_text_is_no_command() {
        for text in [r#"echo "a; b && c""#, "echo 'a; b'", r#"echo "a \" ; b""#, r"echo $'a\'; b'", "echo a # b; it's"] {
            assert_eq!(bash(text, 80), [text]);
        }
        assert_eq!(bash("echo 'a\nrm b'; c", 80), ["echo 'a", "| rm b';", "c"]);
        assert_eq!(bash("a \\\n  b; c", 80), ["a \\", "|   b;", "c"]);
        // Kept in one piece if it fits.
        assert_eq!(bash(r#"cat "/c/Program Files/x y" z"#, 24), ["cat", r#"> "/c/Program Files/x y""#, "> z"]);
        assert_eq!(bash(r#"cat "/c/Program Files/x y" z"#, 22), ["cat", r#"> "/c/Program Files/x"#, r#"> y" z"#]);
        // A quote that never ends hides nothing.
        assert_eq!(bash("echo it's; rm b", 80), ["echo it's;", "rm b"]);
        assert_eq!(bash("echo \"a; rm b", 80), ["echo \"a;", "rm b"]);
        assert_eq!(bash("echo '\\'; rm b '", 80), ["echo '\\';", "rm b '"]);
    }

    #[test]
    fn text_in_the_lines_below_is_no_command() {
        assert_eq!(bash("cat <<'EOF' > a; b\nit's; c\nEOF\nd; e", 80), ["cat <<'EOF' > a;", "b", "| it's; c", "| EOF", "d;", "e"]);
        assert_eq!(bash("cat <<A <<-B\n1;\nA\n2;\n\tB\nc", 80), ["cat <<A <<-B", "| 1;", "| A", "| 2;", "|     B", "c"]);
        let commit = "git commit -m \"$(cat <<'EOF'\nDon't \"stop\"; go\nEOF\n)\" && git push";
        assert_eq!(bash(commit, 80), ["git commit -m \"$(cat <<'EOF'", "| Don't \"stop\"; go", "| EOF", "| )\" &&", "git push"]);
        // Without an end it is no such text.
        assert_eq!(bash("cat <<EOF\na; b", 80), ["cat <<EOF", "a;", "b"]);
        assert_eq!(bash("cat <<<a; b", 80), ["cat <<<a;", "b"]);
    }

    #[test]
    fn powershell_has_its_own_rules() {
        let power = |text| put(text, Some('`'), 80);
        assert_eq!(power(r#"cd "C:\"; rm b; & "C:\a b.exe" c"#), [r#"cd "C:\";"#, "rm b;", r#"& "C:\a b.exe" c"#]);
        assert_eq!(power("echo `; \"a`\"; b\"; c"), ["echo `; \"a`\"; b\";", "c"]);
        assert_eq!(power("ls | select @{n='a'; e={$_; 1}}; b"), ["ls | select @{n='a'; e={$_; 1}};", "b"]);
        assert_eq!(power("git commit -m @'\nit's; a\n'@; b"), ["git commit -m @'", "| it's; a", "| '@;", "b"]);
        assert_eq!(escape(true, "PowerShell"), Some('`'));
        assert_eq!((escape(true, "Bash"), escape(false, "WebFetch")), (Some('\\'), None));
    }

    #[test]
    fn nothing_is_left_out_or_added() {
        let texts = [
            "cd ~/a/b; rm -rf '/tmp/x y'  &&  echo \"$(cat <<E\n1 2;\nE\n)\" | tee -a /var/log/some/long/name.txt 2>&1 &",
            "ls\n\n   \n\t if a; then b; fi; 'x\ny' \\\n z \u{1780}\u{17d2}\u{1781}\u{1780}\u{17d2}\u{1781} \u{4fee}\u{590d}\u{95ee}\u{9898}\u{1f600}\u{fe0f}",
            "'''\"\"\" <<A <<'B' ;;;&&&|||& \\", "@{{}}@'\n`", "",
        ];
        let bare = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>();
        for (text, escape) in texts.iter().flat_map(|t| [(t, Some('\\')), (t, Some('`')), (t, None)]) {
            for letters in 0..60 {
                let wide = |s: &str| Ok(s.chars().count() as f32 * 8.0);
                let rows = rows(text, escape, letters as f32 * 8.0, wide).unwrap();
                assert_eq!(rows.iter().map(|r| bare(&r.text)).collect::<String>(), bare(text), "{letters}");
            }
        }
    }

    #[test]
    fn rows_fit_as_they_are_drawn() {
        let on = Text::new(None).unwrap();
        let text = "cd ~/projects/my-site; rm -rf /tmp/old-build && tar -czf \"/var/backups/my site/\u{1780}\u{17b6}\u{179a}.tar.gz\" \
            --exclude=node_modules ./\u{4fee}\u{590d}\u{95ee}\u{9898} | tee /a/very/long/path/that/goes/on/and/on/without/any/space/in/it/at/all.log";
        for width in [180.0, 392.0, 600.0] {
            let (rows, tall) = lay(&on, "Outside the sandbox:\n", text, Some('\\'), width).unwrap();
            assert_eq!(rows[0].kind, Kind::Notice);
            let mut top = 0.0;
            for row in &rows {
                let room = width - row.from() - if row.torn { TORN } else { 0.0 };
                assert!(on.width(&row.text, BODY).unwrap() <= room, "{width}: {}", row.text);
                // One line, or a part would be drawn below its place.
                assert_eq!((on.lines(&row.text, BODY, WIDE).unwrap(), row.top), (1, top));
                assert!(row.high > 10.0);
                top += row.high;
            }
            assert_eq!(top, tall);
        }
    }

    #[test]
    fn the_longest_command_is_laid_out_quickly() {
        let on = Text::new(None).unwrap();
        for text in ["cd /tmp/a-b; ls -la | sort ".repeat(300), "x".repeat(8192), "a ".repeat(4096), "\"<<A $(".repeat(1170)] {
            let began = std::time::Instant::now();
            lay(&on, "", &text, Some('\\'), 392.0).unwrap();
            println!("{:?}", began.elapsed());
            assert!(began.elapsed().as_secs() < 10);
        }
    }
}
