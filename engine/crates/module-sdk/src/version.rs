//! The contract version and the version a module requires.
//!
//! Stability: a change to the contract is either an addition (the minor version grows, and every
//! module of the same major version still compiles and works) or a new major version (a module that
//! requires the old one does not compile until its author updates it).
//!
//! A module states its requirement with [`sdk_requirement!`](crate::sdk_requirement), a constant
//! evaluated by the compiler: if this version of the crate does not meet it, the module's build
//! fails (the check «під час build», `tests/extension_ui/sdk_major_mismatch.rs`). When the host
//! assembles the application (`module-host`), it checks the manifest's requirement again, in case
//! the manifest came as data.

use serde::{Deserialize, Serialize};

/// A version of the contract: `major.minor`.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
    schemars::JsonSchema,
)]
pub struct SdkVersion {
    pub major: u16,
    pub minor: u16,
}

/// The version of the contract this crate implements.
pub const SDK_VERSION: SdkVersion = SdkVersion { major: 1, minor: 0 };

impl std::fmt::Display for SdkVersion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}", self.major, self.minor)
    }
}

/// The contract version a module needs: a major version and the lowest minor version (`"1.x"` is
/// any minor version of 1, `"1.2"` is 1.2 or newer within 1). It can only be obtained through
/// [`SdkRequirement::parse`] or the macro [`sdk_requirement!`](crate::sdk_requirement).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(try_from = "String", into = "String")]
#[schemars(with = "String")]
pub struct SdkRequirement {
    major: u16,
    min_minor: u16,
}

/// Why a text is no requirement of the contract.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequirementError {
    /// Not `<major>.x` nor `<major>.<minor>` of decimal digits.
    Malformed,
    /// A number does not fit 16 bits.
    TooLarge,
}

impl std::fmt::Display for RequirementError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            RequirementError::Malformed => {
                "версія module-sdk має вигляд «1.x» або «1.2» (мажорна й мінорна версії)"
            }
            RequirementError::TooLarge => "номер версії module-sdk завеликий",
        })
    }
}

impl std::error::Error for RequirementError {}

impl SdkRequirement {
    /// Parses `"<major>.x"` or `"<major>.<minor>"`. A `const fn`: the macro
    /// [`sdk_requirement!`](crate::sdk_requirement) runs it in the compiler.
    pub const fn parse(text: &str) -> Result<Self, RequirementError> {
        let bytes = text.as_bytes();
        let (major, dot) = match number(bytes, 0) {
            Ok(v) => v,
            Err(e) => return Err(e),
        };
        if dot >= bytes.len() || bytes[dot] != b'.' {
            return Err(RequirementError::Malformed);
        }
        let rest = dot + 1;
        if rest + 1 == bytes.len() && bytes[rest] == b'x' {
            return Ok(SdkRequirement {
                major,
                min_minor: 0,
            });
        }
        match number(bytes, rest) {
            Ok((min_minor, end)) if end == bytes.len() => Ok(SdkRequirement { major, min_minor }),
            Ok(_) => Err(RequirementError::Malformed),
            Err(e) => Err(e),
        }
    }

    /// The requirement a module states, checked by the compiler: a malformed text or a
    /// requirement [`SDK_VERSION`] does not meet stops the build with the reason. Used through
    /// [`sdk_requirement!`](crate::sdk_requirement).
    #[expect(
        clippy::panic,
        reason = "evaluated only in a constant (sdk_requirement!): the panic is the error of \
                  compilation that refuses a module of another version of the contract"
    )]
    pub const fn checked(text: &str) -> Self {
        match Self::parse(text) {
            Ok(r) if r.is_met_by(SDK_VERSION) => r,
            Ok(_) => {
                panic!("module-sdk: модуль потребує іншої версії контракту, ніж 1.0 цієї збірки")
            }
            Err(_) => panic!("module-sdk: версія контракту має вигляд «1.x» або «1.2»"),
        }
    }

    /// Whether `version` meets the requirement: the same major version and an equal or newer minor
    /// version.
    pub const fn is_met_by(&self, version: SdkVersion) -> bool {
        version.major == self.major && version.minor >= self.min_minor
    }

    /// The major version required.
    pub const fn major(&self) -> u16 {
        self.major
    }
}

