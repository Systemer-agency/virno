"""Checks deploy/virno-pay with a stand-in for docker and a server that answers as the program does:
what the payment service is asked, what it gets, and that the administrator's password goes only to
the program.

    python3 -B deploy/test_virno_pay.py
"""

import json
import os
import subprocess
import tempfile
import threading
import unittest
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path

SCRIPT = Path(__file__).with_name("virno-pay")
ADMIN = 'сек"рет\\1'
BASES = {"jsonrpc": "2.0", "id": 1, "result": {"bases": [{"id": "b-1", "name": "ТОВ «Приклад»"}]}}

DOCKER = """#!/bin/sh
if [ "$1 $2" = "compose ps" ]; then cat "$STAND/$4"; exit; fi
if [ "$1 $2" = "compose exec" ]; then
  shift 5
  for a in "$@"; do printf '%s\\n' "$a"; done > "$STAND/asked"
  cat > "$STAND/given"
  echo "№ 1"
  exit
fi
cat "$STAND/env"
"""


class Server(BaseHTTPRequestHandler):
    passwords: list[str] = []

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        Server.passwords.append(body["params"]["serverPassword"])
        assert body["method"] == "infobase.listAll"
        self.send_response(200)
        self.end_headers()
        self.wfile.write(json.dumps(BASES, ensure_ascii=False).encode())

    def log_message(self, *_):
        pass


class VirnoPay(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.server = HTTPServer(("127.0.0.1", 0), Server)
        threading.Thread(target=cls.server.serve_forever, daemon=True).start()

    @classmethod
    def tearDownClass(cls):
        cls.server.shutdown()
        cls.server.server_close()

    def setUp(self):
        Server.passwords.clear()
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.stand = Path(tmp.name)
        for service in ("virno", "pay"):
            (self.stand / service).write_text(f"{service}-1\n")
        (self.stand / "env").write_text(
            f"PATH=/usr/bin\nOBLIK_SERVER_ADMIN_PASSWORD={ADMIN}\n"
            f"OBLIK_ALLOW_ORIGINS=http://127.0.0.1:{self.server.server_port}\n"
        )
        (self.stand / "docker").write_text(DOCKER)
        (self.stand / "docker").chmod(0o755)

    def run_script(self, *args):
        path = f"{self.stand}:{os.environ['PATH']}"
        return subprocess.run(
            [str(SCRIPT), *args],
            capture_output=True,
            text=True,
            env={**os.environ, "PATH": path, "NO_PROXY": "*", "STAND": str(self.stand)},
            check=False,
        )

    def asked(self, *args):
        r = self.run_script(*args)
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(r.stdout, "№ 1\n")
        given = (self.stand / "given").read_text("utf-8").strip()
        self.assertNotIn("рет", given + r.stderr)
        return (self.stand / "asked").read_text("utf-8").splitlines(), json.loads(given or "null")

    def test_a_client_of_our_server_goes_with_the_list_of_the_databases(self):
        words, given = self.asked("add", "ТОВ «Приклад»", "team")
        self.assertEqual(words, ["add", "--package", "team", "--base", "--", "ТОВ «Приклад»"])
        self.assertEqual(given, BASES)
        self.assertEqual(Server.passwords, [ADMIN])

    def test_an_individual_sum_and_the_other_settings(self):
        words, _ = self.asked("add", "-1", "1500", "--days", "14", "--contact", "Олена Приклад")
        expected = ["add", "--sum", "1500", "--base", "--days", "14", "--contact", "Олена Приклад", "--", "-1"]
        self.assertEqual(words, expected)

    def test_what_needs_no_database_does_not_ask_the_program(self):
        for args, expected in (
            (["own", "ФОП Зразок", "one"], ["add", "--package", "one", "--own", "--", "ФОП Зразок"]),
            (["list"], ["list"]),
            (["until", "3", "31.12.2027"], ["until", "--", "3", "2027-12-31"]),
            (["cancel", "3"], ["cancel", "--", "3"]),
        ):
            self.assertEqual(self.asked(*args), (expected, None))
        self.assertEqual(Server.passwords, [])

    def test_an_order_of_the_website_is_linked_to_a_database(self):
        words, given = self.asked("link", "3", "ТОВ «Приклад»")
        self.assertEqual((words, given), (["link", "--", "3", "ТОВ «Приклад»"], BASES))

    def test_refuses_wrong_arguments_and_a_stopped_service(self):
        for args in ([], ["add", "x"], ["until", "3", "2027-12-31"], ["cancel"], ["list", "x"], ["nema"]):
            self.assertEqual(self.run_script(*args).returncode, 2, args)
        (self.stand / "pay").write_text("")
        r = self.run_script("list")
        self.assertEqual(r.returncode, 1)
        self.assertIn("docker compose up -d", r.stderr)
        self.assertFalse((self.stand / "asked").exists())


if __name__ == "__main__":
    unittest.main()
