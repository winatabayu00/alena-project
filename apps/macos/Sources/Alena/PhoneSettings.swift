import AlenaKit
import CoreImage.CIFilterBuiltins
import SwiftUI

/// A QR code of `text`, scaled up without blurring.
func qrImage(_ text: String) -> NSImage? {
    let filter = CIFilter.qrCodeGenerator()
    filter.message = Data(text.utf8)
    guard let output = filter.outputImage?.transformed(by: CGAffineTransform(scaleX: 6, y: 6)),
          let image = CIContext().createCGImage(output, from: output.extent) else { return nil }
    return NSImage(cgImage: image, size: output.extent.size)
}

struct PhoneSettings: View {
    @EnvironmentObject var store: AppStore
    @StateObject private var status = Box<PhoneStatus?>(nil)
    @StateObject private var offer = Box<PhonePairing?>(nil)

    var body: some View {
        Section("iPhone") {
            Toggle(L("Allow my iPhone to connect through Tailscale", "Izinkan iPhone saya tersambung lewat Tailscale"),
                   isOn: Binding(get: { status.v?.enabled ?? false }, set: { on in
                       Task {
                           await store.send("settings.update", ["key": "phone", "value": ["enabled": on, "repo": status.v?.repo == true, "work": status.v?.work == true]])
                           offer.v = nil
                           await load()
                       }
                   }))
            Text(L("The phone reaches this Mac only over your own Tailscale network, and only after you pair it here. It cannot approve permissions or change settings.", "HP hanya bisa menjangkau Mac ini lewat jaringan Tailscale kamu, dan hanya setelah dipasangkan di sini. HP tidak bisa menyetujui izin atau mengubah pengaturan.")).font(.caption).foregroundStyle(.secondary)
            if let s = status.v, s.enabled {
                Toggle(L("The phone may ask about project files", "HP boleh bertanya soal file proyek"),
                       isOn: Binding(get: { s.repo == true }, set: { on in
                           Task {
                               await store.send("settings.update", ["key": "phone", "value": ["enabled": true, "repo": on, "work": s.work == true]])
                               await load()
                           }
                       }))
                Text(L("Read only, and only projects you allowed on the Assistant screen. Whoever holds the unlocked phone can ask; what is read goes to the model provider.", "Hanya membaca, dan hanya proyek yang kamu izinkan di layar Asisten. Siapa pun yang memegang HP yang terbuka bisa bertanya; isi yang dibaca dikirim ke penyedia model.")).font(.caption).foregroundStyle(.secondary)
                Toggle(L("The phone may send plans to Claude", "HP boleh mengirim rencana ke Claude"),
                       isOn: Binding(get: { s.work == true }, set: { on in
                           Task {
                               await store.send("settings.update", ["key": "phone", "value": ["enabled": true, "repo": s.repo == true, "work": on]])
                               await load()
                           }
                       }))
                Text(L("Only the assistant's plan, only after a tap on the phone, and only in projects whose folder you trusted in Chat. Claude then changes files by itself; what it asks permission for waits for you on this Mac. Its reports go to the assistant's model provider. Whoever holds the unlocked phone can tap.", "Hanya rencana dari asisten, hanya setelah diketuk di HP, dan hanya di proyek yang foldernya sudah kamu percayai di Chat. Setelah itu Claude mengubah file sendiri; izin yang ia minta menunggu kamu di Mac ini. Laporannya dikirim ke penyedia model asisten. Siapa pun yang memegang HP yang terbuka bisa mengetuk.")).font(.caption).foregroundStyle(.secondary)
                Text(L("For talking, install “Whisper” in the voice settings: the Mac then understands your speech better than the phone. The sound crosses only your Tailscale network and is not kept.", "Untuk ngobrol, pasang “Whisper” di pengaturan suara: Mac jadi lebih paham ucapanmu daripada HP. Suara hanya lewat jaringan Tailscale kamu dan tidak disimpan.")).font(.caption).foregroundStyle(.secondary)
                if s.addresses.isEmpty {
                    Text(L("Tailscale is not connected on this Mac, so nothing is listening.", "Tailscale belum tersambung di Mac ini, jadi belum ada yang menerima sambungan.")).foregroundStyle(.secondary)
                } else {
                    Text(verbatim: "\(s.addresses.joined(separator: ", ")):\(s.port)").font(.caption.monospaced())
                }
                Button(L("Pair a phone", "Pasangkan HP")) {
                    Task { offer.v = await store.fetch(PhonePairing.self, "phone.pair_start") }
                }
                .disabled(s.addresses.isEmpty || !store.writable)
                if let o = offer.v, let text = try? String(decoding: JSONEncoder().encode(PairingOffer(host: o.host, port: o.port, code: o.code)), as: UTF8.self), let image = qrImage(text) {
                    Image(nsImage: image).interpolation(.none).accessibilityLabel(L("Pairing QR code", "Kode QR pemasangan"))
                    Text(L("Scan it in Alena on the phone. It works once, for 5 minutes.", "Pindai di Alena pada HP. Berlaku sekali, selama 5 menit.")).font(.caption)
                }
                ForEach(s.devices) { device in
                    HStack {
                        VStack(alignment: .leading) {
                            Text(verbatim: device.name)
                            Text(verbatim: L("Last used: ", "Terakhir dipakai: ") + (device.lastSeenAt.map(when) ?? L("never", "belum pernah"))).font(.caption).foregroundStyle(.secondary)
                        }
                        Spacer()
                        Button(L("Remove", "Cabut"), role: .destructive) {
                            Task {
                                await store.send("phone.revoke", ["id": device.id])
                                await load()
                            }
                        }
                    }
                }
            }
        }
        .task(id: store.revision) { await load() }
    }

    private func load() async {
        let found = await store.fetch(PhoneStatus.self, "phone.status")
        // A new device means the code was used; take it off the screen.
        if let found, found.devices.count > (status.v?.devices.count ?? found.devices.count) { offer.v = nil }
        status.v = found
    }
}
