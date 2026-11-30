//! The JSON half of vanilla `UnflattenTextComponentFix`.
//!
//! Before 1.21.5 banner names were JSON strings. Vanilla parses them with Gson's
//! lenient reader and converts the tree to NBT with DFU's `JsonOps`. Steel only
//! parses strict JSON: for strict input both readers agree, while input only the
//! lenient reader accepts is refused rather than guessed at.

use simdnbt::owned::{NbtCompound, NbtList, NbtTag};

use crate::datafix::FixError;

/// Gson `JsonReader.DEFAULT_NESTING_LIMIT`: deeper arrays and objects fail to parse.
const GSON_NESTING_LIMIT: usize = 255;
/// Length of Gson's `JsonReader` buffer; a number literal that fills it is read as text.
const GSON_BUFFER_LENGTH: usize = 1024;
/// Gson `NumberLimits.parseBigDecimal` rejects a `BigDecimal` scale this large.
const GSON_MAX_NUMBER_SCALE: i128 = 10_000;

/// Vanilla `UnflattenTextComponentFix.unflattenJson`.
///
/// JSON that Gson cannot parse, or that `JsonOps` cannot convert, falls back to
/// the raw string, which vanilla then reads as a plain text component.
pub(super) fn unflatten_json(json: &str) -> Result<NbtTag, FixError> {
    let raw = || NbtTag::String(json.into());
    let value = match Parser::new(json).parse_document() {
        Ok(Some(Json::Null) | None) | Err(ParseError::NestingLimit) => return Ok(raw()),
        Ok(Some(value)) => value,
        Err(ParseError::Syntax) => {
            return Err(FixError::Unsupported(
                "a banner name is not strict JSON; vanilla reads it with Gson's lenient \
                 parser, which Steel does not port"
                    .to_owned(),
            ));
        }
        Err(ParseError::LoneSurrogate) => {
            return Err(FixError::Unsupported(
                "a banner name escapes an unpaired UTF-16 surrogate, which Steel cannot \
                 represent"
                    .to_owned(),
            ));
        }
    };
    Ok(value.into_nbt().unwrap_or_else(raw))
}

/// A parsed JSON value; numbers keep their text, as Gson's `LazilyParsedNumber` does.
enum Json {
    Null,
    Bool(bool),
    Number(String),
    String(String),
    Array(Vec<Self>),
    Object(Vec<(String, Self)>),
}

impl Json {
    /// DFU `JsonOps.convertTo(NbtOps)`, or `None` where vanilla's conversion throws
    /// (a nested `null`, or a number Gson cannot turn into a `BigDecimal`).
    fn into_nbt(self) -> Option<NbtTag> {
        Some(match self {
            Self::Null => return None,
            Self::Bool(value) => NbtTag::Byte(i8::from(value)),
            Self::Number(token) => number_tag(&token)?,
            Self::String(value) => NbtTag::String(value.into()),
            Self::Array(elements) => NbtTag::List(NbtList::from(
                elements
                    .into_iter()
                    .map(Self::into_nbt)
                    .collect::<Option<Vec<_>>>()?,
            )),
            Self::Object(entries) => {
                let mut compound = NbtCompound::new();
                for (key, value) in entries {
                    let value = value.into_nbt()?;
                    while compound.remove(&key).is_some() {}
                    compound.insert(key, value);
                }
                NbtTag::Compound(compound)
            }
        })
    }
}

/// How Gson and `JsonOps` turn a number literal into NBT.
#[expect(
    clippy::float_cmp,
    reason = "JsonOps picks a float exactly when `(float) d == d`"
)]
fn number_tag(token: &str) -> Option<NbtTag> {
    if token.len() >= GSON_BUFFER_LENGTH || gson_reads_as_literal(token) {
        return Some(NbtTag::String(token.into()));
    }
    let decimal = Decimal::parse(token);
    if decimal.scale.abs() >= GSON_MAX_NUMBER_SCALE {
        return None;
    }
    if let Some(value) = decimal.exact_long() {
        return Some(narrowest_integer(value));
    }
    let double = token.parse::<f64>().ok()?;
    let float = double as f32;
    Some(if f64::from(float) == double {
        NbtTag::Float(float)
    } else {
        NbtTag::Double(double)
    })
}

/// Gson `JsonReader.peekNumber` accumulates the integer digits in a wrapping `long`
/// and treats the literal as text once that accumulator reads zero before a digit.
fn gson_reads_as_literal(token: &str) -> bool {
    let unsigned = token.strip_prefix('-').unwrap_or(token);
    let mut value: i64 = 0;
    for (index, digit) in unsigned
        .bytes()
        .take_while(u8::is_ascii_digit)
        .map(|digit| i64::from(digit - b'0'))
        .enumerate()
    {
        if index > 0 && value == 0 {
            return true;
        }
        value = value.wrapping_mul(10).wrapping_sub(digit);
    }
    false
}

