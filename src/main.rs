use std::{
    env,
    error::Error,
    fs::{self, OpenOptions},
    io::{BufRead, Read, Write},
    path::Path,
    sync::atomic::AtomicBool,
    time::{SystemTime, UNIX_EPOCH},
};

use cairn::{
    Network, crypto,
    ledger::Block,
    pow,
    release::{Platform, TrustedRoot},
    release_policy::ReleasePolicy,
    store::Store,
    transaction::{Body, MAX_BYTES, Output, Transaction},
    wallet::Recovery,
    wallet_file,
};
use zeroize::Zeroizing;

mod connected_cli;

type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;

const HELP: &str = "Cairn proof-of-work
  Use --network mainnet|testnet|regtest before a command (default regtest).
  init DB
  verify DB
  recover-db SOURCE_DB NEW_DB
  create-wallet WALLET
  backup-wallet WALLET DESTINATION
  restore-wallet BACKUP WALLET
  change-password WALLET
  address WALLET
  balance DB ADDRESS
  sign DB WALLET DESTINATION AMOUNT_GRAINS FEE_GRAINS TX_FILE
  mine DB REWARD_ADDRESS [TX_FILE]
  verify-release MANIFEST SIGNATURE ARTIFACT ROOT_KEY_HEX ROOT_VERSION MIN_SEQUENCE
  init-release-policy POLICY ROOT_KEY_HEX ROOT_VERSION MIN_SEQUENCE
  accept-release POLICY MANIFEST SIGNATURE ARTIFACT
  identity-create FILE
  identity-id FILE
  invitation ENDPOINT NODE_ID
  serve DB BIND IDENTITY [--advertise ENDPOINT] [--peer IP:PORT] [--allow-peer ID] [--allow-wallet ID]
       [--open-peers] [--public-wallet] [--public-mining] [--prune-mib MIB]
  remote-status INVITATION IDENTITY
  remote-balance INVITATION IDENTITY ADDRESS
  remote-tx-status INVITATION IDENTITY TX_ID
  remote-submit INVITATION IDENTITY TX_FILE
  remote-pay INVITATION IDENTITY WALLET ADDRESS AMOUNT_GRAINS FEE_GRAINS TX_FILE
  remote-mine INVITATION IDENTITY REWARD_ADDRESS
  genesis
  Use the standalone cairn-node CLI to create, check, recover or compact pruned databases.";

fn main() -> std::process::ExitCode {
    match run(&env::args().skip(1).collect::<Vec<_>>()) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Cairn: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}

fn password() -> Result<Zeroizing<String>> {
    Ok(Zeroizing::new(rpassword::prompt_password(
        "Wallet password: ",
    )?))
}

fn clock() -> Result<u64> {
    Ok(SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs())
}

