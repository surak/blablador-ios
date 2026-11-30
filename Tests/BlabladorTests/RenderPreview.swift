import SwiftUI
import XCTest
@testable import BlabladorCore

/// Renders views to PNG for a look (RENDER_DIR=… swift test --filter RenderPreview).
@MainActor
final class RenderPreview: XCTestCase {
    /// A real window is needed for anything with a ScrollView in it (tables among them): ImageRenderer, and a
    /// hosting view on its own, leave a scroll view's content blank.
    func saveInWindow<V: View>(_ view: V, _ name: String, size: CGSize, dir: String) {
        let window = NSWindow(contentRect: CGRect(origin: .zero, size: size),
                              styleMask: [.titled], backing: .buffered, defer: false)
        window.appearance = NSAppearance(named: .darkAqua)
        window.contentView = NSHostingView(rootView: view.frame(width: size.width, height: size.height)
            .background(Color(white: 0.12)).environment(\.colorScheme, .dark))
        window.orderFront(nil)
        RunLoop.current.run(until: Date().addingTimeInterval(0.6))
        window.contentView?.layoutSubtreeIfNeeded()
        window.displayIfNeeded()
        RunLoop.current.run(until: Date().addingTimeInterval(0.2))
        if let content = window.contentView, let rep = content.bitmapImageRepForCachingDisplay(in: content.bounds) {
            content.cacheDisplay(in: content.bounds, to: rep)
            try? rep.representation(using: .png, properties: [:])?
                .write(to: URL(fileURLWithPath: dir).appendingPathComponent(name + ".png"))
        }
        window.orderOut(nil)
    }

