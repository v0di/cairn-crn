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
            case "phone-invitation-network", "wallet-format-network-kdf", "address-network":
                return "Choose the network that matches this item."
            case "wallet-authentication-failed":
                return "The password did not unlock this wallet."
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
    @Published var endpoint = ""
    @Published var balance: [String: Any] = [:]
    @Published var history: [String: Any] = [:]
    @Published var busy = false
    @Published var notice: WalletNotice?
    @Published var stale = false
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
        self.network = network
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
        } catch {
            if !Task.isCancelled, started == revision, !stale { stale = true }
        }
    }

    func refreshWallet() async {
        if let wallet = await run("wallet") {
            address = wallet["address"] as? String ?? ""
            endpoint = wallet["endpoint"] as? String ?? ""
        }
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
    @State private var showReceive = false
    @State private var showEntry = false
    @State private var restore = false
    @State private var restoreBytes: Data?
    @State private var export = false
    @State private var backup = BackupDocument()
    @State private var scan: ScanPurpose?

    private var accent: Color {
        financeColor(0xBCBBFF, 0x4737A9)
    }

    private var canvas: Color { financeColor(0x10141D, 0xEEF2F8) }
    private var surface: Color { financeColor(0x191F2C, 0xFFFFFF) }
    private var line: Color { financeColor(0x343E53, 0xD5DDEC) }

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
            .overlay { Rectangle().strokeBorder(line) }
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

    private var balanceSummary: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text("Spendable balance").font(.subheadline.weight(.semibold))
                    .foregroundStyle(.secondary)
                Spacer()
                Button {
                    hide.toggle()
                } label: {
                    Image(systemName: hide ? "eye.slash" : "eye")
                        .frame(width: 44, height: 44)
                }
                .buttonStyle(.borderless)
                .accessibilityLabel(hide ? "Show balances" : "Hide balances")
            }
            Text(hide ? "••••••" : units(wallet.balance["spendable"]))
                .font(.largeTitle.weight(.semibold)).monospacedDigit()
                .foregroundStyle(hide || wallet.balance["spendable"] == nil ? Color.primary : WalletTone.good.color(colorScheme))
                .lineLimit(1).minimumScaleFactor(0.55)
            if !hide && wallet.balance["spendable"] != nil {
                HStack(alignment: .top, spacing: 12) {
                    summaryAmount("Pending", key: "unconfirmed")
                    summaryAmount("Immature", key: "immature")
                }
            }
            if wallet.stale {
                Label("Node unavailable", systemImage: "exclamationmark.circle")
                    .font(.footnote).foregroundStyle(WalletTone.warning.color(colorScheme))
            }
        }
        .padding(.vertical, 8)
        .padding(.horizontal, 2)
    }

    private func summaryAmount(_ label: String, key: String) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(label).font(.caption).foregroundStyle(.secondary)
            Text(units(wallet.balance[key])).font(.subheadline.weight(.semibold))
                .foregroundStyle(WalletTone.warning.color(colorScheme)).monospacedDigit()
                .lineLimit(1).minimumScaleFactor(0.5)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    var body: some View {
        TabView(selection: $tab) {
            NavigationStack {
                ScrollView {
                    VStack(alignment: .leading, spacing: 12) {
                        financeCard(stripe: WalletTone.good.color(colorScheme)) {
                            balanceSummary
                            Button("Refresh balance") { Task { await wallet.refreshBalance() } }
                        }
                        financeCard(stripe: accent) {
                            Text("Receive CRN").font(.headline)
                            if wallet.address.isEmpty {
                                Button("Create wallet") { password = ""; showCreate = true }
                                Button("Restore encrypted backup") { restore = true }
                            } else {
                                Text(wallet.address).font(.footnote.monospaced()).textSelection(.enabled)
                                Button("Show receiving QR") { showReceive = true }
                            }
                        }
                    }
                    .frame(maxWidth: 740).padding(16).frame(maxWidth: .infinity)
                }.navigationTitle("Cairn").toolbar {
                    ToolbarItem(placement: .topBarTrailing) { networkPicker }
                }.background(canvas.ignoresSafeArea())
            }.tabItem { Label("Wallet", systemImage: "wallet.bifold") }.tag(0)
            NavigationStack {
                Form {
                    if !hide && wallet.balance["spendable"] != nil {
                        Text("Total spendable  \(units(wallet.balance["spendable"]))")
                            .foregroundStyle(WalletTone.good.color(colorScheme))
                    }
                    TextField("Receiving address", text: $recipient)
                        .textInputAutocapitalization(.never).autocorrectionDisabled()
                    Button("Scan address") { scan = .address }
                    TextField("Amount in CRN", text: $amount).keyboardType(.decimalPad)
                    if let funding {
                        fundingCard(funding).listRowInsets(EdgeInsets()).listRowBackground(Color.clear)
                    }
                    Button("Review transfer") {
                        funding = nil
                        Task {
                            if let result = await wallet.run("prepare", fields: [
                                "address": recipient.trimmingCharacters(in: .whitespacesAndNewlines),
                                "amount": amount.trimmingCharacters(in: .whitespacesAndNewlines),
                            ]) {
                                if let issue = result["funding"] as? [String: Any] { funding = issue }
                                else if result["approval"] is String { password = ""; review = Approval(payload: result) }
                            }
                        }
                    }
                }.scrollContentBackground(.hidden).background(canvas)
                    .onChange(of: recipient) { _, _ in funding = nil }
                    .onChange(of: amount) { _, _ in funding = nil }
                    .onChange(of: savedNetwork) { _, _ in funding = nil }
                    .navigationTitle("Send")
            }.tabItem { Label("Send", systemImage: "arrow.up.right") }.tag(1)
            NavigationStack {
                ScrollView {
                    VStack(alignment: .leading, spacing: 12) {
                        Button("Refresh history") { Task { await wallet.refreshHistory() } }
                        let entries = wallet.history["entries"] as? [[String: Any]] ?? []
                        if entries.isEmpty {
                            Text("No confirmed activity to display.").foregroundStyle(.secondary)
                        }
                        LazyVGrid(columns: [GridItem(.adaptive(minimum: 268), spacing: 12)], spacing: 12) {
                            ForEach(entries, id: \.selfHash) { row in activityCard(row) }
                        }
                        if wallet.history["cursor"] is String {
                            Button("Older activity") { Task { await wallet.refreshHistory(older: true) } }
                        }
                    }
                    .frame(maxWidth: 860).padding(16).frame(maxWidth: .infinity)
                }.background(canvas.ignoresSafeArea()).navigationTitle("Activity")
            }.tabItem { Label("Activity", systemImage: "clock") }.tag(2)
            NavigationStack {
                Form {
                    Section("Node connection") {
                        Text(wallet.endpoint.isEmpty ? "No node paired" : wallet.endpoint)
                            .foregroundStyle((wallet.endpoint.isEmpty ? WalletTone.warning : .good).color(colorScheme))
                        Button("Scan desktop invitation") { scan = .pairing }
                        Button("Enter invitation") { invitation = ""; showEntry = true }
                        if !wallet.endpoint.isEmpty {
                            Button("Disconnect this phone", role: .destructive) {
                                Task {
                                    if await wallet.run("disconnect") != nil {
                                        wallet.balance = [:]; wallet.history = [:]; await wallet.refreshWallet()
                                    }
                                }
                            }
                        }
                    }
                    Section("Wallet and display") {
                        Button("Save encrypted backup") {
                            Task {
                                if let result = await wallet.run("backup"),
                                   let text = result["envelope"] as? String, let bytes = Data(base64Encoded: text) {
                                    backup = BackupDocument(bytes); export = true
                                }
                            }
                        }
                        Toggle("Hide balances", isOn: $hide)
                        Picker("Appearance", selection: $appearance) {
                            ForEach(["System", "Light", "Dark"], id: \.self) { Text($0) }
                        }
                    }
                }.navigationTitle("Settings")
            }.tabItem { Label("Settings", systemImage: "gearshape") }.tag(3)
        }
        .disabled(wallet.busy)
        .tint(accent)
        .overlay(alignment: .topTrailing) { if wallet.busy { ProgressView().padding() } }
        .preferredColorScheme(appearance == "Dark" ? .dark : appearance == "Light" ? .light : nil)
        .task { await wallet.select(savedNetwork) }
        .task(id: scenePhase) {
            guard scenePhase == .active else { return }
            while !Task.isCancelled {
                if tab == 0 || tab == 2 { await wallet.refreshVisible(includeHistory: tab == 2) }
                try? await Task.sleep(for: .seconds(wallet.stale ? 12 : 4))
            }
        }
        .overlay(alignment: .bottom) {
            if let notice = wallet.notice {
                Text(notice.text).font(.footnote).padding(12)
                    .foregroundStyle(notice.tone.color(colorScheme))
                    .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 10))
                    .padding(.horizontal).padding(.bottom, 54)
                    .allowsHitTesting(false)
                    .task(id: notice.id) {
                        try? await Task.sleep(for: .seconds(8))
                        if !Task.isCancelled, wallet.notice?.id == notice.id { wallet.notice = nil }
                    }
            }
        }
        .sheet(isPresented: $showCreate, onDismiss: { password = "" }) {
            passwordSheet("Create wallet") { data in
                Task { if await wallet.run("create", password: data) != nil { await wallet.refreshWallet() } }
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
                    if await wallet.run("restore", fields: ["envelope": bytes.base64EncodedString()], password: data) != nil {
                        await wallet.refreshWallet()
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
