//! An item's notes as the apps show them: Markdown's headings, bold, italics, lists, code and links, read here once for
//! every app and handed over as a flat list of blocks (DESIGN "Notes").
//!
//! Two things make this narrower than Markdown. Notes come from anyone who can write to the vault, from imports and from
//! agents, so nothing in them is ever fetched, HTML is text, and a link shows the address it opens. And most notes were
//! never written as Markdown, so a mark goes away only where it can't be part of a password, a code or a path: when in
//! doubt it stays, and what was typed is always what the editor and the copy button have.

use serde::Serialize;

/// Past this many bytes, or pieces, a note is shown as typed: nobody formats a note that long, and an app would choke on
/// the pieces.
const MAX_BYTES: usize = 100_000;
const MAX_PIECES: usize = 4_000;
const MAX_URL: usize = 2_000;
/// The longest text one pair of marks styles, so a line of openings isn't read to a far closing one each time.
const MAX_MARKED: usize = 2_000;
/// What may follow a code block's opening ```: anything else could be the first line of what's in it.
const LANGUAGES: &[&str] = &[
    "", "bash", "bat", "c", "c#", "c++", "cmd", "conf", "console", "cpp", "css", "csv", "diff", "docker", "dockerfile", "env", "fish", "go", "html", "http", "ini", "java", "javascript", "js", "json", "kotlin", "log", "lua",
    "makefile", "markdown", "md", "nginx", "perl", "php", "powershell", "ps1", "py", "python", "ruby", "rust", "sh", "shell", "sql", "swift", "text", "toml", "ts", "txt", "typescript", "xml", "yaml", "yml", "zsh",
];
/// A line that starts with one of these is a command, whose `*` and `_` are its own (`cp *jpg backup*`).
const COMMANDS: &[&str] = &["$", "cat", "chmod", "chown", "cp", "docker", "find", "git", "grep", "head", "kubectl", "less", "ls", "mv", "rm", "rsync", "scp", "SELECT", "sudo", "tail", "tar", "unzip", "zip"];

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// Lines as typed, line breaks and blank lines included.
    Text,
    /// `level` 1 to 6.
    Heading,
    /// A list's item: `level` is how deep it's nested (from 0), `marker` its bullet or its number as typed.
    Item,
    /// Between two ``` lines, exactly as typed.
    Code,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Block {
    pub kind: Kind,
    pub level: u8,
    pub marker: String,
    pub spans: Vec<Span>,
}

/// A run of text in one style. It's what to show, never markup.
#[derive(Serialize, Clone, Debug, Default, PartialEq)]
pub struct Span {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    /// The address a tap opens (`https`, `http` or `mailto`, ASCII only): the text of this span, or of one right after it.
    pub link: Option<String>,
}

/// A note as blocks to show, top to bottom. One without any Markdown is a single `Text` holding all of it.
pub fn parse(notes: &str) -> Vec<Block> {
    // Windows' text box ends a line with a lone \r.
    let notes = notes.replace("\r\n", "\n").replace('\r', "\n");
    if notes.is_empty() {
        return vec![];
    }
    if notes.len() <= MAX_BYTES {
        let blocks = blocks(&notes);
        if blocks.iter().map(|b| 1 + b.spans.len()).sum::<usize>() <= MAX_PIECES {
            return blocks;
        }
    }
    vec![block(Kind::Text, 0, "", vec![Span { text: notes, ..Default::default() }])]
}

fn block(kind: Kind, level: u8, marker: &str, spans: Vec<Span>) -> Block {
    Block { kind, level, marker: marker.into(), spans }
}

