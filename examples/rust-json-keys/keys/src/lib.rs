use hifijson::{
    token::Lex,
    value::{parse_bounded, Value},
    SliceLexer,
};
use std::collections::HashSet;

pub fn duplicate_keys(input: &[u8]) -> Result<u32, u32> {
    if input.len() > u32::MAX as usize {
        return Err(u32::MAX);
    }
    let mut lexer = SliceLexer::new(input);
    let value = lexer
        .exactly_one(Lex::ws_peek, |next, lexer| parse_bounded(32, next, lexer))
        .map_err(|_| (input.len() - lexer.as_slice().len()) as u32)?;
    let Value::Object(entries) = value else {
        return Err(0);
    };
    let mut seen = HashSet::new();
    let mut duplicates = 0;
    for (key, _) in entries {
        if !seen.insert(key) {
            duplicates += 1;
        }
    }
    Ok(duplicates)
}
