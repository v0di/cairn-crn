import AVFoundation
import BackgroundTasks
import UserNotifications
import CoreImage.CIFilterBuiltins
import SwiftUI
import UniformTypeIdentifiers

private enum WorkspaceError: LocalizedError {
    case code(String)
    var errorDescription: String? {
        guard case let .code(key) = self else { return nil }
        switch key {
        case "wallet-authentication-failed": return "That password did not unlock this wallet."
        case "password-length-12-to-1024": return "Use a password between 12 and 1,024 bytes."
        case "wallet-saved-registration-failed": return "The encrypted wallet was saved. Reopen Wallets to find it before trying again."
        case "wallet-format-network-kdf", "phone-network", "address-network", "node-network":
            return "Select the network that matches the wallet, node, or address."
        case "wallet-file-missing": return "The selected wallet file could not be found."
        case "wallet-size", "wallet-backup-format": return "Choose an encrypted Cairn wallet backup."
        case "phone-connect": return "Could not reach the node. Check its endpoint and retry."
        case "phone-identity": return "Node identity could not be verified. Check the address or the operator’s fingerprint."
        case "node-trust-confirmation": return "Review the node identity before connecting."
        case "node-trust-review-expired": return "The identity review expired or connection details changed."
        case "connection-network", "connection-genesis": return "This address belongs to a different Cairn network."
        case "connection-server-pin": return "The node key changed. Cairn kept the saved identity."
        case "connection-service-unavailable": return "The node does not offer wallet sync."
        case "connection-address-version": return "This node needs an update for address-only connections."
        case "node-trust-selection": return "The saved node changed. Review its connection details again."
        case "connection-code-type", "connection-code-format", "connection-code-size", "connection-code-details":
            return "This QR is not a supported Cairn node connection code."
        case "phone-fingerprint", "node-fingerprint": return "Enter the 128-character node identity fingerprint from the operator."
        case "connection-identity-locked": return "Create or unlock your connection identity first."
        case "phone-protocol": return "This address does not serve the current Cairn wallet protocol."
        case "name-length-or-character": return "Enter a name from 1 to 48 characters."
        case "payment-review-expired", "payment-review-changed": return "Review the payment again before authorizing."
        case "fee-rate-format", "fee-rate-range": return "Enter 0.00000001 to 1 CRN per kB with up to eight decimal places."
        case "fee-rate-below-policy": return "This fee is below the connected node’s relay minimum."
        case "payment-limit": return "This wallet has 128 unresolved payments. Check Activity before sending again."
        case "payment-recipients": return "Use a distinct address and fixed positive amount for each recipient."
        case "payment-in-progress": return "Another payment is being processed. Try again shortly."
        case "payment-storage": return "The saved payments could not be checked. Review the wallet storage."
        case "workspace-unavailable": return "The wallet workspace could not be opened."
        default: return "Cairn could not finish the operation. Check the wallet, network, and node settings."
        }
    }
}

private actor WalletAccess {
    let root: URL
    let network: String
    var handle: Int64 = 0

    init(root: URL, network: String) {
        self.root = root
        self.network = network
    }

    deinit {
        if handle != 0 { cairn_mobile_close(handle) }
    }

    func request(_ payload: Data, secret: Data) throws -> Data {
        var scratch = secret
        defer { scratch.resetBytes(in: 0..<scratch.count) }
        if handle == 0 {
            let filename = Data(root.path.utf8)
            let context = Data(network.utf8)
            handle = filename.withUnsafeBytes { path in
                context.withUnsafeBytes { net in
                    cairn_mobile_open(path.bindMemory(to: UInt8.self).baseAddress, filename.count,
                                      net.bindMemory(to: UInt8.self).baseAddress, context.count)
                }
            }
            if handle == 0 { throw WorkspaceError.code("workspace-unavailable") }
        }
        let output = payload.withUnsafeBytes { bytes in
            scratch.withUnsafeBytes { secret in
                cairn_mobile_request(handle, bytes.bindMemory(to: UInt8.self).baseAddress, payload.count,
                                     secret.bindMemory(to: UInt8.self).baseAddress, scratch.count)
            }
        }
        guard let output else { throw WorkspaceError.code("workspace-response") }
        defer { cairn_mobile_free(output) }
        return Data(String(cString: output).utf8)
    }
}

private enum MobileSync {
    static let identifier = (Bundle.main.bundleIdentifier ?? "org.cairn.wallet") + ".wallet-sync"
    static let backgroundKey = "background-sync"
    static let alertsKey = "transaction-notifications"
    static var enabled: Bool { UserDefaults.standard.object(forKey: backgroundKey) as? Bool ?? true }
    static var alerts: Bool { UserDefaults.standard.bool(forKey: alertsKey) }

    static func schedule() {
        let scheduler = BGTaskScheduler.shared
        scheduler.cancel(taskRequestWithIdentifier: identifier)
        guard enabled else { return }
        let request = BGAppRefreshTaskRequest(identifier: identifier)
        request.earliestBeginDate = Date(timeIntervalSinceNow: 15 * 60)
        do { try scheduler.submit(request) }
        catch { /* iOS can disable background refresh. Foreground refresh remains available. */ }
    }

    static func notify() async {
        guard alerts, !Task.isCancelled else { return }
        let content = UNMutableNotificationContent()
        content.title = "Cairn Wallet"
        content.body = "A wallet transaction was confirmed. Open Cairn to view activity."
        let request = UNNotificationRequest(identifier: identifier, content: content, trigger: nil)
        try? await UNUserNotificationCenter.current().add(request)
    }
}

private struct VaultChange: Identifiable {
    let id = UUID()
    let opening: Bool
}

@MainActor
private final class WalletWorkspace: ObservableObject {
    @Published private(set) var wallet = [String: Any]()
    @Published var node = [String: Any]()
    @Published var snapshot = [String: Any]()
    @Published var history = [String: Any]()
    @Published var current: Date?
    @Published var catchingUp = false
    @Published var error = ""
    @Published var loading = false
    @Published var ready = false
    @Published var motion: VaultChange?
    let networks = ["regtest", "testnet", "mainnet"]

    private var deferred: [String: Any]?
    private var access: WalletAccess?
    private var revision = 0
    private var refreshing = false

    var name: String { wallet["name"] as? String ?? "Choose wallet" }
    var address: String { wallet["address"] as? String ?? "" }
    var endpoint: String? { wallet["endpoint"] as? String }
    var opened: Bool { wallet["locked"] as? Bool == false && motion == nil && !address.isEmpty }
    var exists: Bool { wallet["hasWallet"] as? Bool == true }
    var syncAllWallets: Bool { wallet["syncAllWallets"] as? Bool ?? true }
    var wallets: [[String: Any]] { wallet["wallets"] as? [[String: Any]] ?? [] }
    var nodes: [[String: Any]] { wallet["nodes"] as? [[String: Any]] ?? [] }
    var liveWallet: Bool {
        let mode = wallet["mode"] as? String ?? node["mode"] as? String ?? ""
        return mode == "public" || mode == "trusted"
    }

