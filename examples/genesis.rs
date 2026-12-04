use std::{
    env,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

use cairn::{Network, ledger::Block, pow, transport::Result};

fn main() -> Result<()> {
    let mut args = env::args().skip(1);
    let network = Network::named(
        &args
            .next()
            .ok_or("provide network, last nonce and worker count")?,
    )?;
    let end = args.next().ok_or("last nonce required")?.parse()?;
    let parallelism = thread::available_parallelism()?.get().min(8) as u16;
    let workers = args.next().map_or(Ok(parallelism), |count| count.parse())?;
    if workers > parallelism || args.next().is_some() {
        return Err("invalid genesis worker count or trailing arguments".into());
    }
    let stop = Arc::new(AtomicBool::new(false));
    let signal = Arc::clone(&stop);
    ctrlc::set_handler(move || signal.store(true, Ordering::Relaxed))?;
    let mut header = Block::genesis(network).header;
    header.nonce = 0;
    let header = pow::mine(
        &header,
        end,
        workers,
        u32::from(workers) * pow::MEMORY_KIB,
        &stop,
    )?
    .ok_or("no genesis proof in the scanned range")?;
    let tag = pow::Verifier::new()?.tag(&header)?;
    if tag > header.target {
        return Err("genesis proof reconstruction differs".into());
    }
    println!(
        "network={} nonce={}\nheader={}\nchallenge={}\nsalt={}\nproof={}\nid={}",
        network.name(),
        header.nonce,
        hex::encode(header.encode()),
        hex::encode(header.challenge()),
        hex::encode(header.salt()),
        hex::encode(tag),
        hex::encode(header.id())
    );
    Ok(())
}
