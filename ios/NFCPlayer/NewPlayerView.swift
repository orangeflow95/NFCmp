import SwiftUI
import NetworkExtension

/// The player while it's in Wi-Fi setup: its own open network, "NFC Movie Player", at 192.168.4.1
/// (onboarding.py on the board). In the simulator, launch with `-setupAddress http://<mac-ip>:<port>/`
/// to use a test server instead.
enum SetupAPI {
    static let playerNetwork = "NFC Movie Player"

    static var url: URL {
        let typed = UserDefaults.standard.string(forKey: "setupAddress") ?? ""
        return URL(string: typed.isEmpty ? "http://192.168.4.1/" : typed) ?? URL(string: "http://192.168.4.1/")!
    }

    struct WiFi: Decodable, Identifiable, Hashable {
        let ssid: String
        let rssi: Int
        let secure: Bool
        var id: String { ssid }
        /// 0 to 1, for the Wi-Fi symbol's bars.
        var strength: Double { min(1, max(0.2, Double(rssi + 90) / 40)) }
    }
    struct Info: Decodable {
        let version: String
        let networks: [WiFi]
        let savedSsid: String?
    }
    struct Test: Decodable {
        let state: String // idle, joining, joined, failed
        let error: String?
    }

    static func info(rescan: Bool = false) async throws -> Info {
        try JSONDecoder().decode(Info.self, from: await send("api/setup" + (rescan ? "?rescan=1" : ""), timeout: rescan ? 15 : 4))
    }

    /// Starts the player joining the home Wi-Fi; ask test() for the result.
    static func startTest(ssid: String, password: String) async throws -> Test {
        try JSONDecoder().decode(Test.self, from: await send("api/setup/wifi", form: ["wifi_ssid": ssid, "wifi_password": password]))
    }

    static func test() async throws -> Test {
        try JSONDecoder().decode(Test.self, from: await send("api/setup/wifi", timeout: 3))
    }

    /// Asks iOS to join the player's network. Throws if the person declines or iOS can't.
    static func joinPlayerNetwork() async throws {
        let configuration = NEHotspotConfiguration(ssid: playerNetwork)
        configuration.joinOnce = false // joinOnce drops the network when the app is in the background
        do {
            try await NEHotspotConfigurationManager.shared.apply(configuration)
        } catch let error as NSError where error.domain == NEHotspotConfigurationErrorDomain
                    && error.code == NEHotspotConfigurationError.alreadyAssociated.rawValue {
            return
        }
    }

    /// Forgets the player's network, so the phone goes back to the home Wi-Fi.
    static func leavePlayerNetwork() {
        NEHotspotConfigurationManager.shared.removeConfiguration(forSSID: playerNetwork)
    }

    private static func send(_ path: String, form: [String: String]? = nil, timeout: TimeInterval = 6) async throws -> Data {
        var request = URLRequest(url: URL(string: path, relativeTo: url)!)
        request.timeoutInterval = timeout
        if let form {
            request.httpMethod = "POST"
            request.setValue("application/x-www-form-urlencoded", forHTTPHeaderField: "Content-Type")
            request.httpBody = Data(form.map { "\($0.key)=\(formEncode($0.value))" }.joined(separator: "&").utf8)
        }
        let (data, response) = try await URLSession.shared.data(for: request)
        let status = (response as? HTTPURLResponse)?.statusCode ?? 0
        guard status == 200 else { throw LookupError.http("The player", status) }
        return data
    }
}

/// Setting up a new player from the app: join the player's own Wi-Fi, give it the home Wi-Fi
/// (the player tests the password before saving), find it again on the home Wi-Fi, choose
/// Roku or Google TV, then pick the TV (and pair a Google TV).
struct NewPlayerView: View {
    private enum Step: Equatable {
        case intro, connecting, manualJoin, wifi, testing, finding, notFound, tvKind, chooseTV(String), done
    }

    @ObservedObject private var player = Player.shared
    @Environment(\.dismiss) private var dismiss
    @State private var step = Step.intro
    @State private var networks: [SetupAPI.WiFi] = []
    @State private var chosen: SetupAPI.WiFi?
    @State private var otherName = ""
    @State private var password = ""
    @State private var problem: String?
    @State private var rescanning = false
    @State private var joinedPlayerNetwork = false
    @FocusState private var passwordFocused: Bool