    func select(network: String) async {
        guard networks.contains(network), !loading else { return }
        if ready, access?.network == network { return }
        revision &+= 1
        deferred = nil; motion = nil; access = nil; wallet = [:]; node = [:]; ready = false
        clearPrivate()
        do {
            let base = try FileManager.default.url(for: .applicationSupportDirectory, in: .userDomainMask,
                                                  appropriateFor: nil, create: true)
            var root = base.appendingPathComponent("CairnRust", isDirectory: true)
            try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true,
                attributes: [.protectionKey: FileProtectionType.completeUntilFirstUserAuthentication])
            var flags = URLResourceValues()
            flags.isExcludedFromBackup = true
            try root.setResourceValues(flags)
            access = WalletAccess(root: root, network: network)
            if let loaded = await call("workspace") { adopt(loaded) }
        } catch { self.error = "Cairn could not open its private wallet directory." }
    }

    func adopt(_ profile: [String: Any]) {
        revision &+= 1
        wallet = profile
        ready = true
        deferred = nil
        motion = nil
        clearPrivate()
        if let cached = wallet.removeValue(forKey: "cachedView") as? [String: Any], opened {
            snapshot = cached
            if let seconds = cached["cachedAt"] as? TimeInterval {
                current = Date(timeIntervalSince1970: seconds)
            }
        }
    }

    func clearPrivate() {
        snapshot = [:]; history = [:]; current = nil; catchingUp = false
    }

    private func send(_ access: WalletAccess, op: String, fields: [String: Any], secret: Data) async throws -> [String: Any] {
        var request = fields
        request["op"] = op
        let encoded = try JSONSerialization.data(withJSONObject: request)
        let bytes = try await access.request(encoded, secret: secret)
        guard let response = try JSONSerialization.jsonObject(with: bytes) as? [String: Any] else {
            throw WorkspaceError.code("workspace-response")
        }
        if let issue = response["error"] as? String { throw WorkspaceError.code(issue) }
        guard let result = response["result"] as? [String: Any] else { throw WorkspaceError.code("workspace-response") }
        return result
    }

    func call(_ op: String, fields: [String: Any] = [:], password: Data = Data()) async -> [String: Any]? {
        guard !loading, let access else { return nil }
        let stamp = revision
        loading = true
        error = ""
        defer { if stamp == revision { loading = false } }
        do {
            let response = try await send(access, op: op, fields: fields, secret: password)
            return revision == stamp ? response : nil
        } catch {
            if revision == stamp { self.error = error.localizedDescription }
            return nil
        }
    }

    func changeRecipient(_ operation: String, address: String, name: String) async {
        if let result = await call(operation, fields: ["address": address, "name": name]) {
            wallet["recipients"] = result["recipients"]
        }
    }

    func setSyncAllWallets(_ enabled: Bool) async {
        if let result = await call("set-sync-all-wallets", fields: ["enabled": enabled]) {
            wallet["syncAllWallets"] = result["syncAllWallets"]
        }
    }

    func previewFees(address: String, amount: String, rate: String, additional: [[String:String]]) async -> [String: Any]? {
        guard opened, !loading, endpoint != nil, let access else { return nil }
        let stamp = revision
        let result = try? await send(access, op: "fee-preview", fields: ["address": address, "amount": amount, "feeRateCrn": rate, "additional": additional.isEmpty ? NSNull() as Any : additional], secret: Data())
        guard revision == stamp, !Task.isCancelled else { return nil }
        return result?["options"] as? [String: Any]
    }

    func snapshotNow(follow: Bool = false) async {
        let showPrivate = opened
        guard showPrivate || (liveWallet && (exists || (syncAllWallets && !wallets.isEmpty))),
              !loading, !refreshing, endpoint != nil, let access else { return }
        let stamp = revision
        refreshing = true
        defer { refreshing = false }
        do {
            var fields: [String: Any] = ["wallet": true, "follow": follow, "lockedScan": !showPrivate,
                                         "notify": MobileSync.alerts]
            if showPrivate, let known = snapshot["revision"] as? String { fields["known"] = known }
            let response = try await send(access, op: "refresh", fields: fields, secret: Data())
            guard revision == stamp, !Task.isCancelled else { return }
            if response["transactionNotice"] as? Bool == true { await MobileSync.notify() }
            guard revision == stamp, !Task.isCancelled else { return }
            guard let status = response["node"] as? [String: Any] else { return }
            node = status
            catchingUp = response["catchingUp"] as? Bool == true
            guard showPrivate, opened else { return }
            if response["syncing"] as? Bool == true {
                snapshot["revision"] = nil
            }
            if response["unchanged"] as? Bool == true { current = .now; return }
            guard var next = response["view"] as? [String: Any] else { return }
            next["revision"] = response["revision"]
            snapshot = next
            if let nextHistory = next["history"] as? [String: Any] {
                let latest = nextHistory["entries"] as? [[String: Any]] ?? []
                let older = history["entries"] as? [[String: Any]] ?? []
                if (nextHistory["tip"] as? String) == (history["tip"] as? String),
                   older.filter({ ($0["confirmations"] as? Int ?? 0) > 0 }).count >
                   latest.filter({ ($0["confirmations"] as? Int ?? 0) > 0 }).count {
                    history["entries"] = latest.filter { ($0["confirmations"] as? Int ?? 0) == 0 }
                        + older.filter { ($0["confirmations"] as? Int ?? 0) > 0 }
                } else {
                    history = nextHistory
                }
            }
            current = .now
        } catch {
            if revision == stamp && !Task.isCancelled { node["state"] = "disconnected" }
        }
    }

    func backgroundSync(network: String) async {
        guard MobileSync.enabled, !Task.isCancelled else { return }
        if !ready { await select(network: network) }
        guard let access, access.network == network, liveWallet, !opened, !loading, !refreshing else { return }
        let stamp = revision
        let deadline = ContinuousClock.now + .seconds(20)
        for _ in 0..<8 {
            guard !Task.isCancelled, MobileSync.enabled, revision == stamp,
                  ContinuousClock.now < deadline else { return }
            let result = try? await send(access, op: "background-sync",
                fields: ["notify": MobileSync.alerts], secret: Data())
            guard !Task.isCancelled, revision == stamp else { return }
            if result?["transactionNotice"] as? Bool == true { await MobileSync.notify() }
            if result?["more"] as? Bool != true { return }
        }
    }

    func paymentStatus(_ id: String) async -> [String: Any]? {
        guard opened, !loading, !refreshing, let access else { return nil }
        let stamp = revision
        refreshing = true
        defer { refreshing = false }
        let response = try? await send(access, op: "payment-status", fields: ["txid": id], secret: Data())
        guard revision == stamp, opened, !Task.isCancelled else { return nil }
        return response
    }

    func unlock(_ password: Data, reduced: Bool) async {
        guard let verified = await call("unlock", password: password) else { return }
        if reduced {
            adopt(verified)
            await snapshotNow()
        } else {
            deferred = verified
            motion = VaultChange(opening: true)
        }
    }

    func lock(animated: Bool) {
        let wasOpen = opened || deferred != nil
        revision &+= 1
        loading = false
        deferred = nil
        wallet["address"] = nil
        wallet["recipients"] = nil
        wallet["locked"] = true
        clearPrivate()
        motion = (wasOpen && animated) ? VaultChange(opening: false) : nil
        if let access {
            Task { _ = try? await send(access, op: "lock", fields: [:], secret: Data()) }
        }
    }

    func finish(_ change: VaultChange) {
        guard motion?.id == change.id else { return }
        motion = nil
        if change.opening, let verified = deferred {
            adopt(verified)
            Task { await snapshotNow() }
        }
    }
}

private struct DeskColors {
    let dark: Bool
    func color(_ light: UInt32, _ night: UInt32) -> Color {
        let value = dark ? night : light
        return Color(red: Double((value >> 16) & 255) / 255,
                     green: Double((value >> 8) & 255) / 255,
                     blue: Double(value & 255) / 255)
    }
    var paper: Color { color(0xF2EFE8, 0x141917) }
    var raised: Color { color(0xFFFDFA, 0x202823) }
    var inset: Color { color(0xF3F4ED, 0x19211D) }
    var line: Color { color(0xD2D8CD, 0x3B4941) }
    var text: Color { color(0x232C27, 0xF1F5EE) }
    var quiet: Color { color(0x4F5E55, 0xB4C2B7) }
    var accent: Color { color(0x175849, 0x9BD8BF) }
    var primaryText: Color { color(0xFFFFFF, 0x092D22) }
    var selected: Color { color(0xE5EFE5, 0x294337) }
    var warning: Color { color(0x765011, 0xF4CB86) }
    var problem: Color { color(0x9C342E, 0xFFADAC) }
    var vault: Color { color(0xE2EDE4, 0x23372E) }
    var brass: Color { color(0x8D5928, 0xFFDCAA) }
}

private struct WorkspaceMark: View {
    let colors: DeskColors
    var body: some View {
        ZStack {
            RoundedRectangle(cornerRadius: 7).fill(colors.accent)
            Path { path in
                path.move(to: CGPoint(x: 23, y: 8))
                path.addLines([CGPoint(x: 13, y: 8), CGPoint(x: 8, y: 13),
                               CGPoint(x: 8, y: 19), CGPoint(x: 13, y: 24), CGPoint(x: 23, y: 24)])
                path.move(to: CGPoint(x: 16, y: 16)); path.addLine(to: CGPoint(x: 23, y: 16))
            }.stroke(colors.primaryText, style: StrokeStyle(lineWidth: 2.2, lineCap: .round))
        }.frame(width: 32, height: 32).accessibilityHidden(true)
    }
}

private struct WorkspaceVault: View, Animatable {
    var phase: Double
    let opening: Bool
    let colors: DeskColors
    var animatableData: Double {
        get { phase }
        set { phase = newValue }
    }

    var body: some View {
        Canvas { original, size in
            let scale = min(size.width / 236, size.height / 132)
            var pen = original
            pen.translateBy(x: (size.width - 236 * scale) / 2, y: (size.height - 132 * scale) / 2)
            pen.scaleBy(x: scale, y: scale)
            pen.fill(Path(roundedRect: CGRect(x: 0, y: 0, width: 236, height: 132), cornerRadius: 15), with: .color(colors.vault))
            func ease(_ value: Double) -> Double {
                let x = max(0, min(1, value))
                return x * x * (3 - 2 * x)
            }
            let raised = opening ? ease((phase - 0.63) / 0.34) : 1 - ease(phase / 0.42)
            var hinge = pen
            hinge.translateBy(x: 128, y: 69)
            hinge.rotate(by: .degrees(raised * 16))
            hinge.translateBy(x: -128, y: -69)
            let shackle = Path { path in
                path.move(to: CGPoint(x: 128, y: 70)); path.addLine(to: CGPoint(x: 128, y: 48))
                path.addCurve(to: CGPoint(x: 76, y: 48), control1: CGPoint(x: 128, y: 14), control2: CGPoint(x: 76, y: 14))
                path.addLine(to: CGPoint(x: 76, y: 67))
            }
            hinge.stroke(shackle, with: .color(colors.accent), style: StrokeStyle(lineWidth: 8, lineCap: .round))
            pen.fill(Path(roundedRect: CGRect(x: 60, y: 64, width: 84, height: 47), cornerRadius: 9), with: .color(colors.accent))
            pen.fill(Path(ellipseIn: CGRect(x: 97, y: 79, width: 10, height: 10)), with: .color(colors.primaryText))
            pen.fill(Path(roundedRect: CGRect(x: 100, y: 84, width: 4, height: 12), cornerRadius: 2), with: .color(colors.primaryText))
            let insertion = opening ? ease((phase - 0.04) / 0.37) : 1 - ease((phase - 0.64) / 0.35)
            if insertion > 0 && phase < 0.995 {
                var key = pen
                let turn = ease((phase - 0.42) / 0.27)
                key.translateBy(x: 154 - 52 * insertion, y: 85)
                key.rotate(by: .degrees(-32 * (opening ? turn : 1 - turn)))
                let teeth = Path { path in
                    path.move(to: .zero); path.addLine(to: CGPoint(x: 35, y: 0))
                    path.move(to: CGPoint(x: 5, y: 0)); path.addLine(to: CGPoint(x: 5, y: 7))
                    path.move(to: CGPoint(x: 16, y: 0)); path.addLine(to: CGPoint(x: 16, y: 5))
                    path.addEllipse(in: CGRect(x: 35, y: -11, width: 22, height: 22))
                }
                key.stroke(teeth, with: .color(colors.brass), style: StrokeStyle(lineWidth: 5, lineCap: .round))
            }
        }.frame(maxWidth: 236).frame(height: 132).accessibilityHidden(true)
    }
}

