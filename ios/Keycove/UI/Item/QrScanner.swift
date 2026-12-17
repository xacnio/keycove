import SwiftUI
import UIKit
import AVFoundation
import PhotosUI
import Vision

// Scanning the QR code a site shows for two-factor setup: with the camera, or from a picture in Photos.
// The result is the `otpauth://` address, which Keycove reads when the item is saved.

private enum ScanProblem: Error {
    case notCode
    case migration
    case noQr

    var text: String {
        switch self {
        case .notCode: return L("ios_scan_not_totp")
        case .migration: return L("ios_scan_migration")
        case .noQr: return L("ios_scan_no_code")
        }
    }
}

/// The address a scanned text stands for, or why it can't be used.
private func authenticatorAddress(_ raw: String) -> Result<String, ScanProblem> {
    let text = raw.trimmingCharacters(in: .whitespacesAndNewlines)
    let lower = text.lowercased()
    if lower.hasPrefix("otpauth-migration://") { return .failure(.migration) }
    if lower.hasPrefix("otpauth://totp") { return .success(text) }
    return .failure(.notCode)
}

/// Every QR code Vision finds in a picture.
private func qrPayloads(in data: Data) -> [String] {
    let request = VNDetectBarcodesRequest()
    request.symbologies = [.qr]
    let handler = VNImageRequestHandler(data: data, options: [:])
    guard (try? handler.perform([request])) != nil else { return [] }
    return (request.results ?? []).compactMap { $0.payloadStringValue }
}

/// "Scan QR code" under a one-time-code field: opens the scanner and hands back the address it read.
struct TotpScanAction: View {
    let onCode: (String) -> Void
    @State private var scanning = false

    var body: some View {
        ItemSmallAction(text: L("ios_scan_qr"), symbol: "qrcode.viewfinder") { scanning = true }
            .fullScreenCover(isPresented: $scanning) { QrScannerSheet(onCode: onCode) }
    }
}

@MainActor
struct QrScannerSheet: View {
    let onCode: (String) -> Void
    @Environment(\.dismiss) private var dismiss
    @Environment(\.openURL) private var openURL
    @State private var access = AVCaptureDevice.authorizationStatus(for: .video)
    @State private var cameraFailed = false
    @State private var problem: String?
    @State private var photo: PhotosPickerItem?
    @State private var working = false

    var body: some View {
        ZStack {
            Color.black.ignoresSafeArea()
            content
            VStack(spacing: 0) {
                HStack {
                    Spacer()
                    ItemIconButton(symbol: "xmark", color: .white, label: L("ios_close")) { dismiss() }
                }
                .padding(.horizontal, 12).padding(.top, 8)
                Spacer()
                bottom
            }
        }
        .preferredColorScheme(.dark)
        .task {
            if access == .notDetermined {
                _ = await AVCaptureDevice.requestAccess(for: .video)
                access = AVCaptureDevice.authorizationStatus(for: .video)
            }
        }
        .onReceive(NotificationCenter.default.publisher(for: UIApplication.didBecomeActiveNotification)) { _ in
            access = AVCaptureDevice.authorizationStatus(for: .video)
        }
        .task(id: problem) {
            guard problem != nil else { return }
            try? await Task.sleep(nanoseconds: 3_500_000_000)
            if !Task.isCancelled { problem = nil }
        }
        .onChange(of: photo) { _, item in
            guard let item else { return }
            Task {
                await read(item)
                photo = nil
            }
        }
    }

    @ViewBuilder private var content: some View {
        if access == .authorized && !cameraFailed {
            ZStack {
                CameraView(onCode: found, onFailure: { cameraFailed = true })
                    .ignoresSafeArea()
                RoundedRectangle(cornerRadius: 24, style: .continuous)
                    .strokeBorder(Color.white.opacity(0.85), lineWidth: 3)
                    .frame(width: 240, height: 240)
                    .allowsHitTesting(false)
            }
            .accessibilityElement(children: .ignore)
            .accessibilityLabel(L("ios_scan_hint"))
        } else if access == .notDetermined && !cameraFailed {
            ProgressView().tint(.white)
        } else {
            VStack(spacing: 14) {
                Image(systemName: "camera.fill").font(.system(size: 34)).foregroundStyle(.white.opacity(0.7))
                Text(cameraFailed ? L("ios_scan_no_camera") : L("ios_scan_camera_denied"))
                    .font(.kcCallout).foregroundStyle(.white)
                    .multilineTextAlignment(.center)
                if !cameraFailed {
                    Button(L("ios_open_settings")) {
                        if let url = URL(string: UIApplication.openSettingsURLString) { openURL(url) }
                    }
                    .buttonStyle(.borderedProminent)
                }
            }
            .padding(.horizontal, 32)
        }
    }

