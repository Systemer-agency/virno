"""The script of the copies outside the server, with a restic that only records its calls.

python3 -m unittest discover -s deploy/backup
"""

import json
import os
import subprocess
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).with_name("virno-backup.sh")

# Answers with the code in $FAKE/<command>, writes what it was asked.
RESTIC = """#!/bin/sh
echo "$RESTIC_REPOSITORY $*" >> "$FAKE/calls"
case "$1" in
  snapshots) echo '[{"time":"t","short_id":"a"},{"time":"t","short_id":"b"}]' ;;
  stats) echo '{"total_size":2048,"snapshots_count":2}' ;;
  restore) cp -r "$FAKE/stored/." "$VIRNO_BACKUP_RECOVER" ;;
esac
code=0
if [ -f "$FAKE/$1" ]; then read -r code < "$FAKE/$1"; fi
exit "$code"
"""

KEYS = {
    "VIRNO_R2_ACCOUNT_ID": "account",
    "VIRNO_R2_BUCKET": "virno-backups",
    "VIRNO_R2_ACCESS_KEY_ID": "id",
    "VIRNO_R2_SECRET_ACCESS_KEY": "secret",
    "RESTIC_PASSWORD": "password",
}


class Backup(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        for name in ("bin", "data/backups/tov", "data/backups/_catalog", "status", "recover", "fake"):
            (self.root / name).mkdir(parents=True)
        restic = self.root / "bin/restic"
        restic.write_text(RESTIC)
        restic.chmod(0o755)
        self.copy("tov", "2026-11-01_09-00-00_daily.db")
        self.copy("tov", "2026-11-02_09-00-00_manual.db")
        self.copy("tov", ".2026-11-03_09-00-00_daily.db.7-1.partial")
        self.copy("_catalog", "2026-11-02_01-00-00_daily.db")

    def copy(self, base, name):
        (self.root / "data/backups" / base / name).write_text(name)

    def answer(self, command, code):
        (self.root / "fake" / command).write_text(f"{code}\n")

    def run_script(self, command="once", keys=KEYS):
        env = {
            "PATH": f"{self.root / 'bin'}:{os.environ['PATH']}",
            "FAKE": str(self.root / "fake"),
            "VIRNO_BACKUP_DATA": str(self.root / "data"),
            "VIRNO_BACKUP_STATUS": str(self.root / "status"),
            "VIRNO_BACKUP_RECOVER": str(self.root / "recover"),
            "VIRNO_BACKUP_OWNER": f"{os.getuid()}:{os.getgid()}",
            **keys,
        }
        return subprocess.run(["sh", SCRIPT, command], env=env, capture_output=True, text=True)

    def status(self):
        return json.loads((self.root / "status/status.json").read_text())

    def calls(self):
        file = self.root / "fake/calls"
        return file.read_text().splitlines() if file.exists() else []

    def test_without_keys_it_only_says_that_the_copies_stay_here(self):
        self.assertEqual(self.run_script(keys={}).returncode, 0)
        self.assertEqual(self.status()["state"], "OFF")
        self.assertEqual(self.calls(), [])

    def test_half_of_the_keys_is_an_error_that_names_the_rest(self):
        done = self.run_script(keys={**KEYS, "RESTIC_PASSWORD": "", "VIRNO_R2_ACCOUNT_ID": ""})
        self.assertEqual(done.returncode, 1)
        self.assertEqual(self.status()["state"], "FAILED")
        self.assertIn("VIRNO_R2_ACCOUNT_ID VIRNO_BACKUP_PASSWORD", self.status()["error"])
        self.assertNotIn("secret", json.dumps(self.status()) + done.stderr + done.stdout)

    def test_a_run_sends_the_copies_and_names_the_newest_of_each_base(self):
        done = self.run_script()
        self.assertEqual(done.returncode, 0, done.stderr)
        status = self.status()
        self.assertEqual(status["state"], "OK")
        self.assertEqual(status["copies"], {"tov": "2026-11-02_09-00-00_manual.db"})
        self.assertEqual((status["snapshots"], status["bytes"]), (2, 2048))
        self.assertIsNotNone(status["successAt"])
        sent = [c for c in self.calls() if " backup " in c]
        self.assertEqual(len(sent), 1)
        self.assertTrue(
            sent[0].startswith("s3:https://account.r2.cloudflarestorage.com/virno-backups/restic ")
        )

    def test_old_copies_are_removed_once_a_day_and_the_storage_is_read_once_a_week(self):
        self.run_script()
        self.run_script()
        for word in (" forget ", " check "):
            self.assertEqual(len([c for c in self.calls() if word in c]), 1, word)

    def test_the_first_run_makes_the_storage(self):
        self.answer("cat", 10)
        self.assertEqual(self.run_script().returncode, 0)
        self.assertTrue(any(c.endswith(" init") for c in self.calls()))

    def test_a_storage_that_refuses_is_reported_and_the_last_success_stays(self):
        self.run_script()
        before = self.status()
        self.copy("tov", "2026-11-04_09-00-00_daily.db")
        for code, word in ((12, "VIRNO_BACKUP_PASSWORD"), (1, "не відповідає")):
            self.answer("cat", code)
            self.assertEqual(self.run_script().returncode, 1)
            status = self.status()
            self.assertEqual(status["state"], "FAILED")
            self.assertIn(word, status["error"])
            self.assertEqual(status["successAt"], before["successAt"])
            self.assertEqual(status["copies"], before["copies"])
        self.assertFalse(any(c.endswith(" init") for c in self.calls()))

    def test_a_server_without_copies_yet_is_not_an_error(self):
        (self.root / "data/backups").rename(self.root / "data/other")
        self.assertEqual(self.run_script().returncode, 0)
        self.assertEqual(self.status()["state"], "UNKNOWN")

    def test_a_new_server_gets_the_newest_copy_of_every_base(self):
        (self.root / "fake/stored").mkdir()
        (self.root / "data/backups").rename(self.root / "fake/stored/backups")
        recover = self.root / "recover"
        done = self.run_script("recover")
        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertEqual(
            (recover / "bases/tov/oblik.db").read_text(), "2026-11-02_09-00-00_manual.db"
        )
        self.assertEqual((recover / "catalog.db").read_text(), "2026-11-02_01-00-00_daily.db")
        # A second one would replace what people entered since.
        (recover / "bases/tov/oblik.db").write_text("new work")
        self.assertEqual(self.run_script("recover").returncode, 1)
        self.assertEqual((recover / "bases/tov/oblik.db").read_text(), "new work")


if __name__ == "__main__":
    unittest.main()
