//! Java standard-library behavior used by vanilla parsing.

use std::iter::repeat;

/// Returns whether Java's `Character.isWhitespace` recognizes `character`.
#[must_use]
pub const fn is_whitespace(character: char) -> bool {
    matches!(
        character,
        '\u{0009}'..='\u{000d}'
            | '\u{001c}'..='\u{0020}'
            | '\u{1680}'
            | '\u{2000}'..='\u{2006}'
            | '\u{2008}'..='\u{200a}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{205f}'
            | '\u{3000}'
    )
}

/// Returns whether Java's `Character.isSpaceChar` recognizes `character`.
#[must_use]
pub const fn is_space_char(character: char) -> bool {
    matches!(
        character,
        '\u{0020}' | '\u{00a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}'
    )
}

/// Returns whether a string is blank (all whitespace characters).
#[must_use]
pub fn is_blank(value: &str) -> bool {
    value
        .chars()
        .all(|character| is_whitespace(character) || is_space_char(character))
}

/// Formats an `f32` like Java's `Float.toString`.
#[must_use]
pub fn float_to_string(value: f32) -> String {
    floating_to_string(
        value.is_sign_negative(),
        value.is_nan(),
        value.is_infinite(),
        value == 0.0,
        &format!("{:.8e}", value.abs()),
        9,
        |precision| format!("{:.*e}", precision, value.abs()),
        |candidate| candidate.parse::<f32>().ok().map(f32::to_bits) == Some(value.abs().to_bits()),
    )
}

/// Formats an `f64` like Java's `Double.toString`.
#[must_use]
pub fn double_to_string(value: f64) -> String {
    floating_to_string(
        value.is_sign_negative(),
        value.is_nan(),
        value.is_infinite(),
        value == 0.0,
        &format!("{:.16e}", value.abs()),
        17,
        |precision| format!("{:.*e}", precision, value.abs()),
        |candidate| candidate.parse::<f64>().ok().map(f64::to_bits) == Some(value.abs().to_bits()),
    )
}

/// Formats an `f64` like Java's `String.format(Locale.ROOT, "%.2f", value)`.
///
/// Java rounds the shortest round-trip decimal digits half-up, so `0.125` gives `0.13`, and
/// prints non-finite values as `NaN`, `Infinity` and `-Infinity`. Negative values, including
/// `-0.0` and those that round to zero, keep their sign.
#[must_use]
pub fn format_two_decimals(value: f64) -> String {
    if value.is_nan() {
        return "NaN".to_owned();
    }
    if value.is_infinite() {
        return if value < 0.0 { "-Infinity" } else { "Infinity" }.to_owned();
    }
    let shortest = format!("{}", value.abs());
    let (integer, fraction) = shortest.split_once('.').unwrap_or((&shortest, ""));
    let mut digits: Vec<u8> = integer
        .bytes()
        .chain(fraction.bytes().chain(repeat(b'0')).take(3))
        .map(|digit| digit - b'0')
        .collect();
    let round_up = digits.pop().is_some_and(|digit| digit >= 5);
    if round_up {
        let mut carry = true;
        for digit in digits.iter_mut().rev() {
            if !carry {
                break;
            }
            *digit += 1;
            carry = *digit == 10;
            if carry {
                *digit = 0;
            }
        }
        if carry {
            digits.insert(0, 1);
        }
    }
    let split = digits.len() - 2;
    let text: String = digits
        .iter()
        .map(|digit| char::from(b'0' + digit))
        .collect();
    format!(
        "{}{}.{}",
        if value.is_sign_negative() { "-" } else { "" },
        &text[..split],
        &text[split..]
    )
}