/// DFU `JsonOps.convertTo`: `createByte`, `createShort`, `createInt` or `createLong`.
fn narrowest_integer(value: i64) -> NbtTag {
    if let Ok(byte) = i8::try_from(value) {
        NbtTag::Byte(byte)
    } else if let Ok(short) = i16::try_from(value) {
        NbtTag::Short(short)
    } else if let Ok(int) = i32::try_from(value) {
        NbtTag::Int(int)
    } else {
        NbtTag::Long(value)
    }
}

/// The parts of a strict JSON number that `BigDecimal` exposes.
struct Decimal {
    negative: bool,
    /// Integer and fraction digits, in order.
    digits: Vec<u8>,
    /// `BigDecimal.scale()`: fraction digits minus the exponent, saturated.
    scale: i128,
}

impl Decimal {
    fn parse(token: &str) -> Self {
        let negative = token.starts_with('-');
        let unsigned = token.trim_start_matches('-');
        let (mantissa, exponent) = unsigned
            .split_once(['e', 'E'])
            .map_or((unsigned, None), |(mantissa, exponent)| {
                (mantissa, Some(exponent))
            });
        let (integer, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
        let exponent = exponent.map_or(0, |exponent| {
            exponent
                .parse::<i128>()
                .unwrap_or(if exponent.starts_with('-') {
                    i128::MIN
                } else {
                    i128::MAX
                })
        });
        Self {
            negative,
            digits: integer
                .bytes()
                .chain(fraction.bytes())
                .map(|digit| digit - b'0')
                .collect(),
            scale: (fraction.len() as i128).saturating_sub(exponent),
        }
    }

    /// `BigDecimal.longValueExact()`, or `None` for fractions and values outside `long`.
    fn exact_long(&self) -> Option<i64> {
        let significant = self.digits.iter().skip_while(|&&digit| digit == 0).count();
        if significant == 0 {
            return Some(0);
        }
        let digits = &self.digits[self.digits.len() - significant..];
        let trailing_zeros = digits.iter().rev().take_while(|&&digit| digit == 0).count();
        let digits = &digits[..digits.len() - trailing_zeros];
        let scale = self.scale.checked_sub(trailing_zeros as i128)?;
        if scale > 0 {
            return None;
        }
        let shift = u32::try_from(-scale).ok()?;
        let mut magnitude: i128 = 0;
        for &digit in digits {
            magnitude = magnitude.checked_mul(10)?.checked_add(i128::from(digit))?;
        }
        magnitude = magnitude.checked_mul(10_i128.checked_pow(shift)?)?;
        i64::try_from(if self.negative { -magnitude } else { magnitude }).ok()
    }
}

/// Why strict parsing failed.
enum ParseError {
    /// Not strict JSON; Gson's lenient reader may still accept it.
    Syntax,
    /// Deeper than Gson's nesting limit, so Gson fails too.
    NestingLimit,
    /// A `\u` escape left an unpaired surrogate.
    LoneSurrogate,
}

/// A strict RFC 8259 parser that also accepts the raw control characters Gson allows in strings.
struct Parser<'a> {
    input: &'a str,
    position: usize,
    depth: usize,
}

impl<'a> Parser<'a> {
    const fn new(input: &'a str) -> Self {
        Self {
            input,
            position: 0,
            depth: 0,
        }
    }

    /// The document's single value, or `None` when it is only whitespace (Gson's `JsonNull`).
    fn parse_document(mut self) -> Result<Option<Json>, ParseError> {
        self.skip_whitespace();
        if self.peek().is_none() {
            return Ok(None);
        }
        let value = self.parse_value()?;
        self.skip_whitespace();
        if self.peek().is_some() {
            return Err(ParseError::Syntax);
        }
        Ok(Some(value))
    }

    fn peek(&self) -> Option<char> {
        self.input[self.position..].chars().next()
    }

    fn bump(&mut self) -> Option<char> {
        let character = self.peek()?;
        self.position += character.len_utf8();
        Some(character)
    }

    fn expect(&mut self, expected: char) -> Result<(), ParseError> {
        if self.bump() == Some(expected) {
            Ok(())
        } else {
            Err(ParseError::Syntax)
        }
    }

    fn skip_whitespace(&mut self) {
        while matches!(self.peek(), Some(' ' | '\t' | '\n' | '\r')) {
            self.position += 1;
        }
    }

