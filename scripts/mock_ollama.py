#!/usr/bin/env python3
"""Minimal mock Ollama server for AgentFit demos and manual testing.

Serves the workspace fixtures under /api/version, /api/tags, /api/ps,
/api/show and /api/chat. Standard library only.

Examples:
  python3 scripts/mock_ollama.py --port 11500
  python3 scripts/mock_ollama.py --scenario no-tool --port 11501

Then in another terminal:
  agentfit doctor --ollama-url http://127.0.0.1:11500
  agentfit test demo-coder:7b --ollama-url http://127.0.0.1:11500
"""

from __future__ import annotations

import argparse
import json
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

FIXTURES = Path(__file__).resolve().parent.parent / "fixtures" / "ollama"


class Handler(BaseHTTPRequestHandler):
    scenario = "tool"
    delay = 0.0

    def log_message(self, fmt: str, *args) -> None:  # quiet by default
        if self.server.verbose:  # type: ignore[attr-defined]
            super().log_message(fmt, *args)

    def _send(self, status: int, payload: bytes, content_type: str = "application/json") -> None:
        self.send_response(status)
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(payload)))
        self.end_headers()
        self.wfile.write(payload)

    def _send_json(self, status: int, value) -> None:
        self._send(status, json.dumps(value, indent=2).encode())

    def _fixture(self, name: str) -> bytes:
        return (FIXTURES / name).read_bytes()

    def do_GET(self) -> None:  # noqa: N802
        path = self.path.split("?", 1)[0]
        if path == "/api/version":
            self._send(200, self._fixture("version.json"))
        elif path == "/api/tags":
            self._send(200, self._fixture("tags.json"))
        elif path == "/api/ps":
            self._send(200, self._fixture("ps.json"))
        else:
            self._send_json(404, {"error": f"not found: {path}"})

    def do_POST(self) -> None:  # noqa: N802
        length = int(self.headers.get("Content-Length", "0"))
        raw = self.rfile.read(length) if length else b"{}"
        try:
            body = json.loads(raw or b"{}")
        except json.JSONDecodeError:
            body = {}
        path = self.path.split("?", 1)[0]

        if path == "/api/show":
            model = str(body.get("model", ""))
            if "demo-coder" in model:
                self._send(200, self._fixture("show-demo-coder.json"))
            elif "demo-small" in model:
                self._send(200, self._fixture("show-demo-small.json"))
            else:
                self._send_json(404, {"error": f"model '{model}' not found (mock)"})
            return

        if path == "/api/chat":
            if self.delay:
                time.sleep(self.delay)
            if self.scenario == "no-tool":
                self._send(200, self._fixture("chat-no-tool.json"))
            elif self.scenario == "declined":
                self._send(200, self._fixture("chat-declined.json"))
            elif self.scenario == "empty":
                self._send(200, self._fixture("chat-empty.json"))
            elif self.scenario == "length":
                self._send(200, self._fixture("chat-length.json"))
            elif self.scenario == "content-call":
                self._send(200, self._fixture("chat-content-tool-call.json"))
            elif self.scenario == "wrong-name":
                self._send(200, self._fixture("chat-wrong-name.json"))
            elif self.scenario == "malformed":
                self._send_json(
                    200,
                    {
                        "model": "demo-coder:7b",
                        "message": {
                            "role": "assistant",
                            "content": "",
                            "tool_calls": [
                                {
                                    "function": {
                                        "name": "agentfit_ping",
                                        "arguments": "{not valid json",
                                    }
                                }
                            ],
                        },
                        "done": True,
                    },
                )
            elif self.scenario == "error":
                self._send_json(500, {"error": "mock model does not support tools"})
            else:
                self._send(200, self._fixture("chat-tool-call.json"))
            return

        self._send_json(404, {"error": f"not found: {path}"})


def main() -> None:
    parser = argparse.ArgumentParser(description="Mock Ollama server for AgentFit demos")
    parser.add_argument("--port", type=int, default=11500)
    parser.add_argument("--host", default="127.0.0.1")
    parser.add_argument(
        "--scenario",
        choices=[
            "tool",
            "no-tool",
            "wrong-name",
            "malformed",
            "content-call",
            "declined",
            "empty",
            "length",
            "error",
        ],
        default="tool",
    )
    parser.add_argument("--delay", type=float, default=0.0, help="delay /api/chat responses (s)")
    parser.add_argument("--verbose", action="store_true")
    args = parser.parse_args()

    Handler.scenario = args.scenario
    Handler.delay = args.delay
    server = ThreadingHTTPServer((args.host, args.port), Handler)
    server.verbose = args.verbose  # type: ignore[attr-defined]
    print(f"mock Ollama on http://{args.host}:{args.port} (scenario={args.scenario})")
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        pass
    finally:
        server.server_close()


if __name__ == "__main__":
    main()
