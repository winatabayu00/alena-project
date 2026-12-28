import Accelerate
import COnnx
import Foundation

/// The input Smart Turn expects, as `WhisperFeatureExtractor(chunk_length=8)` computes it in the
/// upstream analyzer: the last 8 s at 16 kHz, zero-padded in front, normalized, then an 80-bin log
/// mel spectrogram of 800 frames.
struct MelFeatures: Sendable {
    static let samples = 8 * 16_000
    static let bins = 80
    static let frames = 800
    private static let size = 400
    private static let hop = 160
    private static let frequencies = size / 2 + 1

    /// frequencies x bins.
    private let filters: [Float]
    /// size x frequencies.
    private let cosine: [Float]
    private let sine: [Float]
    private let window: [Float]

    init() {
        let (size, count, bins) = (Self.size, Self.frequencies, Self.bins)
        window = (0..<size).map { Float(0.5 - 0.5 * cos(2 * Double.pi * Double($0) / Double(size))) }
        var cosine = [Float](repeating: 0, count: size * count)
        var sine = cosine
        for n in 0..<size {
            for k in 0..<count {
                let angle = 2 * Double.pi * Double(n * k % size) / Double(size)
                cosine[n * count + k] = Float(cos(angle))
                sine[n * count + k] = Float(sin(angle))
            }
        }
        (self.cosine, self.sine) = (cosine, sine)

        // Slaney's mel scale and area normalization, 0 to 8000 Hz.
        let step = log(6.4) / 27
        func mel(_ hz: Double) -> Double { hz < 1000 ? hz * 3 / 200 : 15 + log(hz / 1000) / step }
        func hz(_ mel: Double) -> Double { mel < 15 ? mel * 200 / 3 : 1000 * exp(step * (mel - 15)) }
        let edges = (0..<bins + 2).map { hz(mel(8000) * Double($0) / Double(bins + 1)) }
        var filters = [Float](repeating: 0, count: count * bins)
        for k in 0..<count {
            let f = 8000 * Double(k) / Double(count - 1)
            for m in 0..<bins {
                let up = (f - edges[m]) / (edges[m + 1] - edges[m])
                let down = (edges[m + 2] - f) / (edges[m + 2] - edges[m + 1])
                filters[k * bins + m] = Float(max(0, min(up, down)) * 2 / (edges[m + 2] - edges[m]))
            }
        }
        self.filters = filters
    }

    /// bins x frames, row by row.
    func compute(_ audio: [Float]) -> [Float] {
        let (size, hop, count, bins, frames) = (Self.size, Self.hop, Self.frequencies, Self.bins, Self.frames)
        var x = [Float](repeating: 0, count: max(0, Self.samples - audio.count)) + audio.suffix(Self.samples)
        let mean = vDSP.mean(x)
        x = vDSP.add(-mean, x)
        x = vDSP.divide(x, (vDSP.meanSquare(x) + 1e-7).squareRoot())
        // Mirrored by half a window on both sides, as a centred transform does.
        let half = size / 2
        let padded = x[1...half].reversed() + x + x[(x.count - half - 1)..<(x.count - 1)].reversed()

        var windows = [Float](repeating: 0, count: frames * size)
        for frame in 0..<frames {
            for n in 0..<size { windows[frame * size + n] = padded[frame * hop + n] * window[n] }
        }
        func product(_ a: [Float], _ b: [Float], _ rows: Int, _ columns: Int, _ inner: Int) -> [Float] {
            var out = [Float](repeating: 0, count: rows * columns)
            vDSP_mmul(a, 1, b, 1, &out, 1, vDSP_Length(rows), vDSP_Length(columns), vDSP_Length(inner))
            return out
        }
        let real = product(windows, cosine, frames, count, size)
        let imaginary = product(windows, sine, frames, count, size)
        let power = vDSP.add(vDSP.multiply(real, real), vDSP.multiply(imaginary, imaginary))
        let mels = product(power, filters, frames, bins, count)

        var logs = mels.map { log10(max($0, 1e-10)) }
        let floor = vDSP.maximum(logs) - 8
        logs = logs.map { (max($0, floor) + 4) / 4 }
        var out = [Float](repeating: 0, count: bins * frames)
        vDSP_mtrans(logs, 1, &out, 1, vDSP_Length(bins), vDSP_Length(frames))
        return out
    }
}

/// Smart Turn v3.2 (BSD-2-Clause), run inside the app from the file the daemon verified.
actor SmartTurn: TurnAnalyzer {
    private let session: OpaquePointer
    private let features = MelFeatures()
    let path: String

    init?(path: String) {
        guard let session = alena_onnx_open(path) else { return nil }
        self.session = session
        self.path = path
    }

    deinit { alena_onnx_close(session) }

    func completion(_ samples: [Float]) -> Float? {
        let input = features.compute(samples)
        var probability: Float = 0
        let status = alena_onnx_run(session, input, Int64(MelFeatures.bins), Int64(MelFeatures.frames), &probability)
        return status == 0 && (0...1).contains(probability) ? probability : nil
    }
}
