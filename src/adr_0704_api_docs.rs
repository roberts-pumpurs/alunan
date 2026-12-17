use crate::{
    adr_0070_core_by_default::{LIBRARIES, SOURCES},
    syntax::{self, Declaration},
};
use std::collections::BTreeMap;

pub(crate) fn library(path: &str) -> Result<String, String> {
    Ok(library_entries(path)?
        .into_iter()
        .map(|(name, value)| format!("{name}\t{value}\n"))
        .collect())
}

fn modules() -> impl Iterator<Item = (&'static str, &'static [&'static str], Option<&'static str>)>
{
    LIBRARIES
        .iter()
        .map(|&(module, names)| (module, names, None))
        .chain(SOURCES.iter().map(|s| (s.module, s.exports, Some(s.text))))
}

pub(crate) fn spellings() -> impl Iterator<Item = &'static str> {
    modules().flat_map(|(module, names, _)| module.split("::").chain(names.iter().copied()))
}

pub(crate) fn library_entries(path: &str) -> Result<BTreeMap<String, String>, String> {
    let mut entries = BTreeMap::new();
    for (module, names, source) in modules() {
        if let Some(rest) = module.strip_prefix(path).and_then(|s| s.strip_prefix("::")) {
            let child = rest.split("::").next().unwrap();
            entries.insert(format!("{path}::{child}"), "module".into());
            continue;
        }
        let selected = match path.rsplit_once("::") {
            _ if path == module => names,
            Some((parent, name)) if parent == module && names.contains(&name) => &[name][..],
            _ => continue,
        };
        let tokens = source.map(tokens).transpose()?;
        for &name in selected {
            let item = format!("{module}::{name}");
            let value = if let (Some(source), Some(tokens)) = (source, &tokens) {
                exported(source, tokens, name)?
            } else {
                "builtin".into()
            };
            entries.insert(item, value);
        }
    }
    if entries.is_empty() {
        return Err(format!("unknown public library path {path}"));
    }
    Ok(entries)
}

pub(crate) fn reexport(symbol: &str) -> Result<String, String> {
    for source in SOURCES {
        if let Some(name) = source
            .exports
            .iter()
            .find(|name| source.symbol(name) == symbol)
        {
            return exported(source.text, &tokens(source.text)?, name);
        }
    }
    Ok("builtin".into())
}

fn exported(source: &str, tokens: &[Token<'_>], name: &str) -> Result<String, String> {
    let i = tokens
        .windows(3)
        .position(|w| w[0].word == "pub" && w[2].word == name)
        .ok_or_else(|| format!("missing public declaration for {name}"))?;
    declaration(source, &tokens[i..])
}

struct Token<'a> {
    start: usize,
    word: &'a str,
    end: usize,
}

fn tokens(source: &str) -> Result<Vec<Token<'_>>, String> {
    let mut errors = Vec::new();
    let tokens = syntax::lexer::tokens(source, &mut errors);
    if let Some(error) = errors.into_iter().next() {
        return Err(error.message);
    }
    Ok(tokens
        .into_iter()
        .map(|(start, _, end)| Token {
            start,
            word: &source[start..end],
            end,
        })
        .collect())
}

pub(crate) fn signature(source: &str, name_start: usize) -> Result<String, String> {
    let tokens = tokens(source)?;
    let i = tokens
        .windows(3)
        .position(|w| w[0].word == "pub" && w[2].start == name_start)
        .ok_or_else(|| format!("expected a public declaration at byte {name_start}"))?;
    declaration(source, &tokens[i..])
}

