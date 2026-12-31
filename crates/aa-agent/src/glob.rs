//! Minimal glob: `*`, `**`, `?`. Paths are posix-separated.

use regex::Regex;

pub fn glob_match(rel_posix: &str, pattern: &str) -> bool {
    let Some(rx) = glob_to_regex(pattern) else {
        return false;
    };
    if rx.is_match(rel_posix) {
        return true;
    }
    let base = rel_posix.rsplit('/').next().unwrap_or(rel_posix);
    rx.is_match(base)
}

fn glob_to_regex(pattern: &str) -> Option<Regex> {
    let p = pattern.replace('\\', "/");
    let mut out = String::from("^");
    let chars: Vec<char> = p.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let Some(c) = chars.get(i).copied() else {
            break;
        };
        if c == '*' && chars.get(i + 1) == Some(&'*') {
            if chars.get(i + 2) == Some(&'/') {
                out.push_str("(?:.*/)?");
                i += 3;
            } else {
                out.push_str(".*");
                i += 2;
            }
            continue;
        }
        if c == '*' {
            out.push_str("[^/]*");
            i += 1;
            continue;
        }
        if c == '?' {
            out.push_str("[^/]");
            i += 1;
            continue;
        }
        if "\\^$+()[]{}|.".contains(c) {
            out.push('\\');
        }
        out.push(c);
        i += 1;
    }
    out.push('$');
    Regex::new(&out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn star_and_basename() {
        assert!(glob_match("compendium/characters/mara.nwd", "*.nwd"));
        assert!(glob_match("books/a/content/abc.nwd", "**/*.nwd"));
        assert!(!glob_match("compendium/characters/mara.json", "*.nwd"));
    }
}
