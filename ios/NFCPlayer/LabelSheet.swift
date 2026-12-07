import SwiftUI
import UIKit

// Poster labels for the printed cartridges (hardware/nfcmp_cartridge.scad).
// Titles are queued from their card options, then printed onto Avery 5395
// sheets: US Letter, 8 labels of 3-3/8 x 2-1/3 in, 2 across and 4 down.
// The labels are landscape on the sheet, so each poster is turned a quarter turn.

/// One queued label.
struct PosterLabel: Codable, Identifiable, Hashable {
    var id = UUID()
    var title: String
    var year: String?
    var posterURL: URL?
}

/// The titles waiting to be printed, kept between launches.
@MainActor
final class LabelQueue: ObservableObject {
    static let shared = LabelQueue()
    private static let key = "labelQueue"

    @Published var labels: [PosterLabel] {
        didSet {
            UserDefaults.standard.set(try? JSONEncoder().encode(labels), forKey: Self.key)
        }
    }

    private init() {
        labels = UserDefaults.standard.data(forKey: Self.key)
            .flatMap { try? JSONDecoder().decode([PosterLabel].self, from: $0) } ?? []
    }

    func index(of title: String, year: String?) -> Int? {
        labels.firstIndex { $0.title == title && $0.year == year }
    }

    func add(title: String, year: String?, posterURL: URL?) {
        labels.append(PosterLabel(title: title, year: year, posterURL: Self.printable(posterURL)))
    }

    /// The poster at print size: TMDB's w780 (about 345 dpi on the label), or a bigger Jellyfin image.
    static func printable(_ url: URL?) -> URL? {
        guard let url else { return nil }
        var text = url.absoluteString
        if text.contains("image.tmdb.org/t/p/") {
            text = text.replacingOccurrences(of: #"/t/p/w\d+/"#, with: "/t/p/w780/", options: .regularExpression)
        }
        text = text.replacingOccurrences(of: "maxHeight=300", with: "maxHeight=1200")
        return URL(string: text)
    }
}

/// Where the labels are on an Avery 5395 sheet, in points (1/72 in).
enum Avery5395 {
    static let page = CGSize(width: 8.5 * 72, height: 11 * 72)
    static let label = CGSize(width: 3.375 * 72, height: 2.3333 * 72)
    static let margin = CGPoint(x: 0.6875 * 72, y: 0.55 * 72)
    static let pitch = CGSize(width: (3.375 + 0.375) * 72, height: (2.3333 + 0.19) * 72)
    static let perSheet = 8
    static let cornerRadius: CGFloat = 0.125 * 72

    /// Slot 0...7, left to right, then top to bottom.
    static func rect(_ slot: Int) -> CGRect {
        CGRect(x: margin.x + CGFloat(slot % 2) * pitch.width,
               y: margin.y + CGFloat(slot / 2) * pitch.height,
               width: label.width, height: label.height)
    }
}

/// What goes on each page, drawn the same way for the preview, the PDF and the printer.
struct LabelLayout {
    var labels: [PosterLabel]
    var images: [UUID: UIImage]
    var start = 0                 // First free slot on the first sheet
    var nudge = CGSize.zero       // Printer alignment, in points
    var testSheet = false         // Outlines and numbers only
    var preview = false           // Faint outlines and greyed-out used labels

    var pageCount: Int {
        testSheet || labels.isEmpty ? 1 : (start + labels.count + Avery5395.perSheet - 1) / Avery5395.perSheet
    }

    func draw(page: Int, in ctx: CGContext) {
        if preview {
            for slot in 0..<Avery5395.perSheet {
                let path = UIBezierPath(roundedRect: Avery5395.rect(slot), cornerRadius: Avery5395.cornerRadius)
                (page == 0 && slot < start ? UIColor.systemGray4 : UIColor.systemGray6).setFill()
                path.fill()
            }
        }
        if testSheet {
            drawTestSheet(in: ctx)
            return
        }
        for (i, label) in labels.enumerated() {
            let n = start + i
            guard n / Avery5395.perSheet == page else { continue }
            let r = Avery5395.rect(n % Avery5395.perSheet).offsetBy(dx: nudge.width, dy: nudge.height)
            drawLabel(label, image: images[label.id], in: r, ctx: ctx)
        }
    }

