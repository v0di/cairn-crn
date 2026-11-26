import AVFoundation
import CoreImage.CIFilterBuiltins
import SwiftUI
import UniformTypeIdentifiers

private enum WalletTone {
    case good, warning, error

    func color(_ scheme: ColorScheme) -> Color {
        let dark = scheme == .dark
        switch self {
        case .good: return Color(red: dark ? 0.54 : 0.08, green: dark ? 0.85 : 0.41, blue: dark ? 0.69 : 0.28)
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

private enum WalletError: LocalizedError {
    case operation(String)
    var errorDescription: String? {
        switch self {
        case .operation(let code):
            switch code {
            case "phone-not-paired", "phone-authentication", "phone-session-expired":
                return "Use a fresh invitation from your node to pair again."
            case "phone-route-unreachable":
                return "Your phone has no route to the node. Check your network connection."
            case "phone-port-refused":
                return "The node refused the connection. Check that its wallet listener is running."
            case "phone-resolve":
                return "The node’s hostname could not be found."
            case "phone-connect", "phone-connect-timeout", "phone-timeout":
                return "Could not reach the node. Check its address and wallet port."
            case "phone-invitation-network", "wallet-format-network-kdf", "address-network":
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

private struct WalletTransition: Equatable {
    let id = UUID()
    let locked: Bool
}

@MainActor
private final class WalletModel: ObservableObject {
    @Published var network: String = "regtest"
    @Published var address = ""
    @Published var hasWallet = false
    @Published var transition: WalletTransition?
    @Published var endpoint = ""
    @Published var balance: [String: Any] = [:]
    @Published var history: [String: Any] = [:]
    @Published var busy = false
    @Published var notice: WalletNotice?
    @Published var stale = false
    @Published var cachedAt: Date?
    private var bridge: RustWallet?
    private var root: URL?
    private var revision: UInt64 = 0
    private var refreshing = false
    private var olderHistory = false

    func show(_ text: String, tone: WalletTone = .error) {
        notice = WalletNotice(text: text, tone: tone)
    }

    func select(_ network: String) async {
        guard !busy, ["regtest", "testnet", "mainnet"].contains(network) else { return }
        revision &+= 1
        if !address.isEmpty { transition = WalletTransition(locked: true) }
        self.network = network
        cachedAt = nil
        hasWallet = false
        address = ""
        endpoint = ""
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
            if let update = report["history"] as? [String: Any],
               !olderHistory || update["tip"] as? String != history["tip"] as? String {
                if NSDictionary(dictionary: update) != NSDictionary(dictionary: history) { history = update }
                olderHistory = false
            }
            if stale { stale = false }
            if cachedAt != nil { cachedAt = nil }
        } catch {
            if !Task.isCancelled, started == revision, !stale { stale = true }
        }
    }

    func applyWallet(_ wallet: [String: Any]) {
        let nextAddress = wallet["address"] as? String ?? ""
        let wasUnlocked = !address.isEmpty
        hasWallet = wallet["hasWallet"] as? Bool == true
        address = nextAddress
        endpoint = wallet["endpoint"] as? String ?? ""
        if wasUnlocked != !nextAddress.isEmpty {
            transition = WalletTransition(locked: nextAddress.isEmpty)
        }
        let cached = nextAddress.isEmpty ? nil : wallet["cachedView"] as? [String: Any]
        balance = cached?["balance"] as? [String: Any] ?? [:]
        history = cached?["history"] as? [String: Any] ?? [:]
        cachedAt = (cached?["cachedAt"] as? Double).map { Date(timeIntervalSince1970: $0) }
        stale = cached != nil
        olderHistory = false
    }

    func refreshWallet() async {
        if let info = await run("wallet") { applyWallet(info) }
    }

    func lock() async {
        if let info = await run("lock") { applyWallet(info) }
    }

    func unlock(_ secret: Data) async {
        if let info = await run("unlock", password: secret) { applyWallet(info) }
    }

    func refreshBalance() async {
        if let current = await run("balance") { balance = current; stale = false }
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
                Image(systemName: visible ? "eye" : "eye.slash")
                    .frame(width: 44, height: 44)
            }
            .buttonStyle(.borderless)
            .accessibilityLabel(visible ? "Hide password" : "Show password")
        }
        .onChange(of: scenePhase) { _, phase in
            if phase != .active { visible = false }
        }
    }
}

private struct WalletLockFeedback: View {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var progress = 0.0
    @State private var opacity = 1.0
    let transition: WalletTransition
    let color: Color
    let surface: Color
    let line: Color
    var dismiss: () -> Void

    var body: some View {
        HStack(spacing: 9) {
            WalletLockArtwork(progress: progress, locked: transition.locked, color: color)
                .frame(width: 83, height: 44).accessibilityHidden(true)
            Text(transition.locked ? "Wallet locked" : "Wallet unlocked")
                .font(.subheadline.weight(.semibold)).foregroundStyle(color)
            Spacer(minLength: 0)
        }
        .padding(.horizontal, 10).padding(.vertical, 5)
        .frame(maxWidth: 728)
        .background(surface, in: RoundedRectangle(cornerRadius: 11)).overlay { RoundedRectangle(cornerRadius: 11).strokeBorder(line) }
        .opacity(opacity)
        .task(id: transition.id) {
            opacity = 1
            if !reduceMotion {
                progress = 0
                try? await Task.sleep(for: .milliseconds(24))
                guard !Task.isCancelled else { return }
                withAnimation(.linear(duration: 0.56)) { progress = 1 }
            } else { progress = 1 }
            try? await Task.sleep(for: .milliseconds(1680))
            guard !Task.isCancelled else { return }
            if !reduceMotion {
                withAnimation(.easeOut(duration: 0.18)) { opacity = 0 }
                try? await Task.sleep(for: .milliseconds(180))
            }
            if !Task.isCancelled { dismiss() }
        }
    }
}

private struct WalletLockArtwork: View, Animatable {
    var progress: Double
    let locked: Bool
    let color: Color

    var animatableData: Double {
        get { progress }
        set { progress = newValue }
    }

    var body: some View {
        Canvas { context, _ in
            func ease(_ value: Double) -> Double {
                let x = min(1, max(0, value))
                return x * x * (3 - 2 * x)
            }
            let turned = ease((progress - 0.28) / 0.4)
            let opening = locked ? 1 - turned : turned
            let stroke = StrokeStyle(lineWidth: 1.8, lineCap: .round, lineJoin: .round)
            var hinge = context
            hinge.translateBy(x: 41, y: 24)
            hinge.rotate(by: .degrees(23 * opening))
            hinge.translateBy(x: -41, y: -24)
            let shackle = Path { path in
                path.move(to: CGPoint(x: 41, y: 24))
                path.addLine(to: CGPoint(x: 41, y: 14))
                path.addCurve(to: CGPoint(x: 21, y: 14),
                              control1: CGPoint(x: 41, y: 2), control2: CGPoint(x: 21, y: 2))
                path.addLine(to: CGPoint(x: 21, y: 24))
            }
            hinge.stroke(shackle, with: .color(color), style: stroke)
            let body = Path(roundedRect: CGRect(x: 16, y: 22, width: 30, height: 19), cornerRadius: 3)
            context.fill(body, with: .color(color.opacity(0.15)))
            context.stroke(body, with: .color(color), style: stroke)
            let hole = Path(ellipseIn: CGRect(x: 29.2, y: 28.2, width: 3.6, height: 3.6))
            context.stroke(hole, with: .color(color), style: stroke)
            let stem = Path { path in
                path.move(to: CGPoint(x: 31, y: 32))
                path.addLine(to: CGPoint(x: 31, y: 35))
            }
            context.stroke(stem, with: .color(color), style: stroke)

            let insertion = ease(progress / 0.32) * (1 - ease((progress - 0.7) / 0.3))
            if insertion > 0 {
                var keyContext = context
                keyContext.translateBy(x: 59 - insertion * 28, y: 30)
                keyContext.rotate(by: .degrees(sin(.pi * turned) * (locked ? 25 : -25)))
                let key = Path { path in
                    path.addEllipse(in: CGRect(x: 15, y: -4, width: 8, height: 8))
                    path.move(to: CGPoint(x: 0, y: 0))
                    path.addLine(to: CGPoint(x: 15, y: 0))
                    path.move(to: CGPoint(x: 2, y: 0))
                    path.addLine(to: CGPoint(x: 2, y: 4))
                    path.move(to: CGPoint(x: 7, y: 0))
                    path.addLine(to: CGPoint(x: 7, y: 3))
                }
                keyContext.stroke(key, with: .color(color.opacity(min(1, insertion * 2))), style: stroke)
            }
        }
    }
}

private struct WalletView: View {
    @Environment(\.scenePhase) private var scenePhase
    @Environment(\.colorScheme) private var colorScheme
    @StateObject private var wallet = WalletModel()
    @State private var tab = 0
    @AppStorage("network") private var savedNetwork = "regtest"
    @AppStorage("appearance") private var appearance = "System"
    @AppStorage("hideBalances") private var hide = false
    @State private var recipient = ""
    @State private var amount = ""
    @State private var funding: [String: Any]?
    @State private var invitation = ""
    @State private var reviewInvitation: Approval?
    @State private var review: Approval?
    @State private var password = ""
    @State private var showCreate = false
    @State private var showUnlock = false
    @State private var showNetworks = false
    @State private var showShortcuts = false
    @State private var showReceive = false
    @State private var showEntry = false
    @State private var restore = false
    @State private var restoreBytes: Data?
    @State private var export = false
    @State private var backup = BackupDocument()
    @State private var scan: ScanPurpose?

    private var accent: Color {
        financeColor(0x86C6FF, 0x154989)
    }

    private var canvas: Color { financeColor(0x0B1625, 0xEAF2FA) }
    private var surface: Color { financeColor(0x122339, 0xFBFDFF) }
    private var line: Color { financeColor(0x314964, 0xC7D9EB) }

    private func financeColor(_ dark: UInt32, _ light: UInt32) -> Color {
        let hex = colorScheme == .dark ? dark : light
        return Color(red: Double((hex >> 16) & 255) / 255, green: Double((hex >> 8) & 255) / 255,
                     blue: Double(hex & 255) / 255)
    }

    private func financeCard<Content: View>(stripe: Color, @ViewBuilder content: () -> Content) -> some View {
        VStack(alignment: .leading, spacing: 12, content: content)
            .padding(16)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(surface)
            .overlay { RoundedRectangle(cornerRadius: 11).strokeBorder(line) }
            .overlay(alignment: .leading) { Rectangle().fill(stripe).frame(width: 3) }
    }

    private func activityCard(_ row: [String: Any]) -> some View {
        let net = row["net"] as? String ?? ""
        let outgoing = net.hasPrefix("-")
        let reward = row["coinbase"] as? Bool == true
        let kind = reward ? "Mining reward" : outgoing ? "Sent" : "Received"
        let symbol = reward ? "cube" : outgoing ? "arrow.up.right" : "arrow.down.left"
        let ink = (outgoing ? WalletTone.error : .good).color(colorScheme)
        let status = reward ? WalletTone.warning.color(colorScheme) : ink
        let txid = row["txid"] as? String ?? ""
        let count = row["confirmations"] as? Int ?? 0
        return financeCard(stripe: status) {
            Label(kind, systemImage: symbol).font(.headline).foregroundStyle(status)
            Text(hide ? "••••••" : units(net)).font(.title2.weight(.semibold)).monospacedDigit()
                .foregroundStyle(ink).lineLimit(1).minimumScaleFactor(0.55)
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 8) {
                    if let height = row["height"] as? Int { Text("Block #\(height)") }
                    Text(count == 1 ? "1 confirmation" : "\(count) confirmations")
                }
                VStack(alignment: .leading, spacing: 4) {
                    if let height = row["height"] as? Int { Text("Block #\(height)") }
                    Text(count == 1 ? "1 confirmation" : "\(count) confirmations")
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

    private func fundingCard(_ result: [String: Any]) -> some View {
        let limit = result["singlePayment"] as? String
        let tone = (limit == nil ? WalletTone.error : .warning).color(colorScheme)
        return financeCard(stripe: tone) {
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
            Text("Your wallet").font(.title.weight(.semibold)).accessibilityAddTraits(.isHeader)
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
                    Text("Spendable balance").font(.subheadline.weight(.semibold)).foregroundStyle(portfolioMuted)
                    Spacer()
                    Button { hide.toggle() } label: {
                        Image(systemName: hide ? "eye.slash" : "eye")
                            .frame(width: 44, height: 44).foregroundStyle(portfolioMuted)
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(hide ? "Show balances" : "Hide balances")
                }
                Text(hide ? "••••••" : units(wallet.balance["spendable"]))
                    .font(.system(size: 40, weight: .semibold)).monospacedDigit()
                    .foregroundStyle(wallet.balance["spendable"] == nil || hide ? portfolioText : portfolioAmount)
                    .lineLimit(1).minimumScaleFactor(0.45)
                Text(wallet.endpoint.isEmpty ? "Pair a node to load your balance." : "Available across this wallet")
                    .font(.subheadline).foregroundStyle(portfolioMuted)
            }
        }
        .foregroundStyle(portfolioText)
        .padding(18)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(financeColor(0x103461, 0xE1F0FC))
        .overlay(alignment: .leading) { Rectangle().fill(financeColor(0x74C8FF, 0x1C65A7)).frame(width: 3) }
    }

    private var portfolioText: Color { financeColor(0xF4FAFF, 0x0C2942) }
    private var portfolioMuted: Color { financeColor(0xBFDDFC, 0x345D83) }
    private var portfolioAmount: Color { financeColor(0x9AF2D5, 0x126853) }

    private func action(_ title: String, primary: Bool = false, ink: Bool = false,
                        perform: @escaping () -> Void) -> some View {
        Button(action: perform) {
            Text(title)
                .font(.subheadline.weight(.semibold))
                .multilineTextAlignment(.center)
                .padding(.horizontal, 10).padding(.vertical, 7)
                .frame(minHeight: 44).frame(maxWidth: .infinity)
                .foregroundStyle(primary ? .white : ink ? portfolioText : accent)
                .background(primary ? financeColor(0x245BBB, 0x194AA7) : ink ? financeColor(0x224A73, 0xF3F8FF) : canvas, in: RoundedRectangle(cornerRadius: 7))
        }.buttonStyle(.plain)
    }

    private func openUnlock() {
        password = ""
        wallet.notice = nil
        showUnlock = true
    }

    var body: some View {
        VStack(spacing: 0) {
            accountHeader
            if let transition = wallet.transition {
                WalletLockFeedback(transition: transition, color: (transition.locked ? WalletTone.warning : .good).color(colorScheme),
                                   surface: surface, line: line) {
                    if wallet.transition == transition { wallet.transition = nil }
                }.id(transition.id).padding(.horizontal, 16).padding(.top, 8)
            }
            switch tab {
            case 1: sendScreen
            case 2: receiveScreen
            case 3: activityScreen
            case 4: settingsScreen
            default: overviewScreen
            }
            shortcutsFooter
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(canvas.ignoresSafeArea())
        .blur(radius: showUnlock ? 14 : 0)
        .accessibilityHidden(showUnlock)
        .disabled(wallet.busy || showUnlock)
        .tint(accent)
        .overlay(alignment: .center) { if wallet.busy { ProgressView().padding(14).background(surface, in: RoundedRectangle(cornerRadius: 11)).overlay { RoundedRectangle(cornerRadius: 11).strokeBorder(line) } } }
        .preferredColorScheme(appearance == "Dark" ? .dark : appearance == "Light" ? .light : nil)
        .task { await wallet.select(savedNetwork) }
        .task(id: tab) { if tab == 0 || tab == 3 { await wallet.refreshVisible(includeHistory: true) } }
        .task(id: scenePhase) {
            guard scenePhase == .active else { return }
            while !Task.isCancelled {
                if tab == 0 || tab == 3 { await wallet.refreshVisible(includeHistory: true) }
                try? await Task.sleep(for: .seconds(wallet.stale ? 12 : 4))
            }
        }
        .overlay(alignment: .bottom) {
            if let notice = wallet.notice {
                Text(notice.text).font(.footnote).padding(12)
                    .foregroundStyle(notice.tone.color(colorScheme))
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
            if showUnlock {
                ZStack {
                    canvas.opacity(0.92).ignoresSafeArea()
                    VStack(spacing: 15) {
                        Text("Unlock wallet").font(.title2.weight(.semibold))
                        Text(wallet.network.capitalized).foregroundStyle(.secondary)
                        WalletPasswordField(password: $password)
                        if let message = wallet.notice, !wallet.busy {
                            Text(message.text).font(.footnote)
                                .foregroundStyle(message.tone.color(colorScheme))
                        }
                        action(wallet.busy ? "Verifying…" : "Unlock wallet", primary: true) {
                            let secret = Data(password.utf8)
                            password = ""
                            Task {
                                await wallet.unlock(secret)
                                if !wallet.address.isEmpty { showUnlock = false }
                            }
                        }.disabled(wallet.busy || password.isEmpty)
                        action("Cancel") { password = ""; showUnlock = false }.disabled(wallet.busy)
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
        .sheet(item: $review, onDismiss: { password = "" }) { payment in
            NavigationStack {
                Form {
                    Text(payment.payload["network"] as? String ?? "").textCase(.uppercase)
                    Text(units(payment.payload["amount"])).font(.title2.bold())
                    Text("Fee \(units(payment.payload["fee"]))")
                    Text(payment.payload["address"] as? String ?? "").font(.footnote.monospaced())
                    WalletPasswordField(password: $password)
                    Button("Authorize and broadcast") {
                        let data = Data(password.utf8); password = ""; review = nil
                        Task {
                            if let result = await wallet.run("send", fields: ["approval": payment.payload["approval"] ?? ""], password: data) {
                                let prefix = result["uncertain"] as? Bool == true ? "Broadcast uncertain. Saved transaction" : "Broadcast transaction"
                                wallet.show("\(prefix) \(result["txid"] as? String ?? "")",
                                            tone: result["uncertain"] as? Bool == true ? .warning : .good)
                            }
                        }
                    }
                }.navigationTitle("Review transfer").toolbar {
                    ToolbarItem(placement: .cancellationAction) {
                        Button("Cancel") { password = ""; review = nil; Task { _ = await wallet.run("cancel") } }
                    }
                }
            }.interactiveDismissDisabled()
        }
        .sheet(isPresented: $showEntry) {
            NavigationStack {
                Form {
                    TextField("Cairn invitation", text: $invitation, axis: .vertical)
                        .lineLimit(3...8).textInputAutocapitalization(.never).autocorrectionDisabled()
                    Button("Review invitation") {
                        let text = invitation.trimmingCharacters(in: .whitespacesAndNewlines)
                        invitation = ""; showEntry = false
                        Task { await preview(text) }
                    }
                }.navigationTitle("Pair with a node").toolbar {
                    ToolbarItem(placement: .cancellationAction) { Button("Cancel") { invitation = ""; showEntry = false } }
                }
            }
        }
        .sheet(item: $reviewInvitation) { invite in
            NavigationStack {
                Form {
                    Text(invite.payload["address"] as? String ?? "").font(.headline)
                    Text(invite.payload["network"] as? String ?? "").textCase(.uppercase)
                    Text("Identity fingerprint").font(.caption)
                    Text(invite.payload["fingerprint"] as? String ?? "")
                        .font(.system(.footnote, design: .monospaced))
                        .textSelection(.enabled)
                    Text("Use an invitation from a node you trust.")
                    Button("Pair this phone") {
                        reviewInvitation = nil
                        Task {
                            if await wallet.run("pair", fields: ["invitation": invite.payload["invitation"] ?? ""]) != nil {
                                await wallet.refreshWallet()
                            }
                        }
                    }
                }.navigationTitle("Review invitation").toolbar {
                    ToolbarItem(placement: .cancellationAction) { Button("Cancel") { reviewInvitation = nil } }
                }
            }
        }
        .sheet(isPresented: $showReceive) {
            VStack(spacing: 18) {
                Text("Receiving address").font(.title2.bold())
                if let code = receiveQR(wallet.address) {
                    Image(uiImage: code).interpolation(.none).resizable().scaledToFit().frame(maxWidth: 320)
                        .accessibilityLabel("Receiving address QR code")
                }
                Text(wallet.address).font(.caption.monospaced()).textSelection(.enabled)
                Button("Done") { showReceive = false }
            }.padding()
        }
        .sheet(item: $scan) { purpose in
            NavigationStack {
                CameraScanner { decoded in
                    scan = nil
                    Task {
                        if purpose == .pairing { await preview(decoded) }
                        else if let value = await wallet.run("validate-address", fields: ["address": decoded]) {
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

    private var accountHeader: some View {
        VStack(spacing: 8) {
            HStack(spacing: 8) {
                Image("CairnMark").resizable().scaledToFit().frame(width: 49, height: 29)
                    .accessibilityHidden(true)
                Text("Cairn").font(.title2.weight(.semibold)).lineLimit(1).minimumScaleFactor(0.7)
                Spacer(minLength: 4)
                Button {
                    withAnimation(.easeInOut(duration: 0.16)) { showNetworks.toggle() }
                } label: {
                    Text(wallet.network.capitalized)
                        .font(.subheadline.weight(.semibold))
                        .padding(.horizontal, 9).frame(minHeight: 44)
                        .background(surface, in: RoundedRectangle(cornerRadius: 11)).overlay { RoundedRectangle(cornerRadius: 11).strokeBorder(line) }
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Network, \(wallet.network.capitalized)")
                Button {
                    appearance = colorScheme == .dark ? "Light" : "Dark"
                } label: {
                    Image(systemName: colorScheme == .dark ? "sun.max" : "moon.fill")
                        .frame(width: 44, height: 44).background(surface)
                        .overlay { RoundedRectangle(cornerRadius: 11).strokeBorder(line) }
                }
                .buttonStyle(.plain)
                .accessibilityLabel(colorScheme == .dark ? "Switch to light appearance" : "Switch to dark appearance")
            }
            if showNetworks {
                VStack(spacing: 0) {
                    ForEach(["regtest", "testnet", "mainnet"], id: \.self) { network in
                        Button {
                            showNetworks = false
                            if savedNetwork != network {
                                savedNetwork = network
                                recipient = ""; amount = ""; funding = nil
                                Task { await wallet.select(network) }
                            }
                        } label: {
                            HStack {
                                Text(network.capitalized)
                                Spacer()
                                if network == wallet.network { Image(systemName: "checkmark") }
                            }.padding(.horizontal, 10).frame(minHeight: 44).contentShape(Rectangle())
                        }.buttonStyle(.plain)
                        if network != "mainnet" { Divider() }
                    }
                }.overlay { RoundedRectangle(cornerRadius: 11).strokeBorder(line) }
            }
        }
        .frame(maxWidth: 728).padding(.horizontal, 16).padding(.vertical, 8)
        .frame(maxWidth: .infinity).background(surface)
        .overlay(alignment: .bottom) { Rectangle().fill(line).frame(height: 1) }
    }

    private var shortcutsFooter: some View {
        Button { showShortcuts = true } label: {
            Label("Shortcuts", systemImage: "square.grid.2x2")
                .font(.subheadline.weight(.semibold))
                .frame(maxWidth: .infinity, minHeight: 46)
                .background(surface)
                .overlay { RoundedRectangle(cornerRadius: 11).strokeBorder(line) }
        }
        .buttonStyle(.plain).foregroundStyle(accent)
        .confirmationDialog("Shortcuts", isPresented: $showShortcuts, titleVisibility: .visible) {
            Button("Wallet overview") { tab = 0 }
            Button("Send CRN") { tab = 1 }
            Button("Receive CRN") { tab = 2 }
            Button("Activity") { tab = 3 }
            Button("Wallet settings") { tab = 4 }
        }
        .frame(maxWidth: 728).padding(.horizontal, 16).padding(.vertical, 7)
        .frame(maxWidth: .infinity).background(surface)
        .overlay(alignment: .top) { Rectangle().fill(line).frame(height: 1) }
    }

    private var homeShortcuts: some View {
        LazyVGrid(columns: [GridItem(.flexible(), spacing: 8), GridItem(.flexible(), spacing: 8)], spacing: 8) {
            shortcut("Send CRN", systemImage: "arrow.up.right", destination: 1, featured: true)
            shortcut("Receive CRN", systemImage: "arrow.down.left", destination: 2)
            shortcut("Activity", systemImage: "list.bullet", destination: 3)
            shortcut("Wallet settings", systemImage: "slider.horizontal.3", destination: 4)
        }
    }

    private func shortcut(_ title: String, systemImage: String, destination: Int, featured: Bool = false) -> some View {
        let ink = featured ? financeColor(0xFFC494, 0x813D10) : accent
        let background = featured ? financeColor(0x3A2B27, 0xFFE9D8) : surface
        return Button { tab = destination } label: {
            VStack(spacing: 6) {
                Image(systemName: systemImage).font(.title3.weight(.semibold))
                    .frame(width: 43, height: 43)
                    .background(ink.opacity(0.13), in: Circle())
                Text(title).font(.subheadline.weight(.semibold)).lineLimit(1).minimumScaleFactor(0.65)
            }
            .padding(6).frame(maxWidth: .infinity, minHeight: 94)
            .foregroundStyle(ink)
            .background(background, in: RoundedRectangle(cornerRadius: 12))
            .overlay { RoundedRectangle(cornerRadius: 12).strokeBorder(line) }
        }
        .buttonStyle(.plain)
        .accessibilityLabel(title)
    }

    private func screen<Content: View>(_ title: String?, @ViewBuilder content: () -> Content) -> some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 12) {
                if let title { Text(title).font(.largeTitle.weight(.semibold)).accessibilityAddTraits(.isHeader) }
                content()
            }.frame(maxWidth: 728).padding(16).frame(maxWidth: .infinity)
        }.frame(maxHeight: .infinity)
    }

    private func accessCard(_ context: String) -> some View {
        financeCard(stripe: WalletTone.warning.color(colorScheme)) {
            Text(wallet.hasWallet ? "Wallet locked" : "Wallet setup").font(.headline)
            Text(wallet.hasWallet ? context : "Create or restore a wallet to get started.").foregroundStyle(.secondary)
            action(wallet.hasWallet ? "Unlock wallet" : "Go to Overview", primary: true) {
                if wallet.hasWallet { openUnlock() } else { tab = 0 }
            }
        }
    }

    private var overviewScreen: some View {
        screen(nil) {
            portfolio
            homeShortcuts
            if !wallet.address.isEmpty {
                financeCard(stripe: accent) {
                    Text("Funds breakdown").font(.headline)
                    fundsRow("Confirmed", "confirmed")
                    fundsRow("Unconfirmed", "unconfirmed")
                    fundsRow("Awaiting maturity", "immature")
                    fundsRow("Reserved", "reserved")
                }

            }
            financeCard(stripe: (wallet.stale || wallet.endpoint.isEmpty ? WalletTone.warning : .good).color(colorScheme)) {
                Text("Node connection").font(.headline)
                Text(wallet.stale ? "Node unavailable. Showing the last update." : wallet.endpoint.isEmpty ? "No node paired" : wallet.endpoint)
                if let cachedAt = wallet.cachedAt { Text("Cached balance · \(cachedAt.formatted(date: .abbreviated, time: .shortened))").font(.footnote) }
                    .foregroundStyle(.secondary)
                if wallet.endpoint.isEmpty {
                    action("Pair with a node") { tab = 4 }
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
            } else {
                financeCard(stripe: accent) {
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
                    action("Review transfer", primary: true) { prepareTransfer() }
                }
                if let funding { fundingCard(funding) }
            }
        }
        .onChange(of: recipient) { _, _ in funding = nil }
        .onChange(of: amount) { _, _ in funding = nil }
        .scrollDismissesKeyboard(.interactively)
    }

    private func prepareTransfer() {
        funding = nil
        Task {
            if let result = await wallet.run("prepare", fields: [
                "address": recipient.trimmingCharacters(in: .whitespacesAndNewlines),
                "amount": amount.trimmingCharacters(in: .whitespacesAndNewlines)
            ]) {
                if let issue = result["funding"] as? [String: Any] { funding = issue }
                else if result["approval"] is String { password = ""; review = Approval(payload: result) }
            }
        }
    }

    private var receiveScreen: some View {
        screen("Receive CRN") {
            if wallet.address.isEmpty {
                accessCard("Unlock your wallet to get your receiving address.")
            } else {
                financeCard(stripe: accent) {
                    Text("Receiving address").font(.headline)
                    Text(wallet.address).font(.footnote.monospaced()).textSelection(.enabled)
                    action("Show receiving QR", primary: true) { showReceive = true }
                    action("Copy address") {
                        UIPasteboard.general.string = wallet.address
                        wallet.show("Address copied.", tone: .good)
                    }
                }
            }
        }
    }

    private var activityScreen: some View {
        screen("Activity") {
            if wallet.address.isEmpty {
                accessCard("Unlock your wallet to view transactions.")
            } else {
                financeCard(stripe: accent) {
                    Text("Confirmed transactions").font(.headline)
                    if wallet.stale {
                        Text("Node unavailable. Showing the last update.").foregroundStyle(WalletTone.warning.color(colorScheme))
                    }
                    action("Refresh history") { Task { await wallet.refreshHistory() } }
                }
                let entries = wallet.history["entries"] as? [[String: Any]] ?? []
                if entries.isEmpty {
                    financeCard(stripe: line) {
                        Text(wallet.endpoint.isEmpty ? "Pair a node to load activity." : "No confirmed activity to display.")
                            .foregroundStyle(.secondary)
                    }
                }
                LazyVGrid(columns: [GridItem(.adaptive(minimum: 248), spacing: 12)], spacing: 12) {
                    ForEach(entries, id: \.selfHash) { row in activityCard(row) }
                }
                if wallet.history["cursor"] is String {
                    action("Older activity") { Task { await wallet.refreshHistory(older: true) } }
                }
            }
        }
    }

    private var settingsScreen: some View {
        screen("Settings") {
            financeCard(stripe: accent) {
                Text("Node connection").font(.headline)
                networkPicker
                Text(wallet.endpoint.isEmpty ? "No node paired" : wallet.endpoint)
                    .foregroundStyle((wallet.endpoint.isEmpty ? WalletTone.warning : .good).color(colorScheme))
                action("Scan desktop QR", primary: true) { scan = .pairing }
                action("Enter invitation") { invitation = ""; showEntry = true }
                if !wallet.endpoint.isEmpty {
                    action("Disconnect this phone") {
                        Task { if await wallet.run("disconnect") != nil { await wallet.refreshWallet() } }
                    }
                }
            }
            financeCard(stripe: accent) {
                Text("Wallet security").font(.headline)
                if wallet.address.isEmpty {
                    if wallet.hasWallet { action("Unlock wallet", primary: true) { openUnlock() } }
                    else { action("Create or restore wallet") { tab = 0 } }
                } else {
                    action("Lock wallet") {
                        recipient = ""; amount = ""; funding = nil
                        Task { await wallet.lock() }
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
            financeCard(stripe: accent) {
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

    private func preview(_ encoded: String) async {
        if var info = await wallet.run("inspect-invitation", fields: ["invitation": encoded]) {
            info["invitation"] = encoded
            reviewInvitation = Approval(payload: info)
        }
    }

    private func receiveQR(_ address: String) -> UIImage? {
        let filter = CIFilter.qrCodeGenerator()
        filter.message = Data(address.utf8)
        guard let output = filter.outputImage?.transformed(by: CGAffineTransform(scaleX: 8, y: 8)) else { return nil }
        let margin = output.extent.insetBy(dx: -32, dy: -32)
        guard let pixels = CIContext().createCGImage(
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
