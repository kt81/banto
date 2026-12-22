//! Text that must not leave the machine.
//!
//! Only shapes that are near certain: a prefix a vendor issues, followed by as
//! much as a real value has. There is no way to let a match through, so a note
//! that *talks about* tokens must not be caught, and a miss is preferred to a
//! doubt. A shape therefore never starts inside a word (an earlier scan found
//! the `sk-` of `task-outside-...`), and a body of one or few repeated
//! characters, as placeholders are written, does not count.
//!
//! Where the shapes come from, as read on 2026-12-23: GitHub's prefixes from
//! "About authentication to GitHub" (docs.github.com), which also says that
//! `ghs_` tokens are becoming `ghs_APPID_JWT`; AWS's `AKIA` and `ASIA` from
//! "IAM identifiers"; Slack's `xoxb-`, `xoxp-`, `xapp-` from "Tokens"
//! (docs.slack.dev). The lengths, and the whole of the OpenAI, Anthropic and
//! Google shapes, are from gitleaks' `config/gitleaks.toml`: the vendors'
//! pages read here do not state them. The lengths are floors, not exact, where
//! a longer form would not be mistaken for anything else.

/// Fewer different bytes than this is a placeholder (`xxxx...`), not a value.
const MIN_DISTINCT: usize = 8;

/// The kind of the first secret in `bytes`, never its value.
pub fn find(bytes: &[u8]) -> Option<&'static str> {
    (0..bytes.len()).find_map(|at| {
        let rest = &bytes[at..];
        match rest[0] {
            b'-' => private_key(rest),
            b':' => url_password(bytes, at),
            _ if inside_word(bytes, at) => None,
            b'g' => github(rest),
            b'A' => aws(rest).or_else(|| google(rest)),
            b's' => anthropic(rest).or_else(|| openai(rest)),
            b'x' => slack(rest),
            _ => None,
        }
    })
}

/// Whether what starts at `at` continues a word before it. An escape written
/// out, as in the `\n` of a JSON string or the `%3D` of a query, ends a word
/// like what it stands for.
fn inside_word(bytes: &[u8], at: usize) -> bool {
    let Some(&before) = at.checked_sub(1).and_then(|i| bytes.get(i)) else {
        return false;
    };
    let escape = matches!(before, b'n' | b'r' | b't') && at >= 2 && bytes[at - 2] == b'\\';
    let percent =
        at >= 3 && bytes[at - 3] == b'%' && bytes[at - 2..at].iter().all(u8::is_ascii_hexdigit);
    !escape && !percent && (before.is_ascii_alphanumeric() || before == b'-' || before == b'_')
}

fn take_while(bytes: &[u8], wanted: impl Fn(u8) -> bool) -> &[u8] {
    let end = bytes
        .iter()
        .position(|&b| !wanted(b))
        .unwrap_or(bytes.len());
    &bytes[..end]
}

fn alnum(b: u8) -> bool {
    b.is_ascii_alphanumeric()
}

/// Letters, digits, `_` and `-`.
fn token(b: u8) -> bool {
    alnum(b) || b == b'_' || b == b'-'
}

fn varied(body: &[u8]) -> bool {
    let mut seen = [false; 256];
    body.iter().for_each(|&b| seen[usize::from(b)] = true);
    seen.iter().filter(|&&s| s).count() >= MIN_DISTINCT
}

/// Upper case, lower case and a digit: what a long random key has and a
/// hyphenated name in prose does not.
fn mixed(body: &[u8]) -> bool {
    body.iter().any(u8::is_ascii_uppercase)
        && body.iter().any(u8::is_ascii_lowercase)
        && body.iter().any(u8::is_ascii_digit)
        && varied(body)
}

