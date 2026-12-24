// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import SwiftUI
import UIKit

/// App Store screenshots only (scripts/store-screens/ios-watch.sh). A debug build started with
/// `-KeycoveStoreDemo en|tr` shows made-up codes at a fixed moment and leaves the Keychain and the iPhone
/// alone. `-KeycoveOpen <id>` opens a code, `-KeycoveScroll <id>` starts the list there. Release builds
/// never enter it (`language` is always nil there). No real brands: the images go on the store page.
enum StoreDemo {
    #if DEBUG
    /// en or tr; nil outside the demo.
    static let language: String? = {
        guard let value = argument(after: "-KeycoveStoreDemo") else { return nil }
        return value.hasPrefix("tr") ? "tr" : "en"
    }()

    static let scrollTarget: String? = argument(after: "-KeycoveScroll")

    private static func argument(after flag: String) -> String? {
        let arguments = ProcessInfo.processInfo.arguments
        guard let index = arguments.firstIndex(of: flag), index + 1 < arguments.count else { return nil }
        return arguments[index + 1]
    }
    #else
    static let language: String? = nil
    static let scrollTarget: String? = nil
    #endif

    static var active: Bool { language != nil }

    /// In the demo always the same moment, 29 s before the codes change (the ring nearly full): every run gives
    /// the same image.
    static func shown(_ date: Date) -> Date {
        active ? Date(timeIntervalSince1970: 1798020601) : date
    }
}

/// Starts the demo's list at `-KeycoveScroll`; nothing otherwise.
struct StoreDemoScroll: ViewModifier {
    func body(content: Content) -> some View {
        if StoreDemo.active, let target = StoreDemo.scrollTarget {
            ScrollViewReader { proxy in
                content.task {
                    // The list needs its rows first.
                    try? await Task.sleep(nanoseconds: 800_000_000)
                    proxy.scrollTo(target, anchor: .top)
                }
            }
        } else {
            content
        }
    }
}

#if DEBUG
extension StoreDemo {
    private struct Sample {
        let id: String
        let title: String
        let symbol: String
        let top: UInt32
        let bottom: UInt32
        let secret: String
    }

    /// By title, as the iPhone sorts them.
    private static var samples: [Sample] {
        let turkish = language == "tr"
        let bank = Sample(id: "bank", title: turkish ? "Banka" : "Bank", symbol: "building.columns.fill",
                          top: 0x22B07A, bottom: 0x127A55, secret: "JBSWY3DPEHPK3PXQ")
        let cloud = Sample(id: "cloud", title: turkish ? "Bulut" : "Cloud", symbol: "cloud.fill",
                           top: 0x22BEDD, bottom: 0x0784A8, secret: "MFRGGZDFMZTWQ2LKNNWG23TP")
        let forum = Sample(id: "forum", title: "Forum", symbol: "ellipsis.bubble.fill",
                           top: 0xFFA53A, bottom: 0xE0701A, secret: "OBQXG43XN5ZGIZLSMVZXG4Q")
        let games = Sample(id: "games", title: turkish ? "Oyun" : "Games", symbol: "gamecontroller.fill",
                           top: 0xF0608F, bottom: 0xC22F68, secret: "KRUGS4ZANFZSAYJAORSXG5A")
        let mail = Sample(id: "mail", title: turkish ? "Posta" : "Mail", symbol: "envelope.fill",
                          top: 0x5B9BFF, bottom: 0x2563EB, secret: "GEZDGNBVGY3TQOJQGEZDGNBV")
        let work = Sample(id: "work", title: turkish ? "İş" : "Work", symbol: "briefcase.fill",
                          top: 0x9A83FF, bottom: 0x6446E8, secret: "KRSXG5DSNFXGOIDB")
        return turkish ? [bank, cloud, forum, work, games, mail] : [bank, cloud, forum, games, mail, work]
    }

    static var codes: [WatchCode] {
        let account = language == "tr" ? "deniz.ornek@example.com" : "alex.sample@example.com"
        return samples.map { sample in
            WatchCode(id: sample.id, title: sample.title, account: account, uri: "",
                      secret: sample.secret, algorithm: "SHA1", digits: 6, period: 30)
        }
    }

    static var icons: [String: SiteImage] {
        var images: [String: SiteImage] = [:]
        for sample in samples {
            if let data = icon(sample), let image = SiteImage(data: data, look: "full") { images[sample.id] = image }
        }
        return images
    }

    /// A white symbol on a two-colour square; the list cuts it to a circle.
    private static func icon(_ sample: Sample) -> Data? {
        let side: CGFloat = 120
        UIGraphicsBeginImageContextWithOptions(CGSize(width: side, height: side), true, 1)
        defer { UIGraphicsEndImageContext() }
        guard let context = UIGraphicsGetCurrentContext() else { return nil }
        let colors = [color(sample.top).cgColor, color(sample.bottom).cgColor] as CFArray
        if let gradient = CGGradient(colorsSpace: CGColorSpaceCreateDeviceRGB(), colors: colors, locations: [0, 1]) {
            context.drawLinearGradient(gradient, start: .zero, end: CGPoint(x: side, y: side), options: [])
        }
        let configuration = UIImage.SymbolConfiguration(pointSize: 54, weight: .semibold)
        if let symbol = UIImage(systemName: sample.symbol, withConfiguration: configuration)?
            .withTintColor(.white, renderingMode: .alwaysOriginal) {
            let size = symbol.size
            symbol.draw(in: CGRect(x: (side - size.width) / 2, y: (side - size.height) / 2, width: size.width, height: size.height))
        }
        return UIGraphicsGetImageFromCurrentImageContext()?.pngData()
    }

    private static func color(_ rgb: UInt32) -> UIColor {
        UIColor(red: CGFloat((rgb >> 16) & 0xff) / 255, green: CGFloat((rgb >> 8) & 0xff) / 255,
                blue: CGFloat(rgb & 0xff) / 255, alpha: 1)
    }
}
#endif
