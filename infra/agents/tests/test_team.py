"""Evidence, provider, OS command, and real graph regression tests."""
import json
import os
from pathlib import Path
import subprocess
import sys
import threading
import tempfile
import unittest
from unittest.mock import patch
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from evidence import changed_paths, validate_observation
import providers
import system_ops
import team
import local_runtime


class EvidenceTests(unittest.TestCase):
    def payload(self, **changes):
        return {"status":"completed", "summary":"Tests passed", "evidence_quote":"Ran 5 tests", **changes}

    def test_valid_quote(self):
        self.assertEqual(validate_observation(self.payload(), "Ran  5\n tests\nOK"), [])

    def test_invented_quote(self):
        self.assertTrue(validate_observation(self.payload(), "FAILED"))

    def test_blocked(self):
        self.assertTrue(validate_observation(self.payload(status="blocked"), "Ran 5 tests"))

    def test_malformed(self):
        for value in [None, [], True, 1, "hello", {}, {"status":[]}, {"status":True}]:
            with self.subTest(value=value):
                self.assertTrue(validate_observation(value, None))

    def test_empty_long_and_extra_fields(self):
        for changes in [{"summary":" "}, {"summary":"x"*3001}, {"evidence_quote":5}, {"command":"erase"}]:
            self.assertTrue(validate_observation(self.payload(**changes), "Ran 5 tests"))

    def test_none_additions_deletions(self):
        self.assertEqual(changed_paths({"old":None}, {"new":None}), ["new","old"])

    def test_unchanged(self):
        self.assertEqual(changed_paths({"src/lib.rs":"same"}, {"src/lib.rs":"same"}), [])


class ProviderTests(unittest.TestCase):
    def test_secret_overrides_removed(self):
        fake={"ANTHROPIC_API_KEY":"secret", "OPENAI_API_KEY":"secret", "CODEX_API_KEY":"secret", "CLAUDE_CODE_USE_BEDROCK":"1", "CLAUDE_CODE_OAUTH_TOKEN":"secret", "PATH":"keep"}
        with patch.dict(os.environ,fake,clear=True):
            self.assertEqual(providers.subscription_env(), {"PATH":"keep"})

    def test_console_auth_rejected(self):
        with patch.object(providers,"executable",return_value="claude"), patch.object(providers,"execute",return_value=json.dumps({"loggedIn":True,"authMethod":"api_key","subscriptionType":None})):
            with self.assertRaises(RuntimeError):
                providers.require_subscription("claude")

    def test_review_schema(self):
        for value in [{}, {"status":"approved","summary":"ok","issues":"none","deliverable":"ok"}]:
            with self.assertRaises(ValueError):
                providers.validate_result(value,providers.REVIEW_SCHEMA)


class SystemTests(unittest.TestCase):
    def test_service_mutations_are_named_and_not_forced(self):
        for action in ["start", "stop", "restart"]:
            args,env=system_ops.service_command(action,"ExampleService")
            self.assertEqual(env["LIGHT_SERVICE_TARGET"],"ExampleService")
            self.assertIn("-Name $env:LIGHT_SERVICE_TARGET",args[-1])
            self.assertNotIn("-Force",args[-1])

    def test_service_injection(self):
        for name in ["*","Spooler;whoami","Spooler\nStop-Service","","a/b"]:
            with self.assertRaises(ValueError):
                system_ops.service_command("stop",name)

    def test_service_status_only_reads(self):
        args,env=system_ops.service_command("status","Winmgmt")
        self.assertNotIn("Stop-Service",args[-1])
        self.assertNotIn("Start-Service",args[-1])
        self.assertEqual(env["LIGHT_SERVICE_TARGET"],"Winmgmt")

    def test_linux_service_probe_reads_init_name(self):
        command = ["cat", "/proc/1/comm"]
        completed = subprocess.CompletedProcess(command, 0, "systemd\n", "")
        with patch.object(system_ops.sys, "platform", "linux"), patch.object(
            system_ops.subprocess, "run", return_value=completed
        ) as run:
            result = system_ops.check("service_status")
        self.assertEqual(run.call_args.args[0], command)
        self.assertEqual(result, {"command": command, "exit_code": 0, "stdout": "systemd\n", "stderr": ""})

    def test_windows_service_probe_still_queries_winmgmt(self):
        with patch.object(system_ops.sys, "platform", "win32"), patch.object(
            system_ops, "service_action"
        ) as service_action:
            result = system_ops.check("service_status")
        service_action.assert_called_once_with("status", "Winmgmt")
        self.assertIs(result, service_action.return_value)

    def test_unknown_command(self):
        with self.assertRaises(ValueError):
            system_ops.check("arbitrary shell text")


