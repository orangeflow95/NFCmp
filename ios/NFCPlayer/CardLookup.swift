import Foundation

// Test lookup for card records: search TMDB, ask TMDB where the title streams
// in the US, then get each streaming service's own ID from Wikidata, looked up
// by the TMDB ID. TMDB doesn't carry streaming-service IDs itself.

struct TMDBTitle: Identifiable, Hashable {
    enum Kind: String {
        case movie, tv
    }

    let kind: Kind
    let tmdbID: Int
    let title: String
    let year: String?
    let posterPath: String?
    let overview: String

    var id: String { "\(kind.rawValue)-\(tmdbID)" }
    var kindName: String { kind == .movie ? "Movie" : "Show" }
    var posterURL: URL? { posterPath.flatMap { URL(string: "https://image.tmdb.org/t/p/w185\($0)") } }
}

/// A studio or production company on TMDB, for browsing its titles.
struct TMDBCompany: Decodable, Identifiable, Hashable {
    let id: Int
    let name: String
    let logoPath: String?
    let originCountry: String?

    var logoURL: URL? { logoPath.flatMap { URL(string: "https://image.tmdb.org/t/p/w185\($0)") } }

    /// Big studios, listed first: TMDB's company search ranks them below dozens of small namesakes
    /// ("disney" doesn't return Walt Disney Pictures in its first page). IDs checked against TMDB, Nov 2026.
    /// The aliases are parent companies, so searching "Disney" also finds Pixar and Marvel.
    private static let wellKnown: [(company: TMDBCompany, aliases: [String])] = [
        (.init(id: 2, name: "Walt Disney Pictures", logoPath: "/wdrCwmRnLFJhEoH8GSfymY85KHT.png", originCountry: "US"), []),
        (.init(id: 6125, name: "Walt Disney Animation Studios", logoPath: "/8bH86UPmMP8hlITzXV3XgV9eaAc.png", originCountry: "US"), []),
        (.init(id: 3, name: "Pixar", logoPath: "/1TjvGVDMYsj6JBxOAkUHpPEwLf7.png", originCountry: "US"), ["disney"]),
        (.init(id: 420, name: "Marvel Studios", logoPath: "/mIkZDuulwMPzESbzF9lg3rD8CcO.png", originCountry: "US"), ["disney"]),
        (.init(id: 1, name: "Lucasfilm Ltd.", logoPath: "/tlVSws0RvvtPBwViUyOFAO0vcQS.png", originCountry: "US"), ["disney", "star wars"]),
        (.init(id: 3475, name: "Disney Television Animation", logoPath: "/jTPNzDEn7eHmp3nEXEEtkHm6jLg.png", originCountry: "US"), []),
        (.init(id: 127928, name: "20th Century Studios", logoPath: "/h0rjX5vjW5r8yEnUBStFarjcLT4.png", originCountry: "US"), ["disney", "fox"]),
        (.init(id: 25, name: "20th Century Fox", logoPath: "/nM2MfoMqzJQRiSynsDabOtFKetD.png", originCountry: "US"), []),
        (.init(id: 521, name: "DreamWorks Animation", logoPath: "/3BPX5VGBov8SDqTV7wC1L1xShAS.png", originCountry: "US"), ["universal"]),
        (.init(id: 6704, name: "Illumination", logoPath: "/fOG2oY4m1YuYTQh4bMqqZkmgOAI.png", originCountry: "US"), ["universal"]),
        (.init(id: 33, name: "Universal Pictures", logoPath: "/8lvHyhjr8oUKOOy2dKXoALWKdp0.png", originCountry: "US"), []),
        (.init(id: 10342, name: "Studio Ghibli", logoPath: "/uFuxPEZRUcBTEiYIxjHJq62Vr77.png", originCountry: "JP"), ["ghibli"]),
        (.init(id: 174, name: "Warner Bros. Pictures", logoPath: "/zhD3hhtKB5qyv7ZeL4uLpNxgMVU.png", originCountry: "US"), ["warner brothers"]),
        (.init(id: 2785, name: "Warner Bros. Animation", logoPath: "/l5zW8jjmQOCx2dFmvnmbYmqoBmL.png", originCountry: "US"), ["warner brothers"]),
        (.init(id: 128064, name: "DC Films", logoPath: "/13F3Jf7EFAcREU0xzZqJnVnyGXu.png", originCountry: "US"), ["warner"]),
        (.init(id: 4, name: "Paramount Pictures", logoPath: "/jay6WcMgagAklUt7i9Euwj1pzTF.png", originCountry: "US"), []),
        (.init(id: 5, name: "Columbia Pictures", logoPath: "/71BqEFAF4V3qjjMPCpLuyJFB9A.png", originCountry: "US"), ["sony"]),
        (.init(id: 2251, name: "Sony Pictures Animation", logoPath: "/5ilV5mH3gxTEU7p5wjxptHvXkyr.png", originCountry: "US"), []),
        (.init(id: 11537, name: "LAIKA", logoPath: "/AgCkAk8EpUG9fTmK6mWcaJA2Zwh.png", originCountry: "US"), []),
        (.init(id: 297, name: "Aardman", logoPath: "/8ixoR3cvroUqNDLjaX6AZmJIdRY.png", originCountry: "GB"), []),
        (.init(id: 41077, name: "A24", logoPath: "/1ZXsGaFPgrgS6ZZGS37AqD5uU12.png", originCountry: "US"), []),
        (.init(id: 1632, name: "Lionsgate", logoPath: "/cisLn1YAUuptXVBa0xjq7ST9cH0.png", originCountry: "US"), []),
    ]

