import AVFoundation
import CoreImage.CIFilterBuiltins
import SwiftUI
import UniformTypeIdentifiers

private enum WalletTone {
    case good, warning, error

    func color(_ scheme: ColorScheme) -> Color {
        let dark = scheme == .dark
        switch self {
        case .good: return Color(red: dark ? 0.55 : 0.11, green: dark ? 0.86 : 0.41, blue: dark ? 0.67 : 0.24)
        case .warning: return Color(red: dark ? 0.96 : 0.45, green: dark ? 0.82 : 0.31, blue: dark ? 0.50 : 0.0)
        case .error: return Color(red: dark ? 1.0 : 0.63, green: dark ? 0.67 : 0.18, blue: dark ? 0.67 : 0.22)
        }
    }
}

private struct WalletNotice: Identifiable {
    let id = UUID()
    let text: String
    let tone: WalletTone
}

private struct ChainStatus: Equatable {
    let height: Int?
    let peers: Int?
    let phase: String

    var label: String {
        switch phase {
        case "downloading": return "Syncing"
        case "waiting-peers": return "Waiting for peers"
        case "checking": return "Checking chain"
        case "stalled": return "Sync stalled"
        case "caught-up": return "Peers checked"
        case "offline": return "Offline"
        default: return "Sync unavailable"
        }
    }
}

private enum WalletError: LocalizedError {
    case operation(String)
    var errorDescription: String? {
        switch self {
        case .operation(let code):
            switch code {
            case "phone-not-paired", "phone-connection-upgrade":
                return "Add the node again by entering its address."
            case "phone-identity":
                return "Node identity could not be verified. Check the address or the fingerprint from the operator."
            case "node-trust-confirmation":
                return "The saved trust differs. Verify these details with the node operator."
            case "node-trust-selection":
                return "The saved node changed. Review its connection details again."
            case "connection-code-type", "connection-code-size", "connection-code-format", "connection-code-details":
                return "This QR is not a supported Cairn node connection code."
            case "phone-fingerprint":
                return "Enter the 64-character fingerprint from the operator."
            case "phone-protocol":
                return "This address does not serve the current Cairn wallet protocol."
            case "phone-route-unreachable":
                return "This device has no route to the wallet endpoint. Check your network connection."
            case "phone-port-refused":
                return "The node refused the connection. Check that its wallet listener is running."
            case "phone-resolve":
                return "The node’s hostname could not be found."
            case "phone-connect", "phone-connect-timeout", "phone-timeout":
                return "Could not reach the node. Check its address and wallet port."
            case "phone-network", "wallet-format-network-kdf", "address-network":
                return "Choose the network that matches this item."
            case "wallet-authentication-failed":
                return "The password did not unlock this wallet."
            case "wallet-locked":
                return "Unlock your wallet to continue."
            case "insufficient-funds":
                return "There are not enough spendable coins for this amount and fee."
            case "tip-changed-retry":
                return "The chain changed. Refresh and try again."
            default:
                return "Cairn could not finish this operation. \(code)"
            }
        }
    }
}

private actor RustWallet {
    let directory: URL
    let network: String
    var handle: Int64 = 0

    init(_ directory: URL, network: String) {
        self.directory = directory
        self.network = network
    }

    deinit { if handle != 0 { cairn_mobile_close(handle) } }

    func request(_ command: Data, password input: Data) throws -> Data {
        var password = input
        defer { password.resetBytes(in: 0..<password.count) }
        if handle == 0 {
            let path = Data(directory.path.utf8)
            let network = Data(network.utf8)
            handle = path.withUnsafeBytes { pathBuffer in
                network.withUnsafeBytes { networkBuffer in
                    cairn_mobile_open(pathBuffer.bindMemory(to: UInt8.self).baseAddress, path.count,
                                      networkBuffer.bindMemory(to: UInt8.self).baseAddress, network.count)
                }
            }
            if handle == 0 { throw WalletError.operation("wallet-storage-unavailable") }
        }
        let pointer = command.withUnsafeBytes { commandBuffer in
            password.withUnsafeBytes { secret in
                cairn_mobile_request(handle,
                                     commandBuffer.bindMemory(to: UInt8.self).baseAddress, command.count,
                                     secret.bindMemory(to: UInt8.self).baseAddress, password.count)
            }
        }
        guard let pointer else { throw WalletError.operation("wallet-response") }
        defer { cairn_mobile_free(pointer) }
        return Data(String(cString: pointer).utf8)
    }
}

private struct BackupDocument: FileDocument {
    static var readableContentTypes: [UTType] { [.data] }
    var bytes: Data
    init(_ bytes: Data = Data()) { self.bytes = bytes }
    init(configuration: ReadConfiguration) throws {
        guard let bytes = configuration.file.regularFileContents, bytes.count <= 4096 else {
            throw WalletError.operation("wallet-size")
        }
        self.bytes = bytes
    }
    func fileWrapper(configuration: WriteConfiguration) throws -> FileWrapper {
        FileWrapper(regularFileWithContents: bytes)
    }
}

@MainActor
private final class WalletModel: ObservableObject {
    @Published var network: String = "regtest"
    @Published var address = ""
    @Published var hasWallet = false
    @Published var endpoint = ""
    @Published var balance: [String: Any] = [:]
    @Published var history: [String: Any] = [:]
    @Published var busy = false
    @Published var notice: WalletNotice?
    @Published var stale = false
    @Published var cachedAt: Date?
    @Published var lastRefresh: Date?
    @Published var chainStatus: ChainStatus?
    private var bridge: RustWallet?
    private var root: URL?
    private var revision: UInt64 = 0
    private var refreshing = false
    private var olderHistory = false
    private var lastNodeProbe = -Double.infinity

    func show(_ text: String, tone: WalletTone = .error) {
        notice = WalletNotice(text: text, tone: tone)
    }

    func select(_ network: String) async {
        guard !busy, ["regtest", "testnet", "mainnet"].contains(network) else { return }
        revision &+= 1
        self.network = network
        cachedAt = nil
        lastRefresh = nil
        hasWallet = false
        address = ""
        endpoint = ""
        chainStatus = nil
        lastNodeProbe = -Double.infinity
        balance = [:]
        history = [:]
        stale = false
        olderHistory = false
        do {
            if root == nil {
                let base = try FileManager.default.url(for: .applicationSupportDirectory,
                                                      in: .userDomainMask, appropriateFor: nil, create: true)
                var privateRoot = base.appending(path: "CairnRust", directoryHint: .isDirectory)
                try FileManager.default.createDirectory(at: privateRoot, withIntermediateDirectories: true,
                                                        attributes: [.protectionKey: FileProtectionType.completeUntilFirstUserAuthentication])
                var flags = URLResourceValues()
                flags.isExcludedFromBackup = true
                try privateRoot.setResourceValues(flags)
                root = privateRoot
            }
            guard let root else { throw WalletError.operation("wallet-storage-unavailable") }
            bridge = RustWallet(root, network: network)
            await refreshWallet()
        } catch { show(error.localizedDescription) }
    }

    func run(_ op: String, fields: [String: Any] = [:], password: Data = Data()) async -> [String: Any]? {
        guard !busy, let bridge else { return nil }
        revision &+= 1
        busy = true
        defer { busy = false }
        do {
            return try await request(bridge, op, fields: fields, password: password)
        } catch { show(error.localizedDescription); return nil }
    }

