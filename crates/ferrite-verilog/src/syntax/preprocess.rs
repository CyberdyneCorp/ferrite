//! Directives: macros, conditions and included files.

use ferrite_base::{Diagnostic, Diagnostics, Interner, SourceMap, Span, Symbol};
use rustc_hash::FxHashMap;

use super::lexer::Lexer;
use super::token::{Token, TokenKind, p};

/// Included files inside included files.
const MAX_INCLUDES: usize = 64;
/// Macros inside macros.
const MAX_EXPANSIONS: usize = 128;
/// Tokens of a design, to stop macros that grow without bound.
const MAX_TOKENS: usize = 200_000_000;

type Result<T> = std::result::Result<T, Diagnostic>;

#[derive(Clone)]
struct Macro {
    /// Names and default values, or `None` for a macro without parentheses.
    parameters: Option<Vec<(Symbol, Option<Vec<Token>>)>>,
    body: Vec<Token>,
}

/// A level of `` `ifdef ``.
struct Condition {
    /// Whether the code around it is read.
    outer: bool,
    /// Whether a branch was already read.
    taken: bool,
    /// Whether this branch is read.
    active: bool,
    span: Span,
}

/// Finds the text of an included file.
pub(crate) type Include<'a> = dyn Fn(&str) -> Option<String> + 'a;

pub(crate) struct Preprocessor<'a> {
    pub(crate) names: Interner,
    pub(crate) sources: SourceMap,
    include: &'a Include<'a>,
    macros: FxHashMap<Symbol, Macro>,
    conditions: Vec<Condition>,
    out: Vec<Token>,
    /// Whether the text that is read now is SystemVerilog.
    system: bool,
}

impl<'a> Preprocessor<'a> {
    pub(crate) fn new(names: Interner, include: &'a Include<'a>) -> Self {
        Self {
            names,
            sources: SourceMap::default(),
            include,
            macros: FxHashMap::default(),
            conditions: Vec::new(),
            out: Vec::new(),
            system: false,
        }
    }

    /// Defines a macro as if by `` `define ``.
    pub(crate) fn define(
        &mut self,
        name: &str,
        value: &str,
        system: bool,
        problems: &mut Diagnostics,
    ) {
        let text = format!("`define {name} {value}\n");
        self.file("<command line>", text, system, problems);
    }

    /// Reads a file. Macros stay defined for the next one.
    /// `system` tells whether it is SystemVerilog, and so are the files that it includes.
    pub(crate) fn file(
        &mut self,
        name: &str,
        text: String,
        system: bool,
        problems: &mut Diagnostics,
    ) {
        if let Err(problem) = self.read(name, text, system, 0) {
            problems.push(problem);
        }
        if let Some(open) = self.conditions.first() {
            problems.error(open.span, "condition without `endif");
        }
        self.conditions.clear();
    }

    /// The tokens of all files.
    pub(crate) fn finish(mut self) -> (Vec<Token>, Interner, SourceMap) {
        let span = self.out.last().map_or(Span::default(), |token| token.span);
        self.out.push(Token { kind: TokenKind::End, span });
        (self.out, self.names, self.sources)
    }

    fn active(&self) -> bool {
        self.conditions.last().is_none_or(|condition| condition.active)
    }

    fn read(&mut self, name: &str, text: String, system: bool, depth: usize) -> Result<()> {
        let Some((text, base)) = self.sources.add(name, text) else {
            return Err(Diagnostic::error(Span::default(), "the source is larger than 4 GiB"));
        };
        self.system = system;
        let mut lexer = Lexer::new(text, base, system);
        loop {
            let token = match lexer.next(&mut self.names, false) {
                Ok(token) => token,
                Err(_) if !self.active() => continue,
                Err(problem) => return Err(problem),
            };
            match token.kind {
                TokenKind::End => return Ok(()),
                TokenKind::Directive(name) => {
                    self.directive(&mut lexer, name, token.span, depth)?
                }
                _ if self.active() => self.emit(token)?,
                _ => {}
            }
        }
    }

