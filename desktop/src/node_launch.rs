use std::{
    net::{IpAddr, Ipv4Addr, SocketAddrV4, UdpSocket},
    path::Path,
    process::{Command, Stdio},
    thread,
    time::Duration,
};

use cairn_rust::{RunResult, consensus::Network, rpc::Endpoint};
use serde_json::json;

use crate::{Notice, Update};

pub(super) const PHONE_PORT: u16 = 39491;

fn lan_address(ip: &Ipv4Addr) -> bool {
    ip.is_private() || ip.is_link_local()
}

fn select_ip(configured: &str, routed: impl FnOnce() -> Option<Ipv4Addr>) -> Ipv4Addr {
    configured
        .trim()
        .parse::<Ipv4Addr>()
        .ok()
        .filter(lan_address)
        .or_else(|| routed().filter(lan_address))
        .unwrap_or(Ipv4Addr::LOCALHOST)
}

pub(super) fn phone_ip(configured: &str) -> Ipv4Addr {
    select_ip(configured, || {
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
        // Select a local route without sending any traffic.
        socket.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).ok()?;
        match socket.local_addr().ok()?.ip() {
            IpAddr::V4(ip) => Some(ip),
            IpAddr::V6(_) => None,
        }
    })
}

pub(super) fn start(
    net: Network,
    directory: &Path,
    phone_ip: Ipv4Addr,
    preferred_port: u16,
    command: impl Fn() -> RunResult<Command>,
) -> RunResult<Update> {
    // Retry with an OS-assigned port if the first child exits during startup,
    // including when another Cairn node already owns the preferred port.
    'attempt: for port in [preferred_port, 0] {
        let address = SocketAddrV4::new(phone_ip, port).to_string();
        let mut child = command()?
            .args(["--wallet-bind", &address, "--wallet-advertise", &address])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        for _ in 0..30 {
            thread::sleep(Duration::from_millis(100));
            if child.try_wait()?.is_some() {
                continue 'attempt;
            }
            if let Ok(endpoint) = Endpoint::for_profile(directory, net)
                && let Ok(status) = endpoint.call("status", json!({}))
            {
                thread::spawn(move || {
                    let _ = child.wait();
                });
                let notice = if phone_ip.is_loopback() {
                    Notice::Warning(
                        "Node started. To pair over Wi-Fi, connect this computer to a local network and restart the node."
                            .into(),
                    )
                } else {
                    Notice::Success("Node started. Phone pairing is available.".into())
                };
                return Ok(Update::NodeStatus(status, notice));
            }
        }
        thread::spawn(move || {
            let _ = child.wait();
        });
        return Ok(Update::Notice(Notice::Info(
            "Node is starting. Use Check connection to see when it is ready.".into(),
        )));
    }
    Err("Node could not start. Check the settings or use the CLI for details.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use cairn_rust::phone::PhoneClient;
    use std::{fs, net::TcpListener, path::PathBuf};

    #[test]
    fn phone_access_selects_a_local_ipv4_address() {
        let wifi = Ipv4Addr::new(192, 168, 0, 5);
        let wired = Ipv4Addr::new(10, 0, 0, 9);
        assert_eq!(select_ip(" 192.168.0.5 ", || panic!("unused route")), wifi);
        assert_eq!(select_ip("0.0.0.0", || Some(wired)), wired);
        assert_eq!(select_ip("127.0.0.1", || Some(wifi)), wifi);
        assert_eq!(select_ip("192.0.2.7", || Some(wired)), wired);
        assert_eq!(
            select_ip("0.0.0.0", || Some(Ipv4Addr::new(192, 0, 2, 8))),
            Ipv4Addr::LOCALHOST
        );
        assert_eq!(select_ip("", || None), Ipv4Addr::LOCALHOST);
    }

    struct Profile(PathBuf, Network);

    impl Drop for Profile {
        fn drop(&mut self) {
            if let Ok(endpoint) = Endpoint::for_profile(&self.0, self.1) {
                let _ = endpoint.call("shutdown", json!({}));
            }
        }
    }

    #[test]
    #[ignore = "run with CAIRN_TEST_BIN set to the packaged CLI and local sockets available"]
    fn desktop_launch_enables_pairing_even_when_the_preferred_port_is_busy() -> RunResult<()> {
        let cli = std::env::var_os("CAIRN_TEST_BIN").ok_or("CAIRN_TEST_BIN is required")?;
        let net = Network::named("regtest")?;
        let directory = std::env::temp_dir().join(format!(
            "cairn-desktop-phone-{}",
            hex::encode(cairn_rust::wallet::random::<12>()?)
        ));
        fs::create_dir(&directory)?;
        let profile = Profile(directory, net);
        let reserved = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let preferred_port = reserved.local_addr()?.port();
        let result = start(net, &profile.0, Ipv4Addr::LOCALHOST, preferred_port, || {
            let mut cmd = Command::new(&cli);
            cmd.args(["node", "start", "--network", "regtest", "--dir"])
                .arg(&profile.0)
                .args(["--port", "0", "--rpc-port", "0"]);
            Ok(cmd)
        })?;
        assert!(matches!(result, Update::NodeStatus(..)));
        let admin = Endpoint::for_profile(&profile.0, net)?;
        let invitation = admin.call("phone-invite", json!({}))?;
        let phone = PhoneClient::pair(cairn_rust::wire::text(&invitation, "invitation")?, net)?;
        let address: SocketAddrV4 = phone.address().parse()?;
        assert_eq!(*address.ip(), Ipv4Addr::LOCALHOST);
        assert_ne!(address.port(), preferred_port);
        assert_eq!(phone.call("status", json!({}))?["height"], 0);
        assert!(phone.call("shutdown", json!({})).is_err());
        let reward = cairn_rust::wallet::create(
            &profile.0.join("test.wallet"),
            net,
            b"Disposable mining fixture",
        )?;
        let job = crate::mining::Job::default();
        job.run(&admin, net, &reward, 2, crate::mining::Engine::Cpu)?;
        assert_eq!(job.completed(), 2);
        assert_eq!(phone.call("status", json!({}))?["height"], 2);
        Ok(())
    }
}