    func previewFees(address: String, amount: String, rate: String) async -> [String: Any]? {
        guard !busy, !self.address.isEmpty, !endpoint.isEmpty, let bridge else { return nil }
        let stamp = revision
        let result = try? await request(bridge, "fee-preview", fields: ["address": address, "amount": amount, "feeRate": rate])
        guard revision == stamp, !Task.isCancelled else { return nil }
        return result?["options"] as? [String: Any]
    }

    private func request(_ bridge: RustWallet, _ op: String, fields: [String: Any],
                         password: Data = Data()) async throws -> [String: Any] {
        var payload = fields
        payload["op"] = op
        let bytes = try JSONSerialization.data(withJSONObject: payload)
        let output = try await bridge.request(bytes, password: password)
        guard let info = try JSONSerialization.jsonObject(with: output) as? [String: Any] else {
            throw WalletError.operation("wallet-response")
        }
        if let error = info["error"] as? String { throw WalletError.operation(error) }
        guard let result = info["result"] as? [String: Any] else { throw WalletError.operation("wallet-response") }
        return result
    }

    func refreshVisible(includeHistory: Bool) async {
        guard !busy, !refreshing, !endpoint.isEmpty, !address.isEmpty, let bridge else { return }
        let started = revision
        refreshing = true
        defer { refreshing = false }
        do {
            let report = try await request(bridge, "wallet-view", fields: ["history": includeHistory])
            guard !Task.isCancelled, started == revision else { return }
            if let update = report["balance"] as? [String: Any],
               NSDictionary(dictionary: update) != NSDictionary(dictionary: balance) { balance = update }
            if let update = report["history"] as? [String: Any] {
                if !olderHistory || (update["tip"] as? String) != (history["tip"] as? String) {
                    if NSDictionary(dictionary: update) != NSDictionary(dictionary: history) { history = update }
                    olderHistory = false
                } else {
                    let latest = update["entries"] as? [[String: Any]] ?? []
                    let older = history["entries"] as? [[String: Any]] ?? []
                    history["entries"] = latest.filter { ($0["confirmations"] as? Int ?? 0) == 0 }
                        + older.filter { ($0["confirmations"] as? Int ?? 0) > 0 }
                }
            }
            if stale { stale = false }
            if cachedAt != nil { cachedAt = nil }
            lastRefresh = Date()
        } catch {
            if !Task.isCancelled, started == revision, !stale { stale = true }
        }
    }

    func refreshNodeStatus() async {
        let now = ProcessInfo.processInfo.systemUptime
        guard !busy, !refreshing, !endpoint.isEmpty, now - lastNodeProbe >= 10, let bridge else { return }
        lastNodeProbe = now
        let started = revision
        refreshing = true
        defer { refreshing = false }
        let report = try? await request(bridge, "node-status", fields: [:])
        guard !Task.isCancelled, started == revision else { return }
        let chain = report?["chain"] as? [String: Any]
        let sync = chain?["sync"] as? [String: Any]
        let phase = report?["state"] as? String == "connected" ? (sync?["phase"] as? String ?? "") : "offline"
        let next = ChainStatus(height: chain?["height"] as? Int, peers: sync?["peers"] as? Int, phase: phase)
        if chainStatus != next { chainStatus = next }
    }

    func refreshPayment(_ id: String) async -> [String: Any]? {
        guard !busy, !refreshing, !address.isEmpty, let bridge else { return nil }
        let started = revision
        refreshing = true
        defer { refreshing = false }
        let result = try? await request(bridge, "payment-status", fields: ["txid": id])
        guard !Task.isCancelled, started == revision else { return nil }
        return result
    }

    func applyWallet(_ wallet: [String: Any]) {
        let nextAddress = wallet["address"] as? String ?? ""
        hasWallet = wallet["hasWallet"] as? Bool == true
        address = nextAddress
        let selectedEndpoint = wallet["endpoint"] as? String ?? ""
        if endpoint != selectedEndpoint {
            endpoint = selectedEndpoint
            chainStatus = nil
            lastNodeProbe = -Double.infinity
        }

        let cached = nextAddress.isEmpty ? nil : wallet["cachedView"] as? [String: Any]
        balance = cached?["balance"] as? [String: Any] ?? [:]
        history = cached?["history"] as? [String: Any] ?? [:]
        cachedAt = (cached?["cachedAt"] as? Double).map { Date(timeIntervalSince1970: $0) }
        stale = cached != nil
        lastRefresh = nil
        olderHistory = false
    }

    func refreshWallet() async {
        if let info = await run("wallet") { applyWallet(info) }
    }

    func lock() async {
        guard !busy else { return }
        address = ""
        balance = [:]
        history = [:]
        cachedAt = nil
        lastRefresh = nil
        if let info = await run("lock") { applyWallet(info) }
    }

    func unlock(_ secret: Data) async {
        if let info = await run("unlock", password: secret) { applyWallet(info) }
    }

    func refreshBalance() async {
        if let current = await run("balance") {
            balance = current; stale = false; cachedAt = nil; lastRefresh = Date()
        }
    }

    func refreshHistory(older: Bool = false) async {
        let cursor: Any = older ? (history["cursor"] ?? NSNull()) : NSNull()
        let tip: Any = older ? (history["tip"] ?? NSNull()) : NSNull()
        if let result = await run("history", fields: ["cursor": cursor, "tip": tip]) {
            history = result
            olderHistory = older
        }
    }
}

private func units(_ grains: Any?) -> String {
    guard let text = grains as? String, let value = Decimal(string: text, locale: Locale(identifier: "en_US_POSIX")) else {
        return "—"
    }
    return NSDecimalNumber(decimal: value / 100_000_000).stringValue + "\u{00a0}CRN"
}

private struct Approval: Identifiable {
    let id = UUID()
    let payload: [String: Any]
}

private struct WalletPasswordField: View {
    @Environment(\.scenePhase) private var scenePhase
    @Binding var password: String
    @State private var visible = false
    @FocusState private var focused: Field?

    private enum Field: Hashable { case masked, revealed }

    var body: some View {
        HStack(spacing: 12) {
            Group {
                if visible {
                    TextField("Wallet password", text: $password)
                        .focused($focused, equals: .revealed)
                } else {
                    SecureField("Wallet password", text: $password)
                        .focused($focused, equals: .masked)
                }
            }
            .textInputAutocapitalization(.never)
            .autocorrectionDisabled()
            .privacySensitive()

            Button {
                let wasEditing = focused != nil
                visible.toggle()
                if wasEditing { focused = visible ? .revealed : .masked }
            } label: {
                (visible ? CairnGlyph.eye : CairnGlyph.hidden).view(19)
                    .frame(width: 44, height: 44)
            }
            .buttonStyle(.borderless)
            .accessibilityLabel(visible ? "Hide password" : "Show password")
        }
        .padding(.horizontal, 12)
        .background(.background, in: RoundedRectangle(cornerRadius: 8))
        .onChange(of: scenePhase) { _, phase in
            if phase != .active { visible = false }
        }
    }
}

private enum CairnGlyph: String {
    case home = "\u{e464}"
    case activity = "\u{e3ec}"
    case wallets = "\u{e68a}"
    case network = "\u{edde}"
    case settings = "\u{e434}"
    case send = "\u{e522}"
    case receive = "\u{e51c}"
    case reward = "\u{e1da}"
    case eye = "\u{e220}"
    case hidden = "\u{e224}"