    private func drawLabel(_ label: PosterLabel, image: UIImage?, in r: CGRect, ctx: CGContext) {
        ctx.saveGState()
        // A little bleed past the edge, so a slightly off printer leaves no white sliver;
        // the gaps between labels are wider than this
        let bleed: CGFloat = 3
        let area = r.insetBy(dx: -bleed, dy: -bleed)
        ctx.clip(to: area)
        // Turn the poster a quarter turn: its top goes to the label's left edge
        ctx.translateBy(x: r.midX, y: r.midY)
        ctx.rotate(by: -.pi / 2)
        let frame = CGRect(x: -area.height / 2, y: -area.width / 2, width: area.height, height: area.width)
        if let image, image.size.width > 0, image.size.height > 0 {
            let scale = max(frame.width / image.size.width, frame.height / image.size.height)
            let size = CGSize(width: image.size.width * scale, height: image.size.height * scale)
            image.draw(in: CGRect(x: -size.width / 2, y: -size.height / 2, width: size.width, height: size.height))
        } else {
            // No poster: the title on a dark card
            UIColor(white: 0.12, alpha: 1).setFill()
            ctx.fill(frame)
            let style = NSMutableParagraphStyle()
            style.alignment = .center
            let text = NSMutableAttributedString(string: label.title, attributes: [
                .font: UIFont.systemFont(ofSize: 20, weight: .heavy),
                .foregroundColor: UIColor.white, .paragraphStyle: style,
            ])
            if let year = label.year {
                text.append(NSAttributedString(string: "\n\(year)", attributes: [
                    .font: UIFont.systemFont(ofSize: 13, weight: .medium),
                    .foregroundColor: UIColor(white: 0.75, alpha: 1), .paragraphStyle: style,
                ]))
            }
            let box = frame.insetBy(dx: 14, dy: 14)
            let height = text.boundingRect(with: box.size, options: .usesLineFragmentOrigin, context: nil).height
            text.draw(with: CGRect(x: box.minX, y: box.midY - height / 2, width: box.width, height: height),
                      options: .usesLineFragmentOrigin, context: nil)
        }
        ctx.restoreGState()
    }

    private func drawTestSheet(in ctx: CGContext) {
        for slot in 0..<Avery5395.perSheet {
            let r = Avery5395.rect(slot).offsetBy(dx: nudge.width, dy: nudge.height)
            let path = UIBezierPath(roundedRect: r, cornerRadius: Avery5395.cornerRadius)
            path.lineWidth = 0.5
            UIColor.black.setStroke()
            path.stroke()
            ctx.setLineWidth(0.5)
            ctx.move(to: CGPoint(x: r.midX - 10, y: r.midY)); ctx.addLine(to: CGPoint(x: r.midX + 10, y: r.midY))
            ctx.move(to: CGPoint(x: r.midX, y: r.midY - 10)); ctx.addLine(to: CGPoint(x: r.midX, y: r.midY + 10))
            ctx.strokePath()
            NSAttributedString(string: "\(slot + 1)", attributes: [.font: UIFont.systemFont(ofSize: 11)])
                .draw(at: CGPoint(x: r.minX + 8, y: r.minY + 6))
        }
    }

    // MARK: Output

    func pdf() -> Data {
        UIGraphicsPDFRenderer(bounds: CGRect(origin: .zero, size: Avery5395.page)).pdfData { pdf in
            for page in 0..<pageCount {
                pdf.beginPage()
                draw(page: page, in: pdf.cgContext)
            }
        }
    }

    func previewImage(page: Int, width: CGFloat) -> UIImage {
        let scale = width / Avery5395.page.width
        let size = CGSize(width: width, height: Avery5395.page.height * scale)
        return UIGraphicsImageRenderer(size: size).image { image in
            UIColor.white.setFill()
            image.fill(CGRect(origin: .zero, size: size))
            image.cgContext.scaleBy(x: scale, y: scale)
            draw(page: page, in: image.cgContext)
        }
    }

