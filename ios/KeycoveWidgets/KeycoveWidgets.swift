import SwiftUI
import WidgetKit
import AppIntents

// Keycove on the Home Screen, the Lock Screen and in Control Center. None of them shows anything of the vault: each is a
// way in that opens the app at the generator, a new login or search (keycove:// links, `QuickActions` in the app).

@main
struct KeycoveWidgetBundle: WidgetBundle {
    var body: some Widget {
        QuickWidget()
        if #available(iOSApplicationExtension 18.0, *) {
            GeneratorControl()
            NewLoginControl()
            SearchControl()
        }
    }
}

// MARK: - Home Screen and Lock Screen

private struct QuickEntry: TimelineEntry {
    let date: Date
}

private struct QuickProvider: TimelineProvider {
    func placeholder(in context: Context) -> QuickEntry { QuickEntry(date: Date()) }

    func getSnapshot(in context: Context, completion: @escaping (QuickEntry) -> Void) {
        completion(QuickEntry(date: Date()))
    }

    func getTimeline(in context: Context, completion: @escaping (Timeline<QuickEntry>) -> Void) {
        completion(Timeline(entries: [QuickEntry(date: Date())], policy: .never))
    }
}

struct QuickWidget: Widget {
    var body: some WidgetConfiguration {
        StaticConfiguration(kind: "dev.xacnio.keycove.quick", provider: QuickProvider()) { _ in
            QuickWidgetView()
        }
        .configurationDisplayName(L("widget_name"))
        .description(L("widget_text"))
        .supportedFamilies([.systemSmall, .systemMedium, .accessoryCircular, .accessoryRectangular])
    }
}

private let violet = Color(red: 0.49, green: 0.36, blue: 0.98)

private struct QuickWidgetView: View {
    @Environment(\.widgetFamily) private var family

    var body: some View {
        content.widgetBackground(Color(red: 0.05, green: 0.05, blue: 0.09))
    }

    @ViewBuilder
    private var content: some View {
        switch family {
        case .accessoryCircular:
            ZStack {
                AccessoryWidgetBackground()
                Image(systemName: "key.horizontal.fill").font(.system(size: 20, weight: .semibold))
            }
            .widgetURL(URL(string: "keycove://search"))
        case .accessoryRectangular:
            VStack(alignment: .leading, spacing: 2) {
                Label("Keycove", systemImage: "key.horizontal.fill").font(.headline)
                Text(L("control_search")).font(.caption)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .widgetURL(URL(string: "keycove://search"))
        case .systemMedium:
            HStack(spacing: 10) {
                place("generator", "dice.fill", L("control_generator"))
                place("new", "plus", L("control_new_login"))
                place("search", "magnifyingglass", L("control_search"))
            }
        default:
            VStack(alignment: .leading, spacing: 8) {
                Image(systemName: "key.horizontal.fill").font(.system(size: 26, weight: .semibold)).foregroundStyle(violet)
                Spacer(minLength: 0)
                Text("Keycove").font(.headline).foregroundStyle(.white)
                Text(L("control_search")).font(.caption).foregroundStyle(.white.opacity(0.6))
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading)
            .widgetURL(URL(string: "keycove://search"))
        }
    }

    private func place(_ name: String, _ symbol: String, _ title: String) -> some View {
        Link(destination: URL(string: "keycove://\(name)")!) {
            VStack(spacing: 8) {
                Image(systemName: symbol).font(.system(size: 22, weight: .semibold)).foregroundStyle(violet)
                Text(title).font(.caption).foregroundStyle(.white).multilineTextAlignment(.center).lineLimit(2)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(RoundedRectangle(cornerRadius: 14, style: .continuous).fill(Color.white.opacity(0.07)))
        }
    }
}

private extension View {
    /// iOS 17 asks every widget for its background this way; before, it is drawn behind.
    @ViewBuilder
    func widgetBackground(_ color: Color) -> some View {
        if #available(iOSApplicationExtension 17.0, *) {
            containerBackground(for: .widget) { color }
        } else {
            background(color)
        }
    }
}

// MARK: - Control Center (iOS 18)

@available(iOSApplicationExtension 18.0, *)
struct GeneratorControl: ControlWidget {
    var body: some ControlWidgetConfiguration {
        StaticControlConfiguration(kind: "dev.xacnio.keycove.control.generator") {
            ControlWidgetButton(action: OpenPlaceIntent(place: "generator")) {
                Label(L("control_generator"), systemImage: "dice")
            }
        }
        .displayName(LocalizedStringResource("control_generator"))
    }
}

@available(iOSApplicationExtension 18.0, *)
struct NewLoginControl: ControlWidget {
    var body: some ControlWidgetConfiguration {
        StaticControlConfiguration(kind: "dev.xacnio.keycove.control.new") {
            ControlWidgetButton(action: OpenPlaceIntent(place: "new")) {
                Label(L("control_new_login"), systemImage: "plus")
            }
        }
        .displayName(LocalizedStringResource("control_new_login"))
    }
}

@available(iOSApplicationExtension 18.0, *)
struct SearchControl: ControlWidget {
    var body: some ControlWidgetConfiguration {
        StaticControlConfiguration(kind: "dev.xacnio.keycove.control.search") {
            ControlWidgetButton(action: OpenPlaceIntent(place: "search")) {
                Label(L("control_search"), systemImage: "magnifyingglass")
            }
        }
        .displayName(LocalizedStringResource("control_search"))
    }
}