fn blocks(notes: &str) -> Vec<Block> {
    // An override could show a link's address backwards, and a line separator put it far below its label.
    let links = !notes.contains(|c| matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}'));
    let styled = |lines: &[&str]| {
        let mut out = vec![];
        for (i, l) in lines.iter().enumerate() {
            if i > 0 {
                push(&mut out, Span { text: "\n".into(), ..Default::default() });
            }
            // Under "Password:" a line is a value, and a command's marks are its own.
            let typed = command(l) || (i > 0 && lines[i - 1].trim_end_matches(|c: char| c.is_whitespace() || "*_".contains(c)).ends_with(':'));
            inline(l, &Span::default(), links, typed, 0, &mut out);
        }
        out
    };
    let lines: Vec<&str> = notes.split('\n').collect();
    let last_fence = lines.iter().rposition(|l| l.trim() == "```").unwrap_or(0);
    let mut out: Vec<Block> = vec![];
    // Lines of no other kind, waiting to be one Text; the blank ones next to another block are the gap between the two.
    let mut text: Vec<&str> = vec![];
    fn flush<'a>(text: &mut Vec<&'a str>, out: &mut Vec<Block>, end: bool, styled: &impl Fn(&[&'a str]) -> Vec<Span>) {
        let blank = |l: &&str| l.trim().is_empty();
        let from = if out.is_empty() { 0 } else { text.iter().position(|l| !blank(l)).unwrap_or(text.len()) };
        let to = if end && out.is_empty() { text.len() } else { text.iter().rposition(|l| !blank(l)).map_or(from, |i| i + 1) };
        if from < to {
            out.push(block(Kind::Text, 0, "", styled(&text[from..to])));
        }
        text.clear();
    }
    // The indents of the list items above the current one.
    let mut indents: Vec<usize> = vec![];
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        if let Some(indent) = fence(line).filter(|_| i < last_fence) {
            let end = i + 1 + lines[i + 1..].iter().position(|l| l.trim() == "```").expect("before the last fence");
            let code: Vec<&str> = lines[i + 1..end].iter().map(|l| dedent(l, indent)).collect();
            if code.iter().any(|l| !l.trim().is_empty()) {
                flush(&mut text, &mut out, false, &styled);
                out.push(block(Kind::Code, 0, "", vec![Span { text: code.join("\n"), ..Default::default() }]));
                i = end + 1;
                continue;
            }
        }
        if let Some((level, title)) = heading(line) {
            flush(&mut text, &mut out, false, &styled);
            out.push(block(Kind::Heading, level, "", styled(&[title])));
        } else if let Some((indent, marker, first)) = item(line) {
            flush(&mut text, &mut out, false, &styled);
            if out.last().is_none_or(|b| b.kind != Kind::Item) {
                indents.clear();
            }
            while indents.last().is_some_and(|l| *l >= indent) {
                indents.pop();
            }
            // Its own further lines: indented more than it, and among themselves as typed.
            let mut own = vec![first];
            while let Some(l) = lines.get(i + 1).filter(|l| !l.trim().is_empty() && width(l) > indent && item(l).is_none() && fence(l).is_none()) {
                own.push(l);
                i += 1;
            }
            let inner = own[1..].iter().map(|l| indented(l)).min().unwrap_or(0);
            own[1..].iter_mut().for_each(|l| *l = dedent(l, inner));
            out.push(block(Kind::Item, indents.len().min(5) as u8, marker, styled(&own)));
            indents.push(indent);
        } else {
            text.push(line);
        }
        i += 1;
    }
    flush(&mut text, &mut out, true, &styled);
    out
}

/// How far a line is indented, a tab counting as four spaces.
fn width(line: &str) -> usize {
    line.chars().take_while(|c| c.is_whitespace()).map(|c| if c == '\t' { 4 } else { 1 }).sum()
}

/// The same in bytes.
fn indented(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

/// A line without the first `by` bytes of its indent.
fn dedent(line: &str, by: usize) -> &str {
    line.get(by.min(indented(line))..).unwrap_or(line)
}

fn has_letter(s: &str) -> bool {
    s.contains(char::is_alphabetic)
}

/// The indent (bytes) of a line that opens a code block: ``` and at most a language's name.
fn fence(line: &str) -> Option<usize> {
    let lang = line.trim_start().strip_prefix("```")?.trim().to_ascii_lowercase();
    LANGUAGES.contains(&lang.as_str()).then(|| indented(line))
}

/// `## Title`. Not `#tag`, `#!/bin/sh` or `# 42`.
fn heading(line: &str) -> Option<(u8, &str)> {
    let title = line.trim_start_matches('#');
    let level = line.len() - title.len();
    let title = title.strip_prefix(' ')?.trim();
    ((1..=6).contains(&level) && has_letter(title)).then_some((level as u8, title))
}

/// `- one`, `* one`, `1. one`, `1) one`: its indent, marker and text. A number keeps its marker as typed; a bullet needs
/// a letter after it, so `- 42.50` and a row of digits keep theirs, and a `*` no other `*` on its own (`* 2 * * * backup.sh`).
fn item(line: &str) -> Option<(usize, &str, &str)> {
    let rest = line.trim_start();
    let (mark, text) = rest.split_once(' ')?;
    let text = text.trim_start();
    let marker = match mark {
        "-" | "*" if has_letter(text) && (mark == "-" || !text.split_whitespace().any(|w| w == "*" || w.starts_with("*/"))) => "•",
        _ if mark.len() <= 10 && !text.is_empty() && mark.strip_suffix(['.', ')']).is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())) => mark,
        _ => return None,
    };
    Some((width(line), marker, text))
}