private struct CredentialField: View {
    @Binding var password: String
    let colors: DeskColors
    let submit: () -> Void
    @State private var visible = false
    @FocusState private var focus: Bool

    var body: some View {
        HStack(spacing: 8) {
            Group {
                if visible { TextField("Wallet password", text: $password) }
                else { SecureField("Wallet password", text: $password) }
            }
            .focused($focus).submitLabel(.done).onSubmit(submit)
            .textInputAutocapitalization(.never).autocorrectionDisabled().privacySensitive()
            .padding(11).frame(minHeight: 48)
            .background(colors.inset, in: RoundedRectangle(cornerRadius: 8))
            .overlay { RoundedRectangle(cornerRadius: 8).strokeBorder(focus ? colors.accent : colors.line) }
            Button {
                visible.toggle()
                focus = true
            } label: {
                Image(systemName: visible ? "eye.slash" : "eye").frame(width: 48, height: 48)
            }.buttonStyle(.plain).accessibilityLabel(visible ? "Hide password" : "Show password")
        }
    }
}

private struct Backup: FileDocument {
    static var readableContentTypes: [UTType] { [.data] }
    var data: Data
    init(_ data: Data = Data()) { self.data = data }
    init(configuration: ReadConfiguration) throws {
        guard let payload = configuration.file.regularFileContents, payload.count <= 4096 else {
            throw WorkspaceError.code("wallet-size")
        }
        data = payload
    }
    func fileWrapper(configuration: WriteConfiguration) throws -> FileWrapper { FileWrapper(regularFileWithContents: data) }
}

private enum Destination: String, Hashable {
    case home = "Home", activity = "Activity", wallets = "Wallets", settings = "Settings"
    case network = "Network", send = "Send CRN", receive = "Receive CRN", scan = "Scan QR code"
    case create = "Create wallet", restore = "Restore wallet", detail = "Transaction"

    var symbol: String {
        switch self {
        case .home: return "square.grid.2x2"
        case .activity: return "list.bullet.rectangle"
        case .wallets: return "wallet.bifold"
        case .settings: return "slider.horizontal.3"
        default: return "circle"
        }
    }
}

private enum ScannerMode: Equatable { case payment, node }
private enum Authorization: Identifiable {
    case backup, remove(String, String)
    var id: String {
        switch self { case .backup: return "backup"; case let .remove(id, _): return id }
    }
    var title: String {
        switch self { case .backup: return "Export encrypted backup"; case let .remove(_, name): return "Remove \(name)" }
    }
}

private struct WorkspaceScreen: View {
    @Environment(\.colorScheme) private var scheme
    @Environment(\.scenePhase) private var scenePhase
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @AppStorage("network") private var network = "regtest"
    @AppStorage("workspaceHidden") private var hidden = false
    @AppStorage("workspaceAppearance") private var appearance = "system"
    @ObservedObject var model: WalletWorkspace
    @AppStorage(MobileSync.backgroundKey) private var backgroundSync = true
    @AppStorage(MobileSync.alertsKey) private var transactionAlerts = false
    @State private var tab = Destination.home
    @State private var path: [Destination] = []
    @State private var walletPicker = false
    @State private var networkPicker = false
    @State private var entry = ""
    @State private var name = ""
    @State private var password = ""
    @State private var recipient = ""
    private struct RecipientDraft: Identifiable, Hashable {
        let id = UUID()
        var address = ""
        var amount = ""
        var fields: [String:String] {
            ["address": address.trimmingCharacters(in: .whitespacesAndNewlines),
             "amount": amount.trimmingCharacters(in: .whitespacesAndNewlines)]
        }
    }
    @State private var additional: [RecipientDraft] = []
    @State private var recipientName = ""
    @State private var editingRecipient = false
    @State private var sender: String?
    @State private var amount = ""
    @State private var feePriority = "standard"
    @State private var feeRate = ""
    @State private var feeOptions: [String: Any]?
    @State private var review: [String: Any]?
    @State private var outcome: [String: Any]?
    @State private var detail: [String: Any]?
    @State private var nodeAddress = ""
    @State private var connectionPassword = ""
    @State private var nodeFingerprint = ""
    @State private var scannedNodeNetwork = ""
    @State private var nodeTitle = ""
    @State private var nodeMode = "public"
    @State private var filter = "All"
    @State private var search = ""
    @State private var restoreFile = false
    @State private var restoreData: Data?
    @State private var exporting = false
    @State private var backup = Backup()
    @State private var authorization: Authorization?
    @State private var authorizeSecret = ""
    @State private var toast = ""
    @State private var toastIsError = false
    @State private var toastID = UUID()
    @State private var motionProgress = 1.0
    @State private var scannerMode: ScannerMode = .payment
    @State private var scannerAccess = false
    @State private var cameraError = false
    @State private var torch = false
    @State private var importImage = false

    private var colors: DeskColors { DeskColors(dark: scheme == .dark) }
    private var balance: [String: Any] { model.snapshot["balance"] as? [String: Any] ?? [:] }

    init(model: WalletWorkspace) {
        self.model = model
    }

    var body: some View {
        VStack(spacing: 0) {
            contextBar
            NavigationStack(path: $path) {
                display(tab)
                    .navigationBarTitleDisplayMode(.inline)
                    .navigationDestination(for: Destination.self) { screen in
                        display(screen).navigationTitle(screen.rawValue).navigationBarTitleDisplayMode(.inline)
                    }
            }
            bottomBar
        }
        .background(colors.paper.ignoresSafeArea())
        .foregroundStyle(colors.text)
        .tint(colors.accent)
        .privacySensitive()
        .task(id: scenePhase) {
            if scenePhase == .background {
                model.lock(animated: false); clearDraft(); tab = .home; path = []
                if model.liveWallet { MobileSync.schedule() }
            }
            if scenePhase == .active {
                await model.select(network: network)
                while !Task.isCancelled {
                    if model.liveWallet || path.isEmpty && (tab == .home || tab == .activity) {
                        await model.snapshotNow(follow: true)
                    }
                    if path.last == .send { await refreshPayment() }
                    let sync = model.node["walletSync"] as? [String: Any]
                    let synchronized = sync?["complete"] as? Bool == true && sync?["liveUpdates"] as? Bool == true
                    let delay = model.catchingUp ? 40 : (synchronized ? 300 : 5000)
                    try? await Task.sleep(for: .milliseconds(delay))
                }
            }
        }
        .task(id: model.motion?.id) {
            guard let change = model.motion else { motionProgress = 1; return }
            motionProgress = 0
            await Task.yield()
            withAnimation(.linear(duration: 0.76)) { motionProgress = 1 }
            try? await Task.sleep(for: .milliseconds(760))
            if !Task.isCancelled { model.finish(change) }
        }
        .sheet(isPresented: $walletPicker) { walletSheet }
        .sheet(isPresented: $networkPicker) { networkSheet }
        .sheet(item: $authorization, onDismiss: { authorizeSecret = "" }) { operation in
            authorizationSheet(operation)
        }
        .fileImporter(isPresented: $restoreFile, allowedContentTypes: [.data]) { result in
            do {
                let url = try result.get()
                let access = url.startAccessingSecurityScopedResource()
                defer { if access { url.stopAccessingSecurityScopedResource() } }
                let file = try FileHandle(forReadingFrom: url)
                defer { try? file.close() }
                guard let bytes = try file.read(upToCount: 4097), bytes.count <= 4096 else { throw WorkspaceError.code("wallet-size") }
                restoreData = bytes; name = ""; password = ""; path.append(.restore)
            } catch { model.error = "Choose an encrypted Cairn wallet backup under 4 KiB." }
        }
        .fileImporter(isPresented: $importImage, allowedContentTypes: [.image]) { result in
            do { scanned(try WorkspaceCamera.decodeImage(result.get())) }
            catch { model.error = "The image could not be read as a QR code." }
        }
        .fileExporter(isPresented: $exporting, document: backup, contentType: .data, defaultFilename: "cairn-backup.wallet") { result in
            if case .success = result { inform("Encrypted backup saved") }
            else { model.error = "The encrypted backup could not be written." }
            backup = Backup()
        }
        .onChange(of: model.error) { _, text in
            if !text.isEmpty { inform(text, error: true) }
        }
        .overlay(alignment: .bottom){
            if !toast.isEmpty {
                Text(toast).font(.footnote.weight(.semibold)).padding(10)
                    .foregroundStyle(toastIsError ? colors.problem : colors.text)
                    .background(colors.raised, in: RoundedRectangle(cornerRadius: 9))
                    .overlay { RoundedRectangle(cornerRadius: 9).strokeBorder(colors.line) }
                    .padding(.bottom, 68).allowsHitTesting(false).accessibilityAddTraits(.updatesFrequently)
            }
        }
        .overlay {
            if scenePhase != .active {
                colors.paper.ignoresSafeArea()
                    .overlay(WorkspaceMark(colors: colors))
                    .accessibilityHidden(true)
            }
        }
    }

    private var contextBar: some View {
        HStack(spacing: 10) {
            Button { walletPicker = true } label: {
                HStack(spacing: 8) {
                    WorkspaceMark(colors: colors)
                    VStack(alignment: .leading, spacing: 1) {
                        Text("CAIRN").font(.subheadline.bold())
                        Text(model.name).font(.caption).foregroundStyle(colors.quiet).lineLimit(1)
                    }
                }.frame(maxWidth: .infinity, minHeight: 48, alignment: .leading)
            }.buttonStyle(.plain).accessibilityLabel("Choose wallet")
            Button { networkPicker = true } label: {
                VStack(alignment: .trailing, spacing: 2) {
                    Text(network.capitalized).font(.footnote.weight(.semibold)).lineLimit(1)
                    if let status = walletSyncStatus {
                        Text(status).font(.caption).foregroundStyle(colors.quiet).lineLimit(1)
                    }
                }.padding(.horizontal, 8).frame(minHeight: 44)
                    .background(colors.selected, in: RoundedRectangle(cornerRadius: 8))
            }.buttonStyle(.plain).accessibilityLabel(
                [network.capitalized, walletSyncStatus].compactMap { $0 }.joined(separator: ", ")
            )
        }
        .padding(.horizontal, 16).padding(.vertical, 6).frame(maxWidth: 760)
        .frame(maxWidth: .infinity).background(colors.raised)
        .overlay(alignment: .bottom) { Rectangle().fill(colors.line).frame(height: 1) }
    }