    /// Prints at full size. A PDF handed to AirPrint is shrunk to the printer's printable area,
    /// which would miss the labels, so this draws each page itself in paper coordinates.
    @MainActor
    func print(jobName: String, completion: @escaping (Bool) -> Void) {
        let info = UIPrintInfo.printInfo()
        info.outputType = .general
        info.jobName = jobName
        info.duplex = .none
        let controller = UIPrintInteractionController.shared
        controller.printInfo = info
        controller.printPageRenderer = LabelPrintRenderer(layout: self)
        controller.delegate = LetterPaper.shared
        controller.present(animated: true) { _, completed, _ in completion(completed) }
    }

    /// Download the posters, in parallel.
    static func loadImages(for labels: [PosterLabel]) async -> [UUID: UIImage] {
        await withTaskGroup(of: (UUID, UIImage?).self) { group in
            for label in labels {
                group.addTask {
                    guard let url = label.posterURL,
                          let (data, _) = try? await URLSession.shared.data(from: url) else { return (label.id, nil) }
                    return (label.id, UIImage(data: data))
                }
            }
            var images: [UUID: UIImage] = [:]
            for await (id, image) in group { images[id] = image }
            return images
        }
    }
}

private final class LabelPrintRenderer: UIPrintPageRenderer {
    let layout: LabelLayout
    init(layout: LabelLayout) { self.layout = layout }
    override var numberOfPages: Int { layout.pageCount }
    override func drawPage(at pageIndex: Int, in printableRect: CGRect) {
        // The context's origin is the paper's top-left corner
        guard let ctx = UIGraphicsGetCurrentContext() else { return }
        layout.draw(page: pageIndex, in: ctx)
    }
}

/// Asks the printer for US Letter, the size of the label sheets.
private final class LetterPaper: NSObject, UIPrintInteractionControllerDelegate {
    static let shared = LetterPaper()
    func printInteractionController(_ controller: UIPrintInteractionController, choosePaper paperList: [UIPrintPaper]) -> UIPrintPaper {
        UIPrintPaper.bestPaper(forPageSize: Avery5395.page, withPapersFrom: paperList)
    }
}

// MARK: - Views

/// On a title's card options: add its poster to the label sheet, or take it off.
struct AddLabelButton: View {
    let title: String
    let year: String?
    let posterURL: URL?
    @ObservedObject private var queue = LabelQueue.shared

    var body: some View {
        if let index = queue.index(of: title, year: year) {
            Button("Remove from label sheet", systemImage: "minus.circle", role: .destructive) {
                queue.labels.remove(at: index)
            }
        } else {
            Button("Add poster to label sheet", systemImage: "printer") {
                queue.add(title: title, year: year, posterURL: posterURL)
            }
        }
    }
}

/// The queued labels: preview the sheets, line up the printer, print.
struct LabelSheetView: View {
    @ObservedObject private var queue = LabelQueue.shared
    @Environment(\.dismiss) private var dismiss
    @AppStorage("labelStart") private var startNumber = 1     // 1...8, the first free label on the sheet
    @AppStorage("labelNudgeX") private var nudgeX = 0.0       // mm, + moves right
    @AppStorage("labelNudgeY") private var nudgeY = 0.0       // mm, + moves down
    @State private var images: [UUID: UIImage] = [:]
    @State private var loading = false
    @State private var askToClear = false
    @State private var pdfURL: URL?

    private var layout: LabelLayout {
        LabelLayout(labels: queue.labels, images: images, start: startNumber - 1,
                    nudge: CGSize(width: nudgeX * 72 / 25.4, height: nudgeY * 72 / 25.4))
    }

