//! The parts of `java.net.URI`'s parser that vanilla's click-event fix depends on.
//!
//! `TextComponentHoverAndClickEventFix.validateUri` keeps an `open_url` click
//! only when `new URI(value)` parses and the scheme is `http` or `https`. This
//! ports the JDK 25 parser's acceptance rules, except for bracketed IPv6
//! authorities, which are refused instead.

use steel_utils::java::is_space_char;

use crate::datafix::FixError;

/// The JDK parser's ASCII character classes, as bitsets over code points.
#[derive(Clone, Copy)]
struct CharClass {
    ascii: u128,
    /// Whether `%XX` escapes and visible non-ASCII characters are allowed (JDK `L_ESCAPED`).
    escaped: bool,
}

/// Builds an ASCII bitset from the characters of `chars`.
const fn ascii_set(chars: &str) -> u128 {
    let bytes = chars.as_bytes();
    let mut set = 0;
    let mut index = 0;
    while index < bytes.len() {
        set |= 1 << bytes[index];
        index += 1;
    }
    set
}

/// Builds an ASCII bitset from an inclusive range.
const fn ascii_range(first: u8, last: u8) -> u128 {
    let mut set = 0;
    let mut character = first;
    while character <= last {
        set |= 1 << character;
        character += 1;
    }
    set
}

const DIGIT: u128 = ascii_range(b'0', b'9');
const ALPHA: u128 = ascii_range(b'a', b'z') | ascii_range(b'A', b'Z');
const ALPHANUM: u128 = DIGIT | ALPHA;
/// JDK `L_MARK`.
const MARK: u128 = ascii_set("-_.!~*'()");
const UNRESERVED: u128 = ALPHANUM | MARK;
/// JDK `L_RESERVED`.
const RESERVED: u128 = ascii_set(";/?:@&=+$,[]");
const HEX: u128 = DIGIT | ascii_range(b'a', b'f') | ascii_range(b'A', b'F');

const HEX_DIGIT: CharClass = CharClass {
    ascii: HEX,
    escaped: false,
};

const URIC: CharClass = CharClass {
    ascii: RESERVED | UNRESERVED,
    escaped: true,
};
const PATH: CharClass = CharClass {
    ascii: UNRESERVED | ascii_set(":@&=+$,") | ascii_set(";/"),
    escaped: true,
};
const REG_NAME: CharClass = CharClass {
    ascii: UNRESERVED | ascii_set("$,;:@&=+"),
    escaped: true,
};
/// JDK `L_SERVER_PERCENT`, which the parser uses unless the authority starts with `]`.
const SERVER_PERCENT: CharClass = CharClass {
    ascii: UNRESERVED | ascii_set(";:&=+$,") | ascii_set(".:@[]") | ascii_set("%"),
    escaped: true,
};
/// JDK `L_SERVER`.
const SERVER: CharClass = CharClass {
    ascii: UNRESERVED | ascii_set(";:&=+$,") | ascii_set(".:@[]"),
    escaped: true,
};
/// Characters of an `%XX` escape.
const ESCAPE_LENGTH: usize = 3;
/// First code point after ASCII that the JDK parser may accept as an "other" character.
const FIRST_OTHER_CHARACTER: u32 = 129;

impl CharClass {
    const fn matches(self, character: char) -> bool {
        let code = character as u32;
        code != 0 && code < u128::BITS && self.ascii & (1 << code) != 0
    }
}

/// The JDK parser rejected the input.
struct Invalid;

/// Whether `validateUri` keeps this `open_url` value.
pub(super) fn is_web_uri(value: &str) -> Result<bool, FixError> {
    // A scheme ends at the first `:`; one holding `/`, `?` or `#` is never `http`.
    let Some(colon) = value.find(':') else {
        return Ok(false);
    };
    let scheme = &value[..colon];
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return Ok(false);
    }
    match parse_after_scheme(&value[colon + 1..]) {
        Ok(Some(())) => Ok(true),
        Ok(None) => Err(FixError::Unsupported(format!(
            "a banner name's click URL {value:?} has a bracketed authority, and Steel \
             does not port java.net.URI's IPv6 parser"
        ))),
        Err(Invalid) => Ok(false),
    }
}

