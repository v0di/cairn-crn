import AVFoundation
import ImageIO
import SwiftUI
import Vision

private final class CameraPanel: UIView {
    override class var layerClass: AnyClass { AVCaptureVideoPreviewLayer.self }
    var preview: AVCaptureVideoPreviewLayer { layer as! AVCaptureVideoPreviewLayer }
}

struct WorkspaceCamera: UIViewRepresentable {
    let accept: (String) -> Void
    let fail: () -> Void
    @Binding var torch: Bool

    final class CameraRun: NSObject, AVCaptureMetadataOutputObjectsDelegate {
        let session = AVCaptureSession()
        let queue = DispatchQueue(label: "org.cairn.workspace.camera")
        var device: AVCaptureDevice?
        var didRead = false
        let accept: (String) -> Void
        let fail: () -> Void

        init(accept: @escaping (String) -> Void, fail: @escaping () -> Void) {
            self.accept = accept
            self.fail = fail
        }

        func begin() {
            queue.async {
                guard let camera = AVCaptureDevice.default(for: .video),
                      let input = try? AVCaptureDeviceInput(device: camera),
                      self.session.canAddInput(input) else {
                    DispatchQueue.main.async { self.fail() }
                    return
                }
                self.device = camera
                let output = AVCaptureMetadataOutput()
                self.session.beginConfiguration()
                self.session.addInput(input)
                if self.session.canAddOutput(output) {
                    self.session.addOutput(output)
                    output.setMetadataObjectsDelegate(self, queue: .main)
                    if output.availableMetadataObjectTypes.contains(.qr) {
                        output.metadataObjectTypes = [.qr]
                    }
                }
                self.session.commitConfiguration()
                self.session.startRunning()
            }
        }

        func setTorch(_ enabled: Bool) {
            queue.async {
                guard let device = self.device, device.hasTorch else { return }
                do {
                    try device.lockForConfiguration()
                    defer { device.unlockForConfiguration() }
                    device.torchMode = enabled ? .on : .off
                } catch { }
            }
        }

        func stop() {
            queue.async { if self.session.isRunning { self.session.stopRunning() } }
        }

        func metadataOutput(_ output: AVCaptureMetadataOutput, didOutput objects: [AVMetadataObject],
                            from connection: AVCaptureConnection) {
            guard !didRead, let value = objects.compactMap({ ($0 as? AVMetadataMachineReadableCodeObject)?.stringValue }).first,
                  value.utf8.count <= 2400 else { return }
            didRead = true
            accept(value)
        }
    }

    func makeCoordinator() -> CameraRun { CameraRun(accept: accept, fail: fail) }

    func makeUIView(context: Context) -> UIView {
        let panel = CameraPanel()
        panel.preview.videoGravity = .resizeAspect
        panel.preview.session = context.coordinator.session
        context.coordinator.begin()
        return panel
    }

    func updateUIView(_ view: UIView, context: Context) {
        context.coordinator.setTorch(torch)
    }

    static func dismantleUIView(_ view: UIView, coordinator: CameraRun) {
        coordinator.stop()
    }

    static func decodeImage(_ url: URL) throws -> String {
        let access = url.startAccessingSecurityScopedResource()
        defer { if access { url.stopAccessingSecurityScopedResource() } }
        let file = try FileHandle(forReadingFrom: url)
        defer { try? file.close() }
        let limit = 12 * 1024 * 1024
        guard let data = try file.read(upToCount: limit + 1), data.count <= limit,
              let image = CGImageSourceCreateWithData(data as CFData, nil),
              let thumbnail = CGImageSourceCreateThumbnailAtIndex(image, 0, [
                kCGImageSourceCreateThumbnailFromImageAlways: true,
                kCGImageSourceCreateThumbnailWithTransform: true,
                kCGImageSourceThumbnailMaxPixelSize: 1800,
                kCGImageSourceShouldCacheImmediately: false
              ] as CFDictionary) else { throw ScanIssue.invalidImage }
        let request = VNDetectBarcodesRequest()
        request.symbologies = [.qr]
        try VNImageRequestHandler(cgImage: thumbnail).perform([request])
        guard let code = request.results?.compactMap(\.payloadStringValue).first, code.utf8.count <= 2400 else {
            throw ScanIssue.noCode
        }
        return code
    }

    enum ScanIssue: Error { case invalidImage, noCode }
}
