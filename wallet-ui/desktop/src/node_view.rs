use eframe::egui::{self, Ui};
use serde_json::Value;

use crate::model::str_field;
use crate::style::Icon;

pub(super) fn node_type(kind: &str) -> (&'static str, Icon) {
    match kind {
        "local" => ("Local node", Icon::Network),
        "wallet" => ("Wallet endpoint", Icon::Lightning),
        _ => ("Type unavailable", Icon::NetworkOff),
    }
}

pub(super) fn connection_mode(row: &Value) -> &'static str {
    match row["mode"].as_str() {
        Some("public") => "Public network",
        Some("trusted") => "Trusted node only",
        Some("authorized") => "Authorized node",
        _ => node_type(str_field(row, "nodeType")).0,
    }
}

pub(super) fn sync_label(node: &Value) -> Option<&'static str> {
    if node["state"] != "connected" {
        return None;
    }
    match node["chain"]["sync"]["phase"].as_str()? {
        "downloading" => Some("Syncing"),
        "waiting-peers" => Some("Waiting for peers"),
        "stalled" => Some("Sync stalled"),
        "checking" => Some("Checking chain"),
        "caught-up" => Some("Peers checked"),
        "offline" => Some("Chain offline"),
        _ => None,
    }
}

#[derive(Default)]
pub(super) struct NodeFilters {
    network: usize,
    kind: usize,
    status: usize,
}

const NETWORKS: [(&str, &str); 4] = [
    ("", "All networks"),
    ("mainnet", "Mainnet"),
    ("testnet", "Testnet"),
    ("regtest", "Regtest"),
];
const KINDS: [(&str, &str); 3] = [
    ("", "All types"),
    ("local", "Local nodes"),
    ("wallet", "Wallet endpoints"),
];
const STATES: [(&str, &str); 5] = [
    ("", "All statuses"),
    ("running", "Running"),
    ("stopped", "Stopped"),
    ("external", "Saved endpoint"),
    ("unknown", "Status unavailable"),
];

impl NodeFilters {
    pub(super) fn controls(&mut self, ui: &mut Ui) -> bool {
        let before = (self.network, self.kind, self.status);
        ui.horizontal_wrapped(|ui| {
            for (label, options, selected) in [
                ("Network filter", NETWORKS.as_slice(), &mut self.network),
                ("Node type filter", KINDS.as_slice(), &mut self.kind),
                ("Status filter", STATES.as_slice(), &mut self.status),
            ] {
                egui::ComboBox::from_id_salt(label)
                    .width(if ui.available_width() < 420. {
                        80.
                    } else {
                        105.
                    })
                    .selected_text(options[*selected].1)
                    .show_ui(ui, |ui| {
                        for (index, (_, title)) in options.iter().enumerate() {
                            ui.selectable_value(selected, index, *title);
                        }
                    })
                    .response
                    .on_hover_text(label);
            }
            if before != (0, 0, 0) && ui.small_button("Clear filters").clicked() {
                *self = Self::default();
            }
        });
        before != (self.network, self.kind, self.status)
    }

    pub(super) fn entries<'a>(&self, rows: &'a [Value]) -> (Option<&'a Value>, Vec<&'a Value>) {
        let pinned = rows.iter().find(|row| row["active"] == true);
        let mut others: Vec<_> = rows
            .iter()
            .filter(|row| {
                row["active"] != true
                    && (self.network == 0 || row["network"] == NETWORKS[self.network].0)
                    && (self.kind == 0 || row["nodeType"] == KINDS[self.kind].0)
                    && (self.status == 0
                        || row["state"] == STATES[self.status].0
                        || (self.status == 4 && row["state"] == "busy"))
            })
            .collect();
        others.sort_by_key(|row| row["local"] == false);
        (pinned, others)
    }
}

pub(super) fn traffic_amount(number: u64) -> String {
    if number < 1000 {
        return format!("{number} B");
    }
    let mut scaled = number as f64;
    for suffix in ["KB", "MB", "GB", "TB", "PB", "EB"] {
        scaled /= 1000.;
        if scaled < 1000. {
            return format!("{scaled:.1} {suffix}");
        }
    }
    format!("{number} B")
}

pub(super) fn traffic_status(node: &Value) -> String {
    if node["state"] == "disconnected" {
        return "Disconnected".into();
    }
    if !node["traffic"].is_object() {
        return "Transfer metrics unavailable".into();
    }
    let traffic = &node["traffic"];
    let scope = match str_field(traffic, "scope") {
        "p2p" => "Selected node P2P traffic",
        _ => "Wallet endpoint traffic",
    };
    let rate = |field: &str| {
        traffic[field].as_u64().map_or_else(
            || "Measuring…".into(),
            |value| format!("{}/s", traffic_amount(value)),
        )
    };
    let total = |field: &str| {
        traffic[field]
            .as_u64()
            .map_or_else(|| "—".into(), traffic_amount)
    };
    format!(
        "{scope}\nDownload {} · {} total\nUpload {} · {} total",
        rate("downRate"),
        total("downloaded"),
        rate("upRate"),
        total("uploaded")
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn selected_external_node_stays_pinned_and_other_endpoints_follow_local_nodes() {
        let rows = [
            json!({"id":"remote","network":"mainnet","local":false,"nodeType":"wallet","state":"external"}),
            json!({"id":"chosen","network":"testnet","local":false,"active":true,"nodeType":"wallet","state":"external"}),
            json!({"id":"offline","network":"mainnet","local":true,"nodeType":"local","state":"stopped"}),
            json!({"id":"online","network":"mainnet","local":true,"nodeType":"local","state":"running"}),
        ];
        let (_, all) = NodeFilters::default().entries(&rows);
        assert_eq!(
            all.iter()
                .map(|row| row["id"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ["offline", "online", "remote"]
        );
        let filters = NodeFilters {
            network: 1,
            kind: 1,
            status: 2,
        };
        let (pinned, filtered) = filters.entries(&rows);
        assert_eq!(pinned.unwrap()["id"], "chosen");
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0]["id"], "offline");
    }
}
