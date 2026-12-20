// The Home and Lock Screen widget of the iPhone app. It only lays out what the Rust app wrote into the keychain item
// both share (crates/ide-companion-ios/src/widget.rs); every text arrives in the user's language.
import Security
import SwiftUI
import UIKit
import WidgetKit

struct Row: Decodable, Hashable {
    let title: String
    let about: String
    let place: String
    let status: String
    let open: String
}

struct Content: Decodable {
    let at: Double
    let waiting: Int
    let working: Int
    let waiting_text: String
    let working_text: String
    let quiet_text: String
    let rows: [Row]
}

enum Shared {
    static func info(_ key: String) -> String {
        Bundle.main.object(forInfoDictionaryKey: key) as? String ?? ""
    }

    static var name: String { info("CFBundleDisplayName") }

    static var title: String { "\(name) Agents" }

    static func load() -> Content? {
        let app = info("DangoApp")
        let query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: "\(app).widget",
            kSecAttrAccount as String: "state",
            kSecAttrAccessGroup as String: info("DangoAccessGroup"),
            kSecReturnData as String: true,
            kSecMatchLimit as String: kSecMatchLimitOne,
        ]
        var found: CFTypeRef?
        guard SecItemCopyMatching(query as CFDictionary, &found) == errSecSuccess, let data = found as? Data else {
            return nil
        }
        return try? JSONDecoder().decode(Content.self, from: data)
    }

    /// What a tap opens in the app, which reads the path as its `-open` argument.
    static func url(_ open: String) -> URL? {
        let scheme = info("DangoApp")
        guard !scheme.isEmpty else { return nil }
        var parts = URLComponents()
        parts.scheme = scheme
        parts.host = "open"
        parts.path = "/" + open
        return parts.url
    }
}

struct Entry: TimelineEntry {
    let date: Date
    let content: Content?
}

struct Provider: TimelineProvider {
    func placeholder(in context: Context) -> Entry {
        Entry(date: .now, content: nil)
    }

    func getSnapshot(in context: Context, completion: @escaping (Entry) -> Void) {
        completion(Entry(date: .now, content: Shared.load()))
    }

    func getTimeline(in context: Context, completion: @escaping (Timeline<Entry>) -> Void) {
        // The app reloads the widget with every change; the timeline only lets an old reading show its age.
        let entry = Entry(date: .now, content: Shared.load())
        completion(Timeline(entries: [entry], policy: .after(.now.addingTimeInterval(15 * 60))))
    }
}

/// `text` with its first letter capitalized, as a line starts.
func starting(_ text: String) -> String {
    text.prefix(1).uppercased() + text.dropFirst()
}

func colour(_ status: String) -> Color {
    switch status {
    case "waiting", "Waiting": return .orange
    case "failed", "Failed": return .red
    case "running", "Running": return .green
    default: return .secondary
    }
}

/// A reading older than this shows when it was made.
let staleAfter: TimeInterval = 5 * 60

struct Age: View {
    let content: Content

    var body: some View {
        let at = Date(timeIntervalSince1970: content.at / 1000)
        if Date.now.timeIntervalSince(at) > staleAfter {
            Label {
                Text(at, style: .relative)
            } icon: {
                Image(systemName: "clock")
            }
            .font(.caption2)
            .foregroundStyle(.secondary)
        }
    }
}

struct Counts: View {
    let content: Content

    var body: some View {
        if content.waiting_text.isEmpty && content.working_text.isEmpty {
            Text(content.quiet_text).foregroundStyle(.secondary)
        } else {
            HStack(spacing: 4) {
                if !content.waiting_text.isEmpty {
                    Text(starting(content.waiting_text)).foregroundStyle(.orange)
                }
                if !content.waiting_text.isEmpty && !content.working_text.isEmpty {
                    Text(verbatim: "·").foregroundStyle(.secondary)
                }
                if !content.working_text.isEmpty {
                    Text(content.waiting_text.isEmpty ? starting(content.working_text) : content.working_text)
                        .foregroundStyle(.green)
                }
            }
        }
    }
}

struct Small: View {
    let content: Content

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Title(size: 15).font(.caption).bold()
            Spacer(minLength: 0)
            if content.waiting > 0 {
                Text(starting(content.waiting_text)).font(.title2).bold().foregroundStyle(.orange)
                    .minimumScaleFactor(0.7)
                if let first = content.rows.first {
                    Text(first.title).font(.footnote).lineLimit(2)
                }
            }
            if content.waiting == 0 && content.working > 0, let first = content.rows.first {
                Text(first.title).font(.subheadline).bold().lineLimit(3)
            }
            if !content.working_text.isEmpty {
                Label(starting(content.working_text), systemImage: "circle.fill")
                    .labelStyle(Dot())
                    .font(.footnote)
                    .foregroundStyle(.secondary)
            }
            if content.waiting == 0 && content.working == 0 {
                if let first = content.rows.first {
                    Text(first.title).font(.subheadline).bold().lineLimit(3)
                    Text(first.about).font(.caption).foregroundStyle(.red).lineLimit(2)
                } else {
                    Text(content.quiet_text).font(.subheadline).foregroundStyle(.secondary)
                }
            }
            Age(content: content)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading)
        .widgetURL(content.rows.first.flatMap { Shared.url($0.open) })
    }
}