    fn parse_value(&mut self) -> Result<Json, ParseError> {
        match self.peek() {
            Some('{') => self
                .parse_container('}', Self::parse_entry)
                .map(Json::Object),
            Some('[') => self
                .parse_container(']', Self::parse_value)
                .map(Json::Array),
            Some('"') => self.parse_string().map(Json::String),
            Some('-' | '0'..='9') => self.parse_number().map(Json::Number),
            _ => self.parse_keyword(),
        }
    }

    fn parse_keyword(&mut self) -> Result<Json, ParseError> {
        for (keyword, value) in [
            ("true", Json::Bool(true)),
            ("false", Json::Bool(false)),
            ("null", Json::Null),
        ] {
            if self.input[self.position..].starts_with(keyword) {
                self.position += keyword.len();
                return Ok(value);
            }
        }
        Err(ParseError::Syntax)
    }

    fn parse_entry(&mut self) -> Result<(String, Json), ParseError> {
        if self.peek() != Some('"') {
            return Err(ParseError::Syntax);
        }
        let key = self.parse_string()?;
        self.skip_whitespace();
        self.expect(':')?;
        self.skip_whitespace();
        Ok((key, self.parse_value()?))
    }

    fn parse_container<T>(
        &mut self,
        close: char,
        mut element: impl FnMut(&mut Self) -> Result<T, ParseError>,
    ) -> Result<Vec<T>, ParseError> {
        if self.depth >= GSON_NESTING_LIMIT {
            return Err(ParseError::NestingLimit);
        }
        self.depth += 1;
        self.position += 1;
        let mut elements = Vec::new();
        self.skip_whitespace();
        if self.peek() == Some(close) {
            self.position += 1;
            self.depth -= 1;
            return Ok(elements);
        }
        loop {
            self.skip_whitespace();
            elements.push(element(self)?);
            self.skip_whitespace();
            match self.bump() {
                Some(',') => {}
                Some(character) if character == close => break,
                _ => return Err(ParseError::Syntax),
            }
        }
        self.depth -= 1;
        Ok(elements)
    }

    fn parse_number(&mut self) -> Result<String, ParseError> {
        let start = self.position;
        let rest = &self.input[start..];
        let digits = |text: &str| text.bytes().take_while(u8::is_ascii_digit).count();
        let mut length = usize::from(rest.starts_with('-'));
        let integer = digits(&rest[length..]);
        if integer == 0 || (integer > 1 && rest[length..].starts_with('0')) {
            return Err(ParseError::Syntax);
        }
        length += integer;
        if rest[length..].starts_with('.') {
            let fraction = digits(&rest[length + 1..]);
            if fraction == 0 {
                return Err(ParseError::Syntax);
            }
            length += 1 + fraction;
        }
        if rest[length..].starts_with(['e', 'E']) {
            length += 1;
            if rest[length..].starts_with(['+', '-']) {
                length += 1;
            }
            let exponent = digits(&rest[length..]);
            if exponent == 0 {
                return Err(ParseError::Syntax);
            }
            length += exponent;
        }
        self.position += length;
        Ok(rest[..length].to_owned())
    }

    fn parse_string(&mut self) -> Result<String, ParseError> {
        self.position += 1;
        let mut units = Vec::new();
        loop {
            match self.bump().ok_or(ParseError::Syntax)? {
                '"' => break,
                '\\' => units.push(self.parse_escape()?),
                character => {
                    let mut buffer = [0; 2];
                    units.extend_from_slice(character.encode_utf16(&mut buffer));
                }
            }
        }
        String::from_utf16(&units).map_err(|_| ParseError::LoneSurrogate)
    }

    /// One escape as a UTF-16 unit; `\u` escapes may be halves of a surrogate pair.
    fn parse_escape(&mut self) -> Result<u16, ParseError> {
        Ok(match self.bump().ok_or(ParseError::Syntax)? {
            '"' => u16::from(b'"'),
            '\\' => u16::from(b'\\'),
            '/' => u16::from(b'/'),
            'b' => 0x08,
            'f' => 0x0c,
            'n' => u16::from(b'\n'),
            'r' => u16::from(b'\r'),
            't' => u16::from(b'\t'),
            'u' => {
                let hex = self
                    .input
                    .get(self.position..self.position + 4)
                    .filter(|hex| hex.bytes().all(|digit| digit.is_ascii_hexdigit()))
                    .ok_or(ParseError::Syntax)?;
                self.position += 4;
                u16::from_str_radix(hex, 16).map_err(|_| ParseError::Syntax)?
            }
            _ => return Err(ParseError::Syntax),
        })
    }
}

#[cfg(test)]
mod tests;