fn run(args: &[String]) -> Result<()> {
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    let (network, args) = match args.as_slice() {
        ["--network", name, rest @ ..] => (Network::named(name)?, rest),
        ["--network"] => return Err("network name required".into()),
        args => (Network::Regtest, args),
    };
    if let Some(result) = connected_cli::run(network, args) {
        return result;
    }
    match args {
        [] | ["--help" | "-h"] => println!("{HELP}"),
        ["--version" | "-V"] => println!("cairn {}", env!("CARGO_PKG_VERSION")),
        ["init", path] => {
            let node = Store::create(network, Path::new(path))?;
            println!(
                "network={} genesis={}",
                network.name(),
                hex::encode(node.tip_id())
            );
        }
        ["verify", path] => {
            let now = clock()?;
            let node = Store::open(network, Path::new(path), now)?;
            node.verify(now)?;
            println!(
                "height={} tip={} work={}",
                node.chain().tip().height,
                hex::encode(node.tip_id()),
                node.chain().chainwork()
            );
        }
        ["recover-db", source, destination] => {
            let tip = Store::recover(network, Path::new(source), Path::new(destination), clock()?)?;
            println!("recovered_tip={}", hex::encode(tip));
        }
        ["create-wallet", path] => {
            let password = new_password()?;
            let wallet = Recovery::generate(network)?;
            wallet_file::create(Path::new(path), &wallet, password.as_bytes())?;
            println!(
                "{}",
                crypto::address(
                    network,
                    &crypto::owner(network, &wallet.spending_key(0)?.public_key())
                )
            );
        }
        ["backup-wallet" | "restore-wallet", source, destination] => {
            let password = password()?;
            wallet_file::copy_verified(
                network,
                Path::new(source),
                Path::new(destination),
                password.as_bytes(),
            )?;
            println!("Verified and copied wallet envelope");
        }
        ["change-password", path] => {
            let current = Zeroizing::new(rpassword::prompt_password("Current wallet password: ")?);
            let replacement = new_password()?;
            wallet_file::change_password(
                network,
                Path::new(path),
                current.as_bytes(),
                replacement.as_bytes(),
            )?;
            println!("Wallet password updated");
        }
        ["address", path] => {
            let password = password()?;
            let wallet = wallet_file::load(network, Path::new(path), password.as_bytes())?;
            println!(
                "{}",
                crypto::address(
                    network,
                    &crypto::owner(network, &wallet.spending_key(0)?.public_key())
                )
            );
        }
        ["balance", path, address] => {
            let owner = crypto::decode_address(network, address)?;
            let node = Store::open(network, Path::new(path), clock()?)?;
            let (spendable, immature) = node.chain().balance(&owner)?;
            println!("spendable_grains={spendable} immature_grains={immature}");
        }
        ["sign", db, wallet, address, amount, fee, output] => {
            sign(
                network,
                db,
                wallet,
                address,
                amount.parse()?,
                fee.parse()?,
                output,
            )?;
        }
        ["mine", db, address] => mine(network, db, address, None)?,
        ["mine", db, address, tx] => mine(network, db, address, Some(tx))?,
        ["init-release-policy", file, root, version, floor] => {
            ReleasePolicy::initialize(
                Path::new(file),
                release_root(root, version, floor)?,
                native_platform()?,
            )?;
        }
        ["accept-release", file, manifest, signature, artifact] => {
            let accepted = ReleasePolicy::accept(
                Path::new(file),
                &read_bounded(manifest, 263)?,
                &read_bounded(signature, 29_792)?,
                Path::new(artifact),
                native_platform()?,
                clock()?,
            )?;
            println!(
                "Verified release {}, sequence {}",
                accepted.version, accepted.sequence
            );
        }
        [
            "verify-release",
            manifest,
            signature,
            artifact,
            root,
            version,
            floor,
        ] => {
            let root = release_root(root, version, floor)?;
            let metadata = root.verify(
                &read_bounded(manifest, 263)?,
                &read_bounded(signature, 29_792)?,
                native_platform()?,
                clock()?,
            )?;
            let filename = Path::new(artifact)
                .file_name()
                .and_then(|name| name.to_str())
                .ok_or("artifact filename")?;
            metadata.verify_artifact(filename, fs::File::open(artifact)?)?;
            println!(
                "Verified release {}, sequence {}",
                metadata.version, metadata.sequence
            );
        }
        ["genesis"] => {
            let genesis = Block::genesis(network);
            let tag = pow::Verifier::new()?.tag(&genesis.header)?;
            if tag > genesis.header.target {
                return Err("invalid genesis proof".into());
            }
            println!(
                "header={}\nblock={}\nproof={}",
                hex::encode(genesis.header.encode()),
                hex::encode(genesis.header.id()),
                hex::encode(tag)
            );
        }
        _ => return Err("unknown command or incorrect arguments. See --help.".into()),
    }
    Ok(())
}

fn new_password() -> Result<Zeroizing<String>> {
    let password = password()?;
    wallet_file::check_new_password(password.as_bytes())?;
    let confirm = Zeroizing::new(rpassword::prompt_password("Confirm password: ")?);
    if *password != *confirm {
        return Err("password confirmation differs".into());
    }
    Ok(password)
}

fn read_bounded(path: &str, limit: usize) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take((limit + 1) as u64)
        .read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err("file exceeds permitted length".into());
    }
    Ok(bytes)
}

fn native_platform() -> Result<Platform> {
    match (env::consts::OS, env::consts::ARCH) {
        ("windows", "x86_64") => Ok(Platform::WindowsX86_64),
        ("linux", "x86_64") => Ok(Platform::LinuxX86_64),
        ("linux", "aarch64") => Ok(Platform::LinuxArm64),
        ("android", "aarch64") => Ok(Platform::AndroidArm64),
        ("ios", "aarch64") => Ok(Platform::IosArm64),
        ("macos", "aarch64") => Ok(Platform::MacArm64),
        _ => Err("unsupported release platform".into()),
    }
}

