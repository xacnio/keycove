import SwiftUI
import UIKit

/// Who makes Keycove and where to find it. The same on Android (`AppInfo` in `settings/AboutPage.kt`).
enum AppInfo {
    static let developer = "Alperen Çetin"
    static let handle = "xacnio"
    static let source = URL(string: "https://github.com/xacnio/keycove")!
    static let website = URL(string: "https://xacnio.github.io/keycove")!
    static let email = "keycove@xacnio.dev"
    static let copyright = "© 2026 Alperen Çetin"

    static var version: String { Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "" }
    static var build: String { Bundle.main.object(forInfoDictionaryKey: "CFBundleVersion") as? String ?? "" }
}

/// Settings › About Keycove: the app, its developer, links, and the facts a bug report needs.
struct AboutSettingsPage: View {
    @Environment(\.openURL) private var openURL
    @EnvironmentObject private var router: Router

    var body: some View {
        PrefPage(title: L("settings_about")) {
            Panel {
                VStack(spacing: 8) {
                    AppLogo(size: 72)
                    Text("Keycove").font(.kcTitle).foregroundStyle(Palette.text)
                    Text(L("settings_version", AppInfo.version)).font(PrefFont.subtitle).foregroundStyle(Palette.dim)
                    Text(L("about_tagline"))
                        .font(PrefFont.title)
                        .foregroundStyle(Palette.dim)
                        .multilineTextAlignment(.center)
                        .padding(.top, 4)
                }
                .frame(maxWidth: .infinity)
                .padding(.vertical, 20).padding(.horizontal, 16)
            }

            PrefGroup(L("about_developer")) {
                PrefRow(title: AppInfo.developer, subtitle: "@" + AppInfo.handle, symbol: "person", tint: PrefHue.app)
            }

            PrefGroup(L("about_links")) {
                link(L("about_source"), "github.com/xacnio/keycove", "chevron.left.forwardslash.chevron.right", AppInfo.source)
                PrefDivider()
                link(L("about_website"), "xacnio.github.io/keycove", "globe", AppInfo.website)
                PrefDivider()
                link(L("about_contact"), AppInfo.email, "envelope", URL(string: "mailto:\(AppInfo.email)")!)
                PrefDivider()
                PrefRow(title: L("about_licenses"), symbol: "doc.text", tint: PrefHue.app, action: { router.push(.settingsPage("open_source")) }) {
                    PrefChevron()
                }
            }

            PrefGroup(L("about_app_info"), note: L("about_privacy")) {
                fact(L("about_version"), AppInfo.version, "info.circle")
                PrefDivider()
                fact(L("about_build"), AppInfo.build, "hammer")
                PrefDivider()
                fact(L("about_system"), "\(UIDevice.current.systemName) \(UIDevice.current.systemVersion)", "iphone")
            }

            Text(AppInfo.copyright)
                .font(PrefFont.intro)
                .foregroundStyle(Palette.onBackdropText)
                .onBackdrop()
                .frame(maxWidth: .infinity)
                .padding(.top, 4)
        }
    }

    private func link(_ title: String, _ shown: String?, _ symbol: String, _ url: URL) -> some View {
        PrefRow(title: title, subtitle: shown, symbol: symbol, tint: PrefHue.app, action: { openURL(url) }) {
            Image(systemName: "arrow.up.forward").font(.system(size: 12, weight: .semibold)).foregroundStyle(Palette.mute)
        }
        .contextMenu {
            Button {
                UIPasteboard.general.string = shown ?? url.absoluteString
            } label: {
                Label(L("copy"), systemImage: "doc.on.doc")
            }
        }
    }

    /// A value to read, and to copy with a long press.
    private func fact(_ title: String, _ value: String, _ symbol: String) -> some View {
        PrefRow(title: title, symbol: symbol, tint: PrefHue.app) {
            // One line at its full width: on narrow phones the title's priority squeezed it into a column of digits.
            Text(value).font(.geistMono(14)).foregroundStyle(Palette.dim)
                .lineLimit(1).minimumScaleFactor(0.7).fixedSize(horizontal: true, vertical: false)
                .textSelection(.enabled)
        }
    }
}

/// One open-source project inside the app, from `open_source.json` (the Android app's asset, bundled here too).
struct OpenSourceProject: Decodable, Identifiable {
    let group: String
    let name: String
    let detail: String?
    let url: String
    let license: String
    var id: String { url }

    /// The projects this app carries: the shared vault and the fonts and data, not the Android-only ones.
    static let all: [OpenSourceProject] = {
        struct File: Decodable { let projects: [OpenSourceProject] }
        guard let url = Bundle.main.url(forResource: "open_source", withExtension: "json"),
              let data = try? Data(contentsOf: url),
              let file = try? JSONDecoder().decode(File.self, from: data) else { return [] }
        return file.projects.filter { $0.group != "android" }
    }()
}

/// Settings › About › Open-source licenses: every project Keycove is built on, its license, and a link to it.
struct OpenSourceSettingsPage: View {
    @Environment(\.openURL) private var openURL
    private let groups = [("vault", "oss_group_vault"), ("assets", "oss_group_assets")]

    var body: some View {
        PrefPage(title: L("about_licenses")) {
            PrefIntro(L("oss_intro"))
            ForEach(groups, id: \.0) { group, label in
                let shown = OpenSourceProject.all.filter { $0.group == group }
                if !shown.isEmpty {
                    PrefGroup(L(label)) {
                        ForEach(Array(shown.enumerated()), id: \.element.id) { index, project in
                            if index > 0 { PrefDivider() }
                            row(project)
                        }
                    }
                }
            }
        }
    }

    private func row(_ project: OpenSourceProject) -> some View {
        PrefRow(
            title: project.name, subtitle: project.detail, detail: project.license, detailColor: Palette.dim,
            symbol: "shippingbox", tint: PrefHue.app, action: { if let url = URL(string: project.url) { openURL(url) } }
        ) {
            Image(systemName: "arrow.up.forward").font(.system(size: 12, weight: .semibold)).foregroundStyle(Palette.mute)
        }
        .contextMenu {
            Button {
                UIPasteboard.general.string = project.url
            } label: {
                Label(L("copy"), systemImage: "doc.on.doc")
            }
        }
    }
}
