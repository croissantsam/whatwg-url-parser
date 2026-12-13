//! Unit tests for URL parsing, normalization and resolution.

use super::{Url, UrlError, domain_to_ascii};

fn parsed(input: &str) -> Url {
    Url::parse(input).expect("test URL should parse")
}

#[test]
fn normalizes_special_urls() {
    let url = parsed(" HTTPS://User:Pass@Example.COM:443/a/b?q=1#top ");
    assert_eq!(url.scheme(), "https");
    assert_eq!(url.username(), Some("User"));
    assert_eq!(url.password(), Some("Pass"));
    assert_eq!(url.host(), Some("example.com"));
    assert_eq!(url.port(), None);
    assert_eq!(url.path(), "/a/b");
    assert_eq!(url.query(), Some("q=1"));
    assert_eq!(url.fragment(), Some("top"));
    assert_eq!(url.as_str(), "https://User:Pass@example.com/a/b?q=1#top");
}

#[test]
fn adds_empty_paths_and_keeps_ports() {
    let url = parsed("http://example.test:8080");
    assert_eq!(url.path(), "/");
    assert_eq!(url.port(), Some(8080));
    assert_eq!(url.to_string(), "http://example.test:8080/");
}

#[test]
fn supports_non_authority_urls() {
    let about = parsed("ABOUT:blank");
    assert_eq!(about.scheme(), "about");
    assert_eq!(about.host(), None);
    assert_eq!(about.path(), "blank");

    let mail = parsed("mailto:user@example.test");
    assert_eq!(mail.path(), "user@example.test");
}

#[test]
fn supports_ipv6_hosts() {
    let url = parsed("http://[2001:DB8::1]:80/path");
    assert_eq!(url.host(), Some("[2001:db8::1]"));
    assert_eq!(url.port(), None);
}

#[test]
fn converts_a_domain_to_ascii() {
    assert_eq!(
        domain_to_ascii("\u{4f60}\u{597d}\u{4f60}\u{597d}"),
        Ok("xn--6qqa088eba".to_owned())
    );
    assert_eq!(
        domain_to_ascii("B\u{fc}cher.de"),
        Ok("xn--bcher-kva.de".to_owned())
    );
    assert_eq!(domain_to_ascii("gOoGle.com"), Ok("google.com".to_owned()));
    assert_eq!(domain_to_ascii("xn--a"), Ok("xn--a".to_owned()));
    assert_eq!(domain_to_ascii("xn--a.\u{df}"), Err(UrlError::InvalidHost));
    assert_eq!(domain_to_ascii(""), Err(UrlError::InvalidHost));
}

#[test]
fn converts_non_ascii_hosts_to_punycode() {
    let url = parsed("http://\u{4f60}\u{597d}\u{4f60}\u{597d}");
    assert_eq!(url.host(), Some("xn--6qqa088eba"));
    assert_eq!(url.as_str(), "http://xn--6qqa088eba/");
}

#[test]
fn decodes_percent_escapes_in_the_host_before_idna() {
    let url = parsed("http://%E4%BD%A0%E5%A5%BD%E4%BD%A0%E5%A5%BD");
    assert_eq!(url.host(), Some("xn--6qqa088eba"));
    assert_eq!(url.as_str(), "http://xn--6qqa088eba/");
}

#[test]
fn keeps_ascii_punycode_hosts() {
    assert_eq!(
        parsed("http://a.b.c.XN--pokxncvks").host(),
        Some("a.b.c.xn--pokxncvks")
    );
    assert_eq!(
        parsed("http://10.0.0.xN--pokxncvks").host(),
        Some("10.0.0.xn--pokxncvks")
    );
}

#[test]
fn rejects_a_host_with_a_forbidden_character_after_idna() {
    assert_eq!(
        Url::parse("http://\u{ff05}\u{ff14}\u{ff11}.com"),
        Err(UrlError::InvalidHost)
    );
}

#[test]
fn rejects_a_numeric_last_label_that_is_not_an_ipv4_address() {
    assert_eq!(
        Url::parse("http://\u{1f4a9}.123/"),
        Err(UrlError::InvalidHost)
    );
    assert_eq!(parsed("http://127.0.0.1/").host(), Some("127.0.0.1"));
}

