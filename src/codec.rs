use crate::{Result, require};

pub const HEADER_BYTES: usize = 122;
pub const MAX_BLOCK: usize = 1_048_576;
pub const MAX_TX: usize = 32_768;
pub const MAX_TX_INPUTS: u16 = 128;

pub const fn transaction_size(inputs: usize, outputs: usize) -> usize {
    // Callers supply the codec's bounded input and output counts.
    23 + 132 * inputs + 40 * outputs
}
pub type Id = [u8; 32];

struct Reader<'a> {
    left: &'a [u8],
}

impl<'a> Reader<'a> {
    fn take(&mut self, length: usize) -> Result<&'a [u8]> {
        require(length <= self.left.len(), "truncated")?;
        let (bytes, left) = self.left.split_at(length);
        self.left = left;
        Ok(bytes)
    }

    fn fixed<const N: usize>(&mut self) -> Result<[u8; N]> {
        self.take(N)?.try_into().map_err(|_| "truncated")
    }

    fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_be_bytes(self.fixed()?))
    }

    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_be_bytes(self.fixed()?))
    }

    fn u64(&mut self) -> Result<u64> {
        Ok(u64::from_be_bytes(self.fixed()?))
    }

    fn count(&mut self, max: u16) -> Result<usize> {
        let count = self.u16()?;
        require(count <= max, "count")?;
        Ok(usize::from(count))
    }

    fn end(&self) -> Result<()> {
        require(self.left.is_empty(), "trailing")
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Header {
    pub version: u16,
    pub network: u32,
    pub height: u32,
    pub parent: Id,
    pub merkle: Id,
    pub time: u64,
    pub target: Id,
    pub nonce: u64,
}

impl Header {
    pub fn decode(raw: &[u8]) -> Result<Self> {
        require(raw.len() == HEADER_BYTES, "header-size")?;
        let mut r = Reader { left: raw };
        let header = Self {
            version: r.u16()?,
            network: r.u32()?,
            height: r.u32()?,
            parent: r.fixed()?,
            merkle: r.fixed()?,
            time: r.u64()?,
            target: r.fixed()?,
            nonce: r.u64()?,
        };
        require(header.version == 1, "block-version")?;
        Ok(header)
    }

    pub fn encode(&self) -> [u8; HEADER_BYTES] {
        let mut bytes = [0; HEADER_BYTES];
        bytes[..2].copy_from_slice(&self.version.to_be_bytes());
        bytes[2..6].copy_from_slice(&self.network.to_be_bytes());
        bytes[6..10].copy_from_slice(&self.height.to_be_bytes());
        bytes[10..42].copy_from_slice(&self.parent);
        bytes[42..74].copy_from_slice(&self.merkle);
        bytes[74..82].copy_from_slice(&self.time.to_be_bytes());
        bytes[82..114].copy_from_slice(&self.target);
        bytes[114..].copy_from_slice(&self.nonce.to_be_bytes());
        bytes
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct Outpoint {
    pub id: Id,
    pub index: u32,
}

impl Outpoint {
    pub fn key(self) -> [u8; 36] {
        let mut key = [0; 36];
        key[..32].copy_from_slice(&self.id);
        key[32..].copy_from_slice(&self.index.to_be_bytes());
        key
    }

    pub fn from_key(key: &[u8]) -> Result<Self> {
        let mut reader = Reader { left: key };
        let outpoint = Self {
            id: reader.fixed()?,
            index: reader.u32()?,
        };
        reader.end()?;
        Ok(outpoint)
    }
}

#[derive(Clone, Debug)]
pub struct Input {
    pub point: Outpoint,
    pub owner: Id,
    pub signature: [u8; 64],
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Output {
    pub amount: u64,
    pub owner: Id,
}

pub struct Tx<'a> {
    pub raw: &'a [u8],
    pub network: u32,
    pub kind: u8,
    pub height: u32,
    pub extra: u64,
    pub inputs: Vec<Input>,
    pub outputs: Vec<Output>,
}

impl<'a> Tx<'a> {
    pub fn decode(raw: &'a [u8]) -> Result<Self> {
        require(raw.len() <= MAX_TX, "size")?;
        let mut r = Reader { left: raw };
        let version = r.u16()?;
        let network = r.u32()?;
        let [kind] = r.fixed()?;
        let height = r.u32()?;
        let extra = r.u64()?;
        require(version == 1 && kind <= 1, "tx-version-kind")?;
        let ni = r.count(MAX_TX_INPUTS)?;
        require(r.left.len() >= ni * 132 + 2, "truncated")?;
        let mut inputs = Vec::with_capacity(ni);
        for _ in 0..ni {
            inputs.push(Input {
                point: Outpoint {
                    id: r.fixed()?,
                    index: r.u32()?,
                },
                owner: r.fixed()?,
                signature: r.fixed()?,
            });
        }
        let no = r.count(128)?;
        require(r.left.len() >= no * 40, "truncated")?;
        let mut outputs = Vec::with_capacity(no);
        for _ in 0..no {
            outputs.push(Output {
                amount: r.u64()?,
                owner: r.fixed()?,
            });
        }
        r.end()?;
        Ok(Self {
            raw,
            network,
            kind,
            height,
            extra,
            inputs,
            outputs,
        })
    }

    pub fn unsigned(&self) -> Vec<u8> {
        let mut raw = self.raw.to_vec();
        for i in 0..self.inputs.len() {
            let start = 21 + i * 132 + 68;
            raw[start..start + 64].fill(0);
        }
        raw
    }
}

pub fn encode_tx(
    network: u32,
    kind: u8,
    height: u32,
    extra: u64,
    inputs: &[Input],
    outputs: &[Output],
) -> Result<Vec<u8>> {
    require(
        kind <= 1 && inputs.len() <= usize::from(MAX_TX_INPUTS) && outputs.len() <= 128,
        "tx-size-kind",
    )?;
    let mut raw = Vec::with_capacity(transaction_size(inputs.len(), outputs.len()));
    raw.extend(1u16.to_be_bytes());
    raw.extend(network.to_be_bytes());
    raw.push(kind);
    raw.extend(height.to_be_bytes());
    raw.extend(extra.to_be_bytes());
    raw.extend((inputs.len() as u16).to_be_bytes());
    for input in inputs {
        raw.extend(input.point.key());
        raw.extend(input.owner);
        raw.extend(input.signature);
    }
    raw.extend((outputs.len() as u16).to_be_bytes());
    for output in outputs {
        raw.extend(output.amount.to_be_bytes());
        raw.extend(output.owner);
    }
    Ok(raw)
}

pub fn encode_block(header: &Header, txs: &[&[u8]]) -> Result<Vec<u8>> {
    require(
        txs.len() <= 1024 && txs.iter().all(|tx| tx.len() <= MAX_TX),
        "count",
    )?;
    let size = HEADER_BYTES + 2 + txs.iter().map(|tx| 4 + tx.len()).sum::<usize>();
    require(size <= MAX_BLOCK, "block-size")?;
    let mut raw = Vec::with_capacity(size);
    raw.extend(header.encode());
    raw.extend((txs.len() as u16).to_be_bytes());
    for tx in txs {
        raw.extend((tx.len() as u32).to_be_bytes());
        raw.extend(*tx);
    }
    Ok(raw)
}

pub struct Block<'a> {
    pub header: Header,
    pub txs: Vec<Tx<'a>>,
}

impl<'a> Block<'a> {
    pub fn decode(raw: &'a [u8]) -> Result<Self> {
        require(raw.len() <= MAX_BLOCK, "size")?;
        let mut r = Reader { left: raw };
        let header = Header::decode(r.take(HEADER_BYTES)?)?;
        let count = r.count(1024)?;
        require(r.left.len() >= count * 4, "truncated")?;
        let mut txs = Vec::with_capacity(count);
        for _ in 0..count {
            let size = r.u32()? as usize;
            require(size <= MAX_TX, "count")?;
            txs.push(Tx::decode(r.take(size)?)?);
        }
        r.end()?;
        Ok(Self { header, txs })
    }
}