class TeamTests(unittest.TestCase):
    def test_raw_output_quotes_are_not_json_escaped(self):
        text=team.evidence_text([{"exit_code":0,"stdout":'{"Status":"Running"}\n',"stderr":"Ran 23 tests\nOK"}])
        for quote in ['{"Status":"Running"}', 'Ran 23 tests\nOK']:
            self.assertEqual(validate_observation({"status":"completed","summary":"Scoped observation","evidence_quote":quote},text),[])

    def test_failed_check_overrides_model(self):
        reply={"status":"completed","summary":"All good","evidence_quote":"failure"}
        with patch.object(team,"check",return_value={"exit_code":1,"stderr":"failure"}), patch.object(team,"api",return_value={"done":True,"response":json.dumps(reply)}):
            result=team.system_worker("test_operator")({"task":"test"})
        self.assertIn("Executed system check failed",result["results"][0]["errors"])

    def test_truncated_response(self):
        with patch.object(team,"check",return_value={"exit_code":0}), patch.object(team,"api",return_value={"done":True,"done_reason":"length"}):
            self.assertTrue(team.system_worker("test_operator")({"task":"test"})["results"][0]["errors"])

    def test_failure_skips_reviewer(self):
        with patch.object(team,"invoke") as invoke:
            result=team.review_team({"errors":["bad evidence"]})
        invoke.assert_not_called()
        self.assertEqual(result["review"]["result"]["status"],"blocked")

    def test_missing_workers(self):
        self.assertTrue(team.validate_team({"results":[]})["errors"])

    def test_parallel_graph_and_join(self):
        barrier=threading.Barrier(3)
        def factory(name):
            def worker(state):
                barrier.wait(timeout=5)
                return {"results":[{"worker":name,"errors":[]}]}
            return worker
        review={"result":{"status":"approved","summary":"ok","issues":[],"deliverable":"checklist"}}
        with patch.object(team,"system_worker",side_effect=factory), patch.object(team,"invoke",return_value=review) as invoke:
            result=team.build_graph().invoke({"task":"test","results":[],"reviewer":"claude"})
        self.assertEqual(len(result["results"]),3)
        self.assertEqual(result["errors"],[])
        invoke.assert_called_once()


class LifecycleTests(unittest.TestCase):
    def test_failed_gpu_preflight_cleans_owned_server_and_lock(self):
        from unittest.mock import MagicMock
        server=MagicMock()
        server.poll.return_value=None
        with tempfile.TemporaryDirectory() as folder:
            run_dir=Path(folder)/"run"
            run_dir.mkdir()
            with patch.object(local_runtime.shutil,"which",return_value="ollama"), patch.object(local_runtime.socket,"socket"), patch.object(local_runtime.subprocess,"Popen",return_value=server), patch.object(local_runtime,"stop_owned") as stop, patch.object(local_runtime,"api",side_effect=[{}, {}, {"models":[{"name":local_runtime.MODEL,"size":100,"size_vram":50}]}]):
                with self.assertRaises(RuntimeError):
                    with local_runtime.managed_server(run_dir):
                        self.fail("Must not execute workers with partial GPU placement")
                stop.assert_called_once_with(server)
            self.assertFalse((Path(folder)/"local-team.lock").exists())

    def test_existing_lock_is_not_deleted(self):
        with tempfile.TemporaryDirectory() as folder:
            run_dir=Path(folder)/"run"
            run_dir.mkdir()
            lock=Path(folder)/"local-team.lock"
            lock.write_text("another-run")
            with patch.object(local_runtime.shutil,"which",return_value="ollama"):
                with self.assertRaises(FileExistsError):
                    with local_runtime.managed_server(run_dir):
                        self.fail("Must not share a worker runtime")
            self.assertEqual(lock.read_text(),"another-run")


if __name__ == "__main__":
    unittest.main()
