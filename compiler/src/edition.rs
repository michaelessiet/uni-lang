//! Editions and the compiler's own version (SPEC.md section 12.1, docs/stability.md).
//!
//! A package names its edition in `uni.toml` (`edition = "2026"`) and the oldest compiler that
//! builds it (`uni = ">=0.1"`). Every file of a package is checked in that package's edition,
//! so a program may mix packages of different editions. A change that would break programs
//! that compile today goes in a new edition: the checker asks `Checker::edition_at` for the
//! edition of the code it is looking at, and `modules::load` knows each file's edition before
//! it parses it, for a change of syntax.

use crate::pkg::Version;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Edition {
    E2026,
    /// `edition = "next"`: the changes planned for the edition after the newest, to try them.
    /// It has no stability guarantee, and every package in it gets a warning (W0004).
    Next,
}

/// The editions this compiler knows, oldest first, as written in `uni.toml`.
pub const KNOWN: &[(&str, Edition)] = &[("2026", Edition::E2026)];

/// The edition of a file that belongs to no package, and the one `uni new` writes.
pub const NEWEST: Edition = Edition::E2026;

/// The edition of a package whose `uni.toml` names none: the first, so that a package written
/// before editions keeps meaning what it meant.
pub const UNNAMED: Edition = Edition::E2026;

impl Edition {
    pub fn name(self) -> &'static str {
        match self {
            Edition::E2026 => "2026",
            Edition::Next => "next",
        }
    }

    /// The edition `edition = "..."` names, or why it names none.
    pub fn parse(text: &str) -> Result<Edition, String> {
        if text == "next" {
            return Ok(Edition::Next);
        }
        if let Some((_, e)) = KNOWN.iter().find(|(n, _)| *n == text) {
            return Ok(*e);
        }
        let known: Vec<String> = KNOWN.iter().map(|(n, _)| format!("\"{}\"", n)).collect();
        let newest = KNOWN.last().map(|(n, _)| *n).unwrap_or("");
        match (text.parse::<u32>(), newest.parse::<u32>()) {
            (Ok(year), Ok(last)) if year > last => Err(format!(
                "edition \"{}\" is newer than this uni {}, which knows {}; install a newer uni",
                text,
                env!("CARGO_PKG_VERSION"),
                known.join(", ")
            )),
            _ => Err(format!("unknown edition \"{}\"; the editions are {}", text, known.join(", "))),
        }
    }
}

/// The version of this compiler. A build made before a release, such as `0.2.0-rc.1` or
/// `0.2.0-nightly.20270115`, counts as the release it leads to, so that packages written for
/// that release can be tried with it.
pub fn compiler_version() -> Version {
    release_of(env!("CARGO_PKG_VERSION"))
}

/// The release a compiler's version is, or leads to: `0.2.0` for `0.2.0-rc.1`.
fn release_of(version: &str) -> Version {
    let end = version.find(['-', '+']).unwrap_or(version.len());
    crate::pkg::parse_version(&version[..end]).unwrap_or(Version(0, 0, 0))
}

/// The `uni = ">=0.1"` that `uni new` writes: this compiler's major and minor version.
pub fn requirement_for_new() -> String {
    let v = compiler_version();
    format!(">={}.{}", v.0, v.1)
}

/// Checks `uni = ">=X.Y.Z"` against this compiler: Ok when it is new enough.
pub fn check_requirement(text: &str) -> Result<(), String> {
    let Some(min) = text.trim().strip_prefix(">=").map(str::trim).and_then(crate::pkg::parse_version) else {
        return Err(format!("`uni = \"{}\"` is not a minimum version; write it as `uni = \">=0.1\"`", text));
    };
    let have = compiler_version();
    if have < min {
        return Err(format!("this package needs uni {} or newer, and this is uni {}; install a newer uni", text.trim().trim_start_matches(">=").trim(), env!("CARGO_PKG_VERSION")));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editions_and_requirements() {
        assert_eq!(Edition::parse("2026"), Ok(Edition::E2026));
        assert_eq!(Edition::parse("next"), Ok(Edition::Next));
        assert!(Edition::parse("2025").unwrap_err().starts_with("unknown edition \"2025\""));
        assert!(Edition::parse("2031").unwrap_err().contains("is newer than this uni"));
        assert!(Edition::parse("latest").unwrap_err().starts_with("unknown edition"));
        assert!(check_requirement(">=0.1").is_ok());
        assert!(check_requirement(">= 0.0.1").is_ok());
        assert!(check_requirement(">=999.0").unwrap_err().contains("needs uni 999.0 or newer"));
        assert!(check_requirement("0.1").unwrap_err().contains("not a minimum version"));
        assert!(check_requirement("^0.1").is_err());
    }

    #[test]
    fn a_pre_release_counts_as_its_release() {
        assert_eq!(release_of("0.2.0"), Version(0, 2, 0));
        assert_eq!(release_of("0.2.0-rc.1"), Version(0, 2, 0));
        assert_eq!(release_of("1.4.2-nightly.20270115"), Version(1, 4, 2));
        assert_eq!(release_of("0.3.0-dev+d134becd87"), Version(0, 3, 0));
        assert_eq!(release_of("0.3.0+d134becd87"), Version(0, 3, 0));
        // Every real version of this compiler is understood.
        assert!(compiler_version() > Version(0, 0, 0));
    }
}