    fn emit(&mut self, token: Token) -> Result<()> {
        if self.out.len() >= MAX_TOKENS {
            return Err(Diagnostic::error(token.span, "the source has too many tokens"));
        }
        self.out.push(token);
        Ok(())
    }

    fn directive(
        &mut self,
        lexer: &mut Lexer,
        name: Symbol,
        span: Span,
        depth: usize,
    ) -> Result<()> {
        let text = self.names.name(name).to_owned();
        let subject = if takes_name(&text) { Some(self.macro_name(lexer, span)?) } else { None };
        if self.condition(&text, subject, span)? || !self.active() {
            return Ok(());
        }
        match text.as_str() {
            "undefineall" => {
                self.macros.clear();
                Ok(())
            }
            "define" => self.read_define(lexer, span),
            "undef" => {
                let name = self.macro_name(lexer, span)?;
                self.macros.remove(&name);
                Ok(())
            }
            "include" => self.read_include(lexer, span, depth),
            "timescale"
            | "celldefine"
            | "endcelldefine"
            | "resetall"
            | "line"
            | "pragma"
            | "begin_keywords"
            | "end_keywords"
            | "nounconnected_drive"
            | "default_decay_time"
            | "default_trireg_strength" => self.rest_of_line(lexer).map(|_| ()),
            "default_nettype" => self.default_nettype(lexer, span),
            "__FILE__" | "__LINE__" => self.emit_place(&text, span),
            _ => {
                let arguments = self.arguments(lexer, name, span)?;
                self.expand(name, arguments, span, 0)
            }
        }
    }

    /// The name of the file or the number of the line.
    fn emit_place(&mut self, what: &str, span: Span) -> Result<()> {
        let place = self.sources.locate(span.lo);
        let (file, line) =
            place.map_or((String::new(), 0), |place| (place.file.to_owned(), place.line));
        let kind = if what == "__FILE__" {
            TokenKind::Text(self.names.intern(&file))
        } else {
            TokenKind::Decimal(self.names.intern(&line.to_string()))
        };
        self.emit(Token { kind, span })
    }

    /// Passes the directive on to the parser, as a token of its own before the kind of net.
    fn default_nettype(&mut self, lexer: &mut Lexer, span: Span) -> Result<()> {
        let line = self.rest_of_line(lexer)?;
        let word = line.first().map(|token| token.kind);
        let none = match word {
            Some(TokenKind::Name(name)) if self.names.name(name) == "none" => true,
            Some(TokenKind::Keyword(_)) => false,
            _ => return Err(Diagnostic::error(span, "expected a kind of net or none")),
        };
        let kind = TokenKind::Directive(self.names.intern(if none { "none" } else { "wire" }));
        self.emit(Token { kind, span })
    }