/// A PEM header followed by a line of key material. The header alone is how
/// documentation names the thing.
fn private_key(rest: &[u8]) -> Option<&'static str> {
    let label = rest.strip_prefix(b"-----BEGIN ")?;
    let label = take_while(label, |b| {
        b.is_ascii_uppercase() || b.is_ascii_digit() || b == b' '
    });
    if !label.ends_with(b"PRIVATE KEY") && !label.ends_with(b"PRIVATE KEY BLOCK") {
        return None;
    }
    let after = rest[b"-----BEGIN ".len() + label.len()..].strip_prefix(b"-----")?;
    // Far enough for the header lines an encrypted or PGP key has.
    let near = &after[..after.len().min(600)];
    let end = near
        .windows(8)
        .position(|w| w == b"-----END")
        .unwrap_or(near.len());
    near[..end]
        .split(|&b| !(alnum(b) || b"+/=".contains(&b)))
        .any(|run| run.len() >= 40 && varied(run))
        .then_some("PEM private key")
}

fn github(rest: &[u8]) -> Option<&'static str> {
    let found = if let Some(body) = rest.strip_prefix(b"github_pat_") {
        let body = take_while(body, |b| alnum(b) || b == b'_');
        body.len() >= 82 && varied(body)
    } else {
        let [b'g', b'h', kind, b'_', body @ ..] = rest else {
            return None;
        };
        if !b"pousr".contains(kind) {
            return None;
        }
        // The stateless installation token carries a JWT, dots and all.
        let stateless = *kind == b's';
        let body = take_while(body, |b| alnum(b) || (stateless && b"_.-".contains(&b)));
        body.len() >= 36 && varied(body)
    };
    found.then_some("GitHub token")
}

fn aws(rest: &[u8]) -> Option<&'static str> {
    let body = rest
        .strip_prefix(b"AKIA")
        .or_else(|| rest.strip_prefix(b"ASIA"))?;
    let body = take_while(body, alnum);
    let shaped = body.len() == 16
        && body
            .iter()
            .all(|b| b.is_ascii_uppercase() || (b'2'..=b'7').contains(b));
    // The id AWS's documentation uses ends this way.
    (shaped && varied(body) && !body.ends_with(b"EXAMPLE")).then_some("AWS access key ID")
}

fn google(rest: &[u8]) -> Option<&'static str> {
    let body = take_while(rest.strip_prefix(b"AIza")?, token);
    (body.len() == 35 && varied(body)).then_some("Google API key")
}

fn anthropic(rest: &[u8]) -> Option<&'static str> {
    let body = take_while(rest.strip_prefix(b"sk-ant-")?, token);
    (body.len() >= 40 && mixed(body)).then_some("Anthropic API key")
}

fn openai(rest: &[u8]) -> Option<&'static str> {
    let body = rest.strip_prefix(b"sk-")?;
    let scoped = [&b"proj-"[..], b"svcacct-", b"admin-"]
        .iter()
        .find_map(|prefix| body.strip_prefix(*prefix));
    let found = match scoped {
        Some(body) => {
            let body = take_while(body, token);
            body.len() >= 40 && mixed(body)
        }
        // The older form carries `T3BlbkFJ` ("OpenAI" in Base64) in its middle.
        None => {
            let body = take_while(body, alnum);
            body.len() == 48 && &body[20..28] == b"T3BlbkFJ" && varied(body)
        }
    };
    found.then_some("OpenAI API key")
}

fn slack(rest: &[u8]) -> Option<&'static str> {
    let found = if let Some(body) = rest.strip_prefix(b"xapp-") {
        // xapp-<version>-<app id>-<number>-<secret>
        let body = take_while(body, |b| alnum(b) || b == b'-');
        let parts: Vec<&[u8]> = body.split(|&b| b == b'-').collect();
        matches!(parts[..], [_, _, _, secret] if secret.len() >= 32 && varied(secret))
    } else {
        let [b'x', b'o', b'x', kind, b'-', body @ ..] = rest else {
            return None;
        };
        if !b"abeoprs".contains(kind) {
            return None;
        }
        let body = take_while(body, |b| alnum(b) || b == b'-');
        let first = take_while(body, |b| b.is_ascii_digit());
        let tail = body.get(first.len() + 1..).unwrap_or_default();
        // A workspace or user id and more, or (configuration tokens) a version
        // digit and one long value.
        (first.len() >= 8 && tail.len() >= 10 && varied(tail))
            || (first.len() == 1 && tail.len() >= 100 && varied(tail))
    };
    found.then_some("Slack token")
}