#[test]
fn sets_every_component() {
    let mut url = parsed("https://example.test/a/b?q=1#top");
    url.set_username("me");
    assert_eq!(url.as_str(), "https://me@example.test/a/b?q=1#top");
    url.set_password("secret");
    assert_eq!(url.as_str(), "https://me:secret@example.test/a/b?q=1#top");
    url.set_port("8080");
    assert_eq!(
        url.as_str(),
        "https://me:secret@example.test:8080/a/b?q=1#top"
    );
    url.set_port("");
    assert_eq!(url.as_str(), "https://me:secret@example.test/a/b?q=1#top");
    url.set_search("x=1");
    assert_eq!(url.as_str(), "https://me:secret@example.test/a/b?x=1#top");
    url.set_hash("next");
    assert_eq!(url.as_str(), "https://me:secret@example.test/a/b?x=1#next");
    url.set_protocol("http");
    assert_eq!(url.as_str(), "http://me:secret@example.test/a/b?x=1#next");
    url.set_pathname("/c");
    assert_eq!(url.as_str(), "http://me:secret@example.test/c?x=1#next");
    url.set_host("other.test:81");
    assert_eq!(url.as_str(), "http://me:secret@other.test:81/c?x=1#next");
    url.set_hostname("third.test");
    assert_eq!(url.as_str(), "http://me:secret@third.test:81/c?x=1#next");
    url.set_href("mailto:user@example.test");
    assert_eq!(url.as_str(), "mailto:user@example.test");
}

#[test]
fn clears_components_with_an_empty_value() {
    let mut url = parsed("https://me:secret@example.test:8080/a?q=1#top");
    url.set_username("");
    assert_eq!(url.as_str(), "https://:secret@example.test:8080/a?q=1#top");
    url.set_password("");
    assert_eq!(url.as_str(), "https://example.test:8080/a?q=1#top");
    url.set_search("");
    assert_eq!(url.as_str(), "https://example.test:8080/a#top");
    url.set_hash("");
    assert_eq!(url.as_str(), "https://example.test:8080/a");
}

#[test]
fn keeps_an_unsupported_scheme_change_unchanged() {
    let mut url = parsed("a://example.net/");
    url.set_protocol("http");
    assert_eq!(url.as_str(), "a://example.net/");
    url.set_protocol("b:");
    assert_eq!(url.as_str(), "b://example.net/");
}

#[test]
fn removes_dot_segments_in_absolute_urls() {
    assert_eq!(
        parsed("https://example.test/a/./b/../c").as_str(),
        "https://example.test/a/c"
    );
    assert_eq!(parsed("https://example.test/a/..").path(), "/");
}

#[test]
fn parses_file_urls() {
    assert_eq!(parsed("file:///tmp/x").as_str(), "file:///tmp/x");
    assert_eq!(parsed("file:///tmp/x").host(), Some(""));
    assert_eq!(parsed("file://localhost/x").as_str(), "file:///x");
    assert_eq!(parsed("file:/x").as_str(), "file:///x");
    assert_eq!(parsed("file:C|/m/").as_str(), "file:///C:/m/");
    assert_eq!(parsed("file:///C%3A/").path(), "/C%3A/");
    assert!(Url::parse("file://example:1/").is_err());
    assert_eq!(
        parsed("file:///tmp/mock/path")
            .join("test")
            .unwrap()
            .as_str(),
        "file:///tmp/mock/test"
    );
}

#[test]
fn joins_special_references_without_slashes() {
    let base = parsed("http://example.org/foo/bar");
    assert_eq!(
        base.join("http:foo.com").unwrap().as_str(),
        "http://example.org/foo/foo.com"
    );
    assert_eq!(
        base.join("http:/example.com/").unwrap().as_str(),
        "http://example.org/example.com/"
    );
    assert_eq!(
        parsed("http://example.com/")
            .join("http:/")
            .unwrap()
            .as_str(),
        "http://example.com/"
    );
    assert_eq!(parsed("http:example.com/").as_str(), "http://example.com/");
    assert_eq!(parsed("http:/example.com/").as_str(), "http://example.com/");
}

#[test]
fn drops_empty_userinfo() {
    assert_eq!(parsed("https://test:@test").as_str(), "https://test@test/");
    assert_eq!(parsed("https://:@test").as_str(), "https://test/");
    assert_eq!(
        parsed("https://test:pass@test").as_str(),
        "https://test:pass@test/"
    );
}

#[test]
fn keeps_backslashes_outside_the_path() {
    let base = parsed("http://example.org/foo/bar");
    assert_eq!(
        base.join("#\\").unwrap().as_str(),
        "http://example.org/foo/bar#\\"
    );
    assert_eq!(
        base.join("?a\\b").unwrap().as_str(),
        "http://example.org/foo/bar?a\\b"
    );
    assert_eq!(
        base.join("a\\b").unwrap().as_str(),
        "http://example.org/foo/a/b"
    );
}