fn line(tokens: &[Token<'_>]) -> String {
    let mut output = String::new();
    let mut previous = tokens[0].start;
    for token in tokens {
        if token.start != previous {
            output.push(' ');
        }
        output.push_str(token.word);
        previous = token.end;
    }
    output
}

fn declaration(source: &str, tokens: &[Token<'_>]) -> Result<String, String> {
    let kind = tokens[1].word;
    let mut depth = 0usize;
    for (i, token) in tokens.iter().enumerate() {
        match token.word {
            "{" => {
                if depth == 0 && matches!(kind, "fn" | "handler") {
                    // A refinement or a set of borrow sources can also start
                    // with a brace. Ask the parser whether the header is complete.
                    let mut input = parser_input(source, &tokens[1..i]);
                    input.push_str(" {}");
                    if let Ok(items) = syntax::parse_at(&input, tokens[1].start) {
                        let end = match items.as_slice() {
                            [Declaration::Function(f)] => f.header.span.end,
                            [Declaration::Handler { span, .. }] => span.end,
                            _ => return Err(format!("invalid header for {}", tokens[2].word)),
                        };
                        return Ok(line(&tokens[..tokens.partition_point(|t| t.end <= end)]));
                    }
                }
                depth += 1;
            }
            "}" => {
                depth = depth.checked_sub(1).ok_or("unexpected }")?;
                if depth == 0 {
                    match kind {
                        "enum" | "trait" | "effect" => return Ok(line(&tokens[..=i])),
                        "struct" => return record(source, &tokens[..=i]),
                        _ => {}
                    }
                }
            }
            ";" if depth == 0 && matches!(kind, "type" | "effects") => {
                return Ok(line(&tokens[..=i]));
            }
            _ => {}
        }
    }
    Err(format!("incomplete declaration of {}", tokens[2].word))
}

fn record(source: &str, tokens: &[Token<'_>]) -> Result<String, String> {
    let input = parser_input(source, &tokens[1..]);
    let declarations = syntax::parse_at(&input, tokens[1].start).map_err(|e| e.message)?;
    let [Declaration::Struct { fields, .. }] = declarations.as_slice() else {
        return Ok(line(tokens));
    };
    if fields.iter().all(|field| field.public) {
        return Ok(line(tokens));
    }
    let open = tokens.iter().position(|t| t.word == "{").unwrap();
    let mut output = line(&tokens[..open]);
    let public = fields
        .iter()
        .filter(|f| f.public)
        .map(|field| {
            let start = tokens.partition_point(|t| t.start < field.position) - 1;
            let end = tokens.partition_point(|t| t.end <= field.ty.span.end);
            line(&tokens[start..end])
        })
        .collect::<Vec<_>>();
    if !public.is_empty() {
        output.push_str(&format!(" {{ {} }}", public.join(", ")));
    }
    Ok(output)
}

// As in module resolution, blank path prefixes and restricted visibility
// before parsing. Field spans still refer to the original source.
fn parser_input(source: &str, tokens: &[Token<'_>]) -> String {
    let start = tokens[0].start;
    let mut bytes = source.as_bytes()[start..tokens.last().unwrap().end].to_vec();
    for (i, window) in tokens.windows(3).enumerate() {
        if window[1].word == ":" && window[2].word == ":" {
            bytes[window[0].start - start..window[2].end - start].fill(b' ');
        } else if window[0].word == "pub"
            && window[1].word == "("
            && let Some(close) = tokens[i..].iter().find(|t| t.word == ")")
        {
            bytes[window[0].start - start..close.end - start].fill(b' ');
        }
    }
    String::from_utf8(bytes).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_items_keep_refinements_callbacks_and_effects() {
        assert_eq!(
            library("std::fs::readInto").unwrap(),
            "std::fs::readInto\tpub fn readInto<S>(file: &mut ReadFile<S>, dest: &mut [u8]) -> Result<{ n: usize | n <= dest.len() }, ReadError> needs FsRead<S>\n"
        );
        assert_eq!(
            library("std::fs::walk::walkTree").unwrap(),
            "std::fs::walk::walkTree\tpub fn walkTree<E: NoRaise>(storage: &mut [u8], visit: fn(Bytes, EntryKind) -> Bool needs E) -> Result<Bool, ListError> needs FsList, FsInspect, FsOpenRead, Stall, E\n"
        );
    }

    #[test]
    fn modules_list_direct_children_and_items_in_path_order() {
        let std = library("std").unwrap();
        assert!(std.lines().any(|line| line == "std::fs\tmodule"));
        assert!(!std.contains("std::fs::"));
        let fs = library("std::fs").unwrap();
        assert!(fs.lines().is_sorted());
        assert!(fs.contains("std::fs::walk\tmodule\n"));
        assert!(fs.contains(&library("std::fs::readInto").unwrap()));
        assert!(fs.contains("std::fs::FsRead\tbuiltin\n"));
        assert_eq!(
            library("std::fs::readDir").unwrap(),
            "std::fs::readDir\tbuiltin\n"
        );
        assert!(library("std::fs::walk::entryKind").is_err());
        assert!(library("std::f").is_err());
    }

    #[test]
    fn module_entries_match_individual_source_declarations() {
        for source in SOURCES {
            let listing = library(source.module).unwrap();
            for name in source.exports {
                let path = format!("{}::{name}", source.module);
                let item = library(&path).unwrap();
                assert!(item.starts_with(&format!("{path}\tpub ")), "{item}");
                assert!(listing.contains(&item), "{item}");
            }
        }
    }

    #[test]
    fn types_show_the_public_contract() {
        assert_eq!(
            library("std::fs::walk::EntryKind").unwrap(),
            "std::fs::walk::EntryKind\tpub enum EntryKind { Directory, File, Link, Other, Vanished }\n"
        );
        assert!(
            library("std::net::StreamInput")
                .unwrap()
                .contains("fn read(stream: &TcpStream")
        );
        assert_eq!(
            library("std::net::DeadlineReads").unwrap(),
            "std::net::DeadlineReads\tpub handler DeadlineReads(deadline: &ReadDeadline) implements StreamInput\n"
        );
        assert_eq!(
            library("std::board::chipA::Lamp").unwrap(),
            "std::board::chipA::Lamp\tpub struct Lamp\n"
        );
    }

    #[test]
    fn package_offset_selects_original_names_and_borrow_clauses() {
        let source = "pub fn view() -> Unit {}\nmod nested { // π\n\
            pub fn view(a: Bytes, b: Bytes) -> crate::View only { part }\n\
            from {a, b} needs io::Read forbids Suspend { use crate::helper; helper() } }";
        assert_eq!(
            signature(source, source.rfind("view").unwrap()).unwrap(),
            "pub fn view(a: Bytes, b: Bytes) -> crate::View only { part } from {a, b} needs io::Read forbids Suspend"
        );
    }

    #[test]
    fn package_struct_hides_private_and_restricted_fields() {
        let source =
            "pub struct View { private: Bool, pub data: bytes::Data, pub(crate) size: usize }";
        assert_eq!(
            signature(source, source.find("View").unwrap()).unwrap(),
            "pub struct View { pub data: bytes::Data }"
        );
    }
}