/// `scheme://user:password@host`, with `at` on any `:` of the text.
fn url_password(bytes: &[u8], at: usize) -> Option<&'static str> {
    let authority = bytes[at..].strip_prefix(b"://")?;
    if !at.checked_sub(1).is_some_and(|i| alnum(bytes[i])) {
        return None;
    }
    let authority = userinfo_and_host(authority);
    let user_end = authority.iter().rposition(|&b| b == b'@')?;
    let user = &authority[..user_end];
    let colon = user.iter().position(|&b| b == b':')?;
    let password = &user[colon + 1..];
    (!is_placeholder(password)).then_some("URL with a password")
}

/// The authority at the start of `text`. `(`, `)` and `#` end it where a host
/// or a port stands, as in a Markdown link or before a fragment, and belong to
/// it inside a password, which people do not always encode.
fn userinfo_and_host(text: &[u8]) -> &[u8] {
    let (mut colon, mut at_sign) = (None, false);
    let end = text.iter().enumerate().position(|(i, &b)| {
        match b {
            b':' => colon = colon.or(Some(i)),
            b'@' => at_sign = true,
            b'(' | b')' | b'#' => {
                return at_sign
                    || colon.is_none_or(|c| text[c + 1..i].iter().all(u8::is_ascii_digit));
            }
            _ => return b.is_ascii_whitespace() || b"/?\"'`\\<>[]".contains(&b),
        }
        false
    });
    &text[..end.unwrap_or(text.len())]
}

/// What is written where a password would go, in instructions. Only a slot that
/// is the whole of it: `$`, `{` and `%` are also in real passwords, and a URL
/// encodes others with `%`.
fn is_placeholder(password: &[u8]) -> bool {
    let lower = password.to_ascii_lowercase();
    let name =
        |text: &[u8]| !text.is_empty() && text.iter().all(|&b| alnum(b) || b"_:.-".contains(&b));
    let wrapped = |open: &[u8], close: &[u8]| {
        password
            .strip_prefix(open)
            .and_then(|rest| rest.strip_suffix(close))
    };
    password.len() < 3
        // A variable or a slot to be filled in.
        || password.strip_prefix(b"$").is_some_and(name)
        || wrapped(b"${", b"}").is_some()
        || wrapped(b"{", b"}").is_some()
        || wrapped(b"%", b"%").is_some_and(name)
        || wrapped(b"%(", b")s").is_some_and(name)
        || matches!(password, b"%s" | b"%d")
        || password.iter().all(|b| b"*.x".contains(&b.to_ascii_lowercase()))
        || [
            &b"password"[..],
            b"pass",
            b"passwd",
            b"pwd",
            b"secret",
            b"token",
        ]
        .contains(&lower.as_slice())
}

#[cfg(test)]
mod tests {
    use super::*;

    // Every value is put together here, so that nothing shaped like a secret
    // stands in the source of a public repository.

    /// `length` characters that no placeholder rule takes for a placeholder.
    fn body(length: usize) -> String {
        "aB3dE5gH7jK9mN2pQ4rS6tU8vW"
            .chars()
            .cycle()
            .take(length)
            .collect()
    }

    fn upper(length: usize) -> String {
        "QWERTY234567ZXCVBNM".chars().cycle().take(length).collect()
    }

    fn join(parts: &[&str]) -> String {
        parts.concat()
    }

