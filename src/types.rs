use std::fmt;
use std::str::FromStr;

use serde::Serialize;

/// The kind of line a number belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum PhoneType {
    /// A fixed line.
    FixedLine,
    /// A mobile number.
    Mobile,
    /// Either: some countries, such as the US, don't tell them apart by number.
    FixedLineOrMobile,
    /// A freephone number.
    TollFree,
    /// A premium rate number.
    PremiumRate,
    /// A number whose cost the caller and the receiver share.
    SharedCost,
    /// A voice over IP number.
    Voip,
    /// A personal number that forwards to a fixed line or a mobile.
    PersonalNumber,
    /// A pager.
    Pager,
    /// A company number that routes to its offices.
    Uan,
    /// A voicemail access number.
    Voicemail,
    /// None of these.
    Unknown,
}

impl PhoneType {
    /// The name in snake case, such as `fixed_line`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::FixedLine => "fixed_line",
            Self::Mobile => "mobile",
            Self::FixedLineOrMobile => "fixed_line_or_mobile",
            Self::TollFree => "toll_free",
            Self::PremiumRate => "premium_rate",
            Self::SharedCost => "shared_cost",
            Self::Voip => "voip",
            Self::PersonalNumber => "personal_number",
            Self::Pager => "pager",
            Self::Uan => "uan",
            Self::Voicemail => "voicemail",
            Self::Unknown => "unknown",
        }
    }
}

impl fmt::Display for PhoneType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for PhoneType {
    type Err = ();

    /// Reads the snake case name in either case, such as `mobile` or `FIXED_LINE`.
    fn from_str(name: &str) -> Result<Self, ()> {
        const ALL: [PhoneType; 12] = [
            PhoneType::FixedLine,
            PhoneType::Mobile,
            PhoneType::FixedLineOrMobile,
            PhoneType::TollFree,
            PhoneType::PremiumRate,
            PhoneType::SharedCost,
            PhoneType::Voip,
            PhoneType::PersonalNumber,
            PhoneType::Pager,
            PhoneType::Uan,
            PhoneType::Voicemail,
            PhoneType::Unknown,
        ];

        ALL.into_iter()
            .find(|kind| kind.as_str().eq_ignore_ascii_case(name))
            .ok_or(())
    }
}

impl From<phonenumber::Type> for PhoneType {
    fn from(kind: phonenumber::Type) -> Self {
        use phonenumber::Type;

        match kind {
            Type::FixedLine => Self::FixedLine,
            Type::Mobile => Self::Mobile,
            Type::FixedLineOrMobile => Self::FixedLineOrMobile,
            Type::TollFree => Self::TollFree,
            Type::PremiumRate => Self::PremiumRate,
            Type::SharedCost => Self::SharedCost,
            Type::Voip => Self::Voip,
            Type::PersonalNumber => Self::PersonalNumber,
            Type::Pager => Self::Pager,
            Type::Uan => Self::Uan,
            Type::Voicemail => Self::Voicemail,
            _ => Self::Unknown,
        }
    }
}