#[test]
fn keeps_opaque_hosts_as_written() {
    assert_eq!(parsed("sc://ñ").as_str(), "sc://%C3%B1");
    assert_eq!(
        parsed("non-special://H%4fSt/path").as_str(),
        "non-special://H%4fSt/path"
    );
    assert_eq!(parsed("asdf://%43%7C/").as_str(), "asdf://%43%7C/");
    assert_eq!(
        parsed("constructor://HOST:80").as_str(),
        "constructor://HOST:80"
    );
}

#[test]
fn keeps_file_setters_within_their_rules() {
    let mut url = parsed("file://y/");
    url.set_host("x:123");
    assert_eq!(url.as_str(), "file://y/");
    url.set_host("loc%41lhost");
    assert_eq!(url.as_str(), "file:///");
    url.set_pathname("\\\\");
    assert_eq!(url.as_str(), "file:////");
    let mut path = parsed("file:///some/path");
    path.set_pathname("");
    assert_eq!(path.as_str(), "file:///");
}

#[test]
fn leaves_an_empty_host_alone_for_a_port() {
    let mut url = parsed("sc:///");
    url.set_port("12");
    assert_eq!(url.as_str(), "sc:///");
    let mut port = parsed("https://domain.com:3000");
    port.set_port("\n\n\t\t");
    assert_eq!(port.as_str(), "https://domain.com:3000/");
}

#[test]
fn sets_an_empty_host_on_a_hostless_url() {
    let mut url = parsed("non-spec:/.//p");
    url.set_hostname("");
    assert_eq!(url.as_str(), "non-spec:////p");
}

#[test]
fn trims_a_control_or_a_space_but_not_a_wide_space() {
    assert_eq!(
        parsed(" https://example.test/ \t").as_str(),
        "https://example.test/"
    );
    assert_eq!(parsed("https://example.test/\u{a0}").path(), "/%C2%A0");
}

#[test]
fn encodes_a_query_with_the_document_encoding() {
    let big5 =
        Url::parse_with_base_and_encoding(Some("https://example.net/"), "?†#†", encoding_rs::BIG5)
            .unwrap();
    assert_eq!(big5.query(), Some("%26%238224%3B"));
    assert_eq!(big5.fragment(), Some("%E2%80%A0"));
    let utf8 = parsed("https://example.net/?†#†");
    assert_eq!(utf8.query(), Some("%E2%80%A0"));
}

#[test]
fn rejects_a_hash_in_a_decoded_host() {
    assert_eq!(Url::parse("http://ho%23st/"), Err(UrlError::InvalidHost));
}

#[test]
fn encodes_a_control_in_an_opaque_host() {
    assert_eq!(parsed("sc://\u{1}x\u{7f}").as_str(), "sc://%01x%7F");
}

#[test]
fn encodes_a_caret_in_a_path() {
    assert_eq!(parsed("foo://host/^_").path(), "/%5E_");
}

#[test]
fn keeps_a_drive_above_a_parent_directory() {
    let base = parsed("file:///C:/a/b");
    assert_eq!(base.join("//d:/..").unwrap().as_str(), "file:///d:/");
    assert_eq!(base.join("//d:/../x").unwrap().as_str(), "file:///d:/x");
    assert_eq!(parsed("file:///C:/..").as_str(), "file:///C:/");
}

#[test]
fn parses_ipv4_parts_with_an_empty_hex_prefix() {
    assert_eq!(parsed("https://0x.0x.0").as_str(), "https://0.0.0.0/");
    assert_eq!(parsed("https://0x.0x.0x.0x").as_str(), "https://0.0.0.0/");
    assert_eq!(parsed("http://0x.0x.0x.0x10").host(), Some("0.0.0.16"));
    assert_eq!(parsed("https://0x.1").host(), Some("0.0.0.1"));
    assert_eq!(Url::parse("http://foo.0x"), Err(UrlError::InvalidHost));
}

#[test]
fn reports_the_origin_of_a_blob_url() {
    let origin = |input: &str| parsed(input).origin();
    assert_eq!(
        origin("https://example.test/a").as_deref(),
        Some("https://example.test")
    );
    assert_eq!(
        origin("blob:https://example.com:443/").as_deref(),
        Some("https://example.com")
    );
    assert_eq!(
        origin("blob:http://example.org:88/").as_deref(),
        Some("http://example.org:88")
    );
    assert_eq!(origin("blob:ftp://example.test/path"), None);
    assert_eq!(origin("blob:blob:https://example.test/"), None);
    assert_eq!(origin("blob:not a url"), None);
    assert_eq!(origin("data:text/html,x"), None);
    assert_eq!(origin("file:///C:/a"), None);
}

