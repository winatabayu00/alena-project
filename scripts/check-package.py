#!/usr/bin/env python3
"""Checks a build of Alena without installing it or touching the owner's data.
usage: python3 -I scripts/check-package.py dist/Alena.app      (or a folder with alenad, e.g. target/debug)
Looks at the files and the signature, then runs the daemon on a throwaway data folder: voice off by
default, version 1 voice settings upgraded with nothing switched on, model list without network."""
import json, os, shutil, sqlite3, subprocess, sys, tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from smoke import Rpc, wait  # noqa: E402


def files(app):
    macos, resources = os.path.join(app, "Contents/MacOS"), os.path.join(app, "Contents/Resources")
    programs = [os.path.join(macos, n) for n in ("Alena", "alenad", "alena-voice-worker")] + [os.path.join(resources, "alena")]
    for path in programs:
        assert os.access(path, os.X_OK), f"missing or not executable: {path}"
        archs = subprocess.check_output(["/usr/bin/lipo", "-archs", path], text=True).split()
        assert "arm64" in archs, f"not built for Apple Silicon: {path}"
    for name in ("prompts/assistant-system.md", "Cargo.lock", "THIRD_PARTY.md"):
        assert os.path.isfile(os.path.join(resources, name)), f"missing: {name}"
    # Models are downloaded with the owner's consent, never shipped.
    models = [f for _, _, fs in os.walk(app) for f in fs if f.endswith((".onnx", ".safetensors", ".mlmodelc"))]
    assert not models, f"model files in the bundle: {models}"
    subprocess.run(["/usr/bin/codesign", "--verify", "--deep", "--strict", app], check=True)
    print("files, architecture and signature: ok (not notarized)")
    return macos


def daemon(folder, home):
    env = {"HOME": home, "ALENA_HOME": home, "PATH": "/usr/bin:/bin"}
    proc = subprocess.Popen([os.path.join(folder, "alenad")], env=env, stderr=subprocess.DEVNULL)

    def connect():
        try:
            with open(os.path.join(home, "owner_ui.token")) as token:
                return Rpc(os.path.join(home, "alenad.sock"), token.read().strip(), "owner_ui")
        except OSError:
            return None

    try:
        return proc, wait("alenad", connect)
    except BaseException:
        proc.kill()
        raise


def stop(proc):
    proc.terminate()
    proc.wait(timeout=10)


def main():
    target = os.path.abspath(sys.argv[1])
    folder = files(target) if target.endswith(".app") else target
    assert os.access(os.path.join(folder, "alena-voice-worker"), os.X_OK), "no voice worker beside alenad"
    # Short, because a socket path is limited to 104 bytes.
    home = tempfile.mkdtemp(prefix="alena-pkg-", dir="/tmp")
    try:
        proc, rpc = daemon(folder, home)
        try:
            config = rpc.call("voice.settings.get")["config"]
            assert config["enabled"] is False and config["interaction"]["handsfree_auto_submit"] is False
            models = {m["id"]: m for m in rpc.call("voice.models.list")["items"]}
            assert models["nina-v3"]["installed"] is False, "a new data folder has a model"
            assert rpc.call("voice.capabilities")["tts"]["ready"] is False
        finally:
            stop(proc)
        print("clean start: ok")

        # As an owner of the first voice release would have it.
        config["schema_version"], config["enabled"] = 1, True
        config["profile"]["preset"] = "calm"
        del config["profile"]["apple_fallback"], config["interaction"]["smart_turn"]
        base = next(os.path.join(home, f) for f in os.listdir(home) if f.endswith(".db"))
        db = sqlite3.connect(base)
        db.execute("INSERT INTO settings(key,value_json,version,updated_at) VALUES('voice',?,1,'2026-12-27T00:00:00Z')",
                   [json.dumps({"config": config, "revision": 3})])
        db.commit()
        db.close()
        proc, rpc = daemon(folder, home)
        try:
            now = rpc.call("voice.settings.get")
            assert now["revision"] == 3 and now["config"]["schema_version"] == 2
            assert now["config"]["profile"]["preset"] == "calm" and now["config"]["enabled"] is True
            assert not now["config"]["profile"]["apple_fallback"] and not now["config"]["interaction"]["smart_turn"]
            rpc.call("voice.settings.update", expected_revision=3, config=now["config"])
            assert rpc.call("voice.settings.get")["revision"] == 4
        finally:
            stop(proc)
        print("upgrade of version 1 voice settings: ok")
    finally:
        shutil.rmtree(home)


if __name__ == "__main__":
    main()
