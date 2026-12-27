import SwiftUI
import VisionKit

private struct Scanner: UIViewControllerRepresentable {
    let found: (String) -> Void

    func makeUIViewController(context: Context) -> DataScannerViewController {
        let scanner = DataScannerViewController(recognizedDataTypes: [.barcode(symbologies: [.qr])], isHighlightingEnabled: true)
        scanner.delegate = context.coordinator
        try? scanner.startScanning()
        return scanner
    }

    func updateUIViewController(_: DataScannerViewController, context _: Context) {}
    func makeCoordinator() -> Coordinator { Coordinator(found: found) }

    final class Coordinator: NSObject, DataScannerViewControllerDelegate {
        private var found: ((String) -> Void)?
        init(found: @escaping (String) -> Void) { self.found = found }

        /// One code, one attempt.
        func dataScanner(_: DataScannerViewController, didAdd items: [RecognizedItem], allItems _: [RecognizedItem]) {
            for case .barcode(let code) in items {
                if let text = code.payloadStringValue {
                    found?(text)
                    found = nil
                }
            }
        }
    }
}

struct PairingView: View {
    @EnvironmentObject var mac: Mac
    @State private var scanning = false

    var body: some View {
        VStack(spacing: 16) {
            Text("Connect to your Mac").font(.title2)
            Text("On the Mac: Settings, iPhone, turn access on, then Pair a phone. Tailscale must be on for both.")
                .multilineTextAlignment(.center)
            if let error = mac.error { Text(error).foregroundStyle(.red) }
            if scanning {
                Scanner { text in
                    scanning = false
                    Task { await mac.pair(text) }
                }
                .frame(maxHeight: 360)
                Button("Cancel") { scanning = false }
            } else {
                Button("Scan the QR code") { scanning = true }
                    .buttonStyle(.borderedProminent)
                    .disabled(!DataScannerViewController.isSupported)
            }
        }
        .padding()
    }
}