    func view(_ size: CGFloat) -> some View {
        Text(rawValue).font(.custom("Phosphor-Fill", size: size)).accessibilityHidden(true)
    }
}

private enum Destination: Hashable {
    case home, send, receive, activity, wallets, network, settings

    static let tabs: [Self] = [.home, .activity, .wallets, .network, .settings]

    var title: String {
        switch self {
        case .home: return "Home"
        case .send: return "Send CRN"
        case .receive: return "Receive CRN"
        case .activity: return "Activity"
        case .wallets: return "Wallets"
        case .network: return "Network"
        case .settings: return "Settings"
        }
    }

    var glyph: CairnGlyph {
        switch self {
        case .home: return .home
        case .send: return .send
        case .receive: return .receive
        case .activity: return .activity
        case .wallets: return .wallets
        case .network: return .network
        case .settings: return .settings
        }
    }
}


private enum WalletPrompt: Equatable { case locked, unlock }

private struct FilledFeedback: ButtonStyle {
    let base: Color
    let highlighted: Color

    func makeBody(configuration: Configuration) -> some View {
        Surface(label: configuration.label, base: base, highlighted: highlighted, pressed: configuration.isPressed)
    }

    private struct Surface<Label: View>: View {
        let label: Label
        let base: Color
        let highlighted: Color
        let pressed: Bool
        @State private var hovered = false
        @Environment(\.isEnabled) private var enabled

        var body: some View {
            label
                .background((enabled && (hovered || pressed)) ? highlighted : base,
                            in: RoundedRectangle(cornerRadius: 7))
                .onHover { hovered = $0 }
                .opacity(enabled ? 1 : 0.55)
        }
    }
}

private struct WalletView: View {
    @Environment(\.scenePhase) private var scenePhase
    @Environment(\.colorScheme) private var colorScheme
    @StateObject private var wallet = WalletModel()
    @State private var tab: Destination = .home
    @AppStorage("network") private var savedNetwork = "regtest"
    @AppStorage("appearance") private var appearance = "System"
    @AppStorage("hideBalances") private var hide = false
    @State private var recipient = ""
    @State private var amount = ""
    @State private var feePriority = "standard"
    @State private var feeRate = ""
    @State private var feeOptions: [String: Any]?
    @State private var funding: [String: Any]?
    @State private var nodeAddress = ""
    @State private var nodeFingerprint = ""
    @State private var nodeError = ""
    @State private var scanningNode = false
    @State private var scannedNodeNetwork = ""
    @State private var verifiedTrustChange = false
    @State private var review: Approval?
    @State private var authorizing = false
    @State private var paymentError: String?
    @State private var paymentResult: Approval?
    @State private var transaction: Approval?
    @State private var historyFilter = "All"
    @State private var qrAddress = ""
    @State private var qrImage: UIImage?
    private static let qrContext = CIContext()
    @State private var password = ""
    @State private var showCreate = false
    @State private var walletPrompt: WalletPrompt?
    @State private var showEntry = false
    @State private var restore = false
    @State private var restoreBytes: Data?
    @State private var export = false
    @State private var backup = BackupDocument()
    @State private var scan: ScanPurpose?

    private var accent: Color {
        financeColor(0xA4DBEC, 0x215B72)
    }

    private var canvas: Color { financeColor(0x131E27, 0xF5F4EF) }
    private var surface: Color { financeColor(0x1B2A34, 0xFFFEFA) }
    private var line: Color { financeColor(0x374C58, 0xD9DED9) }

    private func financeColor(_ dark: UInt32, _ light: UInt32) -> Color {
        let hex = colorScheme == .dark ? dark : light
        return Color(red: Double((hex >> 16) & 255) / 255, green: Double((hex >> 8) & 255) / 255,
                     blue: Double(hex & 255) / 255)
    }

    private func panel<Content: View>(@ViewBuilder content: () -> Content) -> some View {
        VStack(alignment: .leading, spacing: 12, content: content)
            .padding(16)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(surface, in: RoundedRectangle(cornerRadius: 11))
            .overlay { RoundedRectangle(cornerRadius: 11).strokeBorder(line) }
    }

