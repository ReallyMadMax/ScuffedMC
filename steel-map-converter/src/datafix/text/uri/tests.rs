//! Each expectation is what vanilla 26.3 (`java.net.URI` on JDK 25) decided for the
//! same click URL, or follows from the JDK parser's character classes.

use super::is_web_uri;
use crate::datafix::FixError;

#[test]
fn only_parsable_http_and_https_uris_are_kept() {
    for (uri, expected) in [
        ("https://x.y", true),
        ("HTTP://X", true),
        ("http:foo", true),
        ("http://x.y/a?b=c#d", true),
        ("http:///x", true),
        ("http://a_b.c/", true),
        ("http://x/\u{e9}", true),
        ("http://user@host:80/p", true),
        ("http://a%41b/", true),
        ("http://x?q=[1]", true),
        ("http://x#frag", true),
        ("http://#f", true),
        ("ftp://x", false),
        ("www.x.com", false),
        ("", false),
        ("http://", false),
        ("https:", false),
        ("https://exa mple.com", false),
        ("http://a#b#c", false),
        ("http://x/%zz", false),
        ("http://a%4/", false),
        ("http://a|b/", false),
        ("http://x/[", false),
        ("http://x/\u{a0}", false),
        ("ht tp://x", false),
        ("http://x?a b", false),
        ("http:foo#b#c", false),
        ("http:foo#a b", false),
    ] {
        assert_eq!(is_web_uri(uri), Ok(expected), "{uri:?}");
    }
}

#[test]
fn bracketed_authorities_need_the_unported_ipv6_parser() {
    assert!(matches!(
        is_web_uri("http://[::1]/"),
        Err(FixError::Unsupported(_))
    ));
    assert_eq!(
        is_web_uri("ftp://[::1]/"),
        Ok(false),
        "the scheme already decides"
    );
}