/// The JDK parser after `scheme:`; `Ok(None)` when only the IPv6 parser could decide.
fn parse_after_scheme(rest: &str) -> Result<Option<()>, Invalid> {
    let fragment_start = rest.find('#').unwrap_or(rest.len());
    if rest.starts_with('/') {
        let decided = parse_hierarchical(&rest[..fragment_start], fragment_start < rest.len())?;
        check_chars(fragment(rest, fragment_start), URIC)?;
        return Ok(decided);
    }
    if fragment_start == 0 {
        return Err(Invalid);
    }
    check_chars(&rest[..fragment_start], URIC)?;
    check_chars(fragment(rest, fragment_start), URIC)?;
    Ok(Some(()))
}

fn fragment(rest: &str, fragment_start: usize) -> &str {
    rest.get(fragment_start + 1..).unwrap_or("")
}

/// JDK `parseHierarchical` up to the fragment.
///
/// An empty authority is allowed when anything, even only a fragment, follows it.
fn parse_hierarchical(input: &str, has_fragment: bool) -> Result<Option<()>, Invalid> {
    let mut rest = input;
    let mut decided = Some(());
    if let Some(after_slashes) = rest.strip_prefix("//") {
        let authority_end = after_slashes
            .find(['/', '?'])
            .unwrap_or(after_slashes.len());
        if authority_end == 0 && after_slashes.is_empty() && !has_fragment {
            return Err(Invalid);
        }
        if authority_end > 0 {
            decided = parse_authority(&after_slashes[..authority_end])?;
        }
        rest = &after_slashes[authority_end..];
    }
    let (path, query) = rest
        .split_once('?')
        .map_or((rest, None), |(path, query)| (path, Some(query)));
    check_chars(path, PATH)?;
    if let Some(query) = query {
        check_chars(query, URIC)?;
    }
    Ok(decided)
}

/// JDK `parseAuthority` with `requireServerAuthority` off.
///
/// A registry-based authority accepts every server character except brackets, so
/// only an authority with `[` or `]` needs the server parse, which Steel leaves undecided.
fn parse_authority(authority: &str) -> Result<Option<()>, Invalid> {
    let server = if authority.starts_with(']') {
        SERVER
    } else {
        SERVER_PERCENT
    };
    let server_chars = scan(authority, server)? == authority.len();
    let reg_chars = scan(authority, REG_NAME)? == authority.len();
    if reg_chars {
        return Ok(Some(()));
    }
    if server_chars {
        return Ok(None);
    }
    Err(Invalid)
}

/// JDK `checkChars`: every character must belong to `class`.
fn check_chars(input: &str, class: CharClass) -> Result<(), Invalid> {
    if scan(input, class)? == input.len() {
        Ok(())
    } else {
        Err(Invalid)
    }
}

/// JDK `scan(start, end, lowMask, highMask)`: the byte length of the accepted prefix.
///
/// A `%` that does not start a valid escape makes the parse fail.
fn scan(input: &str, class: CharClass) -> Result<usize, Invalid> {
    let mut characters = input.char_indices();
    while let Some((index, character)) = characters.next() {
        if class.matches(character) {
            continue;
        }
        if !class.escaped {
            return Ok(index);
        }
        if character == '%' {
            let escape = input.get(index..index + ESCAPE_LENGTH).ok_or(Invalid)?;
            if !escape[1..].chars().all(|digit| HEX_DIGIT.matches(digit)) {
                return Err(Invalid);
            }
            characters.next();
            characters.next();
            continue;
        }
        if character as u32 >= FIRST_OTHER_CHARACTER
            && !is_space_char(character)
            && !character.is_control()
        {
            continue;
        }
        return Ok(index);
    }
    Ok(input.len())
}

#[cfg(test)]
mod tests;