    private func activityCard(_ row: [String: Any]) -> some View {
        let net = row["net"] as? String ?? ""
        let outgoing = net.hasPrefix("-")
        let reward = row["coinbase"] as? Bool == true
        let kind = reward ? "Mining reward" : outgoing ? "Sent" : "Received"
        let symbol: CairnGlyph = reward ? .reward : outgoing ? .send : .receive
        let ink = (outgoing ? WalletTone.error : .good).color(colorScheme)
        let status = reward ? WalletTone.warning.color(colorScheme) : ink
        let txid = row["txid"] as? String ?? ""
        let count = row["confirmations"] as? Int ?? 0
        let confirmation = count > 0 && activityStatus(row) == "Confirmed"
            ? (count == 1 ? "1 confirmation" : "\(count) confirmations") : activityStatus(row)
        return panel {
            HStack(spacing: 8) {
                symbol.view(18)
                Text(kind).font(.headline)
            }.foregroundStyle(status)
            Text(hide ? "••••••" : units(net)).font(.title2.weight(.semibold)).monospacedDigit()
                .foregroundStyle(ink).lineLimit(1).minimumScaleFactor(0.55)
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 8) {
                    if let height = row["height"] as? Int { Text("Block #\(height)") }
                    Text(confirmation)
                }
                VStack(alignment: .leading, spacing: 4) {
                    if let height = row["height"] as? Int { Text("Block #\(height)") }
                    Text(confirmation)
                }
            }.font(.footnote).foregroundStyle(.secondary)
            if txid.count == 64 {
                Divider()
                Text("\(txid.prefix(10))…\(txid.suffix(8))").font(.caption.monospaced()).foregroundStyle(.secondary)
                Button("Copy transaction ID") {
                    UIPasteboard.general.string = txid
                    wallet.show("Transaction ID copied.", tone: .good)
                }
                .font(.footnote.weight(.semibold))
            }
        }
    }

    private func activityRow(_ row: [String: Any]) -> some View {
        let net = row["net"] as? String ?? ""
        let outgoing = net.hasPrefix("-")
        let reward = row["coinbase"] as? Bool == true
        let glyph: CairnGlyph = reward ? .reward : outgoing ? .send : .receive
        let title = reward ? "Mining reward" : outgoing ? "Sent CRN" : "Received CRN"
        let tone: WalletTone = reward ? .warning : outgoing ? .error : .good
        let status = activityStatus(row)
        return panel {
            HStack {
                glyph.view(19).foregroundStyle(tone.color(colorScheme))
                Text(title).font(.subheadline.weight(.semibold))
                Spacer(minLength: 4)
                Text(paymentAmount(net)).font(.body.weight(.semibold)).monospacedDigit()
                    .lineLimit(1).minimumScaleFactor(0.7)
            }
            HStack {
                if let timestamp = row["time"] as? Double {
                    Text(Date(timeIntervalSince1970: timestamp), style: .date).font(.footnote)
                }
                Spacer()
                indicator(status, status == "Confirmed" ? .good : .warning)
            }
        }
    }

    private func activityStatus(_ row: [String: Any]) -> String {
        switch row["status"] as? String {
        case "immature": return "Immature"
        case "replaced": return "Replaced"
        case "conflicting": return "Conflicting"
        case "unknown": return "Unknown"
        default: return (row["confirmations"] as? Int ?? 0) > 0 ? "Confirmed" : "Pending"
        }
    }
    private func fundingCard(_ result: [String: Any]) -> some View {
        let limit = result["singlePayment"] as? String
        let tone = (limit == nil ? WalletTone.error : .warning).color(colorScheme)
        return panel {
            Text(limit == nil ? "Too little available for this payment" : "Split this payment")
                .font(.headline).foregroundStyle(tone)
            if let limit {
                let count = result["maxInputs"] as? Int ?? 128
                Text("One payment can combine up to \(count) outputs.")
                if !hide { Text("That covers \(units(limit)) including the fee.") }
                Text("Enter a smaller amount and let it confirm before sending the rest.")
            } else if hide {
                Text("Enter a smaller amount or wait for pending funds to become available.")
            } else {
                Text("This payment needs \(units(result["required"])) including the fee. \(units(result["available"])) is available for this payment.")
            }
        }
    }

    private var portfolio: some View {
        VStack(alignment: .leading, spacing: 10) {
            if wallet.address.isEmpty {
                Text(wallet.hasWallet ? "Wallet locked" : "Set up your wallet").font(.title.bold())
                Text(wallet.hasWallet ? "Unlock to view balances and make payments."
                     : "Create a wallet on this network or recover one from an encrypted backup.")
                    .foregroundStyle(portfolioMuted)
                if wallet.hasWallet {
                    action("Unlock wallet", primary: true) { openUnlock() }
                } else {
                    action("Create wallet", primary: true) { password = ""; showCreate = true }
                    action("Restore encrypted backup", ink: true) { restore = true }
                }
            } else {
                HStack {
                    Text("Available balance").font(.subheadline.weight(.semibold)).foregroundStyle(portfolioMuted)
                    Spacer()
                    Button { hide.toggle() } label: {
                        (hide ? CairnGlyph.hidden : CairnGlyph.eye).view(20)
                            .frame(width: 44, height: 44).foregroundStyle(portfolioMuted)
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(hide ? "Show balances" : "Hide balances")
                }
                Text(hide ? "••••••" : units(wallet.balance["spendable"]))
                    .font(.system(size: 40, weight: .semibold)).monospacedDigit()
                    .foregroundStyle(wallet.balance["spendable"] == nil || hide ? portfolioText : portfolioAmount)
                    .lineLimit(1).minimumScaleFactor(0.45)
                Text(balanceFreshness)
                    .font(.subheadline).foregroundStyle(portfolioMuted)
            }
        }
        .foregroundStyle(portfolioText)
        .padding(18)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(financeColor(0x243D4B, 0xDCEBEE), in: RoundedRectangle(cornerRadius: 11))
    }

    private var portfolioText: Color { financeColor(0xF4F6F5, 0x192E38) }
    private var portfolioMuted: Color { financeColor(0xB4C3C6, 0x53636B) }
    private var portfolioAmount: Color { financeColor(0xF4F6F5, 0x192E38) }

    private func action(_ title: String, primary: Bool = false, ink: Bool = false,
                        perform: @escaping () -> Void) -> some View {
        Button(action: perform) {
            Text(title)
                .font(.subheadline.weight(.semibold))
                .multilineTextAlignment(.center)
                .padding(.horizontal, 10).padding(.vertical, 7)
                .frame(minHeight: 44).frame(maxWidth: .infinity)
                .foregroundStyle(primary ? financeColor(0x152B37, 0xFFFFFF) : ink ? portfolioText : accent)
        }.buttonStyle(FilledFeedback(
            base: primary ? financeColor(0xA4DBEC, 0x174F66) : ink ? financeColor(0x263944, 0xEAECE7) : canvas,
            highlighted: primary ? financeColor(0xC8ECF6, 0x113C50) : financeColor(0x34525F, 0xD6E8EA)
        ))
    }

    private func openUnlock() {
        password = ""
        wallet.notice = nil
        walletPrompt = .unlock
    }

    var body: some View {
        VStack(spacing: 0) {
            accountHeader
            switch tab {
            case .home: overviewScreen
            case .send: sendScreen
            case .receive: receiveScreen
            case .activity: activityScreen
            case .wallets: walletsScreen
            case .network: networkScreen
            case .settings: settingsScreen
            }
            bottomBar
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(canvas.ignoresSafeArea())
        .blur(radius: walletPrompt == nil ? 0 : 13)
        .accessibilityHidden(walletPrompt != nil)
        .disabled(wallet.busy || walletPrompt != nil)
        .tint(accent)
        .overlay(alignment: .center) { if wallet.busy { ProgressView().padding(14).background(surface, in: RoundedRectangle(cornerRadius: 11)).overlay { RoundedRectangle(cornerRadius: 11).strokeBorder(line) } } }
        .preferredColorScheme(appearance == "Dark" ? .dark : appearance == "Light" ? .light : nil)
        .task { await wallet.select(savedNetwork) }
        .onChange(of: wallet.network) { _, _ in clearPaymentContext() }
        .onChange(of: wallet.address) { _, address in
            if address.isEmpty { clearPaymentContext() }
        }
        .task(id: tab) { if tab == .home || tab == .activity { await wallet.refreshVisible(includeHistory: true) } }
        .task(id: scenePhase) {
            guard scenePhase == .active else { return }
            while !Task.isCancelled {
                await wallet.refreshNodeStatus()
                if tab == .home || tab == .activity { await wallet.refreshVisible(includeHistory: true) }
                if tab == .send { await refreshPaymentResult() }
                try? await Task.sleep(for: .seconds(wallet.stale ? 12 : 4))
            }
        }
        .overlay(alignment: .bottom) {
            if walletPrompt == nil, let notice = wallet.notice {
                indicator(notice.text, notice.tone).padding(12)
                    .background(surface, in: RoundedRectangle(cornerRadius: 11)).overlay { RoundedRectangle(cornerRadius: 11).strokeBorder(line) }
                    .padding(.horizontal).padding(.bottom, 54)
                    .allowsHitTesting(false)
                    .task(id: notice.id) {
                        try? await Task.sleep(for: .seconds(8))
                        if !Task.isCancelled, wallet.notice?.id == notice.id { wallet.notice = nil }
                    }
            }
        }
        .overlay(alignment: .center) {
            if let prompt = walletPrompt {
                ZStack {
                    Color.black.opacity(colorScheme == .dark ? 0.42 : 0.27).ignoresSafeArea()
                    VStack(spacing: 15) {
                        Image("CairnMark").resizable().scaledToFit().frame(width: 60, height: 37).accessibilityHidden(true)
                        Text(prompt == .locked ? "Wallet locked" : "Unlock wallet")
                            .font(.title2.weight(.semibold)).accessibilityAddTraits(.isHeader)
                        Text(wallet.network.capitalized).foregroundStyle(.secondary)
                        if prompt == .locked {
                            Text("Unlock to see your balance, activity, and payments.")
                                .multilineTextAlignment(.center).foregroundStyle(.secondary)
                            action("Unlock wallet", primary: true) { openUnlock() }.disabled(wallet.busy)
                            action("Continue locked") { walletPrompt = nil }
                        } else {
                            WalletPasswordField(password: $password)
                            if let message = wallet.notice, !wallet.busy {
                                indicator(message.text, message.tone)
                            }
                            action(wallet.busy ? "Verifying…" : "Unlock wallet", primary: true) {
                                let secret = Data(password.utf8)
                                password = ""
                                Task {
                                    await wallet.unlock(secret)
                                    if !wallet.address.isEmpty { walletPrompt = nil }
                                }
                            }.disabled(wallet.busy || password.isEmpty)
                            action("Close") { password = ""; walletPrompt = nil }.disabled(wallet.busy)
                        }
                    }
                    .padding(22)
                    .frame(maxWidth: 390)
                    .background(surface, in: RoundedRectangle(cornerRadius: 12))
                    .shadow(color: .black.opacity(0.22), radius: 16, y: 6)
                    .padding(22)
                }
            }
        }
        .sheet(isPresented: $showCreate, onDismiss: { password = "" }) {
            passwordSheet("Create wallet") { data in
                Task { if let info = await wallet.run("create", password: data) { wallet.applyWallet(info) } }
            } close: { showCreate = false }
        }
        .sheet(item: $review, onDismiss: { password = ""; paymentError = nil }) { payment in
            reviewSheet(payment)
                .interactiveDismissDisabled()
        }
        .sheet(item: $transaction) { entry in
            NavigationStack {
                screen("Transaction details") {
                    activityCard(entry.payload)
                    let id = entry.payload["txid"] as? String ?? ""
                    if !id.isEmpty {
                        panel {
                            Text("Transaction ID").font(.headline)
                            Text(id).font(.footnote.monospaced()).textSelection(.enabled)
                            action("Copy transaction ID") {
                                UIPasteboard.general.string = id
                            }
                        }
                    }
                }.toolbar {
                    ToolbarItem(placement: .cancellationAction) {
                        Button("Back to activity") { transaction = nil }
                    }
                }
            }
        }
        .sheet(isPresented: $showEntry) {
            NavigationStack {
                Form {
                    Text(wallet.network.capitalized)
                    TextField("Hostname or IP:port", text: $nodeAddress)
                        .textInputAutocapitalization(.never).autocorrectionDisabled()
                    TextField("Certificate fingerprint", text: $nodeFingerprint, axis: .vertical)
                        .textInputAutocapitalization(.never).autocorrectionDisabled()
                    Text("Use the fingerprint from the node operator. Leave it blank for a publicly trusted certificate.")
                    Button("Scan connection QR") { scanningNode = true }.disabled(wallet.busy)
                    let wrongNetwork = !scannedNodeNetwork.isEmpty && scannedNodeNetwork != wallet.network
                    let needsReview = nodeError == WalletError.operation("node-trust-confirmation").localizedDescription
                    if !scannedNodeNetwork.isEmpty { Text("Scanned network · " + scannedNodeNetwork.capitalized) }
                    if wrongNetwork {
                        Text("Switch networks before using this node.").foregroundStyle(.orange)
                        Button("Clear scan") { nodeAddress = ""; nodeFingerprint = ""; scannedNodeNetwork = "" }
                    }
                    if !nodeError.isEmpty { Text(nodeError).foregroundStyle(.red) }
                    if needsReview { Toggle("I verified the new trust with the node operator", isOn: $verifiedTrustChange) }
                    Button(wallet.busy ? "Verifying…" : needsReview ? "Update trust and connect" : "Connect") {
                        Task {
                            nodeError = ""
                            let result = await wallet.run(needsReview ? "replace-node-trust" : "connect-node", fields: [
                                "address":nodeAddress, "fingerprint":nodeFingerprint
                            ])
                            if result != nil {
                                showEntry = false
                                await wallet.refreshWallet()
                            } else {
                                nodeError = wallet.notice?.text ?? "Could not connect to this node."
                            }
                        }
                    }.disabled(wallet.busy || wrongNetwork || (needsReview && !verifiedTrustChange)
                        || nodeAddress.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                }.onChange(of: nodeAddress) { _, _ in nodeError = ""; verifiedTrustChange = false }
                .onChange(of: nodeFingerprint) { _, _ in nodeError = ""; verifiedTrustChange = false }
                .navigationDestination(isPresented: $scanningNode) {
                    CameraScanner { code in
                        guard scanningNode else { return }
                        scanningNode = false
                        Task {
                            if let view = await wallet.run("inspect-connection-code", fields: ["code":code]), showEntry {
                                nodeAddress = view["address"] as? String ?? ""
                                nodeFingerprint = view["fingerprint"] as? String ?? ""
                                scannedNodeNetwork = view["network"] as? String ?? ""
                            } else if showEntry {
                                nodeError = wallet.notice?.text ?? "Could not read this connection QR."
                            }
                        }
                    }.navigationTitle("Scan connection QR")
                }.navigationTitle("Connect to wallet endpoint").toolbar {
                    ToolbarItem(placement: .cancellationAction) { Button("Cancel") { showEntry = false }.disabled(wallet.busy) }
                }.interactiveDismissDisabled(wallet.busy)
            }
        }
        .sheet(item: $scan) { _ in
            NavigationStack {
                CameraScanner { decoded in
                    scan = nil
                    Task {
                        if let value = await wallet.run("validate-address", fields: ["address": decoded]) {
                            recipient = value["address"] as? String ?? ""
                        }
                    }
                }
                .navigationTitle("Scan a Cairn QR code").navigationBarTitleDisplayMode(.inline)
                .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Cancel") { scan = nil } } }
            }
        }
        .fileImporter(isPresented: $restore, allowedContentTypes: [.data]) { result in
            do {
                let url = try result.get()
                let allowed = url.startAccessingSecurityScopedResource()
                defer { if allowed { url.stopAccessingSecurityScopedResource() } }
                let file = try FileHandle(forReadingFrom: url)
                defer { try? file.close() }
                let bytes = try file.read(upToCount: 4097) ?? Data()
                if bytes.count > 4096 { throw WalletError.operation("wallet-size") }
                password = ""; restoreBytes = bytes
            } catch { wallet.show(error.localizedDescription) }
        }
        .sheet(isPresented: Binding(get: { restoreBytes != nil }, set: { if !$0 { restoreBytes = nil } }),
               onDismiss: { password = "" }) {
            passwordSheet("Restore encrypted backup") { data in
                guard let bytes = restoreBytes else { return }
                restoreBytes = nil
                Task {
                    if let info = await wallet.run("restore", fields: ["envelope": bytes.base64EncodedString()], password: data) {
                        wallet.applyWallet(info)
                    }
                }
            } close: { restoreBytes = nil }
        }
        .fileExporter(isPresented: $export, document: backup, contentType: .data,
                      defaultFilename: "cairn-\(savedNetwork).wallet") { result in
            if case .failure(let error) = result { wallet.show(error.localizedDescription) }
            backup = BackupDocument()
        }
    }

    private var balanceFreshness: String {
        if let cachedAt = wallet.cachedAt {
            return "Cached balance · \(cachedAt.formatted(date: .abbreviated, time: .shortened))"
        }
        if wallet.balance["spendable"] == nil { return "Balance unavailable" }
        if wallet.stale { return "Showing last balance" }
        if let refreshed = wallet.lastRefresh {
            return "Updated \(refreshed.formatted(date: .omitted, time: .shortened))"
        }
        return "Available to spend"
    }

    private func indicator(_ label: String, _ tone: WalletTone) -> some View {
        HStack(spacing: 6) {
            Circle().fill(tone.color(colorScheme)).frame(width: 7, height: 7).accessibilityHidden(true)
            Text(label).font(.footnote).foregroundStyle(.secondary)
        }
    }

    private var accountHeader: some View {
        HStack(spacing: 10) {
            Image("CairnMark").resizable().scaledToFit().frame(width: 42, height: 29)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 3) {
                Text("Cairn").font(.headline)
                Text("Wallet").font(.caption).foregroundStyle(.secondary)
            }
            Spacer(minLength: 8)
            VStack(alignment: .trailing, spacing: 4) {
                Text(wallet.network.capitalized).font(.subheadline.weight(.semibold))
                if wallet.endpoint.isEmpty {
                    indicator("No wallet endpoint selected", .warning)
                } else if let status = wallet.chainStatus {
                    Button { tab = .network } label: {
                        indicator(status.label, status.phase == "offline" ? .error : status.phase == "caught-up" ? .good : .warning)
                    }.buttonStyle(.plain).accessibilityHint("Opens chain synchronization details")
                } else if wallet.stale {
                    indicator("Offline", .error)
                } else if wallet.lastRefresh != nil {
                    indicator("Connected", .good)
                } else {
                    indicator("Node saved", .warning)
                }
            }
        }
        .frame(maxWidth: 660).padding(.horizontal, 16).padding(.vertical, 10)
        .frame(maxWidth: .infinity).background(surface)
        .overlay(alignment: .bottom) { Rectangle().fill(line).frame(height: 1) }
    }

    private var bottomBar: some View {
        HStack(alignment: .top, spacing: 3) {
            ForEach(Destination.tabs, id: \.self) { item in
                let selected = item == tab || (item == .home && (tab == .send || tab == .receive))
                Button { tab = item } label: {
                    VStack(spacing: 5) {
                        item.glyph.view(20)
                        Text(item.title).font(.caption2.weight(.semibold))
                            .multilineTextAlignment(.center).fixedSize(horizontal: false, vertical: true)
                    }
                    .padding(.vertical, 7)
                    .frame(maxWidth: .infinity, minHeight: 52)
                    .foregroundStyle(selected ? accent : Color.secondary)
                }
                .buttonStyle(FilledFeedback(
                    base: selected ? financeColor(0x294856, 0xDFEAEC) : surface,
                    highlighted: financeColor(0x34525F, 0xD6E8EA)
                ))
                .accessibilityLabel(item.title)
                .accessibilityAddTraits(selected ? .isSelected : [])
            }
        }
        .frame(maxWidth: 660).padding(.horizontal, 8).padding(.vertical, 5)
        .frame(maxWidth: .infinity).background(surface)
        .overlay(alignment: .top) { Rectangle().fill(line).frame(height: 1) }
    }

    private var homeShortcuts: some View {
        panel {
            Text("Payments").font(.headline).accessibilityAddTraits(.isHeader)
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 8) {
                    action("Send CRN", primary: true) { tab = .send }
                    action("Receive CRN") { tab = .receive }
                }
                VStack(spacing: 8) {
                    action("Send CRN", primary: true) { tab = .send }
                    action("Receive CRN") { tab = .receive }
                }
            }
        }
    }

    private func screen<Content: View>(_ title: String?, @ViewBuilder content: () -> Content) -> some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 12) {
                if let title { Text(title).font(.largeTitle.weight(.semibold)).accessibilityAddTraits(.isHeader) }
                content()
            }.frame(maxWidth: 660).padding(16).frame(maxWidth: .infinity)
        }.frame(maxHeight: .infinity)
    }

    private func accessCard(_ context: String) -> some View {
        panel {
            Text(wallet.hasWallet ? "Wallet locked" : "No wallet open").font(.headline)
            Text(wallet.hasWallet ? context : "Create or restore a wallet to get started.").foregroundStyle(.secondary)
            action(wallet.hasWallet ? "Unlock wallet" : "Manage wallets", primary: true) {
                if wallet.hasWallet { openUnlock() } else { tab = .wallets }
            }
        }
    }

    private var overviewScreen: some View {
        screen("Your account") {
            portfolio
            if !wallet.address.isEmpty {
                homeShortcuts
                panel {
                    Text("Funds breakdown").font(.headline)
                    fundsRow("Confirmed", "confirmed")
                    fundsRow("Unconfirmed", "unconfirmed")
                    fundsRow("Awaiting maturity", "immature")
                    fundsRow("Reserved", "reserved")
                }

            }
            panel {
                Text("Node connection").font(.headline)
                Text(wallet.stale ? "Node unavailable. Showing the last update." : wallet.endpoint.isEmpty ? "No node connected" : wallet.endpoint)
                if let cachedAt = wallet.cachedAt {
                    Text("Cached balance · \(cachedAt.formatted(date: .abbreviated, time: .shortened))")
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                }
                if wallet.endpoint.isEmpty {
                    action("Connect to a wallet endpoint") { tab = .network }
                } else if !wallet.address.isEmpty {
                    action("Refresh balance") { Task { await wallet.refreshBalance() } }
                }
            }
        }
    }

    private func fundsRow(_ label: String, _ key: String) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Divider()
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Text(label).foregroundStyle(.secondary)
                Spacer(minLength: 8)
                Text(hide ? "••••••" : units(wallet.balance[key]))
                    .font(.subheadline.weight(.semibold)).monospacedDigit()
                    .foregroundStyle((key == "confirmed" ? WalletTone.good : .warning).color(colorScheme))
                    .lineLimit(1).minimumScaleFactor(0.52)
                    .layoutPriority(1)
            }
        }
    }

    private var sendScreen: some View {
        screen("Send CRN") {
            if wallet.address.isEmpty {
                accessCard("Unlock your wallet to send CRN.")
            } else if let paymentResult {
                paymentResultCard(paymentResult)
            } else {
                panel {
                    Text("Payment details").font(.headline)
                    if !hide && wallet.balance["spendable"] != nil {
                        Text("Total spendable  \(units(wallet.balance["spendable"]))")
                            .foregroundStyle(WalletTone.good.color(colorScheme))
                    }
                    Text("Receiving address").font(.subheadline.weight(.semibold))
                    TextField("Paste a Cairn address", text: $recipient)
                        .textInputAutocapitalization(.never).autocorrectionDisabled()
                        .padding(10).frame(minHeight: 44).overlay { RoundedRectangle(cornerRadius: 11).strokeBorder(line) }
                    action("Scan address") { scan = .address }
                    Text("Amount in CRN").font(.subheadline.weight(.semibold))
                    TextField("0.00", text: $amount).keyboardType(.decimalPad)
                        .padding(10).frame(minHeight: 44).overlay { RoundedRectangle(cornerRadius: 11).strokeBorder(line) }
                    action("Use maximum") { amount = "max" }
                    Picker("Network fee", selection: $feePriority) {
                        ForEach(["economy", "standard", "priority", "custom"], id: \.self) { priority in
                            Text(feeOptionTitle(priority)).tag(priority)
                        }
                    }
                    .task(id: [wallet.address, wallet.endpoint, recipient, amount, feeRate]) {
                        feeOptions = nil
                        try? await Task.sleep(for: .milliseconds(320))
                        guard !Task.isCancelled else { return }
                        let options = await wallet.previewFees(
                            address: recipient.trimmingCharacters(in: .whitespacesAndNewlines),
                            amount: amount.trimmingCharacters(in: .whitespacesAndNewlines),
                            rate: feeRate.trimmingCharacters(in: .whitespacesAndNewlines)
                        )
                        if !Task.isCancelled { feeOptions = options ?? [:] }
                    }
                    if feePriority == "custom" {
                        TextField("Fee rate (grains/kB)", text: $feeRate).keyboardType(.numberPad)
                            .padding(10).overlay { RoundedRectangle(cornerRadius: 11).strokeBorder(line) }
                    }
                    if !wallet.endpoint.isEmpty {
                        Text(feeSummary).font(.footnote).foregroundStyle(.secondary)
                    }
                    action("Review transfer", primary: true) { prepareTransfer() }
                }
                if let funding { fundingCard(funding) }
            }
        }
        .onChange(of: recipient) { _, _ in funding = nil }
        .onChange(of: amount) { _, _ in funding = nil }
        .scrollDismissesKeyboard(.interactively)
    }

    private func feeOptionTitle(_ priority: String) -> String {
        let title = priority.capitalized
        guard let option = feeOptions?[priority] as? [String: Any], let fee = option["fee"] as? String else { return title }
        return title + " · " + (hide ? "••••••" : units(fee))
    }

    private var feeSummary: String {
        guard let feeOptions else { return "Estimating network fees…" }
        guard !feeOptions.isEmpty else { return "Could not load a fee estimate." }
        guard let option = feeOptions[feePriority] as? [String: Any] else { return "Enter a valid custom rate." }
        guard let fee = option["fee"] as? String else { return "Estimate unavailable for this amount and fee rate." }
        let label = option["example"] as? Bool == true ? "Example fee (one input, two outputs)" : "Estimated network fee"
        return label + " · " + (hide ? "••••••" : units(fee))
    }

    private func clearPaymentContext() {
        review = nil
        authorizing = false
        paymentError = nil
        paymentResult = nil
        transaction = nil
        funding = nil
        password = ""
        recipient = ""
        amount = ""
        feePriority = "standard"
        feeRate = ""
        feeOptions = nil
        qrAddress = ""
        qrImage = nil
    }

    private func paymentAmount(_ grains: Any?) -> String {
        hide ? "••••••" : units(grains)
    }

    private func reviewSheet(_ payment: Approval) -> some View {
        let input = payment.payload
        let locale = Locale(identifier: "en_US_POSIX")
        let amount = (input["amount"] as? String).flatMap { Decimal(string: $0, locale: locale) }
        let fee = (input["fee"] as? String).flatMap { Decimal(string: $0, locale: locale) }
        let total = amount.flatMap { amount in fee.map { NSDecimalNumber(decimal: amount + $0).stringValue } }
        return NavigationStack {
            screen(authorizing ? "Authorize payment" : "Review payment") {
                panel {
                    Text("Total debit").font(.subheadline).foregroundStyle(.secondary)
                    Text(paymentAmount(total)).font(.title.weight(.semibold)).monospacedDigit()
                    LabeledContent("Amount") { Text(paymentAmount(input["amount"])).font(.body.weight(.semibold)).monospacedDigit() }
                    LabeledContent("Network fee") { Text(paymentAmount(input["fee"])).font(.body.weight(.semibold)).monospacedDigit() }
                    if let selection = input["feeSelection"] as? [String: Any] {
                        LabeledContent("Fee option", value: (selection["priority"] as? String ?? "").capitalized)
                        if let blocks = selection["targetBlocks"] as? Int {
                            let provisional = selection["provisional"] as? Bool ?? true
                            LabeledContent("Confirmation target", value: "\(blocks) block(s)" + (provisional ? " · provisional" : " · estimated"))
                        } else {
                            LabeledContent("Confirmation target", value: "Unavailable")
                        }
                        if let warning = selection["warning"] as? String { indicator(warning, .warning) }
                    }
                }
                panel {
                    LabeledContent("Network", value: (input["network"] as? String ?? "").capitalized)
                    Text("Recipient address").font(.headline)
                    Text(input["address"] as? String ?? "")
                        .font(.footnote.monospaced()).textSelection(.enabled)
                }
                if authorizing {
                    panel {
                        WalletPasswordField(password: $password)
                        if let paymentError { indicator(paymentError, .error) }
                        action(wallet.busy ? "Submitting…" : "Sign and submit", primary: true) {
                            let secret = Data(password.utf8)
                            password = ""
                            paymentError = nil
                            Task {
                                if let result = await wallet.run("send", fields: ["approval": input["approval"] ?? ""], password: secret) {
                                    paymentResult = Approval(payload: result)
                                    review = nil
                                    recipient = ""
                                    self.amount = ""
                                } else {
                                    paymentError = wallet.notice?.text ?? "Could not submit this transaction."
                                }
                            }
                        }.disabled(wallet.busy || password.isEmpty)
                        action("Back to review") {
                            password = ""
                            paymentError = nil
                            authorizing = false
                        }.disabled(wallet.busy)
                    }
                } else {
                    action("Continue to authorization", primary: true) { authorizing = true }
                    action("Back to payment") {
                        password = ""
                        review = nil
                        Task { _ = await wallet.run("cancel") }
                    }
                }
            }
        }
    }

    private func paymentResultCard(_ result: Approval) -> some View {
        let id = result.payload["txid"] as? String ?? ""
        let uncertain = result.payload["uncertain"] as? Bool == true
        let state = result.payload["state"] as? String ?? ""
        return panel {
            if state == "confirmed" || state == "confirmed-pruned" {
                indicator("Confirmed", .good)
                if let count = result.payload["confirmations"] as? Int {
                    Text(count == 1 ? "1 confirmation" : "\(count) confirmations").font(.footnote)
                }
            } else if state == "replaced" {
                indicator("Transaction replaced", .warning)
            } else if state == "mempool" || !uncertain {
                indicator("Awaiting confirmation", .good)
            } else {
                indicator("Submission status unknown", .warning)
                Text("The payment status updates automatically.").font(.footnote)
            }
            Text(id).font(.footnote.monospaced()).textSelection(.enabled)
            action("Copy transaction ID") {
                UIPasteboard.general.string = id
                wallet.show("Transaction ID copied.", tone: .good)
            }
            if !uncertain || state == "confirmed" || state == "confirmed-pruned" || state == "mempool" || state == "replaced" {
                action("Back to payments") { paymentResult = nil }
            }
        }
    }

    private func refreshPaymentResult() async {
        guard let result = paymentResult, let id = result.payload["txid"] as? String,
              let update = await wallet.refreshPayment(id),
              tab == .send, paymentResult?.payload["txid"] as? String == id,
              let state = update["state"] as? String else { return }
        var updated = result.payload
        updated["state"] = state
        updated["confirmations"] = update["confirmations"]
        if state == "mempool" || state.hasPrefix("confirmed") || state == "replaced" {
            updated["uncertain"] = false
        }
        if NSDictionary(dictionary: updated) != NSDictionary(dictionary: result.payload) {
            paymentResult = Approval(payload: updated)
        }
    }
    private func prepareTransfer() {
        funding = nil
        Task {
            if let result = await wallet.run("prepare", fields: [
                "address": recipient.trimmingCharacters(in: .whitespacesAndNewlines),
                "amount": amount.trimmingCharacters(in: .whitespacesAndNewlines),
                "feePriority": feePriority,
                "feeRate": feeRate.trimmingCharacters(in: .whitespacesAndNewlines)
            ]) {
                if let issue = result["funding"] as? [String: Any] { funding = issue }
                else if result["approval"] is String {
                    password = ""
                    authorizing = false
                    paymentError = nil
                    review = Approval(payload: result)
                }
            }
        }
    }

    private var receiveScreen: some View {
        screen("Receive CRN") {
            if wallet.address.isEmpty {
                accessCard("Unlock your wallet to get your receiving address.")
            } else {
                panel {
                    Text("Receiving address").font(.headline)
                    Text(wallet.address).font(.footnote.monospaced()).textSelection(.enabled)
                    if qrAddress == wallet.address, let qrImage {
                        Image(uiImage: qrImage).interpolation(.none).resizable().scaledToFit()
                            .frame(maxWidth: 248).frame(maxWidth: .infinity)
                            .accessibilityLabel("Receiving address QR code")
                    }
                    ShareLink(item: wallet.address) { Text("Share address") }
                    action("Copy address") {
                        UIPasteboard.general.string = wallet.address
                        wallet.show("Address copied.", tone: .good)
                    }
                }
            }
        }
        .task(id: wallet.address) {
            let address = wallet.address
            qrAddress = address
            qrImage = address.isEmpty ? nil : receiveQR(address)
        }
    }

    private var activityScreen: some View {
        screen("Activity") {
            if wallet.address.isEmpty {
                accessCard("Unlock your wallet to view transactions.")
            } else {
                panel {
                    Text("Transactions").font(.headline)
                    if wallet.history["pendingSupported"] as? Bool == false {
                        indicator("Connect to a current node to see incoming pending transfers.", .warning)
                    }
                    if wallet.stale {
                        Text("Node unavailable. Showing the last update.").foregroundStyle(WalletTone.warning.color(colorScheme))
                    }
                    Picker("Direction", selection: $historyFilter) {
                        ForEach(["All", "Sent", "Received"], id: \.self) { Text($0).tag($0) }
                    }
                    .pickerStyle(.segmented)
                    action("Refresh history") { Task { await wallet.refreshHistory() } }
                }
                let entries = wallet.history["entries"] as? [[String: Any]] ?? []
                if entries.isEmpty {
                    panel {
                        Text(wallet.endpoint.isEmpty ? "Connect to a wallet endpoint to load activity." : "No activity to display.")
                            .foregroundStyle(.secondary)
                    }
                }
                let filtered = entries.filter { row in
                    let outgoing = (row["net"] as? String ?? "").hasPrefix("-")
                    return historyFilter == "All" || (historyFilter == "Sent") == outgoing
                }
                if filtered.isEmpty && !entries.isEmpty { Text("No matching transactions.").foregroundStyle(.secondary) }
                LazyVStack(spacing: 8) {
                    ForEach(filtered, id: \.selfHash) { row in
                        Button { transaction = Approval(payload: row) } label: { activityRow(row) }
                            .buttonStyle(.plain)
                    }
                }
                if wallet.history["cursor"] is String {
                    action("Older activity") { Task { await wallet.refreshHistory(older: true) } }
                }
            }
        }
    }

    private var networkScreen: some View {
        screen("Network") {
            panel {
                Text("Wallet connection").font(.headline)
                networkPicker
                Text(wallet.endpoint.isEmpty ? "No wallet endpoint selected" : wallet.endpoint)
                    .foregroundStyle((wallet.endpoint.isEmpty ? WalletTone.warning : .good).color(colorScheme))
                if let status = wallet.chainStatus {
                    Text(status.label).font(.subheadline.weight(.semibold))
                    if let height = status.height { Text("Local height \(height.formatted())") }
                    if let peers = status.peers { Text("Connected peers \(peers.formatted())") }
                    if status.phase == "caught-up" { Text("Connected peers offered no further blocks.").font(.footnote) }
                }
                action("Connect to wallet endpoint", primary: true) {
                    nodeAddress = ""; nodeFingerprint = ""; nodeError = ""
                    scannedNodeNetwork = ""; scanningNode = false; verifiedTrustChange = false; showEntry = true
                }
                if !wallet.endpoint.isEmpty {
                    action("Disconnect wallet endpoint") {
                        Task { if await wallet.run("disconnect") != nil { await wallet.refreshWallet() } }
                    }
                }
            }
        }
    }

    private var walletsScreen: some View {
        screen("Wallets") {
            panel {
                Text("Wallet security").font(.headline)
                Text(wallet.network.capitalized).foregroundStyle(.secondary)
                if wallet.address.isEmpty {
                    if wallet.hasWallet { action("Unlock wallet", primary: true) { openUnlock() } }
                    else {
                        action("Create wallet", primary: true) { password = ""; showCreate = true }
                        action("Restore encrypted backup") { restore = true }
                    }
                } else {
                    action("Lock wallet") {
                        recipient = ""; amount = ""; funding = nil
                        Task {
                            await wallet.lock()
                            if wallet.address.isEmpty { walletPrompt = .locked }
                        }
                    }
                    action("Save encrypted backup") {
                        Task {
                            if let result = await wallet.run("backup"),
                               let text = result["envelope"] as? String, let bytes = Data(base64Encoded: text) {
                                backup = BackupDocument(bytes); export = true
                            }
                        }
                    }
                }
            }
        }
    }

    private var settingsScreen: some View {
        screen("Settings") {
            panel {
                Text("Display").font(.headline)
                Toggle("Hide balances", isOn: $hide)
                Picker("Appearance", selection: $appearance) {
                    ForEach(["System", "Light", "Dark"], id: \.self) { appearance in
                        Text(appearance).tag(appearance)
                    }
                }
            }
        }
    }

    private var networkPicker: some View {
        Menu(wallet.network.uppercased()) {
            ForEach(["regtest", "testnet", "mainnet"], id: \.self) { network in
                Button(network.uppercased()) {
                    savedNetwork = network
                    Task { await wallet.select(network) }
                }
            }
        }
    }

    private func passwordSheet(_ title: String, submit: @escaping (Data) -> Void, close: @escaping () -> Void) -> some View {
        NavigationStack {
            Form {
                WalletPasswordField(password: $password)
                Button("Continue") {
                    let secret = Data(password.utf8)
                    password = ""
                    submit(secret)
                    close()
                }
            }.navigationTitle(title).toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { password = ""; close() } }
            }
        }
    }

    private func receiveQR(_ address: String) -> UIImage? {
        let filter = CIFilter.qrCodeGenerator()
        filter.message = Data(address.utf8)
        guard let output = filter.outputImage?.transformed(by: CGAffineTransform(scaleX: 8, y: 8)) else { return nil }
        let margin = output.extent.insetBy(dx: -32, dy: -32)
        guard let pixels = Self.qrContext.createCGImage(
            output.composited(over: CIImage(color: .white).cropped(to: margin)), from: margin
        ) else { return nil }
        return UIImage(cgImage: pixels)
    }
}

private extension Dictionary where Key == String, Value == Any {
    var selfHash: String { (self["txid"] as? String ?? "") + ":\(self["position"] as? Int ?? 0)" }
}

@main
struct CairnApp: App {
    var body: some Scene { WindowGroup { WalletView() } }
}