    /// TMDB's matches with the big studios moved to the front, then the rest with logos before those without.
    static func ranked(_ found: [TMDBCompany], for text: String) -> [TMDBCompany] {
        let query = text.lowercased().replacingOccurrences(of: "bros", with: "bros.")
        let words = text.lowercased().split(separator: " ").map(String.init)
        let big = query.count < 3 ? [] : wellKnown.filter { entry in
            let name = entry.company.name.lowercased()
            return name.contains(query) || words.allSatisfy(name.contains)
                || entry.aliases.contains { $0.hasPrefix(text.lowercased()) || text.lowercased().hasPrefix($0) }
        }.map(\.company)
        let ids = Set(big.map(\.id))
        let rest = found.filter { !ids.contains($0.id) }
        return big + rest.filter { $0.logoPath != nil } + rest.filter { $0.logoPath == nil }
    }
}

/// A streaming service a card can point at. `svc` matches the card format in CLAUDE.md's roadmap.
struct StreamingService {
    let svc: String
    let name: String
    let movieProperty: String // Wikidata property holding the service's movie ID
    let showProperty: String  // ...and its show ID
    let providerPrefixes: [String] // TMDB provider names, lowercased
    var idPrefix: String? = nil    // Removed from Wikidata's value to get the card's ID

    static let all = [
        StreamingService(svc: "netflix", name: "Netflix", movieProperty: "P1874", showProperty: "P1874", providerPrefixes: ["netflix"]),
        // P13902 "Disney+ browse ID" (entity-<uuid>) is the ID Disney+ share links carry and both TVs play
        // (Google TV: disneyplus.com/play/<uuid>). The older P7595/P7596 codes don't play.
        StreamingService(svc: "disney", name: "Disney+", movieProperty: "P13902", showProperty: "P13902", providerPrefixes: ["disney"], idPrefix: "entity-"),
        StreamingService(svc: "hulu", name: "Hulu", movieProperty: "P6466", showProperty: "P6467", providerPrefixes: ["hulu"]),
        StreamingService(svc: "prime", name: "Prime Video", movieProperty: "P8055", showProperty: "P8055", providerPrefixes: ["amazon prime video"]),
        StreamingService(svc: "appletv", name: "Apple TV", movieProperty: "P9586", showProperty: "P9751", providerPrefixes: ["apple tv"]),
        StreamingService(svc: "max", name: "Max", movieProperty: "P8298", showProperty: "P8298", providerPrefixes: ["max", "hbo max"]),
    ]

    func property(for kind: TMDBTitle.Kind) -> String {
        kind == .movie ? movieProperty : showProperty
    }

    func isProvider(_ providerName: String) -> Bool {
        let name = providerName.lowercased()
        return providerPrefixes.contains { name.hasPrefix($0) }
    }
}

/// A movie or show on the user's own media server, from the player's /library search.
struct LibraryItem: Decodable, Identifiable, Hashable {
    let id: String
    let title: String
    let year: Int?
    let kind: String // "movie" or "tv"
    let tmdb: String?
    let poster: String?

    var tmdbKind: TMDBTitle.Kind { kind == "tv" ? .tv : .movie }
    var kindName: String { kind == "tv" ? "Show" : "Movie" }
    var posterURL: URL? { poster.flatMap(URL.init(string:)) }
}

/// One way to write the card: a service, its IDs for the title, and whether it can play it.
struct CardCandidate: Identifiable {
    let svc: String
    let name: String
    let contentIDs: [String]
    let available: Bool
    let availableText: String

    var id: String { svc }

    func records(title: String, kind: TMDBTitle.Kind) -> [String] {
        let type = kind == .movie ? "movie" : "show"
        let name = title.replacingOccurrences(of: ";", with: ",")
        return contentIDs.map { "v1;svc=\(svc);type=\(type);id=\($0);t=\(name)" }
    }
}

enum LookupError: LocalizedError {
    case badKey
    case busy
    case http(String, Int)
    case player(String)

