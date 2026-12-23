//! Fixture files hold the fake secrets the tests feed the redactor. Written out whole, they look like real leaked
//! keys to code hosts' secret scanners (GitHub refuses the push). So every key-shaped string in a fixture file gets
//! an invisible marker (U+E000, a private-use character) after its first two characters, which no scanner's pattern
//! matches. Whatever reads a fixture removes the markers first (renderer/src/redact.rs and logs.rs: UNHIDE).
//!
//! `cargo xtask hide-fakes FILE...` rewrites each file with the markers in (it replaced tools/fixture_text.py).

use crate::Res;
use fancy_regex::{Regex, RegexBuilder};

pub const MARK: char = '\u{e000}';

/// The secret formats redact.rs knows by shape (renderer/src/redact.rs KNOWN), as the Python redactor had them. Keep
/// in step with it when a format is added.
const KNOWN: &[&str] = &[
    // private key blocks (PEM, OpenSSH, PGP, encrypted). Unterminated blocks mask to the end.
    r"(?s)-----BEGIN[A-Z0-9 ]*PRIVATE KEY(?: BLOCK)?-----.*?(?:-----END[A-Z0-9 ]*PRIVATE KEY(?: BLOCK)?-----|\z)",
    r"(?s)PuTTY-User-Key-File-\d+:.*?(?:Private-MAC:\s*\S+|\z)",
    r"\bAGE-SECRET-KEY-1[0-9A-Z]{50,}",
    // AWS access key ids
    r"\b(?:AKIA|ASIA|AGPA|AIDA|AROA|AIPA|ANPA|ANVA|ABIA|ACCA)[0-9A-Z]{16}\b",
    // Google API key, OAuth client secret / refresh token
    r"\bAIza[0-9A-Za-z_-]{35}\b",
    r"\bGOCSPX-[0-9A-Za-z_-]{20,}",
    r"\b1//0[0-9A-Za-z_-]{30,}",
    r"\bya29\.[0-9A-Za-z_-]{20,}",
    // Azure storage / service bus keys and SAS signatures
    r"(?i)(?<=AccountKey=)[A-Za-z0-9+/=]{20,}",
    r"(?i)(?<=SharedAccessKey=)[A-Za-z0-9+/=]{20,}",
    r"(?i)(?<=[?&]sig=)[A-Za-z0-9%+/=]{16,}",
    // GitHub
    r"\bgh[pousr]_[A-Za-z0-9]{30,}\b",
    r"\bgithub_pat_[A-Za-z0-9_]{40,}\b",
    // GitLab
    r"\bgl(?:pat|dt|rt|ptt|cbt|oas|soat|ft|imt|agent|wt)-[A-Za-z0-9_-]{20,}",
    // Slack tokens and webhooks
    r"\bxox[abposre]-[A-Za-z0-9-]{10,}",
    r"\bxapp-\d-[A-Za-z0-9-]{10,}",
    r"hooks\.slack\.com/(?:services|workflows|triggers)/[A-Za-z0-9/_-]+",
    // Discord webhook and bot token
    r"discord(?:app)?\.com/api/webhooks/\d+/[A-Za-z0-9_-]+",
    r"\b[MN][A-Za-z\d_-]{23,25}\.[A-Za-z\d_-]{6}\.[A-Za-z\d_-]{27,}\b",
    // Stripe
    r"\b(?:sk|rk|pk)_(?:live|test)_[A-Za-z0-9]{10,}\b",
    r"\bwhsec_[A-Za-z0-9]{20,}\b",
    // AI providers (Anthropic, OpenAI, ...)
    r"\bsk-(?:ant-|proj-|svcacct-|admin-)?[A-Za-z0-9_-]{20,}",
    r"\bhf_[A-Za-z0-9]{30,}\b",
    r"\br8_[A-Za-z0-9]{30,}\b",
    r"\bgsk_[A-Za-z0-9]{40,}\b",
    // package registries
    r"\bnpm_[A-Za-z0-9]{36}\b",
    r"\bpypi-AgE[A-Za-z0-9_-]{50,}",
    r"\boy2[a-z0-9]{43}\b", // NuGet
    r"\bdckr_pat_[A-Za-z0-9_-]{20,}",
    // infra and SaaS
    r"\bdop_v1_[a-f0-9]{64}\b",
    r"\bdo[ar]_v1_[a-f0-9]{64}\b",
    r"\bhvs\.[A-Za-z0-9_-]{24,}",
    r"\bhv[br]\.[A-Za-z0-9_-]{24,}",
    r"\btskey-[A-Za-z0-9-]{10,}",
    r"\bshp(?:at|ss|ca|pa)_[a-fA-F0-9]{32}\b",
    r"\bSG\.[A-Za-z0-9_-]{16,}\.[A-Za-z0-9_-]{16,}",
    r"\bkey-[0-9a-f]{32}\b", // Mailgun
    r"\bSK[0-9a-fA-F]{32}\b", // Twilio
    r"\bdp\.(?:pt|st|ct|sa|scim|audit)\.[A-Za-z0-9]{30,}", // Doppler
    r"\bglc_[A-Za-z0-9+/=_-]{30,}", // Grafana cloud
    r"\bglsa_[A-Za-z0-9_]{30,}", // Grafana service account
    r"\bnfp_[A-Za-z0-9]{30,}", // Netlify
    r"\bvercel_[A-Za-z0-9]{20,}",
    r"\bfigd_[A-Za-z0-9_-]{30,}",
    r"\blin_api_[A-Za-z0-9]{30,}",
    r"\bntn_[A-Za-z0-9]{30,}|\bsecret_[A-Za-z0-9]{40,}", // Notion
    r"\bATATT3[A-Za-z0-9_=-]{30,}", // Atlassian
    r"\b\d{8,10}:AA[A-Za-z0-9_-]{30,}\b", // Telegram bot
    r"\bEAA[A-Za-z0-9]{60,}", // Facebook
    // JSON Web Tokens (and other eyJ... base64 JSON blobs)
    r"\beyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}(?:\.[A-Za-z0-9_-]*)?",
];

