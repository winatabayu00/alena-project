"""List what the built app contains, from `cargo metadata` on stdin. Used by package.sh."""
import json
import sys

NATIVE = """# Third-party components

The voice worker links espeak-ng (GPL-3.0-or-later). This build is for the owner's own use.
**Do not distribute it** before a licence review.

## Native libraries in alena-voice-worker

Licences as published upstream, not re-audited.

| Library | Licence |
|---|---|
| sherpa-onnx, kaldi decoder, fbank and FST libraries, ssentencepiece | Apache-2.0 |
| ONNX Runtime | MIT |
| espeak-ng and ucd | GPL-3.0-or-later |
| piper-phonemize, PortAudio | MIT |
| KissFFT | BSD-3-Clause |

The voice model is not in this bundle; its licence is shown before it is downloaded.

## Rust packages (versions locked in Cargo.lock)
"""

packages = json.load(sys.stdin)["packages"]
assert len(packages) > 100, "cargo metadata looks empty"
print(NATIVE)
for p in sorted(packages, key=lambda p: (p["name"], p["version"])):
    print(f"- {p['name']} {p['version']}: {p['license'] or 'see its licence file'}")
