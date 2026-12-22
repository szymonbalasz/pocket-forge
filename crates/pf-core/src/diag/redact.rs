//! What the log and the copied diagnostics must not show (FR-UPD-30, 32).

use std::path::Path;

/// The first `max` characters of `text`, with a mark when it was longer.
pub(crate) fn cut(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((end, _)) => format!("{}… (cut)", &text[..end]),
        None => text.to_owned(),
    }
}

/// Replaces quoted text by its length (FR-UPD-32). Parser errors and panics quote the data they
/// failed on (`invalid type: string "…"`, an `Err` value's `{:?}`), and that data can be a prompt,
/// chat text or a file. Double quotes and backticks count; a quote without its end hides the
/// rest. Kept as they are:
///
/// - the log's own string fields, `name="value"`;
/// - the code names panics and parsers put in backticks (see [`is_code`]).
pub fn redact(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(['"', '`']) {
        let quote = &rest[at..=at];
        out.push_str(&rest[..at]);
        let body = &rest[at + 1..];
        let near = if quote == "\"" {
            end_of_string(body)
        } else {
            body.find('`')
        };
        let keep = near.is_some_and(|end| {
            let span = &body[..end];
            is_length(span)
                || if quote == "\"" {
                    out.ends_with('=')
                } else {
                    is_code(&out, span)
                }
        });
        // Nothing escapes a backtick inside backticks, so hide up to the last one.
        let end = if keep || quote == "\"" {
            near
        } else {
            body.rfind('`')
        };
        let (span, after) = match end {
            Some(end) => (&body[..end], &body[end + 1..]),
            // No end: the rest of the record, but not its line break.
            None => {
                let span = body.trim_end_matches(['\n', '\r']);
                (span, &body[span.len()..])
            }
        };
        out.push_str(quote);
        if keep {
            out.push_str(span);
        } else {
            out.push_str(&format!("<{} chars>", span.chars().count()));
        }
        out.push_str(quote);
        rest = after;
    }
    out.push_str(rest);
    out
}

/// The closing quote of a string printed with `{:?}`: the first one no backslash escapes.
fn end_of_string(body: &str) -> Option<usize> {
    let mut escaped = false;
    body.char_indices().find_map(|(i, c)| {
        if escaped {
            escaped = false;
            return None;
        }
        escaped = c == '\\';
        (c == '"').then_some(i)
    })
}

/// Already replaced: `<13 chars>`.
fn is_length(span: &str) -> bool {
    span.strip_prefix('<')
        .and_then(|s| s.strip_suffix(" chars>"))
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// A name from the code, not from the data: `Option::unwrap()`, `Err`, `left == right`, a missing
/// field, Tauri's "invalid args `input` for command `x`".
fn is_code(before: &str, span: &str) -> bool {
    const NAMES: [&str; 6] = [
        "Err",
        "None",
        "Some",
        "Ok",
        "left == right",
        "left != right",
    ];
    let name = |s: &str| {
        !s.is_empty()
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | ':' | '(' | ')'))
    };
    NAMES.contains(&span)
        || name(span)
            && (span.starts_with("Option::")
                || span.starts_with("Result::")
                || ["missing field ", "invalid args ", "for command "]
                    .iter()
                    .any(|b| before.ends_with(b)))
}