struct Title: View {
    // The list's status dots sit in a column as wide as the emblem, so that row titles line up with the widget's title.
    static let mark: CGFloat = 18
    static let gap: CGFloat = 6

    var size: CGFloat = mark

    var body: some View {
        HStack(spacing: Title.gap) {
            if let emblem = UIImage(named: "Emblem") {
                Image(uiImage: emblem).resizable().scaledToFit().frame(width: size, height: size)
            }
            Text(Shared.title).lineLimit(1).foregroundStyle(Color.primary.opacity(0.7))
        }
    }
}

struct Dot: LabelStyle {
    func makeBody(configuration: Configuration) -> some View {
        HStack(spacing: 6) {
            configuration.icon.font(.system(size: 7)).foregroundStyle(.green)
            configuration.title
        }
    }
}

struct RowView: View {
    let row: Row

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: Title.gap) {
            Circle().fill(colour(row.status)).frame(width: 8, height: 8).frame(width: Title.mark, alignment: .leading)
            VStack(alignment: .leading, spacing: 1) {
                Text(row.title).font(.subheadline).bold().lineLimit(1)
                Text("\(row.about) · \(row.place)").font(.caption).foregroundStyle(.secondary).lineLimit(1)
            }
            Spacer(minLength: 0)
        }
    }
}

struct List: View {
    let content: Content
    let rows: Int

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                Title().font(.subheadline).bold()
                Spacer()
                if !content.rows.isEmpty {
                    Counts(content: content).font(.caption)
                }
            }
            if content.rows.isEmpty {
                Spacer(minLength: 0)
                Text(content.quiet_text).font(.subheadline).foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity)
            }
            ForEach(content.rows.prefix(rows), id: \.self) { row in
                if let url = Shared.url(row.open) {
                    Link(destination: url) { RowView(row: row) }
                } else {
                    RowView(row: row)
                }
            }
            Spacer(minLength: 0)
            Age(content: content)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    }
}

struct Rectangular: View {
    let content: Content

    var body: some View {
        VStack(alignment: .leading, spacing: 1) {
            Text(Shared.title).font(.headline).widgetAccentable()
            Counts(content: content).font(.subheadline)
            if let first = content.rows.first {
                Text(first.title).font(.caption).lineLimit(1)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .widgetURL(content.rows.first.flatMap { Shared.url($0.open) })
    }
}

struct Circular: View {
    let content: Content

    var body: some View {
        Gauge(value: Double(content.waiting), in: 0...Double(max(1, content.waiting + content.working))) {
            Text(Shared.name)
        } currentValueLabel: {
            Text("\(content.waiting)")
        }
        .gaugeStyle(.accessoryCircularCapacity)
        .widgetURL(content.rows.first.flatMap { Shared.url($0.open) })
    }
}

struct Inline: View {
    let content: Content

    var body: some View {
        let parts = [content.waiting_text, content.working_text].filter { !$0.isEmpty }
        Text(parts.isEmpty ? content.quiet_text : starting(parts.joined(separator: " · ")))
    }
}

struct Shown: View {
    @Environment(\.widgetFamily) var family
    let entry: Entry

    var body: some View {
        if let content = entry.content {
            switch family {
            case .systemSmall: Small(content: content)
            case .systemMedium: List(content: content, rows: 3)
            case .systemLarge: List(content: content, rows: 7)
            case .accessoryRectangular: Rectangular(content: content)
            case .accessoryCircular: Circular(content: content)
            case .accessoryInline: Inline(content: content)
            default: List(content: content, rows: 3)
            }
        } else {
            Title().font(.headline)
        }
    }
}

struct AgentsWidget: Widget {
    var body: some WidgetConfiguration {
        StaticConfiguration(kind: "agents", provider: Provider()) { entry in
            Shown(entry: entry).containerBackground(.background, for: .widget)
        }
        .configurationDisplayName(Shared.title)
        .description(Text("Was auf dich wartet und was gerade arbeitet."))
        .supportedFamilies([
            .systemSmall, .systemMedium, .systemLarge, .accessoryRectangular, .accessoryCircular, .accessoryInline,
        ])
    }
}

@main
struct Widgets: WidgetBundle {
    var body: some Widget {
        AgentsWidget()
    }
}