    var body: some View {
        NavigationStack {
            List {
                if queue.labels.isEmpty {
                    Section {
                        Text("No labels yet. Open a title and tap Add poster to label sheet.")
                            .foregroundStyle(.secondary)
                    }
                } else {
                    Section {
                        Group {
                            if layout.pageCount == 1 {
                                sheetPreview(page: 0).frame(maxWidth: .infinity)
                            } else {
                                ScrollView(.horizontal) {
                                    HStack(spacing: 12) {
                                        ForEach(0..<layout.pageCount, id: \.self) { sheetPreview(page: $0) }
                                    }
                                }
                            }
                        }
                        .padding(.vertical, 4)
                        .overlay { if loading { ProgressView() } }
                    } footer: {
                        Text("\(queue.labels.count) label\(queue.labels.count == 1 ? "" : "s") on \(layout.pageCount) Avery 5395 sheet\(layout.pageCount == 1 ? "" : "s"). Posters from TMDB.")
                    }

                    Section("Labels") {
                        ForEach(queue.labels) { label in
                            HStack(spacing: 12) {
                                Group {
                                    if let image = images[label.id] {
                                        Image(uiImage: image).resizable().scaledToFill()
                                    } else {
                                        Color(.systemGray5)
                                    }
                                }
                                .frame(width: 34, height: 50)
                                .clipShape(RoundedRectangle(cornerRadius: 4))
                                VStack(alignment: .leading) {
                                    Text(label.title)
                                    if let year = label.year { Text(year).font(.caption).foregroundStyle(.secondary) }
                                }
                            }
                        }
                        .onDelete { queue.labels.remove(atOffsets: $0) }
                        .onMove { queue.labels.move(fromOffsets: $0, toOffset: $1) }
                    }
                }

                Section {
                    Stepper("Start at label \(startNumber)", value: $startNumber, in: 1...Avery5395.perSheet)
                } footer: {
                    Text("For a sheet that's partly used, start at the first label still on it. Labels count left to right, then down.")
                }

                Section {
                    Stepper(String(format: "Move right %+.1f mm", nudgeX), value: $nudgeX, in: -5...5, step: 0.5)
                    Stepper(String(format: "Move down %+.1f mm", nudgeY), value: $nudgeY, in: -5...5, step: 0.5)
                    Button("Print a test sheet", systemImage: "square.dashed") {
                        var test = layout
                        test.testSheet = true
                        test.print(jobName: "NFCMP label test") { _ in }
                    }
                } header: {
                    Text("Printer alignment")
                } footer: {
                    Text("Print the test sheet on plain paper and hold it over a label sheet against a window. If the outlines are off, move them and print again.")
                }
            }
            .navigationTitle("Label sheet")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Done") { dismiss() }
                }
                ToolbarItemGroup(placement: .primaryAction) {
                    if let pdfURL {
                        ShareLink(item: pdfURL) { Image(systemName: "square.and.arrow.up") }
                            .accessibilityLabel("Share PDF")
                    }
                    Button("Print", systemImage: "printer") {
                        layout.print(jobName: "NFCMP labels") { completed in
                            if completed { askToClear = true }
                        }
                    }
                    .disabled(queue.labels.isEmpty || loading)
                }
            }
            .confirmationDialog("Printed. Clear these labels from the list?", isPresented: $askToClear, titleVisibility: .visible) {
                Button("Clear labels", role: .destructive) {
                    // The next print starts on a fresh sheet, after whatever was left on this one
                    let used = (startNumber - 1 + queue.labels.count) % Avery5395.perSheet
                    startNumber = used + 1
                    queue.labels.removeAll()
                }
                Button("Keep them", role: .cancel) {}
            }
            .task(id: queue.labels) {
                let missing = queue.labels.filter { images[$0.id] == nil }
                if !missing.isEmpty {
                    loading = true
                    images.merge(await LabelLayout.loadImages(for: missing)) { $1 }
                    loading = false
                }
                writePDF()
            }
            .onChange(of: startNumber) { writePDF() }
            .onChange(of: nudgeX) { writePDF() }
            .onChange(of: nudgeY) { writePDF() }
        }
    }

    private func sheetPreview(page: Int) -> some View {
        var shown = layout
        shown.preview = true
        return Image(uiImage: shown.previewImage(page: page, width: 220))
            .border(Color(.separator))
            .accessibilityLabel("Sheet \(page + 1)")
    }

    /// The PDF for Share, for printing from a computer: print it at 100% (actual size), not "fit to page".
    private func writePDF() {
        guard !queue.labels.isEmpty else { pdfURL = nil; return }
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("NFCMP labels.pdf")
        do {
            try layout.pdf().write(to: url)
            pdfURL = url
        } catch {
            pdfURL = nil
        }
    }
}