    func testRender() throws {
        guard let dir = ProcessInfo.processInfo.environment["RENDER_DIR"] else { throw XCTSkip("Set RENDER_DIR") }
        func save<V: View>(_ view: V, _ name: String, size: CGSize) {
            let renderer = ImageRenderer(content: view.frame(width: size.width, height: size.height).background(Color(white: 0.12)).environment(\.colorScheme, .dark))
            renderer.scale = 2
            if let image = renderer.nsImage, let tiff = image.tiffRepresentation, let rep = NSBitmapImageRep(data: tiff),
               let png = rep.representation(using: .png, properties: [:]) {
                try? png.write(to: URL(fileURLWithPath: dir).appendingPathComponent(name + ".png"))
            }
        }
        save(VoiceConversationView().environmentObject(ChatStore()), "talk-short", size: CGSize(width: 440, height: 400))
        save(VoiceConversationView().environmentObject(ChatStore()), "talk-tall", size: CGSize(width: 460, height: 640))
        let release = WhatsNew.releases[0]
        save(VStack(alignment: .leading, spacing: 22) {
            Text("What's new in Blablador \(release.version)").font(.system(size: 28, weight: .semibold)).foregroundStyle(Theme.gradient)
            ForEach(release.items) { item in
                HStack(alignment: .top, spacing: 14) {
                    ToolIcon(name: item.icon, size: 26).font(.title2).foregroundStyle(Theme.gradient).frame(width: 34)
                    VStack(alignment: .leading, spacing: 4) {
                        Text(item.title).font(.headline)
                        Text(item.text).font(.subheadline).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
                        if item.tryIt != nil { Label("Try it", systemImage: "arrow.right.circle.fill").font(.subheadline.weight(.semibold)).foregroundStyle(Theme.gradient) }
                    }
                }
            }
            Spacer()
            Text("Continue").font(.body.weight(.semibold)).frame(maxWidth: .infinity, minHeight: 48).foregroundStyle(.white).background(Theme.gradient, in: RoundedRectangle(cornerRadius: 14))
        }.padding(24), "whatsnew", size: CGSize(width: 420, height: 760))
        let sample = """
        # What's new at Forschungszentrum Jülich
        *fz-juelich.de, as of 31 October 2026*

        ## This week's news

        ### Fast but accurate: a new speed record for quantum gates
        Researchers from Jülich, Aachen and Cologne performed a single-qubit operation in just **6.8 nanoseconds** with **more than 99.98 % accuracy**. Published in *Nature Communications*. [27][29][30]

        ### Jülich at European Hydrogen Week
        Jülich presented itself at the hydrogen trade fair in Brussels (26–28 October). [1]

        > Hettwer received the 2026 KlarText Prize for her article on brain development.

        ---

        - First point
        - Second point [2]
        """
        save(MarkdownText(text: sample).padding(), "markdown", size: CGSize(width: 620, height: 700))
        let doc = """
        This one is **the statutes (*estatuto*) of a Brazilian motorcycle club — “Steel Goose Moto Group”** — written in Portuguese. Here's the gist:

        **What it legally is (Cap. I)**
        - A non-profit civil association, "social and recreational", founded **7 September 1992** in Conselheiro Lafaiete, Minas Gerais; unlimited duration, unlimited members, **not registered with any official body**.
        - It's deliberately **undemocratic by design**: no obligation to hold assemblies or elections.
          - The **Founding President is "sovereign"** in choosing directors.
        - Objectives: bring bikers together, organise rides and events, promote safe riding.

        **Structure**
        1. Local units called **“Facções”** (factions), each with its own board.
        2. Central administration (Cap. III): President, Vice-President, National Director.
        """
        save(MarkdownText(text: doc).padding(), "markdown2", size: CGSize(width: 1100, height: 620))
        let store = ChatStore()
        let panel = ToolsPanelContent(imageMode: .constant(false), videoMode: .constant(true), speechMode: .constant(false)) { _ in }
            .environmentObject(store)
        save(panel, "panel", size: CGSize(width: 440, height: 1200))
        var plan = [PlanItem(text: "Search recent HPC news", status: .done), PlanItem(text: "Read the three best articles", status: .active), PlanItem(text: "Write the summary")]
        plan[0].status = .done
        save(VStack(alignment: .leading, spacing: 12) {
            PlanCard(items: plan)
            MentionChips(mentions: Array(MentionCatalog.tools.prefix(3))) { _ in }
            MentionSuggestions(query: "") { _ in }
        }.padding(), "parts", size: CGSize(width: 440, height: 600))
        // Tables at phone and Mac width: every column has to be on screen and wrap inside it.
        let table = """
        ## Comparison

        | Model | Context | Best for |
        |:------|:-------:|---------:|
        | DeepSeek V4.1 Flash | 128k | Fast chat, coding and long documents in many languages |
        | Kimi K3.1 Pro | 1M | Very large code bases and 3D modelling work |
        | Qwen 3.8 27B | 128k | General help with images and video |
        | alias-fast | small | Titles, summaries and tiny single-step jobs |

        The third column is the one that grows.
        """
        saveInWindow(MarkdownText(text: table).padding(), "table-phone", size: CGSize(width: 360, height: 700), dir: dir)
        saveInWindow(MarkdownText(text: table).padding(), "table-mac", size: CGSize(width: 680, height: 560), dir: dir)
        // More columns than fit: it may scroll sideways, but each cell keeps a readable minimum.
        let wide = """
        | Model | Ctx | Speed | Cost | Languages | Notes |
        |:--|:--|:--|:--|:--|:--|
        | DeepSeek V4.1 Flash | 128k | very fast | cheap | many | good at code |
        | Kimi K3.1 Pro | 1M | slow | pricey | many | huge context |
        """
        saveInWindow(MarkdownText(text: wide).padding(), "table-wide", size: CGSize(width: 360, height: 400), dir: dir)
        // The reported one: a fee table whose Notes column holds sentences and citations.
        let fees = """
        | Registration fee | Recurring | Notes |
        | ---------------- | --------- | ----- |
        | included in membership | $99 / year ≈ €98.99 in Germany | Per membership year, individual or company, same price[6,2] |
        | $25 one-time (~€22) | €0 | Never expires; no renewal[10] |
        | free now | €0 | The old $19 (individual) / $99 (company) fees are unified in the new onboarding flow.[14,18] |
        """
        saveInWindow(MarkdownText(text: fees).padding(), "table-fees-phone", size: CGSize(width: 375, height: 340), dir: dir)
        saveInWindow(MarkdownText(text: fees).padding(), "table-fees-mac", size: CGSize(width: 760, height: 260), dir: dir)
        // The one in the user's screenshot: three rows whose last column holds two to four lines each.
        let storeTable = """
        | Your app is... | Route | What you do |
        | --- | --- | --- |
        | A web app / PWA | PWABuilder — no code changes | pwabuilder.com → enter your URL → choose the Microsoft Store card → Package for Stores → Windows → download a .msixupload |
        | Native Windows (WinUI 3, WPF, .NET MAUI) | MSIX | Build an MSIX package using the PWABuilder or Visual Studio with the Windows Application Packaging Project → paste Package ID / Publisher name / Publisher ID (from Partner Center → Account settings → Partner Center management → Product identity) → download the .msixupload |
        | Classic desktop (.exe, MSI, Electron, Java) | EXE/MSI submission | Host the installer at a URL and submit that URL in Partner Center, or upload a package which contains both .msixbundle and .exe |
        """
        saveInWindow(MarkdownText(text: storeTable).padding(), "table-store-mac", size: CGSize(width: 700, height: 620), dir: dir)
        saveInWindow(MarkdownText(text: storeTable).padding(), "table-store-wide", size: CGSize(width: 1100, height: 500), dir: dir)
        saveInWindow(MarkdownText(text: storeTable).padding(), "table-store-narrow", size: CGSize(width: 380, height: 620), dir: dir)
    }
}
