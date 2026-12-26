#!/usr/bin/env python3
"""Daemon-side NFR measurements (docs/11 §11.3) on a throwaway data folder.
usage: python3 -I scripts/bench.py [idle_seconds]   (build with `cargo build --release` first)"""
import os, subprocess, sys, tempfile, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from smoke import ROOT, Rpc, wait  # noqa: E402

TASKS, WORKSPACES, TOGGLES = 5000, 100, 100


def p95(values):
    return sorted(values)[int(len(values) * 0.95) - 1]


def main():
    idle = int(sys.argv[1]) if len(sys.argv) > 1 else 60
    home = tempfile.mkdtemp(prefix="alena-bench-")
    env = dict(os.environ, ALENA_HOME=home)
    sock, token = os.path.join(home, "alenad.sock"), os.path.join(home, "owner_ui.token")
    binary = os.path.join(ROOT, "target/release/alenad")

    def start():
        began = time.time()
        proc = subprocess.Popen([binary], env=env, stderr=subprocess.DEVNULL)

        def connect():
            try:
                return Rpc(sock, open(token).read(), "owner_ui")
            except OSError:
                return None

        rpc = wait("alenad", connect)
        rpc.call("snapshot.get")
        return proc, rpc, (time.time() - began) * 1000

    daemon, ui, _ = start()
    try:
        ids = [ui.call("workspaces.create", name=f"Bench {i}", mode="project", timezone="Asia/Jakarta")["id"] for i in range(WORKSPACES)]
        for i in range(TASKS):
            ui.call("tasks.create", workspace_id=ids[i % WORKSPACES], title=f"Task {i}")
        toggles = []
        for i in range(TOGGLES):
            task = ui.call("tasks.create", workspace_id=ids[0], title=f"Toggle {i}")
            began = time.time()
            ui.call("tasks.complete", task_id=task["id"], expected_version=task["version"])
            ui.call("tasks.get", task_id=task["id"])
            toggles.append((time.time() - began) * 1000)
        reads = []
        for _ in range(50):
            began = time.time()
            ui.call("snapshot.get")
            reads.append((time.time() - began) * 1000)
        daemon.kill()
        daemon.wait()
        daemon, ui, restart = start()
        time.sleep(idle)
        rss, cpu = subprocess.check_output(["ps", "-o", "rss=,%cpu=", "-p", str(daemon.pid)], text=True).split()
        size = sum(os.path.getsize(os.path.join(d, f)) for d, _, fs in os.walk(home) for f in fs if not f.endswith(".sock"))
        print(f"dataset: {TASKS + TOGGLES} tasks, {WORKSPACES} workspaces")
        print(f"complete + read back p95: {p95(toggles):.1f} ms (target <= 150)")
        print(f"snapshot.get p95: {p95(reads):.1f} ms")
        print(f"restart after kill to first snapshot: {restart:.0f} ms (target <= 5000)")
        print(f"daemon idle after {idle}s: RSS {int(rss) / 1024:.1f} MiB, CPU {cpu}% (one core = 100%)")
        print(f"data folder: {size / 1048576:.1f} MiB")
    finally:
        daemon.terminate()
        daemon.wait()
        subprocess.run(["rm", "-r", home])


if __name__ == "__main__":
    main()
