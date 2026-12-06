use serde::{Deserialize, Serialize};

/// Top-level identity record. Serialises to/from the MongoDB document
/// schema produced by persona_generator.py.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum IdentityCountryGeo {
    US,
    UK,
    JP,
    DE,
    FR,
    CA,
    AU,
    IN,
    BR,
    KR,
    IT,
    ES,
    NL,
    PL,
    SE,
    MX,
    SG,
    ZA,
}

impl IdentityCountryGeo {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::US => "US",
            Self::UK => "UK",
            Self::JP => "JP",
            Self::DE => "DE",
            Self::FR => "FR",
            Self::CA => "CA",
            Self::AU => "AU",
            Self::IN => "IN",
            Self::BR => "BR",
            Self::KR => "KR",
            Self::IT => "IT",
            Self::ES => "ES",
            Self::NL => "NL",
            Self::PL => "PL",
            Self::SE => "SE",
            Self::MX => "MX",
            Self::SG => "SG",
            Self::ZA => "ZA",
        }
    }
}

impl TryFrom<&str> for IdentityCountryGeo {
    type Error = String;

    fn try_from(s: &str) -> Result<Self, Self::Error> {
        match s {
            "US" => Ok(Self::US),
            "UK" => Ok(Self::UK),
            "JP" => Ok(Self::JP),
            "DE" => Ok(Self::DE),
            "FR" => Ok(Self::FR),
            "CA" => Ok(Self::CA),
            "AU" => Ok(Self::AU),
            "IN" => Ok(Self::IN),
            "BR" => Ok(Self::BR),
            "KR" => Ok(Self::KR),
            "IT" => Ok(Self::IT),
            "ES" => Ok(Self::ES),
            "NL" => Ok(Self::NL),
            "PL" => Ok(Self::PL),
            "SE" => Ok(Self::SE),
            "MX" => Ok(Self::MX),
            "SG" => Ok(Self::SG),
            "ZA" => Ok(Self::ZA),
            other => Err(format!("unknown country code: {other}")),
        }
    }
}

/// A persona. Unset fields are not spoofed; the browser keeps its real value.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Identity {
    pub id: Option<u64>,

    /// None means desktop.
    pub device_model: Option<String>,
    /// Defaults to true (laptop on battery). False keeps the real battery values.
    #[serde(default = "default_true")]
    pub has_battery: bool,
    /// Unused; kept so old records still parse.
    #[serde(default = "default_true")]
    pub has_mouse: bool,
    #[serde(default)]
    pub has_touch: bool,

    // UA group: the UA is spoofed only when all five are set.
    pub os: Option<Os>,
    pub os_version: Option<String>,
    pub platform: Option<PlatformInfo>,
    pub browser: Option<Browser>,
    /// e.g. [124, 0, 6367, 78]
    pub browser_version: Option<Vec<u16>>,

    /// Only used for mobile personas.
    pub screen: Option<ScreenResolution>,
    pub hardware_concurrency: Option<u8>,
    /// deviceMemory in GiB
    pub memory: Option<u8>,
    /// WebGL vendor/renderer strings.
    pub gpu: Option<Gpu>,

    /// Unused; kept so old records still parse.
    pub geo: Option<IdentityCountryGeo>,

    /// e.g. ["en-US", "en"]. None or empty keeps the real languages.
    pub language: Option<Vec<String>>,
    pub history_count: Option<u16>,
    /// Full URL with credentials
    pub proxy: Option<String>,
    /// IANA name. Unset with a proxy: the exit IP's timezone is used.
    pub timezone: Option<String>,
    /// Canvas and font noise seed; None means no noise. See `noise_seed_from`.
    pub noise_seed: Option<u32>,
}

fn default_true() -> bool {
    true
}

/// A stable seed for `noise_seed` from any values you have (FNV-1a).
pub fn noise_seed_from(parts: Vec<&str>) -> u32 {
    let text = parts.join("|");
    text.bytes().fold(0x811c_9dc5, |h, b| (h ^ b as u32).wrapping_mul(0x0100_0193))
}

/// The five UA fields, all set.
#[derive(Debug, Clone, Copy)]
pub struct UaPersona<'a> {
    pub os: &'a Os,
    pub os_version: &'a str,
    pub platform: &'a PlatformInfo,
    pub browser: &'a Browser,
    pub browser_version: &'a [u16],
}

impl Identity {
    /// Deserialize from a raw JSON string (MongoDB extended JSON).
    pub fn from_json(s: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(s)
    }

    /// The language list, if set and not empty.
    pub fn languages(&self) -> Option<&[String]> {
        self.language.as_deref().filter(|list| !list.is_empty())
    }

    /// The UA fields when all five are set; otherwise None and the UA is not spoofed.
    pub fn ua_persona(&self) -> Option<UaPersona<'_>> {
        match (
            &self.os,
            &self.os_version,
            &self.platform,
            &self.browser,
            &self.browser_version,
        ) {
            (Some(os), Some(os_version), Some(platform), Some(browser), Some(browser_version)) => {
                Some(UaPersona {
                    os,
                    os_version,
                    platform,
                    browser,
                    browser_version,
                })
            }
            _ => None,
        }
    }

    /// UA fields left unset while others are set. Empty if all or none are set.
    pub fn ua_missing(&self) -> Vec<&'static str> {
        let fields = [
            ("os", self.os.is_some()),
            ("os_version", self.os_version.is_some()),
            ("platform", self.platform.is_some()),
            ("browser", self.browser.is_some()),
            ("browser_version", self.browser_version.is_some()),
        ];
        if fields.iter().all(|(_, set)| *set) || fields.iter().all(|(_, set)| !*set) {
            return Vec::new();
        }
        fields
            .iter()
            .filter(|(_, set)| !*set)
            .map(|(name, _)| *name)
            .collect()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlatformInfo {
    pub bitness: Option<String>,
    pub architecture: Option<String>,
    pub navigator_platform: NavigatorPlatform,
    pub version: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum NavigatorPlatform {
    #[serde(rename = "Win32")]
    Win32,
    #[serde(rename = "MacIntel")]
    MacIntel,
    #[serde(rename = "Linux x86_64")]
    LinuxX86_64,
    #[serde(rename = "Linux armv81")]
    LinuxArmV81,
    #[serde(rename = "iPhone")]
    IPhone,
    Other(String),
}

impl NavigatorPlatform {
    pub fn as_str(&self) -> &str {
        match self {
            Self::Win32 => "Win32",
            Self::MacIntel => "MacIntel",
            Self::LinuxX86_64 => "Linux x86_64",
            Self::LinuxArmV81 => "Linux armv81",
            Self::IPhone => "iPhone",
            Self::Other(s) => s.as_str(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScreenResolution {
    pub logical_width: u16,
    pub logical_height: u16,
    pub original_width: u16,
    pub original_height: u16,
    pub density_pixel_ratio: f32,
}

/// GPU identity — drives WebGL parameter spoofing.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Gpu {
    pub vendor: String,
    /// e.g. "ANGLE (NVIDIA GeForce RTX 3080...)"
    pub webgl_renderer: String,
    /// Exact UNMASKED_VENDOR_WEBGL string, e.g. "Google Inc. (NVIDIA)"
    pub webgl_vendor: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Os {
    Windows,
    Macintosh,
    Linux,
    Android,
    Ios,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Browser {
    Chrome,
    Safari,
    Edge,
}
