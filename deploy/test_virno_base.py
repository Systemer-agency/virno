"""Checks deploy/virno-base against a server that answers as the program does, with a stand-in for
docker: what it sends, what it shows, and that the administrator's password goes nowhere else.

    python3 -B deploy/test_virno_base.py
"""

import json
import os
import subprocess
import tempfile
import threading
import unittest
import urllib.parse
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path

SCRIPT = Path(__file__).with_name("virno-base")
ADMIN = 'сек"рет\\1'


class Server(BaseHTTPRequestHandler):
    calls: list[dict] = []
    bases = ["ТОВ «Приклад»"]

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        Server.calls.append(body)
        params = body["params"]
        if params.get("serverPassword") != ADMIN:
            answer = {"error": {"code": -32001, "message": "Неправильний пароль"}}
        elif body["method"] == "infobase.listAll":
            answer = {"result": {"bases": [{"id": "b", "name": n} for n in Server.bases]}}
        elif params["name"] in Server.bases:
            answer = {"error": {"code": 1005, "message": f'База "{params["name"]}" уже є'}}
        else:
            answer = {"result": {"id": "new-1", "token": "t", "session": {"id": "s"}}}
        data = json.dumps({"jsonrpc": "2.0", "id": 1, **answer}, ensure_ascii=False)
        data = data.replace('": ', '":').encode()
        self.send_response(200)
        self.end_headers()
        self.wfile.write(data)

    def log_message(self, *_):
        pass


class VirnoBase(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.server = HTTPServer(("127.0.0.1", 0), Server)
        threading.Thread(target=cls.server.serve_forever, daemon=True).start()
        cls.site = f"http://127.0.0.1:{cls.server.server_port}"
        cls.bin = tempfile.TemporaryDirectory()
        cls.container = Path(cls.bin.name, "container")
        docker = Path(cls.bin.name, "docker")
        docker.write_text(
            "#!/bin/sh\n"
            f'if [ "$1" = compose ]; then cat "{cls.container}"; exit; fi\n'
            f"printf '%s\\n' 'PATH=/usr/bin' 'OBLIK_SERVER_ADMIN_PASSWORD={ADMIN}'"
            f" 'OBLIK_ALLOW_ORIGINS={cls.site}'\n"
        )
        docker.chmod(0o755)

    @classmethod
    def tearDownClass(cls):
        cls.server.shutdown()
        cls.server.server_close()
        cls.bin.cleanup()

    def setUp(self):
        Server.calls.clear()
        self.container.write_text("virno-1\n")

    def run_script(self, *args):
        return subprocess.run(
            [str(SCRIPT), *args],
            capture_output=True,
            text=True,
            env={**os.environ, "PATH": f"{self.bin.name}:{os.environ['PATH']}", "NO_PROXY": "*"},
            check=False,
        )

    def test_creates_a_base_for_each_pair(self):
        r = self.run_script(
            "add", 'ТОВ "Лін\\ія" & Ко', "Олена Приклад", "ФОП Зразок", "Ігор О'Зразок"
        )
        self.assertEqual(r.returncode, 0, r.stderr)
        first, second = (c["params"] for c in Server.calls)
        self.assertEqual(Server.calls[0]["method"], "infobase.create")
        self.assertEqual(first["name"], 'ТОВ "Лін\\ія" & Ко')
        self.assertEqual(first["template"], "empty")
        self.assertEqual(first["firstUser"]["name"], "Олена Приклад")
        self.assertEqual(second["firstUser"]["name"], "Ігор О'Зразок")
        passwords = {p["firstUser"]["password"] for p in (first, second)}
        self.assertEqual({len(p) for p in passwords}, {20})
        self.assertEqual(len(passwords), 2)
        for p in passwords:
            self.assertIn(p, r.stdout)
        links = [w for w in r.stdout.split() if "/login#/login?name=" in w]
        self.assertEqual(
            [urllib.parse.unquote(link.split("name=")[1]) for link in links],
            [first["name"], second["name"]],
        )
        self.assertTrue(links[0].startswith(self.site))

    def test_the_password_of_the_administrator_is_not_shown(self):
        for args in (["list"], ["add", "ФОП Зразок", "Ігор"], ["add", "ТОВ «Приклад»", "Ігор"]):
            r = self.run_script(*args)
            self.assertNotIn("рет", r.stdout + r.stderr)

    def test_a_refused_base_does_not_stop_the_others(self):
        r = self.run_script("add", "ТОВ «Приклад»", "Олена", "ФОП Зразок", "Ігор")
        self.assertEqual(r.returncode, 1)
        self.assertIn('✗ ТОВ «Приклад»: База "ТОВ «Приклад»" уже є', r.stderr)
        self.assertIn("✓ ФОП Зразок", r.stdout)

    def test_lists_the_bases(self):
        Server.bases.append('ТОВ "Лін\\ія"')
        self.addCleanup(Server.bases.pop)
        r = self.run_script("list")
        self.assertEqual(r.stdout.splitlines(), ["ТОВ «Приклад»", 'ТОВ "Лін\\ія"'])

    def test_refuses_wrong_arguments_and_a_stopped_program(self):
        for args in ([], ["add"], ["add", "ТОВ «Приклад»"], ["remove", "a"]):
            self.assertEqual(self.run_script(*args).returncode, 2, args)
        self.assertEqual(self.run_script("add", "a\nb", "Ігор").returncode, 1)
        self.container.write_text("")
        r = self.run_script("list")
        self.assertEqual(r.returncode, 1)
        self.assertIn("docker compose up -d", r.stderr)
        self.assertEqual(Server.calls, [])


if __name__ == "__main__":
    unittest.main()
