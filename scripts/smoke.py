#!/usr/bin/env python3
"""End-to-end smoke run against a live alenad and an isolated Herdr session.
The "agent" is a pane running `cat`, so the dispatched prompt is captured, never executed."""
import json, os, socket, subprocess, sys, tempfile, time, uuid

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SESSION = "alena-smoke"


class Rpc:
    def __init__(self, path, token, kind):
        self.s = socket.socket(socket.AF_UNIX)
        self.s.connect(path)
        self.f = self.s.makefile()
        self.n = 0
        self.call("session.hello", protocol_version="1.0", client_kind=kind, token=token)

    def call(self, method, **params):
        self.n += 1
        if method.split(".")[-1] not in ("list", "get", "daily", "health", "discover", "preview", "links", "hello"):
            params.setdefault("idempotency_key", str(uuid.uuid4()))
        self.s.sendall((json.dumps({"jsonrpc": "2.0", "id": self.n, "method": method, "params": params}) + "\n").encode())
        out = json.loads(self.f.readline())
        if "error" in out:
            raise RuntimeError(f"{method}: {out['error']['data']['error_code']}: {out['error']['message']}")
        return out["result"]


def herdr(sock, method, **params):
    s = socket.socket(socket.AF_UNIX)
    s.connect(sock)
    s.sendall((json.dumps({"id": "x", "method": method, "params": params}) + "\n").encode())
    out = json.loads(s.makefile().readline())
    assert "error" not in out, out
    return out["result"]


def wait(what, fn, seconds=20):
    end = time.time() + seconds
    while time.time() < end:
        value = fn()
        if value:
            return value
        time.sleep(0.25)
    raise AssertionError(f"timed out waiting for {what}")


