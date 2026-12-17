#![no_std]

use hifijson::{str::LexAlloc, token::Lex, Error, Expect, SliceLexer};

pub fn errors(input: &[u8]) -> Result<u32, u32> {
    if input.len() > u32::MAX as usize {
        return Err(u32::MAX);
    }
    let mut lexer = SliceLexer::new(input);
    lexer
        .exactly_one(Lex::ws_peek, |next, lexer| {
            if next != b'[' {
                return Err(Error::Token(Expect::Value));
            }
            let mut count = 0u32;
            lexer.discarded().seq(b']', Lex::ws_peek, |next, lexer| {
                if next != b'"' {
                    return Err(Error::Token(Expect::String));
                }
                if lexer.discarded().str_string()?.starts_with("ERROR ") {
                    count += 1;
                }
                Ok(())
            })?;
            Ok(count)
        })
        .map_err(|_| (input.len() - lexer.as_slice().len()) as u32)
}
