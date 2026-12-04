#[cfg(feature = "bench-profile")]
fn main() -> Result<(), &'static str> {
    println!("memory_kib,passes,lanes,samples,min_ms,median_ms,max_ms");
    for memory in [65_536, 131_072, 262_144, 524_288] {
        for passes in 1..=3 {
            for lanes in [1, 2, 4] {
                let mut samples = cairn::pow::benchmark_profile(memory, passes, lanes, 9)?;
                samples.sort_unstable();
                println!(
                    "{memory},{passes},{lanes},9,{:.3},{:.3},{:.3}",
                    samples[0].as_secs_f64() * 1000.0,
                    samples[4].as_secs_f64() * 1000.0,
                    samples[8].as_secs_f64() * 1000.0
                );
            }
        }
    }
    Ok(())
}

#[cfg(not(feature = "bench-profile"))]
fn main() {
    eprintln!("Run with --features bench-profile to measure Argon2d profiles.");
    std::process::exit(2);
}