    private var walletSyncStatus: String? {
        guard model.node["state"] as? String == "connected" else { return nil }
        let fallback = model.node["usingFallback"] as? Bool == true
        guard let sync = model.node["walletSync"] as? [String: Any],
              sync["complete"] as? Bool == false else { return fallback ? "Using backup node" : nil }
        switch sync["problem"] as? String {
        case "wallet-filter-quorum-unavailable": return "Waiting for nodes"
        case "wallet-node-behind": return "Node catching up"
        case "wallet-checkpoint-locked": return "Unlock to resume"
        case "wallet-history-pruned": return "Archival node needed"
        case .some: return "Scan paused"
        case nil: return "Wallet syncing"
        }
    }

    private var bottomBar: some View {
        HStack(spacing: 4) {
            ForEach([Destination.home,.activity,.wallets,.settings], id: \.self) { entry in
                Button {
                    tab = entry; path = []
                    if entry == .home || entry == .activity { Task { await model.snapshotNow() } }
                } label: {
                    VStack(spacing: 4) {
                        Image(systemName: entry.symbol).font(.system(size: 16, weight: .semibold))
                        Text(entry.rawValue).font(.caption.weight(.semibold)).lineLimit(1).minimumScaleFactor(0.65)
                    }.frame(maxWidth: .infinity, minHeight: 48)
                        .foregroundStyle(tab == entry ? colors.accent : colors.quiet)
                        .background(tab == entry ? colors.selected : colors.raised, in: RoundedRectangle(cornerRadius: 8))
                }.buttonStyle(.plain).accessibilityLabel(entry.rawValue)
                    .accessibilityAddTraits(tab == entry ? .isSelected : [])
            }
        }.padding(.horizontal, 12).padding(.vertical, 5)
            .frame(maxWidth: 760).frame(maxWidth: .infinity).background(colors.raised)
            .overlay(alignment: .top) { Rectangle().fill(colors.line).frame(height: 1) }
    }