    var body: some View {
        NavigationStack {
            content
                .navigationTitle(title)
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    if step != .done {
                        ToolbarItem(placement: .cancellationAction) {
                            Button("Cancel") { close() }
                        }
                    }
                }
        }
        .interactiveDismissDisabled(step != .intro && step != .done)
    }

    private var title: String {
        switch step {
        case .tvKind, .chooseTV: "Your TV"
        case .done: "All set"
        default: "New player"
        }
    }

    @ViewBuilder private var content: some View {
        switch step {
        case .intro:
            message(icon: "powerplug", title: "Plug in your player",
                    text: "Plug the player into power (if it isn't already) and wait about 20 seconds. Then this phone joins the player's own Wi-Fi to set it up.") {
                Button("Connect to the player") { Task { await connect() } }
                    .buttonStyle(.borderedProminent).controlSize(.large)
            }
        case .connecting:
            message(icon: nil, title: "Connecting to the player…",
                    text: "If iPhone asks to join “\(SetupAPI.playerNetwork)”, tap Join.") { EmptyView() }
        case .manualJoin:
            message(icon: "wifi", title: "Join the player's Wi-Fi",
                    text: "Open Settings → Wi-Fi on this phone and join **\(SetupAPI.playerNetwork)**. If a setup page pops up, close it. Then come back here.") {
                Button("I've joined it") { Task { await connect(manual: true) } }
                    .buttonStyle(.borderedProminent).controlSize(.large)
                Button("Open Settings") {
                    if let url = URL(string: UIApplication.openSettingsURLString) { UIApplication.shared.open(url) }
                }
            }
        case .wifi:
            wifiForm
        case .testing:
            message(icon: nil, title: "Joining \(chosen?.ssid ?? otherName)…",
                    text: "The player is checking the password. This takes up to 20 seconds.") { EmptyView() }
        case .finding:
            message(icon: nil, title: "Finding your player…",
                    text: "The player is restarting on your Wi-Fi, and this phone is going back to it too.") { EmptyView() }
        case .notFound:
            message(icon: "wifi.exclamationmark", title: "Can't find the player yet",
                    text: "Make sure this phone is back on your home Wi-Fi. If the password was wrong, the player brings back “\(SetupAPI.playerNetwork)” in about a minute so you can try again.") {
                Button("Look again") { Task { await find() } }
                    .buttonStyle(.borderedProminent).controlSize(.large)
                Button("Start over") { step = .intro }
            }
        case .tvKind:
            tvKindList
        case .chooseTV(let kind):
            ChooseTVView(kind: kind) { step = .done }
        case .done:
            message(icon: "checkmark.circle.fill", title: "Your player is ready",
                    text: "Tap a card on the player and it plays on \(player.setup?.tv.name ?? "your TV"). To play from your own Jellyfin or Plex, add it under Player settings.") {
                Button("Start making cards") { dismiss() }
                    .buttonStyle(.borderedProminent).controlSize(.large)
            }
        }
    }

    private func message<Actions: View>(icon: String?, title: String, text: String,
                                        @ViewBuilder actions: () -> Actions) -> some View {
        VStack(spacing: 18) {
            Spacer()
            if let icon {
                Image(systemName: icon).font(.system(size: 60)).foregroundStyle(icon.hasPrefix("checkmark") ? .green : .accentColor)
            } else {
                ProgressView().controlSize(.large)
            }
            Text(title).font(.title2.bold())
            Text(.init(text)).foregroundStyle(.secondary)
            if let problem { Text(problem).foregroundStyle(.red) }
            actions()
            Spacer()
            Spacer()
        }
        .multilineTextAlignment(.center)
        .padding(.horizontal, 28)
    }

    private var wifiForm: some View {
        Form {
            Section {
                ForEach(networks) { net in
                    Button {
                        chosen = net
                        password = ""
                        problem = nil
                        if net.secure { passwordFocused = true }
                    } label: {
                        HStack {
                            Text(net.ssid).foregroundStyle(.primary)
                            Spacer()
                            if net.secure { Image(systemName: "lock.fill").font(.caption).foregroundStyle(.secondary) }
                            Image(systemName: "wifi", variableValue: net.strength).foregroundStyle(.secondary)
                            if chosen == net { Image(systemName: "checkmark").foregroundStyle(.tint) }
                        }
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                }
                Button(rescanning ? "Looking…" : "Look again", systemImage: "arrow.clockwise") {
                    Task { await rescan() }
                }
                .disabled(rescanning)
            } header: {
                Text("Your home Wi-Fi")
            } footer: {
                Text("The player needs a 2.4 GHz network. Most home Wi-Fi has one; a name ending in “5G” usually doesn't.")
            }

            Section {
                if chosen == nil {
                    TextField("Other network name", text: $otherName)
                        .textInputAutocapitalization(.never).autocorrectionDisabled()
                }
                if chosen?.secure ?? true {
                    SecureField("Password", text: $password)
                        .focused($passwordFocused)
                        .onSubmit { Task { await test() } }
                }
                Button("Connect") { Task { await test() } }
                    .disabled(chosen == nil && otherName.trimmingCharacters(in: .whitespaces).isEmpty)
            } header: {
                Text(chosen.map { "Password for \($0.ssid)" } ?? "Not listed?")
            } footer: {
                VStack(alignment: .leading, spacing: 6) {
                    if let problem { Text(problem).foregroundStyle(.red) }
                    Text("Don't know the password? On this iPhone, open Settings → Wi-Fi, tap ⓘ next to your network, then tap Password to copy it.")
                }
            }
        }
    }

    private var tvKindList: some View {
        List {
            Section {
                ForEach(player.setup?.tvKinds ?? []) { kind in
                    Button {
                        step = .chooseTV(kind.id)
                    } label: {
                        HStack(spacing: 14) {
                            Image(systemName: "tv").font(.title2).foregroundStyle(kind.available ? Color.accentColor : .secondary)
                                .frame(width: 32)
                            Text(kind.name).font(.title3).foregroundStyle(kind.available ? .primary : .secondary)
                            Spacer()
                            if !kind.available { Text("Coming soon").font(.caption).foregroundStyle(.secondary) }
                        }
                        .padding(.vertical, 8)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .disabled(!kind.available)
                }
            } header: {
                Text("What kind of TV do you have?")
            } footer: {
                Text("Google TV includes TVs with Google TV built in (TCL, Sony, Hisense and others) and Chromecast with Google TV.")
            }
        }
    }

    // MARK: - Steps

    private func connect(manual: Bool = false) async {
        problem = nil
        step = .connecting
        if !manual {
            do {
                try await SetupAPI.joinPlayerNetwork()
                joinedPlayerNetwork = true
            } catch {
                step = .manualJoin // Declined, or the simulator: join by hand
                return
            }
        }
        // The phone takes a few seconds to get an address on the player's network
        for _ in 0..<12 {
            if let info = try? await SetupAPI.info() {
                networks = info.networks
                chosen = info.networks.first { $0.ssid == info.savedSsid }
                step = .wifi
                return
            }
            try? await Task.sleep(for: .seconds(1.5))
        }
        problem = "The player didn't answer. Check that it's plugged in and that this phone is on “\(SetupAPI.playerNetwork)”."
        step = .manualJoin
    }

    private func rescan() async {
        rescanning = true
        defer { rescanning = false }
        if let info = try? await SetupAPI.info(rescan: true), !info.networks.isEmpty { networks = info.networks }
    }

    private func test() async {
        let ssid = chosen?.ssid ?? otherName.trimmingCharacters(in: .whitespaces)
        guard !ssid.isEmpty else { return }
        problem = nil
        step = .testing
        do {
            var result = try await SetupAPI.startTest(ssid: ssid, password: password)
            // The player's network can drop for a moment while it joins; keep asking
            let deadline = Date().addingTimeInterval(40)
            while result.state == "joining", Date() < deadline {
                try? await Task.sleep(for: .seconds(1))
                if let latest = try? await SetupAPI.test() { result = latest }
            }
            switch result.state {
            case "joined":
                await find()
            case "failed":
                problem = result.error ?? "The player couldn't join \(ssid)."
                password = ""
                step = .wifi
            default:
                await find() // Lost touch with the player: it may already be restarting on the home Wi-Fi
            }
        } catch {
            problem = error.localizedDescription
            step = .wifi
        }
    }

    /// Back on the home Wi-Fi, waits for the restarted player to answer at nfc-player.local.
    private func find() async {
        problem = nil
        step = .finding
        if joinedPlayerNetwork {
            SetupAPI.leavePlayerNetwork()
            joinedPlayerNetwork = false
        }
        let deadline = Date().addingTimeInterval(90)
        while Date() < deadline {
            try? await Task.sleep(for: .seconds(3))
            await player.check()
            if let setup = player.setup {
                step = setup.tv.kind == nil || setup.tv.problem != nil ? .tvKind : .done
                return
            }
        }
        step = .notFound
    }

    private func close() {
        if joinedPlayerNetwork { SetupAPI.leavePlayerNetwork() }
        dismiss()
    }
}