/// A decimal number of `bytes` from `start` and the position after it.
const fn number(bytes: &[u8], start: usize) -> Result<(u16, usize), RequirementError> {
    let mut i = start;
    let mut value: u32 = 0;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        #[expect(
            clippy::as_conversions,
            reason = "a const fn: `From` is not callable here; a digit (0..=9) widens to u32"
        )]
        let digit = (bytes[i] - b'0') as u32;
        value = value * 10 + digit;
        if value > 0xFFFF {
            return Err(RequirementError::TooLarge);
        }
        i += 1;
    }
    if i == start {
        return Err(RequirementError::Malformed);
    }
    #[expect(
        clippy::as_conversions,
        reason = "a const fn: the value was checked to fit 16 bits above"
    )]
    let narrow = value as u16;
    Ok((narrow, i))
}

impl TryFrom<String> for SdkRequirement {
    type Error = RequirementError;
    fn try_from(text: String) -> Result<Self, Self::Error> {
        Self::parse(&text)
    }
}

impl From<SdkRequirement> for String {
    fn from(r: SdkRequirement) -> String {
        r.to_string()
    }
}

impl std::fmt::Display for SdkRequirement {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.min_minor == 0 {
            write!(f, "{}.x", self.major)
        } else {
            write!(f, "{}.{}", self.major, self.min_minor)
        }
    }
}

/// Declares a module's requirement as a constant checked by the compiler:
///
/// ```
/// module_sdk::sdk_requirement!(pub SDK = "1.x");
/// assert_eq!(SDK.major(), 1);
/// ```
///
/// A requirement that this version of the contract does not meet is a compile error:
///
/// ```compile_fail
/// module_sdk::sdk_requirement!(pub SDK = "2.x");
/// ```
#[macro_export]
macro_rules! sdk_requirement {
    ($vis:vis $name:ident = $req:literal) => {
        // The check is written out here instead of calling `SdkRequirement::checked`, so that the
        // compiler error points only at the module's requirement and is the same with and without
        // the standard library sources (`tests/extension_ui/sdk_major_mismatch.stderr`).
        $vis const $name: $crate::version::SdkRequirement =
            match $crate::version::SdkRequirement::parse($req) {
                ::core::result::Result::Ok(r) if r.is_met_by($crate::version::SDK_VERSION) => r,
                ::core::result::Result::Ok(_) => ::core::panic!(
                    "module-sdk: модуль потребує іншої версії контракту, ніж 1.0 цієї збірки"
                ),
                ::core::result::Result::Err(_) => {
                    ::core::panic!("module-sdk: версія контракту має вигляд «1.x» або «1.2»")
                }
            };
        // An unnamed constant is always evaluated, so the check runs even if nothing uses `$name`.
        const _: $crate::version::SdkRequirement = $name;
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_requirement_is_a_major_version_and_the_least_minor_one() {
        let any = SdkRequirement::parse("1.x").unwrap();
        assert!(any.is_met_by(SdkVersion { major: 1, minor: 0 }));
        assert!(any.is_met_by(SdkVersion { major: 1, minor: 7 }));
        assert!(!any.is_met_by(SdkVersion { major: 2, minor: 0 }));
        let newer = SdkRequirement::parse("1.2").unwrap();
        assert!(!newer.is_met_by(SdkVersion { major: 1, minor: 1 }));
        assert!(newer.is_met_by(SdkVersion { major: 1, minor: 2 }));
        assert_eq!(newer.to_string(), "1.2");
        assert_eq!(any.to_string(), "1.x");
    }

    #[test]
    fn a_malformed_requirement_is_refused() {
        for text in ["", "1", "1.", "x.1", "1.y", "1.2.3", "1.x1", "99999.x"] {
            assert!(SdkRequirement::parse(text).is_err(), "{text}");
        }
    }

    #[test]
    fn a_requirement_reads_back_from_its_text() {
        let r: SdkRequirement = serde_json::from_str("\"1.x\"").unwrap();
        assert_eq!(serde_json::to_string(&r).unwrap(), "\"1.x\"");
        assert!(serde_json::from_str::<SdkRequirement>("\"one\"").is_err());
    }
}