def main():
    work = tempfile.mkdtemp(prefix="alena-smoke-")
    home = os.path.join(work, "home")
    env = dict(os.environ, ALENA_HOME=home)
    hsock = os.path.expanduser(f"~/.config/herdr/sessions/{SESSION}/herdr.sock")
    server = subprocess.Popen(["herdr", "--session", SESSION, "server"], cwd=work, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    daemon = None
    try:
        wait("herdr", lambda: os.path.exists(hsock))
        ws = herdr(hsock, "workspace.create", cwd=work, label="smoke")
        pane = ws["root_pane"]["pane_id"]
        # A stand-in process named like an agent; herdr only prompts a live agent process.
        herdr(hsock, "pane.send_text", pane_id=pane, text="bash -c 'exec -a claude cat' > received.txt\n")
        time.sleep(1.5)
        herdr(hsock, "pane.report_agent", pane_id=pane, source="alena-smoke", agent="claude", state="idle", agent_session_id="smoke-1")

        daemon = subprocess.Popen([os.path.join(ROOT, "target/debug/alenad")], env=env, stderr=open(os.path.join(work, "alenad.log"), "w"))
        sock = os.path.join(home, "alenad.sock")
        wait("alenad", lambda: os.path.exists(sock) and os.path.exists(os.path.join(home, "owner_ui.token")))
        time.sleep(0.3)
        ui = Rpc(sock, open(os.path.join(home, "owner_ui.token")).read(), "owner_ui")

        project = ui.call("workspaces.create", name="Smoke", mode="project", timezone="Asia/Jakarta")["id"]
        conn = ui.call("runtimes.connect", name=SESSION, endpoint=hsock)["id"]
        link = ui.call("workspaces.link_runtime", workspace_id=project, connection_id=conn, external_workspace_id=ws["workspace"]["workspace_id"])
        agent = wait("agent", lambda: next((a for a in ui.call("agents.list", workspace_id=project)["items"] if a["fresh"] and a["observed_state"] == "idle"), None))
        task = ui.call("tasks.create", workspace_id=project, title="Delegated smoke", kind="delegated")
        d = ui.call("runs.dispatch", task_id=task["id"], target_session_id=agent["id"], prompt="Please do the smoke work",
                    expected_version=1, target_fingerprint=agent["target_fingerprint"], owner_confirmation="smoke")
        run = d["run_id"]
        job = wait("delivery", lambda: next((j for j in ui.call("runs.get", run_id=run)["jobs"] if j["state"] not in ("queued", "claimed")), None))
        assert job["state"] == "succeeded", job
        received = os.path.join(work, "received.txt")
        wait("prompt text", lambda: os.path.exists(received) and "smoke work" in open(received).read())

        cli = os.path.join(ROOT, "target/debug/alena")
        def agent_cli(*args):
            out = subprocess.run([cli, "agent", *args], env=env, capture_output=True, text=True)
            assert out.returncode == 0, out.stderr
            return json.loads(out.stdout)

        screen = ui.call("agents.screen", target_session_id=agent["id"], target_fingerprint=agent["target_fingerprint"])["text"]
        assert "smoke work" in screen, screen

        agent_cli("report", "--run", run, "--seq", "1", "--kind", "progress", "--summary", "started")
        req = os.path.join(work, "req.json")
        json.dump({"external_request_id": "q1", "kind": "choice", "question": "Which layout?", "action_details": {"scope": "docs"},
                   "options": [{"id": "a", "label": "A", "meaning": "first"}]}, open(req, "w"))
        approval = agent_cli("request", "--run", run, "--request-file", req)["approval_id"]
        a = ui.call("approvals.get", approval_id=approval)
        try:
            ui.call("approvals.decide", approval_id=approval, expected_version=a["version"], fingerprint=a["request_fingerprint"],
                    decision="approve", option_id="a", confirmation_id=str(uuid.uuid4()))
            raise AssertionError("approve without a signed confirmation must be refused")
        except RuntimeError as e:
            assert "REQUIRES_USER_ACTION" in str(e), e
        ui.call("approvals.decide", approval_id=approval, expected_version=a["version"], fingerprint=a["request_fingerprint"],
                decision="reject", confirmation_id=str(uuid.uuid4()))
        got = agent_cli("decision", "--run", run, "--request", approval)
        assert got["decision"] == "reject", got
        assert agent_cli("decision", "--run", run, "--request", approval)["decision"] is None, "decision must be consumed once"

        agent_cli("report", "--run", run, "--seq", "2", "--kind", "completion", "--outcome", "success", "--summary", "done")
        t = ui.call("tasks.get", task_id=task["id"])
        assert t["status"] == "awaiting_review", t["status"]
        report = ui.call("runs.get", run_id=run)["reports"][0]["id"]
        ui.call("reviews.submit", task_id=task["id"], run_id=run, report_id=report, decision="accept",
                expected_version=t["version"], override_reason="smoke run has no tests")
        assert ui.call("tasks.get", task_id=task["id"])["status"] == "completed"
        daily = ui.call("reports.daily", local_date=ui.call("tasks.list", view="today")["local_date"], timezone="Asia/Jakarta")
        assert daily["completed_count"] == 1, daily
        if "--dump" in sys.argv:
            ui.call("notes.save", workspace_id=project, title="n", body="b")
            ui.call("tasks.create", workspace_id=project, title="Manual today", plan_date=ui.call("tasks.list", view="today")["local_date"])
            for m, p in [("system.health", {}), ("workspaces.list", {}), ("tasks.list", {"view": "today"}), ("tasks.get", {"task_id": task["id"]}),
                         ("agents.list", {}), ("runtimes.list", {}), ("runtimes.discover", {}), ("workspaces.links", {"workspace_id": project}),
                         ("runs.list", {}), ("runs.get", {"run_id": run}), ("approvals.list", {}), ("approvals.get", {"approval_id": approval}),
                         ("settings.get", {}), ("widgets.list", {}), ("backup.list", {}), ("notes.list", {}), ("focus.get", {}),
                         ("analytics.daily", {"timezone": "Asia/Jakarta"}), ("conversations.list", {}), ("events.list", {"limit": 2}), ("grants.list", {})]:
                try:
                    print(m, json.dumps(ui.call(m, **p))[:900])
                except RuntimeError as e:
                    print("ERR", e)
        print("SMOKE OK")
    finally:
        if daemon:
            daemon.terminate()
            daemon.wait()
        subprocess.run(["herdr", "--session", SESSION, "server", "stop"], capture_output=True)
        server.wait(timeout=10)
        subprocess.run(["herdr", "session", "delete", SESSION], capture_output=True)
        if "--keep" in sys.argv:
            print(work)


if __name__ == "__main__":
    main()
