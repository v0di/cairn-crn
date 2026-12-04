use crate::Result;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
#[repr(u32)]
pub enum Network {
    Mainnet = 0x5051_0001,
    Testnet = 0x5051_0002,
    Regtest = 0x5051_0003,
}

impl Network {
    pub fn named(name: &str) -> Result<Self> {
        match name {
            "mainnet" => Ok(Self::Mainnet),
            "testnet" => Ok(Self::Testnet),
            "regtest" => Ok(Self::Regtest),
            _ => Err("network"),
        }
    }

    pub fn from_id(id: u32) -> Result<Self> {
        match id {
            0x5051_0001 => Ok(Self::Mainnet),
            0x5051_0002 => Ok(Self::Testnet),
            0x5051_0003 => Ok(Self::Regtest),
            _ => Err("network"),
        }
    }

    pub const fn id(self) -> u32 {
        self as u32
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Mainnet => "mainnet",
            Self::Testnet => "testnet",
            Self::Regtest => "regtest",
        }
    }

    pub(crate) const fn address_prefix(self) -> &'static str {
        match self {
            Self::Mainnet => "crn1",
            Self::Testnet => "tcrn1",
            Self::Regtest => "rcrn1",
        }
    }

    pub const fn port(self) -> u16 {
        match self {
            Self::Mainnet => 49_701,
            Self::Testnet => 59_701,
            Self::Regtest => 39_701,
        }
    }

    pub const fn block_seconds(self) -> u64 {
        if matches!(self, Self::Regtest) {
            10
        } else {
            300
        }
    }

    pub(crate) const fn half_life(self) -> u64 {
        if matches!(self, Self::Regtest) {
            60
        } else {
            172_800
        }
    }

    pub(crate) const fn maturity(self) -> u32 {
        if matches!(self, Self::Regtest) {
            3
        } else {
            100
        }
    }

    pub(crate) const fn initial_bits(self) -> usize {
        match self {
            Self::Mainnet => 501,
            Self::Testnet => 505,
            Self::Regtest => 511,
        }
    }

    pub(crate) const fn limit_bits(self) -> usize {
        match self {
            Self::Mainnet => 507,
            Self::Testnet => 510,
            Self::Regtest => 512,
        }
    }

    pub(crate) const fn genesis_time(self) -> u64 {
        if matches!(self, Self::Regtest) {
            1_794_614_400
        } else {
            1_796_313_600
        }
    }

    pub(crate) const fn genesis_nonce(self) -> u64 {
        match self {
            Self::Mainnet => 3261,
            Self::Testnet => 44,
            Self::Regtest => 1,
        }
    }
}
