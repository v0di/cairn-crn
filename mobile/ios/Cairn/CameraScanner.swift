import AVFoundation
import SwiftUI
import UIKit

enum ScanPurpose: String, Identifiable {
    case address
    case pairing
    var id: String { rawValue }
}

struct CameraScanner: UIViewControllerRepresentable {
    var found: (String) -> Void
    func makeUIViewController(context: Context) -> CameraController { CameraController(found: found) }
    func updateUIViewController(_ controller: CameraController, context: Context) {}
    static func dismantleUIViewController(_ controller: CameraController, coordinator: ()) {
        controller.stop()
    }
}

final class CameraController: UIViewController, AVCaptureMetadataOutputObjectsDelegate {
    private let capture = AVCaptureSession()
    private let tasks = DispatchQueue(label: "org.cairn.wallet.camera")
    private let caption = UILabel()
    private var preview: AVCaptureVideoPreviewLayer?
    private var finished = false
    private let found: (String) -> Void

    init(found: @escaping (String) -> Void) {
        self.found = found
        super.init(nibName: nil, bundle: nil)
    }
    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .black
        caption.text = "Point the camera at the center of the QR code."
        caption.font = .preferredFont(forTextStyle: .headline)
        caption.numberOfLines = 0
        caption.textAlignment = .center
        caption.textColor = .white
        caption.backgroundColor = UIColor.black.withAlphaComponent(0.75)
        caption.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(caption)
        NSLayoutConstraint.activate([
            caption.leadingAnchor.constraint(equalTo: view.safeAreaLayoutGuide.leadingAnchor, constant: 20),
            caption.trailingAnchor.constraint(equalTo: view.safeAreaLayoutGuide.trailingAnchor, constant: -20),
            caption.bottomAnchor.constraint(equalTo: view.safeAreaLayoutGuide.bottomAnchor, constant: -28),
        ])
    }

    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        switch AVCaptureDevice.authorizationStatus(for: .video) {
        case .authorized: start()
        case .notDetermined:
            AVCaptureDevice.requestAccess(for: .video) { [weak self] allowed in
                DispatchQueue.main.async {
                    if allowed { self?.start() }
                    else { self?.caption.text = "Camera access was declined. Enter the details manually." }
                }
            }
        default: caption.text = "Camera access is unavailable. Enter the details manually."
        }
    }

    private func start() {
        guard !finished, preview == nil else { return }
        guard let camera = AVCaptureDevice.default(for: .video),
              let input = try? AVCaptureDeviceInput(device: camera) else {
            caption.text = "Camera is unavailable. Enter the details manually."
            return
        }
        let output = AVCaptureMetadataOutput()
        guard capture.canAddInput(input), capture.canAddOutput(output) else {
            caption.text = "Camera could not start."
            return
        }
        capture.beginConfiguration()
        capture.addInput(input)
        capture.addOutput(output)
        if output.availableMetadataObjectTypes.contains(.qr) { output.metadataObjectTypes = [.qr] }
        output.setMetadataObjectsDelegate(self, queue: .main)
        capture.commitConfiguration()
        let layer = AVCaptureVideoPreviewLayer(session: capture)
        layer.frame = view.bounds
        layer.videoGravity = .resizeAspectFill
        view.layer.insertSublayer(layer, at: 0)
        preview = layer
        let session = capture
        tasks.async { session.startRunning() }
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        preview?.frame = view.bounds
    }

    override func viewDidDisappear(_ animated: Bool) {
        super.viewDidDisappear(animated)
        stop()
    }

    func stop() {
        guard !finished else { return }
        finished = true
        let session = capture
        tasks.async { if session.isRunning { session.stopRunning() } }
    }

    func metadataOutput(_ output: AVCaptureMetadataOutput, didOutput objects: [AVMetadataObject],
                        from connection: AVCaptureConnection) {
        guard !finished else { return }
        for item in objects {
            guard item.type == .qr, let code = item as? AVMetadataMachineReadableCodeObject,
                  let value = code.stringValue, value.utf8.count <= 2400 else { continue }
            stop()
            found(value)
            return
        }
    }
}