/// every match of a known secret format, with MARK after its first two characters; already hidden text stays
pub fn hide_fakes(text: &str) -> Res<String> {
    let known: Vec<Regex> = KNOWN.iter().map(|p| RegexBuilder::new(p).backtrack_limit(100_000_000).build().map_err(|e| format!("{p}: {e}"))).collect::<Res<_>>()?;
    let mut text = text.to_string();
    for _ in 0..20 {   // a match can hold another; repeat until nothing matches
        let mut changed = false;
        for rx in &known {
            let mut out = String::with_capacity(text.len());
            let mut last = 0;
            for m in rx.find_iter(&text) {
                let m = m.map_err(|e| e.to_string())?;
                let s = m.as_str();
                let cut = s.char_indices().nth(2).map_or(s.len(), |(i, _)| i);
                out.push_str(&text[last..m.start()]);
                out.push_str(&s[..cut]);
                out.push(MARK);
                out.push_str(&s[cut..]);
                last = m.end();
                changed = true;
            }
            out.push_str(&text[last..]);
            text = out;
        }
        if !changed { return Ok(text); }
    }
    Err("fake secrets still match after 20 passes".into())
}

pub fn run(files: &[&str]) -> Res {
    if files.is_empty() { return Err("usage: cargo xtask hide-fakes FILE...".into()); }
    for f in files {
        let text = std::fs::read_to_string(f).map_err(|e| format!("{f}: {e}"))?;
        let hidden = hide_fakes(&text)?;
        if hidden != text {
            std::fs::write(f, &hidden).map_err(|e| format!("{f}: {e}"))?;
            println!("{f}: {} markers added", hidden.matches(MARK).count() - text.matches(MARK).count());
        } else {
            println!("{f}: nothing to hide");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_once_and_stays_hidden() {
        let fake = format!("token ghp_{} and {}", "a".repeat(36), "AKIA0123456789ABCDEF");
        let once = hide_fakes(&fake).unwrap();
        assert_eq!(once, format!("token gh{MARK}p_{} and AK{MARK}IA0123456789ABCDEF", "a".repeat(36)));
        assert_eq!(hide_fakes(&once).unwrap(), once);
    }

    #[test]
    fn the_fixtures_are_already_hidden() {
        let dir = crate::root().join("tests").join("fixtures");
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let text = std::fs::read_to_string(e.path()).unwrap();
            assert!(hide_fakes(&text).unwrap() == text, "{}: has an unhidden fake key", e.path().display());
        }
    }
}