    var errorDescription: String? {
        switch self {
        case .badKey: return "TMDB didn't accept that key. Check it under Settings → API on themoviedb.org."
        case .busy: return "Too many searches at once. Try again in a minute."
        case .http(let site, let code): return "\(site) answered \(code)."
        case .player(let message): return "The player couldn't search your library: \(message)"
        }
    }
}

struct TMDB {
    /// The NFCMP relay (`relay/` in the repo): it holds the TMDB key, so the app doesn't have to.
    /// `-tmdbRelay http://localhost:8787` points it at `wrangler dev` for testing.
    static var relay: String {
        UserDefaults.standard.string(forKey: "tmdbRelay") ?? "https://nfcmp.pages.dev"
    }

    /// A developer's own TMDB key, set with the `-tmdbDevKey` launch argument; empty means use the relay.
    var key = UserDefaults.standard.string(forKey: "tmdbDevKey") ?? ""

    /// Through the relay, or straight to TMDB with `key`: a v3 API key or a v4 read access token (starts with "eyJ").
    private func get(_ path: String, _ query: [URLQueryItem] = []) async throws -> Data {
        let direct = !key.isEmpty
        var components = URLComponents(string: (direct ? "https://api.themoviedb.org" : Self.relay) + "/3" + path)!
        var items = query
        let usesToken = key.hasPrefix("eyJ")
        if direct, !usesToken { items.append(URLQueryItem(name: "api_key", value: key)) }
        components.queryItems = items
        var request = URLRequest(url: components.url!)
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        if direct, usesToken { request.setValue("Bearer \(key)", forHTTPHeaderField: "Authorization") }
        let (data, response) = try await URLSession.shared.data(for: request)
        let status = (response as? HTTPURLResponse)?.statusCode ?? 0
        if status == 401, direct { throw LookupError.badKey }
        if status == 429 { throw LookupError.busy }
        guard status == 200 else { throw LookupError.http("TMDB", status) }
        return data
    }

    private static let decoder: JSONDecoder = {
        let decoder = JSONDecoder()
        decoder.keyDecodingStrategy = .convertFromSnakeCase
        return decoder
    }()

    func search(_ text: String) async throws -> [TMDBTitle] {
        struct Response: Decodable { let results: [Item] }
        struct Item: Decodable {
            let id: Int
            let mediaType: String
            let title: String?
            let name: String?
            let releaseDate: String?
            let firstAirDate: String?
            let posterPath: String?
            let overview: String?
        }
        let data = try await get("/search/multi", [
            URLQueryItem(name: "query", value: text),
            URLQueryItem(name: "include_adult", value: "false"),
        ])
        return try Self.decoder.decode(Response.self, from: data).results.compactMap { item in
            guard let kind = TMDBTitle.Kind(rawValue: item.mediaType) else { return nil } // Skip people
            let date = item.releaseDate ?? item.firstAirDate ?? ""
            return TMDBTitle(kind: kind, tmdbID: item.id, title: item.title ?? item.name ?? "Untitled",
                             year: date.count >= 4 ? String(date.prefix(4)) : nil,
                             posterPath: item.posterPath, overview: item.overview ?? "")
        }
    }

    /// Studios and production companies matching the text, e.g. "Disney" → Walt Disney Pictures, Pixar, ...
    func searchCompanies(_ text: String) async throws -> [TMDBCompany] {
        struct Response: Decodable { let results: [TMDBCompany] }
        let data = try await get("/search/company", [URLQueryItem(name: "query", value: text)])
        return try Self.decoder.decode(Response.self, from: data).results
    }

    /// One page of a studio's movies or shows, most popular first. Returns the titles and the page count.
    func titles(from company: TMDBCompany, kind: TMDBTitle.Kind, page: Int) async throws -> (titles: [TMDBTitle], pages: Int) {
        struct Response: Decodable { let results: [Item]; let totalPages: Int }
        struct Item: Decodable {
            let id: Int
            let title: String?
            let name: String?
            let releaseDate: String?
            let firstAirDate: String?
            let posterPath: String?
            let overview: String?
        }
        let data = try await get("/discover/\(kind.rawValue)", [
            URLQueryItem(name: "with_companies", value: String(company.id)),
            URLQueryItem(name: "sort_by", value: "popularity.desc"),
            URLQueryItem(name: "include_adult", value: "false"),
            URLQueryItem(name: "page", value: String(page)),
        ])
        let response = try Self.decoder.decode(Response.self, from: data)
        let titles = response.results.map { item in
            let date = item.releaseDate ?? item.firstAirDate ?? ""
            return TMDBTitle(kind: kind, tmdbID: item.id, title: item.title ?? item.name ?? "Untitled",
                             year: date.count >= 4 ? String(date.prefix(4)) : nil,
                             posterPath: item.posterPath, overview: item.overview ?? "")
        }
        return (titles, response.totalPages)
    }