#[expect(
    clippy::too_many_arguments,
    clippy::fn_params_excessive_bools,
    reason = "shared Java float formatting parameters"
)]
fn floating_to_string(
    negative: bool,
    nan: bool,
    infinite: bool,
    zero: bool,
    precise: &str,
    max_digits: usize,
    scientific: impl Fn(usize) -> String,
    rounds_to_value: impl Fn(&str) -> bool,
) -> String {
    if nan {
        return "NaN".to_owned();
    }
    if infinite {
        return if negative { "-Infinity" } else { "Infinity" }.to_owned();
    }
    if zero {
        return if negative { "-0.0" } else { "0.0" }.to_owned();
    }

    let Some((precise_mantissa, _)) = precise.split_once('e') else {
        panic!("Rust scientific formatting omitted its exponent");
    };
    let precise_digits = precise_mantissa.replace('.', "");
    let one_digit_is_exact = precise_digits[1..].bytes().all(|digit| digit == b'0');
    let mut selected = None;
    for length in 1..=max_digits {
        let formatted = scientific(length - 1);
        let Some((mantissa, exponent)) = formatted.split_once('e') else {
            panic!("Rust scientific formatting omitted its exponent");
        };
        if !rounds_to_value(&formatted) {
            continue;
        }
        let Ok(exponent) = exponent.parse::<i32>() else {
            panic!("Rust scientific formatting emitted a non-decimal exponent");
        };
        let digits = mantissa.replace('.', "");
        selected = Some((digits, exponent - length as i32 + 1));
        if length >= 2 || one_digit_is_exact {
            break;
        }
    }
    let Some((mut digits, mut decimal_exponent)) = selected else {
        panic!("full-precision Rust decimal did not round-trip");
    };
    while digits.ends_with('0') {
        digits.pop();
        decimal_exponent += 1;
    }
    let scientific_exponent = digits.len() as i32 + decimal_exponent - 1;
    let mut output = if (-3..0).contains(&scientific_exponent) {
        format!(
            "0.{}{}",
            "0".repeat((-scientific_exponent - 1) as usize),
            digits
        )
    } else if (0..7).contains(&scientific_exponent) {
        let decimal_position = (scientific_exponent + 1) as usize;
        if decimal_position >= digits.len() {
            format!(
                "{}{}.0",
                digits,
                "0".repeat(decimal_position - digits.len())
            )
        } else {
            format!(
                "{}.{}",
                &digits[..decimal_position],
                &digits[decimal_position..]
            )
        }
    } else {
        let fraction = if digits.len() == 1 { "0" } else { &digits[1..] };
        format!("{}.{}E{scientific_exponent}", &digits[..1], fraction)
    };
    if negative {
        output.insert(0, '-');
    }
    output
}

#[cfg(test)]
mod tests {
    use super::{
        double_to_string, float_to_string, format_two_decimals, is_blank, is_space_char,
        is_whitespace,
    };

    #[test]
    fn two_decimals_match_java_format() {
        assert_eq!(format_two_decimals(f64::INFINITY), "Infinity");
        assert_eq!(format_two_decimals(f64::NEG_INFINITY), "-Infinity");
        assert_eq!(format_two_decimals(f64::NAN), "NaN");
        assert_eq!(format_two_decimals(0.125), "0.13");
        assert_eq!(format_two_decimals(1.005), "1.01");
        assert_eq!(format_two_decimals(5.0), "5.00");
        assert_eq!(format_two_decimals(6.54321), "6.54");
        assert_eq!(format_two_decimals(9.999), "10.00");
        assert_eq!(format_two_decimals(0.0), "0.00");
        assert_eq!(format_two_decimals(-2.5), "-2.50");
    }

    #[test]
    fn two_decimals_keep_the_sign_of_negative_values_that_round_to_zero() {
        assert_eq!(format_two_decimals(-0.0), "-0.00");
        assert_eq!(format_two_decimals(-0.001), "-0.00");
        assert_eq!(format_two_decimals(-1e-10), "-0.00");
        assert_eq!(format_two_decimals(1e-10), "0.00");
    }

    #[test]
    fn two_decimals_print_extreme_magnitudes_in_plain_notation() {
        assert_eq!(format_two_decimals(1e20), "100000000000000000000.00");
        assert_eq!(
            format_two_decimals(f64::MAX),
            "179769313486231570000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000.00"
        );
    }

    #[test]
    fn matches_java_whitespace_exclusions() {
        assert!(is_whitespace(' '));
        assert!(is_whitespace('\u{1680}'));
        for non_breaking_space in ['\u{0085}', '\u{00a0}', '\u{2007}', '\u{202f}'] {
            assert!(!is_whitespace(non_breaking_space));
        }
    }

    #[test]
    fn space_char_includes_unicode_space_separators() {
        for space in [' ', '\u{00a0}', '\u{2007}', '\u{202f}'] {
            assert!(is_space_char(space));
        }
        assert!(!is_space_char('\u{0085}'));
    }

    #[test]
    fn blank_combines_java_whitespace_and_space_char() {
        assert!(is_blank(""));
        assert!(is_blank("\u{001c}\u{00a0}\u{202f}"));
        assert!(!is_blank("\u{0085}"));
        assert!(!is_blank(" text "));
    }

    #[test]
    fn float_string_matches_java_integral_values() {
        assert_eq!(float_to_string(0.0), "0.0");
        assert_eq!(float_to_string(-0.0), "-0.0");
        assert_eq!(float_to_string(90.0), "90.0");
        assert_eq!(float_to_string(45.5), "45.5");
    }

    #[test]
    fn short_decimals_that_are_not_exact_keep_their_magnitude() {
        assert_eq!(float_to_string(0.1), "0.1");
        assert_eq!(double_to_string(0.1), "0.1");
        assert_eq!(double_to_string(1.0e-5), "1.0E-5");
        assert_eq!(double_to_string(1.0e49), "1.0E49");
        assert_eq!(double_to_string(1.0e23), "1.0E23");
        assert_eq!(double_to_string(f64::from_bits(1)), "4.9E-324");
    }
}
