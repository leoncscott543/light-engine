import sys
import json
import unittest
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from unittest.mock import patch
import run


class VerificationTests(unittest.TestCase):
    def check(self, code=0, events=None, after=None):
        if events is None:
            events = json.dumps({"type": "item.completed", "item": {"type": "agent_message", "text": json.dumps({"status": "completed"})}}) + '\n{"type":"turn.completed"}'
        with patch.object(run, "fingerprint", return_value=after or {"src/lib.rs": "original"}):
            return run.verify({"before": {"src/lib.rs": "original"},
                               "exit_code": code, "events": events})

    def test_completed_unchanged(self):
        self.assertTrue(self.check()["passed"])

    def test_worker_failure(self):
        self.assertFalse(self.check(code=1)["passed"])

    def test_missing_completion(self):
        self.assertFalse(self.check(events="")["passed"])

    def test_completed_turn_without_task_success(self):
        self.assertFalse(self.check(events='{"type":"turn.completed"}')["passed"])

    def test_kernel_change_rejected(self):
        self.assertFalse(self.check(after={"src/lib.rs": "changed"})["passed"])


if __name__ == "__main__":
    unittest.main()