    /// Handles directives that choose which lines are read. Returns whether this was one.
    fn condition(&mut self, text: &str, name: Option<Symbol>, span: Span) -> Result<bool> {
        let defined = name.is_some_and(|name| self.macros.contains_key(&name));
        match text {
            "ifdef" | "ifndef" => {
                let outer = self.active();
                let holds = defined == (text == "ifdef");
                self.conditions.push(Condition {
                    outer,
                    taken: holds,
                    active: outer && holds,
                    span,
                });
            }
            "elsif" => self.next_branch(defined, text, span)?,
            "else" => self.next_branch(true, text, span)?,
            "endif" => {
                if self.conditions.pop().is_none() {
                    return Err(Diagnostic::error(span, "`endif without `ifdef"));
                }
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    fn next_branch(&mut self, holds: bool, text: &str, span: Span) -> Result<()> {
        let Some(condition) = self.conditions.last_mut() else {
            return Err(Diagnostic::error(span, format!("`{text} without `ifdef")));
        };
        condition.active = condition.outer && !condition.taken && holds;
        condition.taken |= holds;
        Ok(())
    }

    fn macro_name(&mut self, lexer: &mut Lexer, span: Span) -> Result<Symbol> {
        match lexer.next(&mut self.names, false)?.kind {
            TokenKind::Name(name) | TokenKind::Keyword(name) => Ok(name),
            _ => Err(Diagnostic::error(span, "expected a name after the directive")),
        }
    }

    fn rest_of_line(&mut self, lexer: &mut Lexer) -> Result<Vec<Token>> {
        let mut tokens = Vec::new();
        loop {
            let token = lexer.next(&mut self.names, true)?;
            if matches!(token.kind, TokenKind::Newline | TokenKind::End) {
                return Ok(tokens);
            }
            tokens.push(token);
        }
    }

    fn read_include(&mut self, lexer: &mut Lexer, span: Span, depth: usize) -> Result<()> {
        let line = self.rest_of_line(lexer)?;
        let Some(TokenKind::Text(path)) = line.first().map(|token| token.kind) else {
            return Err(Diagnostic::error(span, "expected a file name in quotes"));
        };
        if depth >= MAX_INCLUDES {
            return Err(Diagnostic::error(span, "included files are nested too deeply"));
        }
        let path = self.names.name(path).to_owned();
        let Some(text) = (self.include)(&path) else {
            return Err(Diagnostic::error(span, format!("cannot find the file {path:?}")));
        };
        let outer = self.system;
        self.read(&path, text, outer || is_system(&path), depth + 1)?;
        self.system = outer;
        Ok(())
    }

    fn read_define(&mut self, lexer: &mut Lexer, span: Span) -> Result<()> {
        let line = self.rest_of_line(lexer)?;
        let Some((first, rest)) = line.split_first() else {
            return Err(Diagnostic::error(span, "expected a name after `define"));
        };
        let (TokenKind::Name(name) | TokenKind::Keyword(name)) = first.kind else {
            return Err(Diagnostic::error(first.span, "expected a name after `define"));
        };
        // Only a parenthesis right after the name starts a list of parameters.
        let list = rest.first().is_some_and(|next| is(next, "(") && next.span.lo == first.span.hi);
        let (parameters, body) = if list {
            let (parameters, used) = read_parameters(&rest[1..], first.span)?;
            (Some(parameters), rest[1 + used..].to_vec())
        } else {
            (None, rest.to_vec())
        };
        self.macros.insert(name, Macro { parameters, body });
        Ok(())
    }

    /// Reads the arguments of a macro from the file, if it takes any.
    fn arguments(
        &mut self,
        lexer: &mut Lexer,
        name: Symbol,
        span: Span,
    ) -> Result<Vec<Vec<Token>>> {
        if self.find_macro(name, span)?.parameters.is_none() {
            return Ok(Vec::new());
        }
        let mut tokens = Vec::new();
        let mut depth = 0usize;
        loop {
            let token = lexer.next(&mut self.names, false)?;
            if matches!(token.kind, TokenKind::End) || tokens.is_empty() && !is(&token, "(") {
                return Err(Diagnostic::error(span, "this macro needs arguments"));
            }
            depth = nest(depth, &token);
            tokens.push(token);
            if depth == 0 {
                return Ok(split_arguments(&tokens).0);
            }
        }
    }

    fn find_macro(&self, name: Symbol, span: Span) -> Result<&Macro> {
        self.macros.get(&name).ok_or_else(|| {
            let name = self.names.name(name);
            Diagnostic::error(span, format!("unknown directive or macro `{name}"))
        })
    }

    fn expand(
        &mut self,
        name: Symbol,
        arguments: Vec<Vec<Token>>,
        span: Span,
        depth: usize,
    ) -> Result<()> {
        if depth >= MAX_EXPANSIONS {
            return Err(Diagnostic::error(span, "macros are nested too deeply"));
        }
        let parts = bind(self.find_macro(name, span)?, arguments, span)?;
        let body = self.join(parts, span)?;
        let mut at = 0;
        while let Some(token) = body.get(at) {
            at += 1;
            let TokenKind::Directive(inner) = token.kind else {
                // Problems are shown where the macro is used.
                if self.active() {
                    self.emit(Token { kind: token.kind, span })?;
                }
                continue;
            };
            let text = self.names.name(inner).to_owned();
            let subject = if takes_name(&text) {
                at += 1;
                match body.get(at - 1).map(|token| token.kind) {
                    Some(TokenKind::Name(name) | TokenKind::Keyword(name)) => Some(name),
                    _ => return Err(Diagnostic::error(span, "expected a name after `ifdef")),
                }
            } else {
                None
            };
            if self.condition(&text, subject, span)? || !self.active() {
                continue;
            }
            if matches!(text.as_str(), "__FILE__" | "__LINE__") {
                self.emit_place(&text, span)?;
                continue;
            }
            let mut arguments = Vec::new();
            if self.find_macro(inner, span)?.parameters.is_some() {
                if !body.get(at).is_some_and(|next| is(next, "(")) {
                    return Err(Diagnostic::error(span, "a macro inside needs arguments"));
                }
                let used;
                (arguments, used) = split_arguments(&body[at..]);
                at += used;
            }
            self.expand(inner, arguments, span, depth + 1)?;
        }
        Ok(())
    }

    /// Joins the tokens around a pair of backticks, and makes texts of what stands between quotes
    /// with backticks.
    fn join(&mut self, tokens: Vec<Token>, span: Span) -> Result<Vec<Token>> {
        let mut out: Vec<Token> = Vec::with_capacity(tokens.len());
        let mut tokens = tokens.into_iter();
        while let Some(token) = tokens.next() {
            if token.kind == TokenKind::Quote {
                let inside: Vec<_> =
                    tokens.by_ref().take_while(|token| token.kind != TokenKind::Quote).collect();
                let text = self.text_of(&inside);
                out.push(Token { kind: TokenKind::Text(self.names.intern(&text)), span });
            } else if is(&token, "``") {
                let Some(next) = tokens.next() else { break };
                let pair: Vec<_> = out.pop().into_iter().chain([next]).collect();
                let text: String = pair.iter().map(|&one| self.text_of(&[one])).collect();
                let mut lexer = Lexer::new(text.as_str().into(), 0, self.system);
                let joined = lexer.next(&mut self.names, false)?;
                if lexer.next(&mut self.names, false)?.kind != TokenKind::End {
                    let message = format!("`{text}` is not one word");
                    return Err(Diagnostic::error(span, message));
                }
                out.push(Token { kind: joined.kind, span });
            } else {
                out.push(token);
            }
        }
        Ok(out)
    }

    /// Tokens as text, with a blank where the source has one.
    fn text_of(&self, tokens: &[Token]) -> String {
        let mut text = String::new();
        for (at, token) in tokens.iter().enumerate() {
            if at > 0 && tokens[at - 1].span.hi < token.span.lo {
                text.push(' ');
            }
            match token.kind {
                TokenKind::Directive(_) => text.push('`'),
                TokenKind::Based { .. } => text.push('\''),
                _ => {}
            }
            match token.kind {
                TokenKind::Based { base, signed, digits } => {
                    text.push_str(if signed { "s" } else { "" });
                    text.push(char::from(base));
                    text.push_str(self.names.name(digits));
                }
                TokenKind::Fill(digit) => text.extend(['\'', char::from(digit)]),
                TokenKind::Punct(punct) => text.push_str(&punct.text()),
                kind => text.push_str(kind.symbol().map_or("", |name| self.names.name(name))),
            }
        }
        text
    }
}

/// Whether a file name is one of SystemVerilog.
pub(crate) fn is_system(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.ends_with(".sv") || name.ends_with(".svh")
}

/// Whether a directive tests the name that follows.
fn takes_name(directive: &str) -> bool {
    matches!(directive, "ifdef" | "ifndef" | "elsif")
}

fn is(token: &Token, text: &str) -> bool {
    token.kind == TokenKind::Punct(p(text))
}

fn nest(depth: usize, token: &Token) -> usize {
    if ["(", "[", "{", "'{"].iter().any(|open| is(token, open)) {
        depth + 1
    } else if [")", "]", "}"].iter().any(|close| is(token, close)) {
        depth.saturating_sub(1)
    } else {
        depth
    }
}

/// Splits `(a, b) ...` at its commas. Returns the parts and the number of tokens up to `)`.
fn split_arguments(tokens: &[Token]) -> (Vec<Vec<Token>>, usize) {
    let mut parts = vec![Vec::new()];
    let mut depth = 0;
    for (at, token) in tokens.iter().enumerate() {
        depth = nest(depth, token);
        if depth == 0 {
            return (parts, at + 1);
        }
        if depth == 1 && is(token, ",") {
            parts.push(Vec::new());
        } else if let Some(part) = parts.last_mut().filter(|_| at > 0) {
            part.push(*token);
        }
    }
    (parts, tokens.len())
}

/// Parameters of a macro, with their default texts.
type Parameters = Vec<(Symbol, Option<Vec<Token>>)>;

fn read_parameters(tokens: &[Token], span: Span) -> Result<(Parameters, usize)> {
    let mut parameters: Parameters = Vec::new();
    let mut depth = 1;
    let mut fresh = true;
    for (at, token) in tokens.iter().enumerate() {
        depth = nest(depth, token);
        if depth == 0 {
            return Ok((parameters, at + 1));
        }
        match (token.kind, parameters.last_mut()) {
            (TokenKind::Name(name), _) if fresh => {
                parameters.push((name, None));
                fresh = false;
            }
            _ if depth == 1 && is(token, ",") && !fresh => fresh = true,
            (_, Some((_, default @ None))) if is(token, "=") && !fresh => {
                *default = Some(Vec::new());
            }
            (_, Some((_, Some(default)))) if !fresh => default.push(*token),
            _ => return Err(Diagnostic::error(token.span, "expected the name of a parameter")),
        }
    }
    Err(Diagnostic::error(span, "list of parameters without )"))
}

/// Puts arguments in place of the parameters in the body of a macro.
fn bind(definition: &Macro, arguments: Vec<Vec<Token>>, span: Span) -> Result<Vec<Token>> {
    let Some(parameters) = &definition.parameters else { return Ok(definition.body.clone()) };
    let none = arguments.len() == 1 && arguments[0].is_empty() && parameters.is_empty();
    if arguments.len() > parameters.len() && !none {
        return Err(Diagnostic::error(span, "too many arguments for this macro"));
    }
    let mut values = FxHashMap::default();
    for (at, (name, default)) in parameters.iter().enumerate() {
        let given = arguments.get(at).filter(|given| !given.is_empty() || default.is_none());
        let Some(value) = given.or(default.as_ref()) else {
            return Err(Diagnostic::error(span, "too few arguments for this macro"));
        };
        values.insert(*name, value);
    }
    let mut out = Vec::new();
    let mut empty = false;
    for token in &definition.body {
        if is(token, "``") && empty {
            // Nothing stands before it, so the next token stays as it is.
            empty = false;
            continue;
        }
        empty = false;
        match token.kind {
            TokenKind::Name(name) if values.contains_key(&name) => {
                empty = values[&name].is_empty();
                if empty && out.last().is_some_and(|last| is(last, "``")) {
                    out.pop();
                }
                out.extend(values[&name]);
            }
            _ => out.push(*token),
        }
    }
    Ok(out)
}