fn push(out: &mut Vec<Span>, s: Span) {
    if s.text.is_empty() {
        return;
    }
    if let Some(l) = out.last_mut().filter(|l| (l.bold, l.italic, l.code, &l.link) == (s.bold, s.italic, s.code, &s.link)) {
        l.text.push_str(&s.text);
    } else {
        out.push(s);
    }
}

/// Where the next closing mark of each sort is, looked up once: a line of a thousand opening marks isn't read to its end
/// a thousand times.
#[derive(Default)]
struct Closers([Option<(usize, Option<usize>)>; 5]);

impl Closers {
    fn next(&mut self, s: &str, mark: &str, from: usize) -> Option<usize> {
        let slot = &mut self.0[["*", "**", "_", "__", "`"].iter().position(|m| *m == mark)?];
        if let Some((since, at)) = *slot
            && since <= from
            && at.is_none_or(|at| at >= from)
        {
            return at;
        }
        let at = s[from..].match_indices(&mark[..1]).map(|(i, _)| i + from).find(|&at| s[at..].starts_with(mark) && closes(s, mark, at));
        *slot = Some((from, at));
        at
    }
}

/// Letters of scripts without capitals, most of which put no spaces around a marked word.
fn uncased(c: char) -> bool {
    c.is_alphabetic() && !c.is_ascii() && !c.is_lowercase() && !c.is_uppercase()
}

/// Whether the mark at `at` can end what it marks: something right before it, and after it the end of a word, perhaps
/// with punctuation.
fn closes(s: &str, mark: &str, at: usize) -> bool {
    let m = mark.as_bytes()[0] as char;
    let (before, after) = (&s[..at], &s[at + mark.len()..]);
    if after.starts_with(m) {
        return false;
    }
    // Of `***`, the last two close a `**` and the last one a `*`; a `*` never takes half of a `**`. Longer runs close
    // nothing, so they aren't counted to their start.
    let run = before.bytes().rev().take(4).take_while(|b| *b == m as u8).count() + mark.len();
    if (m != '`' && mark.len() == 1 && run == 2) || (m != '`' && run > 3) {
        return false;
    }
    let ends = |c: char| c.is_alphanumeric() || ".,:;!?…)]\"'”’»%*_`".contains(c);
    if m != '`' && !before.chars().next_back().is_some_and(ends) {
        return false;
    }
    after.trim_start_matches(|c| ".,;:!?…)]}\"'”’»".contains(c)).chars().next().is_none_or(|c| c.is_whitespace() || "—–".contains(c) || uncased(c))
}

/// An ordinary word: letters in ordinary case, so not `Xk9!pQ` nor `hUnTeR`.
fn word(w: &str) -> bool {
    if w.len() > 80 {
        return false;
    }
    let w = w.trim_start_matches(|c| "*_`\"'“‘«([".contains(c)).trim_end_matches(|c| "*_`\"'”’»)].,;:!?…".contains(c));
    let mut rest = w.chars();
    let Some(first) = rest.next() else { return false };
    first.is_alphabetic()
        && rest.clone().all(|c| c.is_alphabetic() || "'’-".contains(c))
        && (rest.clone().all(|c| !c.is_uppercase()) || w.chars().all(|c| !c.is_lowercase()))
}

/// `*x*`, `**x**`, `_x_` and `__x__`: whether `x`, between two marks that could be Markdown, is prose they mark. A
/// password can start and end with a `*`, and code with `__`, so those need an ordinary word at both ends, and not a
/// value (`Password: *correct horse*`, `pin = "_a_"`) or `typed`; `**` on both sides doesn't.
fn marked(mark: &str, x: &str, before: &str, typed: bool) -> bool {
    if x.len() > MAX_MARKED || !x.starts_with(|c: char| c.is_alphanumeric() || "*_`\"'“‘«([¿¡".contains(c)) {
        return false;
    }
    // The last character before it that isn't a quote, a bracket or a mark, looked for no further than a few back: a line
    // can be all marks.
    let value = || before.chars().rev().take(20).find(|c| !(c.is_whitespace() || "\"'“‘«([{*_".contains(*c))).is_some_and(|c| ":=-–".contains(c));
    let mut words = x.split(char::is_whitespace);
    let (first, last) = (words.next().unwrap_or_default(), words.next_back());
    match mark {
        "**" => true,
        // `__init__.py and __main__`, `_a and b_`'s like.
        "__" if last.is_none() => false,
        "_" | "__" if x.contains(mark) => false,
        _ => !typed && !value() && [Some(first), last].into_iter().flatten().all(|w| word(w) || bare(w, None).is_some()),
    }
}