    private func display(_ page: Destination) -> some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 12) {
                if !model.ready {
                    card("CAIRN") {
                        if model.error.isEmpty { ProgressView("Loading wallet workspace") }
                        else {
                            action("Retry", primary: true) { Task { await model.select(network: network) } }
                        }
                    }
                } else {
                    content(page)
                }
            }.padding(16).frame(maxWidth: 760, alignment: .leading)
                .frame(maxWidth: .infinity)
        }
        .scrollDismissesKeyboard(.interactively)
        .background(colors.paper)
    }

    @ViewBuilder private func content(_ page: Destination) -> some View {
        switch page {
        case .wallets: walletsPage
        case .settings: settingsPage
        case .network: networkPage
        case .create, .restore: setupPage(page == .restore)
        case .scan where scannerMode == .node: scanner
        default:
            if !model.exists { firstRun }
            else if !model.opened { locked }
            else {
                switch page {
                case .send: sendPage
                case .receive: receivePage
                case .scan: scanner
                case .detail: transaction
                case .activity: activity(recent: false)
                default: accountPage
                }
            }
        }
    }

    private func card<V: View>(_ title: String? = nil, @ViewBuilder body: () -> V) -> some View {
        VStack(alignment: .leading, spacing: 9) {
            if let title { Text(title).font(.headline).accessibilityAddTraits(.isHeader) }
            body()
        }.padding(16).frame(maxWidth: .infinity, alignment: .leading)
            .background(colors.raised, in: RoundedRectangle(cornerRadius: 12))
            .overlay { RoundedRectangle(cornerRadius: 12).strokeBorder(colors.line) }
    }

    private func action(_ title: String, primary: Bool = false, destructive: Bool = false,
                        perform: @escaping () -> Void) -> some View {
        Button(action: perform) {
            Text(title).font(.subheadline.weight(.semibold)).multilineTextAlignment(.center)
                .padding(.horizontal, 9).padding(.vertical, 6)
                .frame(maxWidth: .infinity, minHeight: 46)
                .foregroundStyle(primary ? colors.primaryText : destructive ? colors.problem : colors.accent)
                .background(primary ? colors.accent : colors.raised, in: RoundedRectangle(cornerRadius: 9))
                .overlay { RoundedRectangle(cornerRadius: 9).strokeBorder(primary ? Color.clear : colors.line) }
        }.buttonStyle(.plain).disabled(model.loading)
    }

    private func field(_ title: String, text: Binding<String>, decimal: Bool = false) -> some View {
        VStack(alignment: .leading, spacing: 5) {
            Text(title).font(.subheadline.weight(.semibold))
            TextField(title, text: text).labelsHidden()
                .keyboardType(decimal ? .decimalPad : .default)
                .textInputAutocapitalization(.never).autocorrectionDisabled()
                .padding(10).frame(minHeight: 46)
                .background(colors.inset, in: RoundedRectangle(cornerRadius: 8))
                .overlay { RoundedRectangle(cornerRadius: 8).strokeBorder(colors.line) }
        }
    }

    private var firstRun: some View {
        card("Set up your wallet") {
            Text(network.capitalized).font(.subheadline).foregroundStyle(colors.quiet)
            action("Create wallet", primary: true) { name = ""; password = ""; path.append(.create) }
            Text("Create an encrypted wallet on this device.").font(.footnote).foregroundStyle(colors.quiet)
            action("Restore wallet") { restoreFile = true }
            Text("Import an encrypted Cairn wallet backup.").font(.footnote).foregroundStyle(colors.quiet)
            action("Node setup", perform: openNetwork)
        }
    }

    private func setupPage(_ restore: Bool) -> some View {
        card {
            Text(network.capitalized).font(.subheadline).foregroundStyle(colors.quiet)
            field("Wallet name", text: $name)
            CredentialField(password: $password, colors: colors) { finishSetup(restore) }
            Text(restore ? "Use the password for the original encrypted wallet." : "Use a password between 12 and 1,024 bytes.")
                .font(.footnote).foregroundStyle(colors.quiet)
            action(restore ? "Verify backup" : "Create encrypted wallet", primary: true) { finishSetup(restore) }
            if model.loading { ProgressView(restore ? "Verifying backup" : "Creating wallet") }
        }
    }

    private func finishSetup(_ restore: Bool) {
        guard !password.isEmpty, !name.trimmingCharacters(in: .whitespaces).isEmpty else { return }
        let secret = takePassword()
        let title = name
        let data = restoreData
        Task {
            var details: [String: Any] = ["name":title]
            if restore {
                guard let data else { return }
                details["envelope"] = data.base64EncodedString()
            }
            if let created = await model.call(restore ? "restore-wallet" : "create-wallet", fields: details, password: secret) {
                restoreData = nil
                model.adopt(created); tab = .home; path = []
                inform(restore ? "Wallet restored" : "Wallet created")
            }
        }
    }

    private var locked: some View {
        card(model.motion?.opening == true ? "Wallet unlocked" : "Wallet locked") {
            WorkspaceVault(phase: model.motion == nil ? 1 : motionProgress, opening: model.motion?.opening == true, colors: colors)
                .frame(maxWidth: .infinity)
            Text(model.name + " · " + network.capitalized).font(.subheadline).foregroundStyle(colors.quiet)
            if model.wallets.count > 1 { action("Switch wallet") { walletPicker = true } }
            if model.loading || model.motion != nil {
                ProgressView(model.loading ? "Verifying credentials" : "Opening your wallet")
            } else {
                CredentialField(password: $password, colors: colors, submit: unlock)
                action("Unlock", primary: true, perform: unlock)
            }
        }
    }

    private func unlock() {
        guard !password.isEmpty else { return }
        let secret = takePassword()
        Task { await model.unlock(secret, reduced: reduceMotion) }
    }

    private var accountPage: some View {
        VStack(alignment: .leading, spacing: 9) {
            let sync = model.node["walletSync"] as? [String: Any]
            let cached = !balance.isEmpty && (model.snapshot["cachedAt"] != nil ||
                sync?["complete"] as? Bool == false || model.node["state"] as? String != "connected")
            card(cached ? "Last known available" : "Available to spend") {
                HStack(alignment: .center) {
                    number(balance, "spendable", large: true)
                    Spacer(minLength: 4)
                    Button { hidden.toggle() } label: {
                        Image(systemName: hidden ? "eye.slash" : "eye").frame(width: 44,height:44)
                    }.buttonStyle(.plain).accessibilityLabel(hidden ? "Show balances" : "Hide balances")
                }
                Text(model.current.map {
                    let height = cached ? (model.snapshot["height"] as? Int).map { " · Height \($0)" } ?? "" : ""
                    let prefix = cached ? "Cached balance\(height)" : "Updated"
                    return "\(prefix) · \($0.formatted(date: .omitted, time: .shortened))"
                } ?? "Balance unavailable")
                    .font(.footnote).foregroundStyle(colors.quiet)
                if !balance.isEmpty {
                    Divider()
                    ViewThatFits(in: .horizontal) {
                        HStack(alignment: .top, spacing: 12) {
                            VStack(alignment: .leading, spacing: 6) {
                                balanceCell("Confirmed", "confirmed")
                                balanceCell("Waiting for maturity", "immature")
                            }
                            VStack(alignment: .leading, spacing: 6) {
                                balanceCell("Pending", "unconfirmed")
                                balanceCell("Reserved", "reserved")
                            }
                        }.fixedSize(horizontal: true, vertical: false)
                        VStack(spacing: 5) {
                            balanceLine("Confirmed", "confirmed")
                            balanceLine("Pending", "unconfirmed")
                            balanceLine("Immature", "immature")
                            balanceLine("Reserved", "reserved")
                        }
                    }
                }
            }
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 8) { paymentActions }
                VStack(spacing: 8) { paymentActions }
            }
            if model.node["state"] as? String == "connected" {
                card {
                    Button(action: openNetwork) {
                        VStack(alignment: .leading, spacing: 4) {
                            HStack {
                                Text(model.node["usingFallback"] as? Bool == true
                                    ? "Backup node"
                                    : model.nodes.first(where: { $0["active"] as? Bool == true })?["name"] as? String ?? "Connected node")
                                    .font(.subheadline.weight(.semibold)).lineLimit(1)
                                Spacer(minLength: 8)
                                Text("Sync details").font(.footnote.weight(.semibold)).foregroundStyle(colors.accent)
                            }
                            Text(overviewSync).font(.footnote).foregroundStyle(colors.quiet)
                        }.frame(minHeight: 44).contentShape(Rectangle())
                    }.buttonStyle(.plain)
                }
            } else if model.endpoint == nil || model.node["state"] as? String == "disconnected" {
                card(model.endpoint == nil ? "No node selected" : "Connection lost") {
                    Text("Connect a node to update the balance and submit payments.").foregroundStyle(colors.warning)
                    action("Open network", perform: openNetwork)
                }
            }
            activity(recent: true)
        }
    }

    private var overviewSync: String {
        let chain = model.node["chain"] as? [String: Any]
        let height = (chain?["height"] as? Int).map { "Node height \($0)" } ?? "Waiting for node height"
        if model.node["state"] as? String != "connected" {
            return (chain?["height"] as? Int).map { "Last known node height \($0)" } ?? "Waiting for a connection"
        }
        guard let sync = model.node["walletSync"] as? [String: Any] else { return height }
        if sync["problem"] as? String == "wallet-checkpoint-locked" { return "Unlock to resume" }
        if sync["problem"] as? String == "wallet-node-behind" {
            return (sync["previousVerifiedHeight"] as? Int).map { height + " · Previously verified \($0)" } ?? height
        }
        if let problem = sync["problem"] as? String {
            switch problem {
            case "wallet-filter-quorum-unavailable": return "Waiting for another wallet-sync node"
            case "wallet-history-pruned": return "History unavailable · Connect to a full node"
            case "wallet-filter-scan-unavailable": return "Scan unavailable · Check the connection"
            default: return "Check sync details"
            }
        }
        guard let tip = chain?["height"] as? Int, let verified = sync["verifiedHeight"] as? Int,
              let scanned = sync["scannedHeight"] as? Int else { return height }
        guard scanned >= 0, verified >= scanned, tip >= verified else { return "Checking wallet status" }
        let verify = tip - verified, scan = tip - scanned
        var progress: String
        if scan == 0 { progress = sync["complete"] as? Bool == true ? "Wallet synced" : "Checking wallet status" }
        else if verify == 0 { progress = scan == 1 ? "1 block to scan" : "\(scan) blocks to scan" }
        else { progress = "\(verify) block\(verify == 1 ? "" : "s") to verify · \(scan) to scan" }
        if let total = sync["backgroundTotal"] as? Int, let done = sync["backgroundSynced"] as? Int, done < total {
            progress += " · Other wallets \(done)/\(total)"
        }
        return progress
    }

    private func balanceCell(_ label: String, _ key: String) -> some View {
        VStack(alignment: .leading, spacing: 3) {
            Text(label).font(.footnote).foregroundStyle(colors.quiet)
            number(balance, key)
        }
    }

    @ViewBuilder private var paymentActions: some View {
        action("Send", primary: true) { path.append(.send) }
        action("Receive") { path.append(.receive) }
        action("Scan") { scan(.payment) }
    }

    private var walletSheet: some View {
        NavigationStack {
            List {
                ForEach(model.wallets, id: \.walletIdentifier) { row in
                    Button {
                        walletPicker = false
                        selectWallet(row)
                    } label: {
                        Label(row["name"] as? String ?? "Wallet",
                              systemImage: row["active"] as? Bool == true ? "checkmark.circle" : "wallet.bifold")
                    }
                }
                Button("Manage wallets") { walletPicker = false; tab = .wallets; path = [] }
            }
            .navigationTitle("Choose wallet")
        }.presentationDetents([.medium,.large])
    }

    private var networkSheet: some View {
        NavigationStack {
            List(model.networks, id: \.self) { option in
                Button {
                    guard !model.loading else { return }
                    networkPicker = false; network = option; clearDraft(); tab = .home; path = []
                    Task { await model.select(network: option) }
                } label: {
                    Label(option.capitalized, systemImage: option == network ? "checkmark.circle" : "globe")
                }
            }.navigationTitle("Choose network")
        }.presentationDetents([.medium])
    }

    private func selectWallet(_ row: [String: Any]) {
        clearDraft()
        Task {
            if let selected = await model.call("select-wallet", fields: ["id":row["id"] ?? ""]) {
                model.adopt(selected); tab = .home; path = []
            }
        }
    }

    private var walletsPage: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Wallets").font(.largeTitle.weight(.semibold))
            HStack(spacing: 8) {
                action("Create", primary: true) { name = ""; password = ""; path.append(.create) }
                action("Restore") { restoreFile = true }
            }
            ForEach(model.wallets.sorted { ($0["active"] as? Bool == true ? 0 : 1) < ($1["active"] as? Bool == true ? 0 : 1) },
                    id: \.walletIdentifier) { row in
                let active = row["active"] as? Bool == true
                card(row["name"] as? String ?? "Wallet") {
                    Text(active ? "Active · Encrypted" : "Encrypted").font(.footnote).foregroundStyle(colors.quiet)
                    action(active ? "Open wallet" : "Switch to wallet") {
                        if active { tab = .home; path = [] }
                        else { selectWallet(row) }
                    }
                    if active {
                        field("New wallet name", text: $entry)
                        action("Save name") {
                            Task {
                                if let renamed = await model.call("rename-wallet", fields:["id":row["id"] ?? "","name":entry]) {
                                    model.adopt(renamed); entry = ""; inform("Wallet name saved")
                                }
                            }
                        }
                        if model.opened {
                            action("Lock wallet") { model.lock(animated: !reduceMotion); clearDraft(); tab = .home; path = [] }
                            action("Export encrypted backup") { authorization = .backup }
                        }
                    }
                    action("Remove from list",destructive: true) {
                        authorization = .remove(row["id"] as? String ?? "", row["name"] as? String ?? "Wallet")
                    }
                }
            }
        }
    }

    private func authorizationSheet(_ operation: Authorization) -> some View {
        NavigationStack {
            ScrollView {
                card {
                    if case .remove = operation {
                        Text("The encrypted file remains on this device. Keep a separate encrypted backup for recovery.")
                            .font(.subheadline).foregroundStyle(colors.quiet)
                    }
                    CredentialField(password: $authorizeSecret, colors: colors) { finishAuthorization(operation) }
                    action(operation.title, primary: true) { finishAuthorization(operation) }
                }.padding(16)
            }
            .background(colors.paper).navigationTitle(operation.title).navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) {
                Button("Cancel") { authorizeSecret = ""; authorization = nil }
            } }
        }
    }

    private func finishAuthorization(_ operation: Authorization) {
        guard !authorizeSecret.isEmpty else { return }
        let secret = Data(authorizeSecret.utf8); authorizeSecret = ""
        Task {
            switch operation {
            case .backup:
                if let value = await model.call("backup", password: secret),
                   let line = value["envelope"] as? String, let bytes = Data(base64Encoded: line) {
                    backup = Backup(bytes); authorization = nil; exporting = true
                }
            case let .remove(id, _):
                if let value = await model.call("remove-wallet", fields: ["id":id], password: secret) {
                    model.adopt(value); authorization = nil; inform("Wallet removed from list")
                }
            }
        }
    }

    private func openNetwork() {
        path.append(.network)
        Task { if let state = await model.call("node-status") { model.node = state } }
    }

    private func connectionMode(_ row: [String: Any]) -> String {
        switch row["mode"] as? String {
        case "public": return "Public network"
        case "trusted": return "Trusted node only"
        case "authorized": return "Authorized node"
        default: return "Wallet endpoint"
        }
    }

    private var networkPage: some View {
        VStack(alignment: .leading, spacing: 12) {
            card(network.capitalized) {
                let state = model.node["state"] as? String
                Label(state == "connected" ? "Connected" : state == "disconnected" ? "Connection lost" : "No connection verified",
                      systemImage: state == "connected" ? "checkmark.circle" : "exclamationmark.circle")
                    .foregroundStyle(state == "connected" ? colors.accent : colors.warning)
                Text(overviewSync).font(.footnote).foregroundStyle(colors.quiet)
                DisclosureGroup("Sync details") {
                if let height = (model.node["chain"] as? [String: Any])?["height"] as? Int {
                    Text("Node chain height \(height)").font(.footnote).foregroundStyle(colors.quiet)
                }
                if let sync = model.node["walletSync"] as? [String: Any], sync["problem"] as? String == "wallet-checkpoint-locked" {
                    Text("Unlock to resume from the encrypted checkpoint.").font(.footnote)
                }
                if let sync = model.node["walletSync"] as? [String: Any],
                   let verified = sync["verifiedHeight"] as? Int, let scanned = sync["scannedHeight"] as? Int {
                    Text("Wallet verified height \(verified) · Scanned \(scanned)")
                        .font(.footnote).foregroundStyle(colors.quiet)
                    if let previous = sync["previousVerifiedHeight"] as? Int {
                        Text("Previously verified height \(previous)")
                            .font(.footnote).foregroundStyle(colors.quiet)
                    }
                    if sync["problem"] as? String == "wallet-node-behind" {
                        Text("Waiting for a node with the previously verified chain work. Payments are paused.")
                            .font(.footnote).foregroundStyle(colors.warning)
                    }
                }
                if let unix = model.node["lastContact"] as? TimeInterval {
                    Text("Last contact \(Date(timeIntervalSince1970: unix).formatted(date: .abbreviated, time: .shortened))").font(.footnote)
                }
                }
                action("Reconnect and test") { Task { if let value = await model.call("reconnect") { model.node = value } } }
            }
            ForEach(model.nodes, id: \.walletIdentifier) { row in
                card(row["name"] as? String ?? "Node") {
                    Text(row["endpoint"] as? String ?? "").textSelection(.enabled)
                    let chain = row["network"] as? String ?? network
                    let fallback = model.node["usingFallback"] as? Bool == true
                    let live = model.node["state"] as? String == "connected" && chain == network &&
                        row["endpoint"] as? String == model.node["endpoint"] as? String
                    Text("\(chain.capitalized) · \(connectionMode(row))").font(.footnote).foregroundStyle(colors.quiet)
                    if live {
                        Text(fallback ? "Connected · Backup" : "Selected · Connected").font(.footnote).foregroundStyle(colors.accent)
                    } else if row["active"] as? Bool == true {
                        Text(fallback ? "Preferred node" : "Selected").font(.footnote).foregroundStyle(colors.accent)
                    }
                    DisclosureGroup("Details") {
                    action("Use this node") {
                        Task { if let value = await model.call("use-node",fields:["id":row["id"] ?? ""]) { model.adopt(value); clearDraft() } }
                    }
                    action("Test connection") {
                        Task {
                            if await model.call("test-node",fields:["id":row["id"] ?? ""]) != nil {
                                inform("Saved \(network.capitalized) node verified")
                            }
                        }
                    }
                    action("Remove node", destructive: true) {
                        Task { if let value = await model.call("remove-node",fields:["id":row["id"] ?? ""]) { model.adopt(value); clearDraft() } }
                    }
                    }
                }
            }
            card("Connect by address") {
                Text(network.capitalized)
                Picker("Connection mode", selection: $nodeMode) {
                    Text("Public network").tag("public")
                    Text("Trusted node only").tag("trusted")
                    Text("Authorized node").tag("authorized")
                }
                .onChange(of: nodeMode) { _, _ in
                    model.error = ""; connectionPassword = ""
                }
                if nodeMode == "authorized" {
                  if let identity = model.wallet["connectionIdentity"] as? String {
                    Text(identity).font(.footnote.monospaced()).textSelection(.enabled)
                    action("Copy wallet connection identity") { UIPasteboard.general.string = identity }
                  }
                  SecureField("Connection identity password", text: $connectionPassword)
                    .textContentType(.password)
                  action("Create or unlock connection identity") {
                    let password = Data(connectionPassword.utf8)
                    connectionPassword = ""
                    Task {
                        if let value = await model.call("connection-identity", password: password) {
                            model.adopt(value)
                        }
                    }
                  }.disabled(model.loading || connectionPassword.isEmpty)
                }
                field("Node IP and port", text: $nodeAddress)
                    .onChange(of: nodeAddress) { _, _ in model.error = "" }
                field("Node name (optional)", text: $nodeTitle)
                if nodeMode == "authorized" {
                    field("Node identity fingerprint", text: $nodeFingerprint)
                        .onChange(of: nodeFingerprint) { _, _ in model.error = "" }
                }
                Text(nodeMode == "authorized"
                    ? "Ask the node operator to authorize your wallet connection identity."
                    : nodeMode == "trusted" ? "Use only this node and trust the filters it returns."
                    : "Compare filters from multiple wallet-sync nodes.")
                    .font(.footnote).foregroundStyle(colors.quiet)
                action("Scan connection QR") { scan(.node) }
                let wrongNetwork = !scannedNodeNetwork.isEmpty && scannedNodeNetwork != network
                let needsReview = model.error == WorkspaceError.code("node-trust-confirmation").localizedDescription
                if !scannedNodeNetwork.isEmpty { Text("Scanned network · " + scannedNodeNetwork.capitalized) }
                if wrongNetwork {
                    Text("Switch networks before using this node.").foregroundStyle(colors.warning)
                    action("Clear scan") { nodeAddress = ""; nodeFingerprint = ""; scannedNodeNetwork = "" }
                }
                if needsReview {
                    Text("The node proved possession of its key. Cairn cannot verify the operator. Verify any changed identity with the operator.")
                }
                action(needsReview ? "Trust and connect" : "Connect", primary: true) {
                    Task {
                        let name = nodeTitle.trimmingCharacters(in: .whitespacesAndNewlines)
                        if let added = await model.call(needsReview ? "replace-node-trust" : "connect-node", fields:[
                            "name":name.isEmpty ? "External node" : name,"address":nodeAddress,"fingerprint":nodeMode == "authorized" ? nodeFingerprint : "","mode":nodeMode
                        ]) {
                            model.adopt(added); nodeAddress = ""; nodeFingerprint = ""; scannedNodeNetwork = ""; clearDraft()
                            inform("Node connected")
                        }
                    }
                }.disabled(wrongNetwork || model.loading)
            }
        }
    }

    private func scan(_ intent: ScannerMode) {
        scannerMode = intent; scannerAccess = false; cameraError = false; torch = false
        path.append(.scan)
    }

    private var scanner: some View {
        card(scannerMode == .node ? "Node connection QR" : "Payment address") {
            if scannerAccess && !cameraError {
                ZStack {
                    WorkspaceCamera(accept: scanned, fail: { cameraError = true }, torch: $torch)
                    RoundedRectangle(cornerRadius: 12).strokeBorder(colors.accent, lineWidth: 3)
                        .frame(width: 175, height: 175).allowsHitTesting(false)
                }.frame(height: 267).clipped()
                if let camera = AVCaptureDevice.default(for: .video), camera.hasTorch {
                    action(torch ? "Turn torch off" : "Turn torch on") { torch.toggle() }
                }
            } else {
                Text(cameraError ? "The camera could not start. Import an image or paste the decoded value." : "Allow camera access to scan here.")
                    .foregroundStyle(colors.warning)
                action("Allow camera") { Task { scannerAccess = await AVCaptureDevice.requestAccess(for: .video) } }
            }
            action("Import QR image") { importImage = true }
            field("Decoded value", text: $entry)
            action("Use decoded value", primary: true) { scanned(entry) }
        }.task { scannerAccess = AVCaptureDevice.authorizationStatus(for: .video) == .authorized }
    }

    private func scanned(_ value: String) {
        guard path.last == .scan, !value.isEmpty, value.utf8.count <= 2400 else { return }
        if scannerMode == .node {
            Task {
                if let details = await model.call("inspect-connection-code", fields:["code":value]),
                    path.last == .scan && scannerMode == .node {
                    nodeAddress = details["address"] as? String ?? ""
                    nodeFingerprint = details["fingerprint"] as? String ?? ""
                    scannedNodeNetwork = details["network"] as? String ?? ""
                    entry = ""
                    _ = path.popLast()
                }
            }
            return
        }
        Task {
            if let data = await model.call("validate-address", fields:["address":value]) {
                recipient = data["address"] as? String ?? ""
                review = nil; outcome = nil; entry = ""
                _ = path.popLast()
                if path.last != .send { path.append(.send) }
                _ = await model.call("cancel")
            }
        }
    }

    private var recipientFields: some View {
        VStack(alignment: .leading, spacing: 12) {
            ForEach($additional) { $draft in
                Divider()
                HStack {
                    Text("Recipient \((additional.firstIndex(of: draft) ?? 0) + 2)").bold()
                    Spacer()
                    Button("Remove") { additional.removeAll { $0.id == draft.id } }
                }
                field("Recipient address", text: $draft.address)
                field("Amount in CRN", text: $draft.amount, decimal: true)
            }
            if additional.count < 127 {
                action("Add recipient") {
                    if amount == "maximum" { amount = "" }
                    additional.append(RecipientDraft())
                }
            }
        }
    }

    private var sendPage: some View {
        card {
            Text(model.name + " · " + network.capitalized).font(.footnote).foregroundStyle(colors.quiet)
            if let outcome {
                let state = outcome["state"] as? String ?? ""
                let title = outcome["uncertain"] as? Bool == true || state == "unknown" ? "Submission status unknown"
                    : state.hasPrefix("confirmed") ? "Payment confirmed"
                    : state == "replaced" ? "Payment replaced" : "Awaiting confirmation"
                Text(title).font(.title2.bold())
                let id = outcome["txid"] as? String ?? ""
                identifier("Transaction ID", id)
                if let count = outcome["confirmations"] as? Int, count > 0 {
                    Text(count == 1 ? "1 confirmation" : "\(count) confirmations")
                }
                if state == "unknown" {
                    Text("The current node has no record of this payment yet.").foregroundStyle(colors.warning)
                }
                if outcome["uncertain"] as? Bool == true && state == "unknown" {
                    Text("Authorize a retry to resend the same signed transaction ID.").foregroundStyle(colors.quiet)
                    CredentialField(password: $password, colors: colors) { retryPayment(id) }
                    action("Retry same transaction", primary: true) {
                        retryPayment(id)
                    }
                }
                action("New payment") { clearDraft() }
            } else if let review {
                Text("Review and authorize").font(.title2.bold())
                HStack { Text(model.wallet["name"] as? String ?? "Wallet"); Spacer(); Text(network.capitalized) }
                if let recipients = review["recipients"] as? [[String:Any]], recipients.count > 1 {
                    ForEach(recipients.indices, id: \.self) { index in
                        HStack { Text("Recipient \(index + 1)"); Spacer(); number(recipients[index], "amount") }
                        identifier("Address", recipients[index]["address"] as? String ?? "")
                    }
                } else {
                    identifier("Recipient", review["address"] as? String ?? "")
                }
                Divider()
                Text("Total debit").foregroundStyle(colors.quiet)
                number(review, "total", large: true)
                Divider()
                HStack { Text(review["maximum"] as? Bool == true ? "Maximum" : "Amount"); Spacer(); number(review, "amount") }
                HStack { Text("Network fee"); Spacer(); number(review, "fee") }
                if let inputs = review["inputs"] as? Int {
                    HStack { Text("Inputs used"); Spacer(); Text("\(inputs) of 256") }
                }
                if let selection = review["feeSelection"] as? [String: Any] {
                    if let priority = selection["priority"] as? String {
                        HStack { Text("Fee option"); Spacer(); Text(priority.capitalized) }
                    }
                    if let rate = review["feeRate"] as? String, let value = feeText(["fee": rate]) {
                        HStack { Text("Effective fee rate"); Spacer(); Text(value + "/kB") }
                    }
                    if let blocks = selection["targetBlocks"] as? Int {
                        let provisional = selection["provisional"] as? Bool ?? true
                        let minutes = ((selection["targetSeconds"] as? Int ?? 0) + 59) / 60
                        HStack {
                            Text("Confirmation target")
                            Spacer()
                            Text(provisional ? "\(blocks) block(s) · provisional" : "\(blocks) block(s) · about \(minutes) min")
                        }
                    } else {
                        HStack { Text("Confirmation target"); Spacer(); Text("Unavailable") }
                    }
                    if let warning = selection["warning"] as? String {
                        Text(warning).foregroundStyle(colors.warning)
                    }
                }

                CredentialField(password: $password, colors: colors) { authorizeSend(review) }
                action("Authorize and send", primary: true) { authorizeSend(review) }
                action("Edit payment") { Task { _ = await model.call("cancel"); self.review = nil; password = "" } }
            } else {
                HStack { Text("Available"); Spacer(); number(balance,"spendable") }
                field("Recipient address", text: $recipient)
                    .onChange(of: recipient) { _, _ in editingRecipient = false; recipientName = "" }
                let recipients = model.wallet["recipients"] as? [[String: String]] ?? []
                let address = recipient.trimmingCharacters(in: .whitespacesAndNewlines)
                let current = recipients.first { $0["address"] == address }
                if !recipients.isEmpty {
                    Menu("Saved recipients") {
                        ForEach(recipients, id: \.self) { row in
                            let value = row["address"] ?? ""
                            Button((row["name"] ?? "") + " · …" + value.suffix(8)) { recipient = value }
                        }
                    }
                }
                if !address.isEmpty {
                    action(current == nil ? "Save address" : "Rename recipient") {
                        recipientName = current?["name"] ?? ""
                        editingRecipient = true
                    }
                    if editingRecipient {
                        field("Recipient name", text: $recipientName)
                        action("Save name") {
                            let name = recipientName
                            Task {
                                await model.changeRecipient(current == nil ? "save-recipient" : "rename-recipient", address: address, name: name)
                                if address == recipient.trimmingCharacters(in: .whitespacesAndNewlines) { editingRecipient = false }
                            }
                        }
                        if current != nil {
                            action("Remove recipient") {
                                editingRecipient = false
                                Task { await model.changeRecipient("remove-recipient", address: address, name: "") }
                            }
                        }
                    }
                }
                action("Scan address") { scan(.payment) }
                if amount == "maximum" {
                    HStack {
                        Text("Maximum")
                        Spacer()
                        if model.endpoint == nil { Text("Connect a node") }
                        else if let option = feeOptions?[feePriority] as? [String: Any], option["amount"] is String {
                            number(option, "amount")
                        } else { Text(feeOptions == nil ? "Calculating…" : "Unavailable") }
                    }
                    action("Enter an amount") { amount = ""; feeOptions = nil }
                } else {
                    field("Amount in CRN", text: $amount, decimal: true)
                    if additional.isEmpty { action("Use maximum") { amount = "maximum"; feeOptions = nil } }
                }
                recipientFields
                Picker("Network fee", selection: $feePriority) {
                    ForEach(["economy", "standard", "priority", "custom"], id: \.self) { priority in
                        Text(feeOptionTitle(priority)).tag(priority)
                    }
                }
                .task(id: [model.address, model.endpoint ?? "", recipient, amount, feeRate, String(describing: additional),
                           (model.snapshot["balance"] as? [String: Any])?["spendable"] as? String ?? ""]) {
                    feeOptions = nil
                    try? await Task.sleep(for: .milliseconds(320))
                    guard !Task.isCancelled else { return }
                    let options = await model.previewFees(
                        address: recipient.trimmingCharacters(in: .whitespacesAndNewlines),
                        amount: amount.trimmingCharacters(in: .whitespacesAndNewlines),
                        rate: feeRate.trimmingCharacters(in: .whitespacesAndNewlines),
                        additional: additional.map(\.fields)
                    )
                    if !Task.isCancelled { feeOptions = options ?? [:] }
                }
                if feePriority == "custom" {
                    field("Fee rate (CRN/kB)", text: $feeRate, decimal: true)
                }
                if model.endpoint != nil {
                    if let option = feeOptions?[feePriority] as? [String: Any], option["total"] is String {
                        HStack { Text("Estimated total debit"); Spacer(); number(option, "total") }
                    } else {
                        Text(feeSummary).font(.footnote).foregroundStyle(colors.quiet)
                    }
                }
                if model.endpoint == nil {
                    Text("Connect a node before reviewing a payment.").foregroundStyle(colors.warning)
                    action("Open network", perform: openNetwork)
                } else {
                    action("Review payment", primary: true) {
                        Task {
                            if let prepared = await model.call("prepare", fields:["address":recipient.trimmingCharacters(in:.whitespacesAndNewlines),
                                                                  "additional":additional.isEmpty ? NSNull() as Any : additional.map(\.fields),
                                                                  "amount":amount.trimmingCharacters(in:.whitespacesAndNewlines),
                                                                  "feePriority":feePriority,
                                                                  "feeRateCrn":feeRate.trimmingCharacters(in:.whitespacesAndNewlines)]) {
                                if let funds = prepared["funding"] as? [String:Any] {
                                    model.error = funds["singlePayment"] is String
                                        ? "This payment needs more inputs than one transaction permits."
                                        : "Available outputs do not cover this amount and fee."
                                } else { review = prepared }
                            }
                        }
                    }
                }
            }
            if model.loading { ProgressView() }
        }
    }

    private func feeText(_ option: [String: Any]) -> String? {
        guard let raw = option["fee"] as? String,
              let fee = Decimal(string: raw, locale: Locale(identifier: "en_US_POSIX")) else { return nil }
        return hidden ? "••••••" : NSDecimalNumber(decimal: fee / 100_000_000).stringValue + "\u{00a0}CRN"
    }

    private func feeOptionTitle(_ priority: String) -> String {
        let title = priority.capitalized
        guard let option = feeOptions?[priority] as? [String: Any], let fee = feeText(option) else { return title }
        return title + " · " + fee
    }

    private var feeSummary: String {
        guard let feeOptions else { return "Estimating network fees…" }
        guard !feeOptions.isEmpty else { return "Could not load a fee estimate." }
        guard let option = feeOptions[feePriority] as? [String: Any] else { return "Enter a valid custom rate." }
        guard let fee = feeText(option) else { return "Estimate unavailable for this amount and fee rate." }
        let label = option["example"] as? Bool == true ? "Example fee (one input, two outputs)" : "Estimated network fee"
        return label + " · " + fee
    }

    private func refreshPayment() async {
        guard let id = outcome?["txid"] as? String,
              let update = await model.paymentStatus(id), path.last == .send,
              outcome?["txid"] as? String == id,
              let state = update["state"] as? String else { return }
        var next = outcome ?? ["txid": id, "uncertain": true]
        next["state"] = state
        next["confirmations"] = update["confirmations"]
        if state == "mempool" || state.hasPrefix("confirmed") || state == "replaced" {
            next["uncertain"] = false
        } else if state == "unknown", let retryable = update["retryable"] as? Bool {
            next["uncertain"] = retryable
        }
        outcome = next
    }

    private func retryPayment(_ id: String) {
        guard !password.isEmpty, !model.loading else { return }
        let secret = Data(password.utf8)
        password = ""
        Task {
            if let result = await model.call("rebroadcast", fields:["txid":id], password:secret), result["txid"] as? String == id {
                outcome = result
                if result["uncertain"] as? Bool == false {
                    inform("Payment submitted")
                }
            }
        }
    }

    private func authorizeSend(_ review: [String: Any]) {
        guard !password.isEmpty else { return }
        let secret = takePassword()
        Task {
            if let sent = await model.call("send", fields:["approval":review["approval"] ?? ""], password: secret) {
                outcome = sent; self.review = nil
            }
        }
    }

    private var receivePage: some View {
        card {
            Text(model.name + " · " + network.capitalized).font(.footnote).foregroundStyle(colors.quiet)
            if let image = code(model.address) {
                Image(uiImage: image).interpolation(.none).resizable().scaledToFit()
                    .frame(maxWidth: 244).frame(maxWidth: .infinity)
                    .accessibilityLabel("Receiving address QR code")
            }
            identifier("Receiving address", model.address)
            action("Copy address", primary: true) { UIPasteboard.general.string = model.address; inform("Receiving address copied") }
            ShareLink(item: model.address) { Label("Share address", systemImage: "square.and.arrow.up").padding(8) }
        }
    }

    private func code(_ value: String) -> UIImage? {
        let filter = CIFilter.qrCodeGenerator()
        filter.message = Data(value.utf8)
        guard let raw = filter.outputImage?.transformed(by: CGAffineTransform(scaleX: 8, y: 8)) else { return nil }
        let extent = raw.extent.insetBy(dx: -32, dy: -32)
        guard let drawing = CIContext().createCGImage(raw.composited(over: CIImage(color: .white).cropped(to: extent)), from: extent)
        else { return nil }
        return UIImage(cgImage: drawing)
    }

    private func activity(recent: Bool) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(recent ? "Recent activity" : "Activity").font(recent ? .title2.bold() : .largeTitle.weight(.semibold))
            if !recent {
                if model.history["pendingSupported"] as? Bool == false {
                    Text("Connect to a current node to see incoming pending transfers.").foregroundStyle(colors.warning)
                }
                Picker("Direction", selection: $filter) {
                    ForEach(["All","Sent","Received"], id:\.self) { Text($0) }
                }.pickerStyle(.segmented)
                field("Search transaction ID", text: $search)
            }
            let rows = model.history["entries"] as? [[String: Any]] ?? []
            let selected = recent ? Array(rows.prefix(4)) : rows.filter { row in
                let sent = isSent(row)
                return (filter == "All" || (filter == "Sent") == sent)
                    && (search.isEmpty || (row["txid"] as? String ?? "").contains(search.lowercased()))
            }
            if selected.isEmpty {
                card { Text(model.current == nil ? "Activity has not loaded." : "No matching transactions.").foregroundStyle(colors.quiet) }
            }
            ForEach(selected, id: \.transactionIdentifier) { row in
                Button { detail = row; path.append(.detail) } label: {
                    card {
                        HStack(alignment: .firstTextBaseline) {
                            let reward = row["coinbase"] as? Bool == true
                            let sent = isSent(row)
                            Image(systemName: reward ? "cube.fill" : sent ? "arrow.up.right" : "arrow.down.left")
                                .foregroundStyle(reward ? colors.warning : sent ? colors.problem : colors.accent)
                                .accessibilityHidden(true)
                            Text(direction(row)).font(.headline)
                            Spacer(minLength: 6)
                            number(row,"net")
                        }
                        Text(activityDate(row) + " · " + txStatus(row)).font(.footnote).foregroundStyle(colors.quiet)
                    }
                }.buttonStyle(.plain)
            }
            if recent { action("View activity") { tab = .activity; path = [] } }
            else if let cursor = model.history["cursor"] as? String {
                action("Older transactions") {
                    Task {
                        if let rows = await model.call("history", fields:["cursor":cursor,"tip":model.history["tip"] ?? NSNull()]) {
                            model.history = rows
                        }
                    }
                }
            }
        }
    }

    private var transaction: some View {
        card(direction(detail ?? [:])) {
            if let detail {
                number(detail,"net",large:true)
                Text(txStatus(detail) + " · " + network.capitalized).font(.footnote)
                let height = detail["height"] as? Int ?? 0
                Text(height > 0 ? "Block height \(height)" : "Block height · Unconfirmed").font(.footnote)
                Text(activityDate(detail)).font(.footnote).foregroundStyle(colors.quiet)
                let id = detail["txid"] as? String ?? ""
                if detail["coinbase"] as? Bool != true {
                    if let sender, sender.count > 100 {
                        identifier("Sender",sender)
                        action("Copy sender") { UIPasteboard.general.string = sender; inform("Sender copied") }
                        if !isSent(detail) {
                            action("Pay this address") {
                                clearDraft()
                                recipient = sender
                                path = [.send]
                            }
                        }
                    } else {
                        Text("Sender · " + (sender ?? "Checking…"))
                    }
                }
                identifier("Transaction ID",id)
                action("Copy ID",primary:true) { UIPasteboard.general.string = id; inform("Transaction ID copied") }
                if detail["local"] as? Bool == true && detail["confirmations"] as? Int == 0 {
                    action("Check payment") {
                        clearDraft()
                        outcome = ["txid":id,"state":"unknown","uncertain":true]
                        path = [.send]
                        Task { await refreshPayment() }
                    }
                }
            }
        }.task(id: detail?["txid"] as? String) {
            sender = nil
            guard let detail, detail["coinbase"] as? Bool != true, let id = detail["txid"] as? String else { return }
            let result = await model.call("transaction-sender", fields: ["txid":id,"height":detail["height"] as? Int ?? 0])
            if !Task.isCancelled && self.detail?["txid"] as? String == id {
                sender = result?["sender"] as? String ?? "Unavailable"
            }
        }
    }

    private var settingsPage: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Settings").font(.largeTitle.weight(.semibold))
            card("Appearance") {
                Picker("Color theme", selection: $appearance) {
                    Text("System").tag("system"); Text("Light").tag("light"); Text("Dark").tag("dark")
                }.pickerStyle(.segmented)
                Toggle("Hide balances and amounts", isOn: $hidden)
            }
            card("Synchronization") {
                Toggle("Sync all saved wallets", isOn: Binding(
                    get: { model.syncAllWallets },
                    set: { enabled in
                        Task { await model.setSyncAllWallets(enabled) }
                    }
                )).disabled(model.loading || !model.ready)
                Text("Scan known wallets on this network with a Public or Trusted connection.")
                    .font(.footnote).foregroundStyle(colors.quiet)
                Toggle("Background sync", isOn: $backgroundSync)
                Text("iOS schedules locked scans. Authorized nodes require an unlocked wallet.")
                    .font(.footnote).foregroundStyle(colors.quiet)
                Toggle("Transaction notifications", isOn: Binding(
                    get: { transactionAlerts },
                    set: { enabled in
                        if !enabled {
                            transactionAlerts = false
                            UNUserNotificationCenter.current().removeDeliveredNotifications(withIdentifiers: [MobileSync.identifier])
                            return
                        }
                        Task {
                            let allowed = (try? await UNUserNotificationCenter.current().requestAuthorization(options: [.alert])) == true
                            transactionAlerts = allowed
                            if !allowed { model.error = "Allow Cairn notifications in iOS Settings to receive transaction alerts." }
                        }
                    }
                ))
                Text("Get a private alert for new confirmed payments. Delivery depends on the next scan.")
                    .font(.footnote).foregroundStyle(colors.quiet)
            }
            card("Connection") { action("Open network", perform: openNetwork) }
            card("Wallet security") {
                if model.opened {
                    action("Lock wallet") { model.lock(animated: !reduceMotion); clearDraft(); tab = .home; path = [] }
                }
                action("Manage wallets") { tab = .wallets; path = [] }
            }
        }
    }

    private func identifier(_ label: String, _ value: String) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(label).font(.footnote.weight(.semibold)).foregroundStyle(colors.quiet)
            Text(value).font(.footnote.monospaced()).textSelection(.enabled).fixedSize(horizontal:false,vertical:true)
        }
    }

    private func activityDate(_ row: [String: Any]) -> String {
        if let unix = row["time"] as? TimeInterval {
            return Date(timeIntervalSince1970:unix).formatted(date:.abbreviated,time:.shortened)
        }
        guard let height = row["height"] as? Int, height > 0 else { return "—" }
        return "Block " + String(height)
    }

    private func balanceLine(_ label: String, _ key: String) -> some View {
        HStack {
            Text(label).foregroundStyle(colors.quiet)
            Spacer()
            number(balance, key)
        }
    }

    private func number(_ value: [String:Any], _ key: String, large: Bool = false) -> some View {
        let amount = (value[key] as? String).flatMap { Decimal(string:$0,locale:Locale(identifier:"en_US_POSIX")) }
        let displayed = hidden ? "••••••" : amount.map { NSDecimalNumber(decimal: $0 / 100_000_000).stringValue } ?? "—"
        return HStack(alignment:.firstTextBaseline,spacing:4) {
            Text(displayed).font(large ? .largeTitle.weight(.semibold) : .subheadline.weight(.semibold))
                .monospacedDigit().lineLimit(1).minimumScaleFactor(0.48)
            Text("CRN").font(.caption.weight(.semibold)).foregroundStyle(colors.quiet).fixedSize()
        }
    }

    private func isSent(_ row: [String:Any]) -> Bool {
        row["sent"] as? Bool == true || (row["net"] as? String ?? "").hasPrefix("-")
    }

    private func direction(_ row: [String:Any]) -> String {
        (row["coinbase"] as? Bool == true) ? "Mining reward" : isSent(row) ? "Sent" : "Received"
    }

    private func txStatus(_ row: [String:Any]) -> String {
        switch row["status"] as? String {
        case "immature": return "Immature"
        case "replaced": return "Replaced"
        case "conflicting": return "Conflicting"
        case "unknown": return "Unknown"
        default: break
        }
        let amount = row["confirmations"] as? Int ?? 0
        return amount == 1 ? "1 confirmation" : amount > 0 ? "\(amount) confirmations" : "Pending"
    }

    private func takePassword() -> Data {
        let secret = Data(password.utf8); password = ""; return secret
    }

    private func clearDraft() {
        password = ""; recipient = ""; amount = ""; feePriority = "standard"; feeRate = ""; feeOptions = nil
        additional = []
        entry = ""; review = nil; outcome = nil; detail = nil; sender = nil
        editingRecipient = false; recipientName = ""
    }

    private func inform(_ text: String, error: Bool = false) {
        let id = UUID()
        toastID = id
        toastIsError = error
        toast = text
        Task {
            try? await Task.sleep(for: .seconds(error ? 6 : 4))
            if toastID == id { toast = "" }
        }
    }
}

private extension Dictionary where Key == String, Value == Any {
    var walletIdentifier: String { self["id"] as? String ?? String(self["id"] as? Int ?? 0) }
    var transactionIdentifier: String { (self["txid"] as? String ?? "") + ":" + String(self["position"] as? Int ?? 0) }
}

@main
struct CairnWorkspaceApp: App {
    @AppStorage("workspaceAppearance") private var appearance = "system"
    @StateObject private var model = WalletWorkspace()
    var body: some Scene {
        WindowGroup {
            WorkspaceScreen(model: model).preferredColorScheme(appearance == "dark" ? .dark : appearance == "light" ? .light : nil)
        }
        .backgroundTask(.appRefresh(MobileSync.identifier)) {
            guard MobileSync.enabled else { return }
            MobileSync.schedule()
            let network = UserDefaults.standard.string(forKey: "network") ?? "regtest"
            await model.backgroundSync(network: network)
        }
    }
}
