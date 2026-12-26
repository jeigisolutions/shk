"""Deterministic loopback services for real npm, gh and kubectl processes, without accounts."""

from __future__ import annotations

import json
import ssl
import threading
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

from release_tools import run


class Service(BaseHTTPRequestHandler):
    """Serve only the package, discovery and GitHub data used by the fixtures."""

    def log_message(self, *args):
        """Suppress access logging for the local server."""

    def reply(self, body, status=200):
        """Return JSON with a deterministic content length."""
        data = json.dumps(body).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):
        """Serve npm metadata, GitHub REST and Kubernetes discovery without forwarding requests."""
        path = self.path.split("?")[0].removeprefix("/api/v3")
        if self.server.kind == "npm":
            name = path.removeprefix("/")
            if not name.startswith("probe-"):
                self.reply({"error": "unknown fixture"}, 404)
                return
            versions = ["1.0.0", "1.1.0", "2.0.0"] if self.server.failed else ["1.0.0"]
            self.reply({
                "name": name,
                "dist-tags": {"latest": versions[-1]},
                "versions": {v: {"name": name, "version": v} for v in versions},
            })
            return
        if path.endswith("/runs/1"):
            self.reply(
                {
                    "id": 1,
                    "name": "Build",
                    "workflow_id": 1,
                    "status": "completed",
                    "conclusion": "success",
                    "display_title": "Probe",
                    "head_branch": "main",
                    "head_sha": "1" * 40,
                    "event": "push",
                    "created_at": "2025-01-01T00:00:00Z",
                    "updated_at": "2025-01-01T00:01:00Z",
                    "jobs_url": self.server.origin
                    + "/api/v3/repos/sample/project/actions/runs/1/jobs",
                }
            )
        elif path.endswith("/workflows/1"):
            self.reply({"id": 1, "name": "Build"})
        elif path.endswith("/artifacts"):
            self.reply({"total_count": 0, "artifacts": []})
        elif path.endswith("/jobs"):
            self.reply(
                {
                    "total_count": 1,
                    "jobs": [
                        {
                            "id": 1,
                            "name": "test",
                            "status": "completed",
                            "conclusion": "success",
                        }
                    ],
                }
            )
        elif path == "/api":
            self.reply({"kind": "APIVersions", "versions": ["v1"]})
        elif path == "/apis":
            version = {"groupVersion": "apps/v1", "version": "v1"}
            self.reply(
                {
                    "kind": "APIGroupList",
                    "apiVersion": "v1",
                    "groups": [
                        {
                            "name": "apps",
                            "versions": [version],
                            "preferredVersion": version,
                        }
                    ],
                }
            )
        elif path == "/apis/apps/v1":
            self.reply(
                {
                    "kind": "APIResourceList",
                    "groupVersion": "apps/v1",
                    "resources": [
                        {
                            "name": "deployments",
                            "singularName": "deployment",
                            "namespaced": True,
                            "kind": "Deployment",
                            "verbs": ["get", "list", "watch"],
                        }
                    ],
                }
            )
        elif path.endswith(("/deployments/price", "/deployments")):
            obj = {
                "apiVersion": "apps/v1",
                "kind": "Deployment",
                "metadata": {"name": "price", "namespace": "default", "generation": 1},
                "spec": {"replicas": 1},
                "status": {
                    "observedGeneration": 1,
                    "updatedReplicas": 1,
                    "replicas": 1,
                    "availableReplicas": 1,
                },
            }
            self.reply(
                obj
                if path.endswith("/price")
                else {"apiVersion": "apps/v1", "kind": "DeploymentList", "items": [obj]}
            )
        elif path == "/api/v1":
            self.reply(
                {
                    "kind": "APIResourceList",
                    "groupVersion": "v1",
                    "resources": [
                        {
                            "name": "pods",
                            "singularName": "pod",
                            "namespaced": True,
                            "kind": "Pod",
                            "verbs": ["get", "list"],
                        }
                    ],
                }
            )
        elif path.endswith("/pods"):
            pod = {
                "apiVersion": "v1",
                "kind": "Pod",
                "metadata": {"name": "price", "namespace": "default"},
                "status": {
                    "phase": "Running",
                    "containerStatuses": [
                        {"name": "app", "ready": True, "restartCount": 0}
                    ],
                },
            }
            self.reply({"kind": "PodList", "apiVersion": "v1", "items": [pod]})
        else:
            self.reply(
                {
                    "kind": "Status",
                    "apiVersion": "v1",
                    "status": "Failure",
                    "reason": "NotFound",
                    "message": "missing",
                    "details": {"kind": "pods", "name": "missing"},
                    "code": 404,
                },
                404,
            )

    def do_POST(self):
        """Handle GitHub GraphQL check rollups."""
        query = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        if self.server.failed:
            self.reply({"errors": [{"message": "missing", "type": "NOT_FOUND"}]})
            return
        q = query["query"]
        if "PullRequestForRun" in q:
            self.reply({"data": {"repository": {"pullRequests": {"nodes": []}}}})
            return
        if "__type(" in q:
            types = (
                ["WorkflowRun"]
                if "WorkflowRun" in q
                else ["PullRequest", "StatusCheckRollupContextConnection"]
            )
            self.reply({"data": {k: {"fields": []} for k in types}})
            return
        context = {
            "__typename": "StatusContext",
            "context": "test",
            "state": "SUCCESS",
            "description": "ok",
        }
        rollup = {"contexts": {"nodes": [context], "pageInfo": {"hasNextPage": False}}}
        commit = {"statusCheckRollup": rollup}
        self.reply(
            {
                "data": {"node": {"statusCheckRollup": {"nodes": [{"commit": commit}]}}}
                if "node(" in q
                else {
                    "repository": {
                        "pullRequest": {
                            "number": 1,
                            "id": "PR_1",
                            "headRefName": "main",
                        }
                    }
                }
            }
        )