#[test]
fn protects_a_path_that_starts_with_two_slashes() {
    let url = parsed("non-spec:/.//");
    assert_eq!(url.as_str(), "non-spec:/.//");
    assert_eq!(url.path(), "//");
    assert_eq!(parsed("non-spec:/..//path").as_str(), "non-spec:/.//path");
    assert_eq!(parsed("non-spec:/a/..//path").path(), "//path");
    let base = parsed("non-spec:/p");
    assert_eq!(base.join("/.//path").unwrap().as_str(), "non-spec:/.//path");
    assert_eq!(base.join("..//path").unwrap().path(), "//path");
    let mut set = parsed("non-spec:/p");
    set.set_pathname("/.//p");
    assert_eq!(set.as_str(), "non-spec:/.//p");
    assert_eq!(parsed("non-spec:/a/b").path(), "/a/b");
}

#[test]
fn fails_to_join_on_an_opaque_base() {
    let base = parsed("sc:sd");
    assert_eq!(base.join("i"), Err(UrlError::MissingAuthority));
    assert_eq!(base.join("#top").unwrap().as_str(), "sc:sd#top");
}

#[test]
fn skips_slashes_before_a_special_authority() {
    assert_eq!(parsed("http:////test").as_str(), "http://test/");
    assert_eq!(
        parsed("http:/\\/\\google.com/foo/").as_str(),
        "http://google.com/foo/"
    );
    let base = parsed("http://example.org/");
    assert_eq!(base.join("///test").unwrap().as_str(), "http://test/");
    assert_eq!(
        base.join("///example.org/path").unwrap().as_str(),
        "http://example.org/path"
    );
}

#[test]
fn ignores_an_empty_port() {
    assert_eq!(parsed("http://f:/c").as_str(), "http://f/c");
}

#[test]
fn joins_file_references() {
    let base = parsed("file:///tmp/mock/path");
    assert_eq!(
        base.join("C|/foo/bar").unwrap().as_str(),
        "file:///C:/foo/bar"
    );
    assert_eq!(
        base.join("/C|\\foo\\bar").unwrap().as_str(),
        "file:///C:/foo/bar"
    );
    assert_eq!(
        base.join("\\\\server\\file").unwrap().as_str(),
        "file://server/file"
    );
    assert_eq!(
        base.join("file:test").unwrap().as_str(),
        "file:///tmp/mock/test"
    );
    let drive = parsed("file:///C:/a/b");
    assert_eq!(drive.join("/").unwrap().as_str(), "file:///C:/");
    assert_eq!(
        parsed("file:///C:/").join("..").unwrap().as_str(),
        "file:///C:/"
    );
}

#[test]
fn keeps_spaces_in_opaque_paths() {
    assert_eq!(parsed("a: foo.com").as_str(), "a: foo.com");
    assert_eq!(
        parsed("non-special:opaque  x?hi").as_str(),
        "non-special:opaque  x?hi"
    );
    assert_eq!(
        parsed("non-special:opaque  ?hi").as_str(),
        "non-special:opaque %20?hi"
    );
    assert_eq!(parsed("lolscheme:x x#x x").as_str(), "lolscheme:x x#x%20x");
    assert_eq!(
        parsed("http://example.test/").join("a b").unwrap().as_str(),
        "http://example.test/a%20b"
    );
}

#[test]
fn keeps_percent_escape_digits() {
    let url = parsed("https://example.test/a%7eb?q=%2f#x%7e");
    assert_eq!(url.path(), "/a%7eb");
    assert_eq!(url.query(), Some("q=%2f"));
    assert_eq!(url.fragment(), Some("x%7e"));
    assert_eq!(parsed("https://example.test/100%").path(), "/100%");
}

#[test]
fn rejects_invalid_urls() {
    for value in [
        "",
        "   ",
        "relative/path",
        "1http://example.test",
        "http://",
        "http://example.test:bad",
        "http://example.test:80:90",
        "http://exa mple.test",
        "http://[2001:db8::1",
    ] {
        assert!(
            Url::parse(value).is_err(),
            "URL should be invalid: {value:?}"
        );
    }
    assert_eq!(Url::parse(""), Err(UrlError::Empty));
    assert_eq!(Url::parse("relative"), Err(UrlError::MissingScheme));
    assert_eq!(Url::parse("1http:x"), Err(UrlError::InvalidScheme));
}