    private var bottom: some View {
        VStack(spacing: 12) {
            if let problem {
                Text(problem)
                    .font(.kcCallout).foregroundStyle(.white)
                    .multilineTextAlignment(.center)
                    .padding(.horizontal, 14).padding(.vertical, 8)
                    .background(Color.red.opacity(0.75), in: RoundedRectangle(cornerRadius: 12, style: .continuous))
                    .accessibilityAddTraits(.updatesFrequently)
            } else if access == .authorized && !cameraFailed {
                Text(L("ios_scan_hint"))
                    .font(.kcCallout).foregroundStyle(.white)
                    .multilineTextAlignment(.center)
                    .shadow(color: .black.opacity(0.6), radius: 3)
            }
            PhotosPicker(selection: $photo, matching: .images) {
                HStack(spacing: 8) {
                    if working { ProgressView().tint(.white) } else { Image(systemName: "photo.on.rectangle") }
                    Text(L("ios_scan_photo")).font(.kcButton)
                }
                .foregroundStyle(.white)
                .padding(.horizontal, 18).padding(.vertical, 12)
                .background(Color.white.opacity(0.18), in: Capsule())
            }
            .disabled(working)
        }
        .padding(.horizontal, 24).padding(.bottom, 24)
    }

    /// A code the camera saw. True when it was taken, so the scanner stops looking.
    private func found(_ text: String) -> Bool {
        switch authenticatorAddress(text) {
        case .success(let address):
            finish(address)
            return true
        case .failure(let reason):
            problem = reason.text
            UINotificationFeedbackGenerator().notificationOccurred(.warning)
            return false
        }
    }

    private func finish(_ address: String) {
        UINotificationFeedbackGenerator().notificationOccurred(.success)
        onCode(address)
        dismiss()
    }

    /// A QR code in a picture the person chose.
    private func read(_ item: PhotosPickerItem) async {
        working = true
        defer { working = false }
        guard let data = try? await item.loadTransferable(type: Data.self) else {
            problem = ScanProblem.noQr.text
            return
        }
        let payloads = await Task.detached(priority: .userInitiated) { qrPayloads(in: data) }.value
        var failure: ScanProblem = payloads.isEmpty ? .noQr : .notCode
        for text in payloads {
            switch authenticatorAddress(text) {
            case .success(let address):
                finish(address)
                return
            case .failure(let reason):
                failure = reason
            }
        }
        problem = failure.text
        UINotificationFeedbackGenerator().notificationOccurred(.warning)
    }
}

// MARK: - Camera

private struct CameraView: UIViewControllerRepresentable {
    let onCode: (String) -> Bool
    let onFailure: () -> Void

    func makeUIViewController(context: Context) -> ScannerController {
        let controller = ScannerController()
        controller.onCode = onCode
        controller.onFailure = onFailure
        return controller
    }

    func updateUIViewController(_ controller: ScannerController, context: Context) {
        controller.onCode = onCode
        controller.onFailure = onFailure
    }
}

private final class ScannerController: UIViewController, AVCaptureMetadataOutputObjectsDelegate {
    var onCode: (String) -> Bool = { _ in false }
    var onFailure: () -> Void = {}
    private let capture = AVCaptureSession()
    private let queue = DispatchQueue(label: "keycove.qr.capture")
    private var preview: AVCaptureVideoPreviewLayer?
    private var configured = false
    private var done = false
    private var rejected: (text: String, at: Date)?

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .black
        guard let device = AVCaptureDevice.default(for: .video),
              let input = try? AVCaptureDeviceInput(device: device),
              capture.canAddInput(input) else { return fail() }
        capture.addInput(input)
        let output = AVCaptureMetadataOutput()
        guard capture.canAddOutput(output) else { return fail() }
        capture.addOutput(output)
        output.setMetadataObjectsDelegate(self, queue: .main)
        guard output.availableMetadataObjectTypes.contains(.qr) else { return fail() }
        output.metadataObjectTypes = [.qr]
        let layer = AVCaptureVideoPreviewLayer(session: capture)
        layer.videoGravity = .resizeAspectFill
        view.layer.addSublayer(layer)
        preview = layer
        configured = true
    }

    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        guard configured, !done else { return }
        let capture = capture
        queue.async { if !capture.isRunning { capture.startRunning() } }
    }

    override func viewWillDisappear(_ animated: Bool) {
        super.viewWillDisappear(animated)
        stop()
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        preview?.frame = view.bounds
        if let connection = preview?.connection, connection.isVideoOrientationSupported {
            let orientation = view.window?.windowScene?.interfaceOrientation ?? .portrait
            connection.videoOrientation = AVCaptureVideoOrientation(rawValue: orientation.rawValue) ?? .portrait
        }
    }

    private func fail() {
        DispatchQueue.main.async { [weak self] in self?.onFailure() }
    }

    private func stop() {
        let capture = capture
        queue.async { if capture.isRunning { capture.stopRunning() } }
    }

    func metadataOutput(
        _ output: AVCaptureMetadataOutput, didOutput objects: [AVMetadataObject], from connection: AVCaptureConnection
    ) {
        guard !done else { return }
        for object in objects {
            guard let code = object as? AVMetadataMachineReadableCodeObject, let text = code.stringValue else { continue }
            // A refused code is seen on every frame: say so once in a while, not all the time.
            if let last = rejected, last.text == text, Date().timeIntervalSince(last.at) < 3.5 { continue }
            if onCode(text) {
                done = true
                stop()
                return
            }
            rejected = (text, Date())
        }
    }
}