/// Whether a line is a command: by its first word, or an option (`-v`, `--name`) anywhere in it.
fn command(s: &str) -> bool {
    s.split_whitespace().next().is_some_and(|w| COMMANDS.contains(&w))
        || s.split_whitespace().any(|w| w.starts_with('-') && w.trim_start_matches('-').starts_with(|c: char| c.is_ascii_alphabetic()))
}

/// Whether `text` is `url` to a person's eye: the same, but for capitals in its scheme and host.
fn shows(text: &str, url: &str) -> bool {
    text.is_ascii() && safe_link(text).as_deref() == Some(url)
}

/// A line's text in styles, onto `out`. `style` is what's around it.
/// `typed`: its single marks stay.
fn inline(s: &str, style: &Span, links: bool, typed: bool, depth: u8, out: &mut Vec<Span>) {
    let mut closers = Closers::default();
    let plain = |text: &str| Span { text: text.into(), ..style.clone() };
    let (mut i, mut done) = (0, 0);
    while let Some(c) = s[i..].chars().next() {
        let (before, rest) = (&s[..i], &s[i..]);
        let prev = before.chars().next_back();
        let opens = || prev.is_none_or(|p| p.is_whitespace() || "([{\"'“‘«—–".contains(p) || uncased(p));
        let mut found = vec![];
        let mut end = None;
        match c {
            '`' if opens() && !rest[1..].starts_with(['`', ' ']) => {
                if let Some(at) = closers.next(s, "`", i + 1) {
                    found.push(Span { code: true, ..plain(&s[i + 1..at]) });
                    end = Some(at + 1);
                }
            }
            '*' | '_' if depth < 4 && opens() => {
                let run = rest.len() - rest.trim_start_matches(c).len();
                let mark = match (c, run) {
                    ('*', 1) => "*",
                    ('*', 2 | 3) => "**",
                    ('_', 1) => "_",
                    ('_', 2 | 3) => "__",
                    _ => "",
                };
                let from = i + mark.len();
                if !mark.is_empty()
                    && let Some(at) = closers.next(s, mark, from)
                    && marked(mark, &s[from..at], before, typed)
                {
                    let inner = Span { bold: style.bold || mark.len() == 2, italic: style.italic || mark.len() == 1, ..style.clone() };
                    inline(&s[from..at], &inner, links, typed, depth + 1, &mut found);
                    end = Some(at + mark.len());
                }
            }
            '[' if links && prev != Some('!') => {
                if let Some((label, url, len)) = bracketed(rest)
                    && let Some(url) = safe_link(url)
                {
                    inline(label, style, false, typed, depth.max(3), &mut found);
                    let same = shows(&found.iter().map(|s| s.text.as_str()).collect::<String>(), &url);
                    found.iter_mut().for_each(|s| s.link = Some(url.clone()));
                    if !same {
                        found.extend([plain(" ("), Span { link: Some(url.clone()), ..plain(&url) }, plain(")")]);
                    }
                    end = Some(i + len);
                }
            }
            'h' | 'H' | 'm' | 'M' if links && !prev.is_some_and(char::is_alphanumeric) => {
                if let Some(raw) = bare(rest, prev)
                    && let Some(url) = safe_link(raw)
                {
                    let same = shows(raw, &url);
                    found.push(Span { link: Some(url.clone()), ..plain(raw) });
                    if !same {
                        found.extend([plain(" ("), Span { link: Some(url.clone()), ..plain(&url) }, plain(")")]);
                    }
                    end = Some(i + raw.len());
                }
            }
            _ => {}
        }
        if let Some(end) = end {
            push(out, plain(&s[done..i]));
            found.into_iter().for_each(|f| push(out, f));
            (i, done) = (end, end);
        } else {
            i += c.len_utf8();
        }
    }
    push(out, plain(&s[done..]));
}