#[test]
fn resolves_relative_paths() {
    let base = parsed("https://example.test/a/b/c?q=1#top");
    assert_eq!(
        base.join("d").unwrap().as_str(),
        "https://example.test/a/b/d"
    );
    assert_eq!(
        base.join("../d").unwrap().as_str(),
        "https://example.test/a/d"
    );
    assert_eq!(
        base.join("./d").unwrap().as_str(),
        "https://example.test/a/b/d"
    );
    assert_eq!(base.join("../../../../d").unwrap().path(), "/d");
    assert_eq!(
        base.join("").unwrap().as_str(),
        "https://example.test/a/b/c?q=1"
    );
    assert_eq!(base.join("d").unwrap().query(), None);
}

#[test]
fn resolves_absolute_paths_and_hosts() {
    let base = parsed("https://example.test/a/b?q=1");
    assert_eq!(
        base.join("/x/y").unwrap().as_str(),
        "https://example.test/x/y"
    );
    assert_eq!(
        base.join("//other.test/z").unwrap().as_str(),
        "https://other.test/z"
    );
    assert_eq!(base.join("//other.test").unwrap().path(), "/");
    assert_eq!(
        base.join("http://plain.test/p").unwrap().as_str(),
        "http://plain.test/p"
    );
}

#[test]
fn resolves_queries_and_fragments() {
    let base = parsed("https://example.test/a/b?q=1#top");
    assert_eq!(
        base.join("?q=2").unwrap().as_str(),
        "https://example.test/a/b?q=2"
    );
    assert_eq!(
        base.join("#next").unwrap().as_str(),
        "https://example.test/a/b?q=1#next"
    );
    assert_eq!(base.join("#").unwrap().fragment(), Some(""));
    assert_eq!(
        base.join("c?x=1#y").unwrap().as_str(),
        "https://example.test/a/c?x=1#y"
    );
}

#[test]
fn encodes_resolved_components() {
    let base = parsed("https://example.test/a/");
    assert_eq!(base.join("caf\u{e9}").unwrap().path(), "/a/caf%C3%A9");
    assert_eq!(base.join("b{1}").unwrap().path(), "/a/b%7B1%7D");
    assert_eq!(base.join("?q=\u{e9}").unwrap().query(), Some("q=%C3%A9"));
    assert_eq!(base.join("#\u{e9}").unwrap().fragment(), Some("%C3%A9"));
}

#[test]
fn normalizes_backslashes_for_special_schemes() {
    let base = parsed("https://example.test/a/b");
    assert_eq!(
        base.join("..\\..\\x").unwrap().as_str(),
        "https://example.test/x"
    );
}

#[test]
fn resolves_against_opaque_bases() {
    let base = parsed("about:blank");
    assert_eq!(base.join("#top").unwrap().as_str(), "about:blank#top");
    assert_eq!(base.join("?q"), Err(UrlError::MissingAuthority));
    assert_eq!(base.join("other"), Err(UrlError::MissingAuthority));
}

#[test]
fn rejects_bad_references() {
    let base = parsed("https://example.test/a");
    assert_eq!(
        base.join("a b").unwrap().as_str(),
        "https://example.test/a%20b"
    );
    assert_eq!(base.join("//"), Err(UrlError::InvalidHost));
    assert_eq!(base.join("http://"), Err(UrlError::InvalidHost));

    let relative = base.join("1http:x").unwrap();
    assert_eq!(relative.path(), "/1http:x");
}

#[test]
fn parses_with_a_base() {
    assert_eq!(
        Url::parse_with_base(Some("https://example.test/a/b"), "../c")
            .unwrap()
            .as_str(),
        "https://example.test/c"
    );
    assert_eq!(
        Url::parse_with_base(Some("https://example.test/a"), "http://other.test/x")
            .unwrap()
            .as_str(),
        "http://other.test/x"
    );
    assert_eq!(
        Url::parse_with_base(None, "https://example.test/a")
            .unwrap()
            .as_str(),
        "https://example.test/a"
    );
    assert!(Url::parse_with_base(Some("https://example.test/"), "http://").is_err());
}

#[test]
fn drops_tabs_newlines_and_surrounding_controls() {
    assert_eq!(
        Url::parse_with_base(Some("http://example.org/foo/bar"), "http://example\t.\norg")
            .unwrap()
            .as_str(),
        "http://example.org/"
    );
    assert_eq!(
        parsed("\u{0000} http://example.test/ \u{001F}").as_str(),
        "http://example.test/"
    );
}