/// Shows the home folder as `~` (FR-UPD-30), in every way a path is written: with `/`, with `\`,
/// with the doubled `\\` of `{:?}`, and with `%20` for a space. ASCII case doesn't matter.
pub fn hide_home(text: &str, home: &Path) -> String {
    let home = home.to_string_lossy();
    let home = home
        .strip_prefix(r"\\?\")
        .unwrap_or(&home)
        .trim_end_matches(['/', '\\']);
    // `/` or `C:` is no home folder.
    if !home.trim_start_matches(['/', '\\']).contains(['/', '\\']) && home.len() < 4 {
        return text.to_owned();
    }
    let mut forms = vec![
        home.replace('\\', r"\\"),
        home.to_owned(),
        home.replace('\\', "/"),
    ];
    forms.push(forms[2].replace(' ', "%20"));
    forms.dedup();
    forms
        .iter()
        .fold(text.to_owned(), |text, form| replace_path(&text, form))
}

fn replace_path(text: &str, path: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while let Some(c) = text[i..].chars().next() {
        let hit = text
            .get(i..i + path.len())
            .is_some_and(|t| t.eq_ignore_ascii_case(path))
            && ends_a_name(&text[i + path.len()..]);
        if hit {
            out.push('~');
            i += path.len();
        } else {
            out.push(c);
            i += c.len_utf8();
        }
    }
    out
}

/// True if a folder name can't go on with `rest`: `…/ann` is not the start of `…/anna`.
fn ends_a_name(rest: &str) -> bool {
    let mut chars = rest.chars();
    match chars.next() {
        Some('.') => !chars.next().is_some_and(char::is_alphanumeric),
        Some(c) => !(c.is_alphanumeric() || matches!(c, '_' | '-' | '%')),
        None => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fr_upd_32_quoted_text_becomes_its_length() {
        for (text, want) in [
            (
                r#"invalid type: string "a \"red\" dragon", expected u32"#,
                r#"invalid type: string "<16 chars>", expected u32"#,
            ),
            // The data holds backticks of its own.
            (
                "byte index 9 is out of bounds of `a `mossy` floor`",
                "byte index 9 is out of bounds of `<15 chars>`",
            ),
            (
                "called `Result::unwrap()` on an `Err` value: Error(\"a dragon\", line: 1)",
                "called `Result::unwrap()` on an `Err` value: Error(\"<8 chars>\", line: 1)",
            ),
            (
                "missing field `prompt` at line 3",
                "missing field `prompt` at line 3",
            ),
            (
                "invalid args `input` for command `prm_chat_send`: invalid type: string \"hi\"",
                "invalid args `input` for command `prm_chat_send`: invalid type: string \"<2 chars>\"",
            ),
            // No end: the rest goes, the line break stays.
            (
                "Unexpected token \"a mossy fl\nnext\n",
                "Unexpected token \"<15 chars>\"\n",
            ),
            (
                "tool=\"forge_status\" ok=true",
                "tool=\"forge_status\" ok=true",
            ),
            ("nothing quoted, it's fine", "nothing quoted, it's fine"),
        ] {
            let got = redact(text);
            assert_eq!(got, want);
            assert_eq!(redact(&got), got, "a second pass changes nothing");
        }
    }

    #[test]
    fn fr_upd_30_the_home_folder_shows_as_a_tilde() {
        let home = Path::new("/homes/ann b");
        for (text, want) in [
            ("dir=/homes/ann b/lib/Maps", "dir=~/lib/Maps"),
            ("file:///homes/ann%20b/x", "file://~/x"),
            ("in /homes/ann b.", "in ~."),
            ("/homes/ann b", "~"),
            ("/Homes/Ann B/x", "~/x"),
            // Another folder that starts the same.
            (
                "/homes/ann bee/x /homes/ann b.old/y",
                "/homes/ann bee/x /homes/ann b.old/y",
            ),
        ] {
            assert_eq!(hide_home(text, home), want);
        }
        let win = Path::new(r"D:\Homes\ann\");
        assert_eq!(
            hide_home(r#"D:\Homes\ann\x "D:\\Homes\\ann\\x" d:/homes/ann/x"#, win),
            r#"~\x "~\\x" ~/x"#
        );
        assert_eq!(hide_home("/a/b", Path::new("/")), "/a/b");
        assert_eq!(hide_home("C:/a", Path::new(r"C:\")), "C:/a");
        assert_eq!(hide_home("/a/b", Path::new("")), "/a/b");
    }

    #[test]
    fn fr_upd_29_long_text_is_cut_between_characters() {
        assert_eq!(cut("äöü", 3), "äöü");
        assert_eq!(cut("äöüß", 3), "äöü… (cut)");
    }
}