    /// Names of the services that stream the title in the US (subscription, free or with ads).
    func usProviders(for title: TMDBTitle) async throws -> [String] {
        struct Response: Decodable { let results: [String: Country] }
        struct Country: Decodable { let flatrate: [Provider]?; let free: [Provider]?; let ads: [Provider]? }
        struct Provider: Decodable { let providerName: String }
        let data = try await get("/\(title.kind.rawValue)/\(title.tmdbID)/watch/providers")
        guard let us = try Self.decoder.decode(Response.self, from: data).results["US"] else { return [] }
        let names = (us.flatrate ?? []) + (us.free ?? []) + (us.ads ?? [])
        var unique: [String] = []
        for name in names.map(\.providerName) where !unique.contains(name) { unique.append(name) }
        return unique
    }
}

enum Wikidata {
    /// The streaming-service IDs Wikidata has for the title, by service property.
    static func serviceIDs(for title: TMDBTitle) async throws -> [String: [String]] {
        let tmdbProperty = title.kind == .movie ? "P4947" : "P4983"
        let properties = Array(Set(StreamingService.all.map { $0.property(for: title.kind) })).sorted()
        let optionals = properties.map { "OPTIONAL { ?item wdt:\($0) ?\($0) }" }.joined(separator: " ")
        let query = "SELECT * WHERE { ?item wdt:\(tmdbProperty) \"\(title.tmdbID)\" . \(optionals) } LIMIT 50"

        var components = URLComponents(string: "https://query.wikidata.org/sparql")!
        components.queryItems = [URLQueryItem(name: "query", value: query), URLQueryItem(name: "format", value: "json")]
        var request = URLRequest(url: components.url!)
        request.setValue("NFCPlayer/0.1 (card lookup test)", forHTTPHeaderField: "User-Agent") // Wikidata asks for one
        let (data, response) = try await URLSession.shared.data(for: request)
        let status = (response as? HTTPURLResponse)?.statusCode ?? 0
        guard status == 200 else { throw LookupError.http("Wikidata", status) }

        struct Response: Decodable { let results: Results }
        struct Results: Decodable { let bindings: [[String: Value]] }
        struct Value: Decodable { let value: String }
        var ids: [String: [String]] = [:]
        for row in try JSONDecoder().decode(Response.self, from: data).results.bindings {
            for property in properties {
                if let value = row[property]?.value, !(ids[property] ?? []).contains(value) {
                    ids[property, default: []].append(value)
                }
            }
        }
        return ids
    }
}

enum CardLookup {
    /// Every service that either streams the title or has an ID for it, best matches first.
    static func candidates(for title: TMDBTitle) async throws -> (candidates: [CardCandidate], providers: [String]) {
        async let providers = TMDB().usProviders(for: title)
        async let ids = Wikidata.serviceIDs(for: title)
        let (providerNames, serviceIDs) = try await (providers, ids)
        let candidates = StreamingService.all.compactMap { service -> CardCandidate? in
            let found = (serviceIDs[service.property(for: title.kind)] ?? []).map { id in
                if let prefix = service.idPrefix, id.hasPrefix(prefix) { return String(id.dropFirst(prefix.count)) }
                return id
            }
            let streams = providerNames.contains(where: service.isProvider)
            guard streams || !found.isEmpty else { return nil }
            return CardCandidate(svc: service.svc, name: service.name, contentIDs: found, available: streams,
                                 availableText: streams ? "Streams here" : "Not in the US")
        }
        let ranked = candidates.sorted { a, b in
            let score = { (c: CardCandidate) in (c.available ? 2 : 0) + (c.contentIDs.isEmpty ? 0 : 1) }
            return score(a) > score(b)
        }
        return (ranked, providerNames)
    }
}

/// The user's own media server, searched through the player, which holds the sign-in.
enum PlayerLibrary {
    /// Returns nil when the player has no media server signed in.
    static func search(_ text: String) async throws -> (server: String, items: [LibraryItem])? {
        var components = URLComponents(url: Player.url.appendingPathComponent("library"), resolvingAgainstBaseURL: false)!
        components.queryItems = [URLQueryItem(name: "q", value: text)]
        var request = URLRequest(url: components.url!)
        request.timeoutInterval = 15 // The player asks the media server in turn
        let (data, response) = try await URLSession.shared.data(for: request)
        let status = (response as? HTTPURLResponse)?.statusCode ?? 0
        guard status == 200 else { throw LookupError.http("The player", status) }

        struct Response: Decodable { let server: String?; let items: [LibraryItem]; let error: String? }
        let result = try JSONDecoder().decode(Response.self, from: data)
        if let error = result.error { throw LookupError.player(error) }
        guard let server = result.server else { return nil }
        return (server, result.items)
    }

    static func serverName(_ server: String) -> String {
        server == "plex" ? "Plex" : "Jellyfin"
    }
}
