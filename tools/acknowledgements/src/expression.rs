//! A package's licence as its manifest states it: an SPDX expression (`MIT OR Apache-2.0`,
//! `(MIT OR Apache-2.0) AND Unicode-3.0`, `Apache-2.0 WITH LLVM-exception`), with the older `/`
//! for `OR` that some manifests still use. `choose` picks the licences the app takes a package
//! under: every side of an `AND`, and one side of an `OR`.

use std::fmt;

/// One licence, with the exception it is granted under, if any.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Licence {
    pub id: String,
    pub exception: Option<String>,
}

impl fmt::Display for Licence {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.exception {
            Some(exception) => write!(formatter, "{} WITH {exception}", self.id),
            None => formatter.write_str(&self.id),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Expression {
    Licence(Licence),
    /// Every one applies.
    All(Vec<Expression>),
    /// Any one may be chosen.
    Any(Vec<Expression>),
}

/// The order an `OR` is chosen in, among sides that all ship their text: Apache-2.0 first, as
/// Northroom itself is, which also grants its patents; then MIT, and the other short permissive
/// licences. A licence not named here comes after them.
const PREFERENCE: [&str; 13] = [
    "Apache-2.0",
    "MIT",
    "BSD-3-Clause",
    "BSD-2-Clause",
    "ISC",
    "Zlib",
    "Unicode-3.0",
    "BSL-1.0",
    "MIT-0",
    "0BSD",
    "Unlicense",
    "CC0-1.0",
    "MPL-2.0",
];

#[derive(Clone, Debug, PartialEq, Eq)]
enum Token {
    Open,
    Close,
    And,
    Or,
    With,
    Word(String),
}

/// Splits an expression into its words and brackets; `/` is the older `OR`.
fn tokens(text: &str) -> Vec<Token> {
    text.replace('(', " ( ")
        .replace(')', " ) ")
        .replace('/', " OR ")
        .split_whitespace()
        .map(|word| match word.to_ascii_uppercase().as_str() {
            "(" => Token::Open,
            ")" => Token::Close,
            "AND" => Token::And,
            "OR" => Token::Or,
            "WITH" => Token::With,
            _ => Token::Word(word.to_owned()),
        })
        .collect()
}

/// Reads `text` as an SPDX licence expression.
pub fn parse_expression(text: &str) -> Result<Expression, String> {
    let tokens = tokens(text);
    let mut at = 0;
    let expression = parse_any(&tokens, &mut at)?;
    match tokens.get(at) {
        None => Ok(expression),
        Some(token) => Err(format!("{token:?} where the expression should end")),
    }
}

fn parse_any(tokens: &[Token], at: &mut usize) -> Result<Expression, String> {
    let mut sides = vec![parse_all(tokens, at)?];
    while tokens.get(*at) == Some(&Token::Or) {
        *at += 1;
        sides.push(parse_all(tokens, at)?);
    }
    Ok(joined(sides, Expression::Any))
}

fn parse_all(tokens: &[Token], at: &mut usize) -> Result<Expression, String> {
    let mut sides = vec![parse_one(tokens, at)?];
    while tokens.get(*at) == Some(&Token::And) {
        *at += 1;
        sides.push(parse_one(tokens, at)?);
    }
    Ok(joined(sides, Expression::All))
}

/// One side alone, or the sides joined.
fn joined(mut sides: Vec<Expression>, join: fn(Vec<Expression>) -> Expression) -> Expression {
    if sides.len() == 1 {
        sides.remove(0)
    } else {
        join(sides)
    }
}

/// A licence with its exception, or a bracketed expression.
fn parse_one(tokens: &[Token], at: &mut usize) -> Result<Expression, String> {
    let token = tokens.get(*at).cloned();
    *at += 1;
    match token {
        Some(Token::Open) => {
            let inner = parse_any(tokens, at)?;
            if tokens.get(*at) != Some(&Token::Close) {
                return Err("a bracket that is not closed".to_owned());
            }
            *at += 1;
            Ok(inner)
        }
        Some(Token::Word(id)) => Ok(Expression::Licence(Licence {
            id,
            exception: parse_exception(tokens, at)?,
        })),
        Some(other) => Err(format!("{other:?} where a licence should be")),
        None => Err("nothing where a licence should be".to_owned()),
    }
}

fn parse_exception(tokens: &[Token], at: &mut usize) -> Result<Option<String>, String> {
    if tokens.get(*at) != Some(&Token::With) {
        return Ok(None);
    }
    *at += 1;
    match tokens.get(*at) {
        Some(Token::Word(exception)) => {
            *at += 1;
            Ok(Some(exception.clone()))
        }
        _ => Err("WITH and no exception after it".to_owned()),
    }
}

/// Where `licence` comes in `PREFERENCE`. An exception puts it after the plain licence.
fn rank(licence: &Licence) -> usize {
    let plain = PREFERENCE
        .iter()
        .position(|id| *id == licence.id)
        .unwrap_or(PREFERENCE.len());
    plain * 2 + usize::from(licence.exception.is_some())
}

/// The licences the app takes a package under: every side of an `AND`; of an `OR`, the side
/// whose licences all ship their text (`ships_text`), else the one with fewest missing, then the
/// first by `PREFERENCE`, then the first written.
pub fn choose(expression: &Expression, ships_text: &dyn Fn(&Licence) -> bool) -> Vec<Licence> {
    match expression {
        Expression::Licence(licence) => vec![licence.clone()],
        Expression::All(sides) => sides
            .iter()
            .flat_map(|side| choose(side, ships_text))
            .collect(),
        Expression::Any(sides) => sides
            .iter()
            .map(|side| choose(side, ships_text))
            .min_by_key(|chosen| {
                let missing = chosen.iter().filter(|licence| !ships_text(licence)).count();
                let best = chosen.iter().map(rank).min().unwrap_or(usize::MAX);
                (missing, best)
            })
            .unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn licence(id: &str) -> Licence {
        Licence {
            id: id.to_owned(),
            exception: None,
        }
    }

    fn ids(chosen: &[Licence]) -> Vec<String> {
        chosen.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn an_or_is_taken_under_apache_when_both_ship_their_text() {
        let expression = parse_expression("MIT OR Apache-2.0").unwrap();
        assert_eq!(ids(&choose(&expression, &|_| true)), ["Apache-2.0"]);
    }

    #[test]
    fn an_or_is_taken_under_the_licence_whose_text_ships() {
        let expression = parse_expression("Apache-2.0 OR MIT").unwrap();
        let only_mit = |licence: &Licence| licence.id == "MIT";
        assert_eq!(ids(&choose(&expression, &only_mit)), ["MIT"]);
    }

    #[test]
    fn the_older_slash_is_an_or() {
        let expression = parse_expression("MIT/Apache-2.0").unwrap();
        assert_eq!(
            expression,
            Expression::Any(vec![
                Expression::Licence(licence("MIT")),
                Expression::Licence(licence("Apache-2.0")),
            ])
        );
    }

    #[test]
    fn every_side_of_an_and_is_taken() {
        let expression = parse_expression("(MIT OR Apache-2.0) AND Unicode-3.0").unwrap();
        assert_eq!(
            ids(&choose(&expression, &|_| true)),
            ["Apache-2.0", "Unicode-3.0"]
        );
    }

    #[test]
    fn and_binds_closer_than_or() {
        let expression = parse_expression("ISC AND MIT OR Apache-2.0").unwrap();
        let none = |_: &Licence| false;
        assert_eq!(ids(&choose(&expression, &none)), ["Apache-2.0"]);
    }

    #[test]
    fn an_exception_is_kept_and_comes_after_its_plain_licence() {
        let expression =
            parse_expression("Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT").unwrap();
        assert_eq!(ids(&choose(&expression, &|_| true)), ["Apache-2.0"]);
        let alone = parse_expression("Apache-2.0 WITH LLVM-exception").unwrap();
        assert_eq!(
            ids(&choose(&alone, &|_| true)),
            ["Apache-2.0 WITH LLVM-exception"]
        );
    }

    #[test]
    fn a_broken_expression_is_refused() {
        assert!(parse_expression("(MIT OR Apache-2.0").is_err());
        assert!(parse_expression("MIT OR").is_err());
        assert!(parse_expression("Apache-2.0 WITH").is_err());
    }
}