@contextmanager
def local_service(kind, path, env, failed):
    """Only alter the subprocess environment. Trust an ephemeral loopback certificate for gh."""
    if not kind:
        yield
        return
    with ThreadingHTTPServer(("127.0.0.1", 0), Service) as server:
        server.kind = kind
        server.failed = failed
        host = f"127.0.0.1:{server.server_port}"
        if kind == "gh":
            config = "[req]\ndistinguished_name=dn\n[dn]\n[extensions]\nsubjectAltName=IP:127.0.0.1\n"
            (path / "tls.cnf").write_text(config)
            run(
                [
                    "openssl",
                    "req",
                    "-newkey",
                    "rsa:2048",
                    "-nodes",
                    "-x509",
                    "-days",
                    "1",
                    "-subj",
                    "/CN=localhost",
                    "-config",
                    "tls.cnf",
                    "-extensions",
                    "extensions",
                    "-keyout",
                    "key.pem",
                    "-out",
                    "cert.pem",
                ],
                path,
            )
            ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
            ctx.load_cert_chain(path / "cert.pem", path / "key.pem")
            server.socket = ctx.wrap_socket(server.socket, server_side=True)
            server.origin = "https://" + host
            env.update(
                GH_HOST=host,
                GH_ENTERPRISE_TOKEN="fixture",
                GH_TOKEN="fixture",
                GH_CONFIG_DIR=str(path / "gh"),
                SSL_CERT_FILE=str(path / "cert.pem"),
                GH_PROMPT_DISABLED="1",
                GH_NO_UPDATE_NOTIFIER="1",
                GH_NO_EXTENSION_UPDATE_NOTIFIER="1",
            )
        elif kind == "npm":
            env.update(
                npm_config_registry="http://" + host + "/",
                npm_config_cache=str(path / ".npm-cache"),
                npm_config_update_notifier="false",
                npm_config_fetch_retries="0",
                npm_config_color="false",
            )
        else:
            config = {
                "apiVersion": "v1",
                "kind": "Config",
                "clusters": [{"name": "test", "cluster": {"server": "http://" + host}}],
                "contexts": [
                    {"name": "test", "context": {"cluster": "test", "user": "test"}}
                ],
                "current-context": "test",
                "users": [{"name": "test", "user": {}}],
            }
            (path / "config").write_text(json.dumps(config))
            env["KUBECONFIG"] = str(path / "config")
        thread = threading.Thread(
            target=server.serve_forever, args=(0.05,), daemon=True
        )
        thread.start()
        try:
            yield
        finally:
            server.shutdown()
            thread.join()