/// Whether two characters in a row show as nothing.
fn gap(s: &str) -> bool {
    let blank = |c: char| {
        c.is_whitespace()
            || matches!(c, '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}' | '\u{180b}'..='\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}' | '\u{feff}' | '\u{ffa0}')
    };
    // What only picks how the character before it looks, as after an emoji, isn't looked at.
    let seen = || s.chars().filter(|c| !matches!(c, '\u{fe00}'..='\u{fe0f}' | '\u{e0000}'..='\u{e0fff}'));
    seen().zip(seen().skip(1)).any(|(a, b)| blank(a) && blank(b))
}

/// `[label](url)` at the start of `s`: the two and how long it is. No label with a gap in it that could push the address
/// away from it.
fn bracketed(s: &str) -> Option<(&str, &str, usize)> {
    let close = s.char_indices().skip(1).take(300).find(|(_, c)| "[]".contains(*c)).map(|(i, _)| i)?;
    let label = &s[1..close];
    let url = s[close..].strip_prefix("](").filter(|_| !label.trim().is_empty() && !label.contains(char::is_control) && !gap(label))?;
    let mut open = 0;
    for (i, c) in url.char_indices().take_while(|(i, _)| *i <= MAX_URL) {
        match c {
            '(' => open += 1,
            ')' if open == 0 => return Some((label, &url[..i], close + 2 + i + 1)),
            ')' => open -= 1,
            c if c.is_whitespace() => return None,
            _ => {}
        }
    }
    None
}

/// The address at the start of `s`, without the punctuation of the sentence it's in. A `_` can end an address, so it goes
/// only where one is right before it too (`prev`).
fn bare(s: &str, prev: Option<char>) -> Option<&str> {
    ["https://", "http://", "mailto:"].iter().find(|p| s.get(..p.len()).is_some_and(|h| h.eq_ignore_ascii_case(p)))?;
    let end = s.char_indices().take_while(|(i, _)| *i <= MAX_URL + 1).find(|(_, c)| c.is_whitespace() || "<>\"`“”«»".contains(*c)).map(|(i, _)| i);
    let mut url = match end {
        Some(i) => &s[..i],
        None if s.len() <= MAX_URL => s,
        None => return None,
    };
    // How many of its `)` have no `(`: those are the sentence's.
    let mut extra = url.matches(')').count().saturating_sub(url.matches('(').count());
    while let Some(c) = url.chars().next_back().filter(|c| ".,;:!?…'’*]}".contains(*c) || (*c == ')' && extra > 0) || (*c == '_' && prev == Some('_'))) {
        extra -= usize::from(c == ')');
        url = &url[..url.len() - c.len_utf8()];
    }
    Some(url)
}

/// `raw` as the address to open and to show, or None when it isn't one to offer: only `https`, `http` and `mailto`, no
/// user name before the host (`https://bank.example@evil.example`), and only a host in ASCII, since one in other letters
/// can look like another (`аpple.com`); after the host they're percent-encoded.
pub fn safe_link(raw: &str) -> Option<String> {
    if raw.len() > MAX_URL || raw.contains(|c: char| c.is_whitespace() || c.is_control() || "\\<>\"`".contains(c)) {
        return None;
    }
    let (scheme, rest) = raw.split_once(':')?;
    let scheme = scheme.to_ascii_lowercase();
    let ok = |s: &str, more: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || more.contains(c));
    if scheme == "mailto" {
        // An address alone: a subject and a text would be someone else's words in the person's mail.
        let (user, host) = rest.split_once('@')?;
        return (ok(user, ".+-_") && ok(host, ".-") && host.contains('.')).then(|| format!("mailto:{rest}"));
    }
    if !matches!(scheme.as_str(), "http" | "https") {
        return None;
    }
    let rest = rest.strip_prefix("//")?;
    let (authority, tail) = rest.split_at(rest.find(['/', '?', '#']).unwrap_or(rest.len()));
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) if !authority.ends_with(']') => (h, Some(p)),
        _ => (authority, None),
    };
    let name = ok(host, ".-_") && !host.split('.').any(str::is_empty);
    let v6 = host.strip_prefix('[').and_then(|h| h.strip_suffix(']')).is_some_and(|h| h.parse::<std::net::Ipv6Addr>().is_ok());
    if !(name || v6) || port.is_some_and(|p| p.starts_with('+') || p.parse::<u16>().is_err()) {
        return None;
    }
    let tail: String = tail.bytes().map(|b| if b.is_ascii() { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
    Some(format!("{scheme}://{}{tail}", authority.to_ascii_lowercase()))
}

#[cfg(test)]
mod tests;