fn release_root(root: &str, version: &str, floor: &str) -> Result<TrustedRoot> {
    Ok(TrustedRoot {
        public_key: hex::decode(root)?
            .try_into()
            .map_err(|_| "release-key length")?,
        version: version.parse()?,
        minimum_sequence: floor.parse()?,
    })
}

fn sign(
    network: Network,
    db: &str,
    wallet: &str,
    destination: &str,
    amount: u64,
    fee: u64,
    output: &str,
) -> Result<()> {
    let recipient = crypto::decode_address(network, destination)?;
    let total = amount
        .checked_add(fee)
        .ok_or("payment amount exceeds range")?;
    if amount == 0 || total > cairn::MAX_MONEY {
        return Err("payment amount exceeds range".into());
    }
    let password = password()?;
    let key =
        wallet_file::load(network, Path::new(wallet), password.as_bytes())?.spending_key(0)?;
    let owner = crypto::owner(network, &key.public_key());
    let node = Store::open(network, Path::new(db), clock()?)?;
    let mut coins: Vec<_> = node.chain().spendable(&owner)?.collect();
    coins.sort_unstable_by(|(a_point, a), (b_point, b)| {
        b.output
            .amount
            .cmp(&a.output.amount)
            .then_with(|| a_point.cmp(b_point))
    });
    let mut inputs = Vec::new();
    let mut available = 0u64;
    for (point, coin) in coins.into_iter().take(cairn::transaction::MAX_ITEMS) {
        available = available
            .checked_add(coin.output.amount)
            .ok_or("spend selection exceeds range")?;
        inputs.push(point);
        if available >= total {
            break;
        }
    }
    let change = available
        .checked_sub(total)
        .ok_or("insufficient spendable funds within the input limit")?;
    let mut outputs = vec![Output {
        amount,
        owner: recipient,
    }];
    if change > 0 {
        outputs.push(Output {
            amount: change,
            owner,
        });
    }
    println!(
        "recipient={destination} amount_grains={amount} fee_grains={fee} total_grains={total}"
    );
    eprint!("Type SIGN to authorize this local development payment: ");
    std::io::stderr().flush()?;
    let mut confirm = String::new();
    std::io::stdin().lock().take(16).read_line(&mut confirm)?;
    if confirm.trim_end() != "SIGN" {
        return Err("payment cancelled".into());
    }
    let keys = vec![&key; inputs.len()];
    let tx = Transaction::authorize(
        Body {
            network,
            height: 0,
            extra: 0,
            inputs,
            outputs,
        },
        &keys,
    )?;
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(output)?;
    file.write_all(&tx.encode())?;
    file.sync_all()?;
    println!("txid={}", hex::encode(tx.id()));
    Ok(())
}

fn mine(network: Network, db: &str, address: &str, tx: Option<&str>) -> Result<()> {
    let owner = crypto::decode_address(network, address)?;
    let now = clock()?;
    let mut node = Store::open(network, Path::new(db), now)?;
    let mut transactions = Vec::new();
    if let Some(path) = tx {
        transactions.push(Transaction::decode(&read_bounded(path, MAX_BYTES)?)?);
    }
    let time = node
        .chain()
        .tip()
        .time
        .checked_add(1)
        .ok_or("block timestamp limit")?;
    if time > now {
        return Err("wait until the development block timestamp is current".into());
    }
    let mut extra = [0; 8];
    getrandom::getrandom(&mut extra).map_err(|_| "os-entropy")?;
    let mut block = node.chain().template(
        &node.tip_id(),
        time.max(now),
        u64::from_be_bytes(extra),
        owner,
        transactions,
    )?;
    block.header = pow::mine(
        &block.header,
        4095,
        1,
        pow::MEMORY_KIB,
        &AtomicBool::new(false),
    )?
    .ok_or("no proof in the scanned nonce range")?;
    node.accept(block, now)?;
    println!(
        "height={} block={}",
        node.chain().tip().height,
        hex::encode(node.tip_id())
    );
    Ok(())
}
