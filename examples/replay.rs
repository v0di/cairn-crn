use cairn::Network;
use std::{env, error::Error, fs, path::Path, sync::atomic::AtomicBool, time::Instant};

use cairn::{ledger::Block, pow, store::Store};

type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;

fn main() -> Result<()> {
    let mut args = env::args().skip(1);
    let path = args
        .next()
        .ok_or("provide a new path for the disposable database")?;
    let path = Path::new(&path);
    let count = args
        .next()
        .map(|value| value.parse())
        .transpose()?
        .unwrap_or(64u32);
    if !(1..=8192).contains(&count) || args.next().is_some() {
        return Err("provide a count between 1 and 8192".into());
    }
    let epoch = Block::genesis(Network::Regtest).header.time;
    let clock = epoch + 10 * u64::from(count);
    let mut node = Store::create(Network::Regtest, path)?;
    let start = Instant::now();
    let mut accepted = Vec::with_capacity(count as usize);
    for height in 1..=count {
        let time = epoch + 10 * u64::from(height);
        let mut block = node
            .chain()
            .template(&node.tip_id(), time, 0, [1; 64], vec![])?;
        block.header = pow::mine(
            &block.header,
            1024,
            1,
            pow::MEMORY_KIB,
            &AtomicBool::new(false),
        )?
        .ok_or("nonce range exhausted")?;
        let verify = Instant::now();
        if !node.accept(block, clock)? {
            return Err("mined block failed to extend the chain".into());
        }
        accepted.push(verify.elapsed());
    }
    let tip = node.tip_id();
    let mine_commit = start.elapsed();
    drop(node);
    let start = Instant::now();
    let replay = Store::open(Network::Regtest, path, clock)?;
    let reopen_seconds = start.elapsed().as_secs_f64();
    if replay.tip_id() != tip || replay.chain().tip().height != count {
        return Err("replay differs".into());
    }
    let start = Instant::now();
    replay.verify(clock)?;
    let replay_seconds = start.elapsed().as_secs_f64();
    let bytes = fs::metadata(path)?.len();
    accepted.sort_unstable();
    let percentile_ms = |percentile: usize| {
        accepted[(accepted.len() * percentile).div_ceil(100) - 1].as_secs_f64() * 1000.0
    };
    println!(
        "{{\"blocks\":{count},\"database_bytes\":{bytes},\"mine_commit_seconds\":{:.3},\"reopen_seconds\":{reopen_seconds:.3},\"replay_seconds\":{replay_seconds:.3},\"accept_p50_ms\":{:.3},\"accept_p95_ms\":{:.3},\"accept_p99_ms\":{:.3}}}",
        mine_commit.as_secs_f64(),
        percentile_ms(50),
        percentile_ms(95),
        percentile_ms(99)
    );
    Ok(())
}