    fn kind(text: &str) -> Option<&'static str> {
        find(text.as_bytes())
    }

    fn pem(label: &str, lines: &str) -> String {
        let fence = "-----";
        join(&[
            fence, "BEGIN ", label, fence, "\n", lines, "\n", fence, "END ", label, fence,
        ])
    }

    fn openai_old() -> String {
        join(&["sk", "-", &body(20), "T3Blbk", "FJ", &body(20)])
    }

    fn samples() -> Vec<(String, &'static str)> {
        let mut all = vec![
            (pem("PRIVATE KEY", &body(64)), "PEM private key"),
            (pem("RSA PRIVATE KEY", &body(64)), "PEM private key"),
            (pem("OPENSSH PRIVATE KEY", &body(70)), "PEM private key"),
            (pem("PGP PRIVATE KEY BLOCK", &body(64)), "PEM private key"),
            // As a service account's JSON holds it.
            (
                pem("PRIVATE KEY", &body(64)).replace('\n', "\\n"),
                "PEM private key",
            ),
            (join(&["github", "_pat_", &body(82)]), "GitHub token"),
            (
                join(&["gh", "s_123_", &body(30), ".", &body(30)]),
                "GitHub token",
            ),
            (join(&["AK", "IA", &upper(16)]), "AWS access key ID"),
            (join(&["AS", "IA", &upper(16)]), "AWS access key ID"),
            (join(&["AI", "za", &body(35)]), "Google API key"),
            (join(&["sk", "-ant-api03-", &body(95)]), "Anthropic API key"),
            (join(&["sk", "-proj-", &body(120)]), "OpenAI API key"),
            (join(&["sk", "-svcacct-", &body(80)]), "OpenAI API key"),
            (openai_old(), "OpenAI API key"),
            (
                join(&["xo", "xb-1234567890-1234567890123-", &body(24)]),
                "Slack token",
            ),
            (
                join(&["xo", "xp-1234567890-1234567890-1234567890-", &body(32)]),
                "Slack token",
            ),
            (
                join(&["xa", "pp-1-A0123456789-1234567890123-", &body(64)]),
                "Slack token",
            ),
            (join(&["xo", "xe-1-", &body(146)]), "Slack token"),
            (
                join(&["postgres", "://app:", &body(12), "@db.example.com/x"]),
                "URL with a password",
            ),
            (
                join(&["redis", "://:", &body(12), "@localhost:6379"]),
                "URL with a password",
            ),
        ];
        for letter in ["p", "o", "u", "s", "r"] {
            all.push((join(&["gh", letter, "_", &body(36)]), "GitHub token"));
        }
        all
    }

    #[test]
    fn each_shape_is_found_alone_and_inside_prose() {
        for (value, expected) in samples() {
            for text in [
                value.clone(),
                format!("token: {value}\n"),
                format!("KEY=\"{value}\""),
                format!("(`{value}`)"),
                format!("これは{value}です"),
                format!("first line\\n{value}\\n"),
            ] {
                assert_eq!(kind(&text), Some(expected), "{text}");
            }
        }
    }

    #[test]
    fn nothing_starts_inside_a_word() {
        for (value, _) in samples() {
            // A PEM fence and a URL carry their own boundary.
            if value.starts_with('-') || value.contains("://") {
                continue;
            }
            for before in ["ta", "x_", "a-", "9"] {
                let text = format!("{before}{value}");
                assert_eq!(kind(&text), None, "{text}");
            }
        }
        // A percent escape stands for what ends a word.
        let token = join(&["gh", "p_", &body(36)]);
        assert_eq!(kind(&format!("q=token%3D{token}")), Some("GitHub token"));
        assert_eq!(kind(&format!("100%done{token}")), None);
        let prose = join(&["task-outside-the-plan-and-", &body(48)]);
        assert_eq!(kind(&prose), None);
    }

    #[test]
    fn what_only_names_a_shape_is_let_through() {
        let fence = "-----";
        for text in [
            "Keys start with sk-... and tokens with ghp_xxx or github_pat_....".to_string(),
            "AWS ids begin with AKIA or ASIA; Google's with AIza; Slack's with xoxb-.".to_string(),
            join(&["gh", "p_", &"x".repeat(36)]),
            join(&["gh", "p_", &body(35)]),
            join(&["github", "_pat_", &body(40)]),
            join(&["sk", "-proj-", &"X".repeat(60)]),
            join(&["sk", "-ant-api03-R2D...igAA"]),
            // A long hyphenated name has no digit and no capital.
            join(&["sk", "-proj-", &"some-long-branch-name-".repeat(4)]),
            join(&["sk", "-", &body(48)]),
            join(&["AK", "IAIOSFODNN7EXAMPLE"]),
            join(&["AK", "IA", &upper(15)]),
            join(&["AK", "IA", &upper(17)]),
            join(&["AI", "za", &body(34)]),
            join(&["AI", "za", &body(36)]),
            join(&["xo", "xp-111-222-333-d6bc768412"]),
            join(&["xo", "xb-your-token-here"]),
            format!("a PEM file opens with {fence}BEGIN PRIVATE KEY{fence} on its own line"),
            pem("PRIVATE KEY", "..."),
            pem("PUBLIC KEY", &body(64)),
            pem("CERTIFICATE", &body(64)),
        ] {
            assert_eq!(kind(&text), None, "{text}");
        }
    }

    #[test]
    fn a_url_without_a_real_password_is_let_through() {
        for url in [
            "https://user@example.com/repo",
            "ssh://git@github.com:22/kt81/banto",
            "https://example.com:8080/a@b",
            "https://example.com/?to=a:b@c",
            "git@github.com:kt81/banto.git",
            "mailto:someone@example.com",
            "https://user:password@example.com",
            "https://user:PASS@example.com",
            "https://user:<password>@example.com",
            "https://user:$PASSWORD@example.com",
            "https://user:${TOKEN}@example.com",
            "https://user:{token}@example.com",
            "https://user:{{token}}@example.com",
            "https://user:%PASSWORD%@example.com",
            "https://user:%(password)s@example.com",
            "https://user:$env:PGPASS@example.com",
            "https://user:%s@example.com",
            "https://user:****@example.com",
            "https://user:xxxxx@example.com",
            "https://user:...@example.com",
            "https://x-access-token:TOKEN@github.com/o/r",
        ] {
            assert_eq!(kind(url), None, "{url}");
        }
    }

    #[test]
    fn a_password_that_only_has_the_signs_of_a_slot_is_found() {
        for password in [
            "s3cr%40tXy9Q",
            "Pa$$w0rd9x",
            "ab{9Kq2mZx",
            "ab(9Kq2mZx",
            "ab#9Kq2mZx",
            "ab)9Kq2mZx",
            "%409Kq2mZx",
        ] {
            let url = join(&["postgres", "://app:", password, "@db.example.com/x"]);
            assert_eq!(kind(&url), Some("URL with a password"), "{url}");
        }
    }

    #[test]
    fn a_port_before_a_bracket_or_a_fragment_ends_the_address() {
        for text in [
            "[docs](https://example.com:8080)@someone",
            "https://example.com:8080#a@b",
            "(see https://example.com)#x:y@z",
            "https://example.com#x:y@z",
        ] {
            assert_eq!(kind(text), None, "{text}");
        }
    }

    #[test]
    fn bytes_that_are_not_text_are_read_too() {
        let mut bytes = vec![0xff, 0xfe, b' '];
        bytes.extend(join(&["gh", "p_", &body(36)]).bytes());
        assert_eq!(find(&bytes), Some("GitHub token"));
        assert_eq!(find(b""), None);
        assert_eq!(find(b"-----BEGIN "), None);
        assert_eq!(find(b"://"), None);
        assert_eq!(find(b"xoxb-"), None);
    }
}
