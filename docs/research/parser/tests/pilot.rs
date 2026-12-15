use lalrpop_util::{ParseError, lexer::Token};
use std::ops::Range;

lalrpop_util::lalrpop_mod!(pilot);

type Error<'a> = ParseError<usize, Token<'a>, &'static str>;

#[derive(Default)]
struct Events<'a> {
    functions: Vec<Range<usize>>,
    questions: Vec<(Range<usize>, Range<usize>)>,
    errors: Vec<Error<'a>>,
}

const GREP: &str = include_str!("../../complexity/grep-before-semicolons.txt");

fn matcher() -> &'static str {
    &GREP[GREP.find("fn report(").unwrap()..]
}

fn parse(source: &str) -> Result<Events<'_>, Error<'_>> {
    let mut events = Events::default();
    pilot::FileParser::new().parse(&mut events, source)?;
    Ok(events)
}

fn names<'a>(source: &'a str, events: &Events<'_>) -> Vec<&'a str> {
    events
        .functions
        .iter()
        .map(|r| &source[r.clone()])
        .collect()
}

#[test]
fn locate_functions_and_propagation_in_both_examples() {
    for (source, expected) in [
        (
            GREP,
            &[
                "main",
                "fail",
                "validPattern",
                "search",
                "report",
                "matches",
            ][..],
        ),
        (matcher(), &["report", "matches"]),
    ] {
        let events = parse(source).unwrap();
        assert!(events.errors.is_empty(), "{:?}", events.errors);
        assert_eq!(names(source, &events), expected);
        let questions: Vec<_> = source.match_indices('?').map(|(i, _)| i..i + 1).collect();
        let marks: Vec<_> = events
            .questions
            .iter()
            .map(|(_, mark)| mark.clone())
            .collect();
        assert_eq!(marks, questions);
        let (operand, _) = events.questions.last().unwrap();
        assert_eq!(&source[operand.clone()], "Output.line(line)");
    }
}

#[test]
fn keep_the_next_function_after_two_broken_statements() {
    let source = matcher().replace("Output.line(line)?", "let n =\n    Output.line(line?");
    let events = parse(&source).unwrap();
    assert_eq!(names(&source, &events), ["report", "matches"]);
    assert_eq!(events.errors.len(), 2);
    for (error, line) in events.errors.iter().zip(["let n =", "Output.line(line?"]) {
        let ParseError::UnrecognizedToken {
            token: (start, _, end),
            ..
        } = error
        else {
            panic!("{error}");
        };
        assert_eq!(&source[*start..*end], "\n");
        assert!(source[..*start].ends_with(line));
    }
}

#[test]
fn line_breaks_separate_statements_in_the_probe() {
    for edit in [
        "Output.line(line)\n    ?\n    Ok(true)",
        "Output.line(line)? Ok(true)",
    ] {
        let source = matcher().replace("Output.line(line)?\n    Ok(true)", edit);
        let events = parse(&source).unwrap();
        assert_eq!(events.errors.len(), 1);
    }
}

#[test]
fn an_unknown_character_stops_the_builtin_lexer() {
    let source = matcher().replace("Output.line(line)?", "Output.line(line)@");
    assert!(
        matches!(parse(&source), Err(ParseError::InvalidToken { location }) if source[location..].starts_with('@'))
    );
}
