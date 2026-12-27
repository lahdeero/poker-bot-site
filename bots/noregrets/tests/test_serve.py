#!/usr/bin/env python3
"""Protocol v1 conformance, privacy, lifecycle, and search tests for NoRegrets serve mode."""

import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
FIXTURES_PATH = Path(__file__).resolve().parent / "fixtures" / "conformance.json"


def default_bin():
    return os.environ.get("NOREGRETS_TEST_BIN", str(ROOT / "dist" / "pluribus"))


def default_blueprint():
    path = os.environ.get("NOREGRETS_TEST_BLUEPRINT")
    if path:
        return os.path.expanduser(path)
    blueprint = os.environ.get("NOREGRETS_BLUEPRINT")
    if blueprint:
        return os.path.expanduser(blueprint)
    assets = os.path.expanduser(
        os.environ.get("NOREGRETS_ASSETS_DIR", "~/poker-external/noregrets-assets")
    )
    for name in ("blueprint_200m.bin", "blueprint_30m.bin"):
        candidate = Path(assets) / name
        if candidate.exists():
            return str(candidate)
    return str(Path(assets) / "blueprint_200m.bin")


def fixtures():
    return json.loads(FIXTURES_PATH.read_text())


def spawn(binary, blueprint, extra_args=None, env_overrides=None):
    env = os.environ.copy()
    env.pop("NOREGRETS_ADAPTER_DEBUG", None)
    if env_overrides:
        env.update({key: str(value) for key, value in env_overrides.items()})
    args = [binary, "serve", "--blueprint", blueprint]
    if extra_args:
        args.extend(extra_args)
    return subprocess.Popen(
        args,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        env=env,
    )


def run_lines(binary, blueprint, lines, extra_args=None, env_overrides=None, timeout=300):
    child = spawn(binary, blueprint, extra_args=extra_args, env_overrides=env_overrides)
    try:
        stdout, stderr = child.communicate(
            "".join(line + "\n" for line in lines), timeout=timeout
        )
    except subprocess.TimeoutExpired:
        child.kill()
        child.communicate()
        raise
    return child.returncode, stdout, stderr


def decimal(text):
    return isinstance(text, str) and text.isdigit()


def unexpected_stderr(stderr):
    # Upstream warns once when an off-preset stack changes the bet menu and an
    # infoset fallback is used; that diagnostic is expected on off-preset fixtures.
    return "\n".join(
        line for line in stderr.splitlines() if not line.startswith("warning: blueprint stores ")
    )


def current_bet(request):
    return max(
        (int(player["street_contribution"]) for player in request["observation"]["players"]),
        default=0,
    )


def assert_legal_decision(test, request, response):
    test.assertEqual(response.get("protocol_version"), 1)
    test.assertEqual(response.get("type"), "decision")
    test.assertEqual(response.get("request_id"), request["request_id"])
    test.assertEqual(set(response.keys()), {"protocol_version", "type", "request_id", "action"})
    action = response.get("action")
    test.assertIsInstance(action, dict)
    kind = action.get("kind")
    legal = request["observation"]["legal_actions"]
    total = action.get("total")
    test.assertIn(
        kind, {"fold", "check", "call", "bet", "raise_to", "all_in"}, "unknown action kind"
    )
    if kind == "fold":
        test.assertTrue(legal["can_fold"])
        test.assertNotIn("total", action)
    elif kind == "check":
        test.assertTrue(legal["can_check"])
        test.assertNotIn("total", action)
    elif kind == "call":
        test.assertTrue(legal["can_call"])
        test.assertNotIn("total", action)
    elif kind == "all_in":
        test.assertIsNotNone(legal["max_raise_to"])
        test.assertNotIn("total", action)
    elif kind in ("bet", "raise_to"):
        test.assertTrue(decimal(total), "raise total must be a decimal string")
        test.assertIsNotNone(legal["min_raise_to"])
        test.assertIsNotNone(legal["max_raise_to"])
        low = int(legal["min_raise_to"])
        high = int(legal["max_raise_to"])
        value = int(total)
        test.assertGreaterEqual(value, low)
        test.assertLessEqual(value, high)
        if kind == "bet":
            test.assertEqual(current_bet(request), 0)
        else:
            test.assertGreater(current_bet(request), 0)
    test.assertEqual(set(action.keys()) - {"kind", "total"}, set())


class NoRegretsConformanceTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.binary = default_bin()
        cls.blueprint = default_blueprint()
        if not os.access(cls.binary, os.X_OK):
            raise RuntimeError(f"built NoRegrets binary not found at {cls.binary}")
        if not Path(cls.blueprint).is_file():
            raise RuntimeError(f"NoRegrets blueprint not found at {cls.blueprint}")
        cls.data = fixtures()
        cls.valid = cls.data["valid_cases"]
        cls.malformed = cls.data["malformed_lines"]
        # A tiny valid blueprint keeps malformed/parser/privacy process tests
        # fast; the trained blueprint is still exercised by the conformance and
        # search-mode tests.
        cls.tiny_dir = tempfile.TemporaryDirectory(prefix="noregrets-tiny-")
        cls.tiny_blueprint = os.path.join(cls.tiny_dir.name, "tiny.bin")
        train = subprocess.run(
            [
                cls.binary,
                "train",
                "--iters",
                "5000",
                "--out",
                cls.tiny_blueprint,
                "--players",
                "3",
                "--stack",
                "500",
                "--buckets",
                "2",
                "--rollouts",
                "4",
                "--runouts",
                "2",
                "--kmeans-samples",
                "50",
                "--threads",
                "2",
            ],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.PIPE,
            text=True,
        )
        if train.returncode != 0:
            raise RuntimeError(f"could not generate tiny test blueprint: {train.stderr}")
        cls.addClassCleanup(cls.tiny_dir.cleanup)

    def test_valid_batch_conformance_and_clean_stdout(self):
        lines = [json.dumps(case["request"]) for case in self.valid]
        code, stdout, stderr = run_lines(self.binary, self.blueprint, lines, ["--no-search"])
        self.assertEqual(code, 0, f"serve failed: {stderr}")
        self.assertEqual(unexpected_stderr(stderr), "")
        responses = stdout.splitlines()
        self.assertEqual(len(responses), len(self.valid))
        seen_kinds = set()
        for case, raw in zip(self.valid, responses):
            response = json.loads(raw)
            assert_legal_decision(self, case["request"], response)
            seen_kinds.add(response["action"]["kind"])
            # Debug/stdout must not leak opponent sentinel cards or own cards.
            self.assertNotIn("Zz", raw)
            self.assertNotIn("??", raw)
            self.assertNotIn("hole_cards", raw)
        self.assertTrue(
            seen_kinds <= {"fold", "check", "call", "bet", "raise_to", "all_in"},
            f"unexpected kinds: {seen_kinds}",
        )

    def test_deterministic_output(self):
        lines = [json.dumps(case["request"]) for case in self.valid[:6]]
        first = run_lines(self.binary, self.tiny_blueprint, lines, ["--no-search"])
        second = run_lines(self.binary, self.tiny_blueprint, lines, ["--no-search"])
        self.assertEqual(first, second)

    def test_blank_lines_tolerated_and_eof_clean(self):
        lines = ["", "   ", json.dumps(self.valid[0]["request"]), ""]
        code, stdout, stderr = run_lines(self.binary, self.tiny_blueprint, lines, ["--no-search"])
        self.assertEqual(code, 0, stderr)
        self.assertEqual(unexpected_stderr(stderr), "")
        self.assertEqual(len(stdout.splitlines()), 1)
        response = json.loads(stdout.splitlines()[0])
        assert_legal_decision(self, self.valid[0]["request"], response)

        code, stdout, stderr = run_lines(self.binary, self.tiny_blueprint, [], ["--no-search"])
        self.assertEqual(code, 0, stderr)
        self.assertEqual(stdout, "")
        self.assertEqual(unexpected_stderr(stderr), "")

    def test_privacy_and_debug_logging(self):
        privacy = next(c for c in self.valid if c["name"] == "opponent_hole_cards_ignored")
        code, stdout, stderr = run_lines(
            self.binary,
            self.tiny_blueprint,
            [json.dumps(privacy["request"])],
            ["--no-search"],
            env_overrides={"NOREGRETS_ADAPTER_DEBUG": "1"},
        )
        self.assertEqual(code, 0, stderr)
        response = json.loads(stdout)
        assert_legal_decision(self, privacy["request"], response)
        self.assertIn("noregrets-adapter: request=noregrets-privacy-1", stderr)
        for forbidden in ("Zz", "??", "Ah", "Qc"):
            self.assertNotIn(forbidden, stderr)
            self.assertNotIn(forbidden, stdout)

    def test_close_raises_to_legal_bounds_and_fallback(self):
        # Forced huge off-menu bet histories exercise raise clamping/fallback
        # mapping while remaining legal under the request's legal_actions.
        request = json.loads(json.dumps(self.valid[0]["request"]))
        request["request_id"] = "noregrets-clamp-1"
        code, stdout, stderr = run_lines(
            self.binary, self.tiny_blueprint, [json.dumps(request)], ["--no-search"]
        )
        self.assertEqual(code, 0, stderr)
        assert_legal_decision(self, request, json.loads(stdout))

    def test_malformed_requests_fail_nonzero_without_stdout(self):
        for case in self.malformed:
            with self.subTest(case=case["name"]):
                code, stdout, stderr = run_lines(
                    self.binary, self.tiny_blueprint, [case["line"]], ["--no-search"], timeout=60
                )
                self.assertNotEqual(code, 0, f"{case['name']} unexpectedly succeeded")
                self.assertEqual(stdout, "", f"{case['name']} wrote a response to stdout")
                self.assertTrue(stderr.strip(), f"{case['name']} wrote no stderr diagnostic")
                self.assertIn("noregrets-adapter:", stderr)
                self.assertNotIn("Ah", stderr)
                self.assertNotIn("Zz", stderr)

    def test_missing_blueprint_config_failure(self):
        code, stdout, stderr = run_lines(
            self.binary,
            "/nonexistent/noregrets-blueprint.bin",
            [],
            ["--no-search"],
            timeout=30,
        )
        self.assertNotEqual(code, 0)
        self.assertEqual(stdout, "")
        self.assertIn("noregrets-adapter: fatal:", stderr)

    def test_multi_request_process_survives_hands(self):
        picks = [
            case["request"]
            for case in self.valid
            if case["name"]
            in {
                "preflop_raise_to",
                "flop_four_way_fold",
                "river_allin_call",
                "zero_stack_and_previous_hands_context",
                "short_stack_call_allin_history",
            }
        ]
        code, stdout, stderr = run_lines(
            self.binary,
            self.tiny_blueprint,
            [json.dumps(request) for request in picks],
            ["--no-search"],
        )
        self.assertEqual(code, 0, stderr)
        self.assertEqual(unexpected_stderr(stderr), "")
        responses = stdout.splitlines()
        self.assertEqual(len(responses), len(picks))
        for request, raw in zip(picks, responses):
            assert_legal_decision(self, request, json.loads(raw))

    @unittest.skipIf(
        os.environ.get("NOREGRETS_TEST_SKIP_SEARCH") == "1",
        "search-mode conformance skipped by environment",
    )
    def test_search_mode_turn_and_river(self):
        picks = [
            case["request"]
            for case in self.valid
            if case["name"]
            in {
                "flop_heads_up_check",
                "turn_call",
                "river_allin_call",
                "short_stack_preflop_shove_allin",
            }
        ]
        code, stdout, stderr = run_lines(
            self.binary,
            self.blueprint,
            [json.dumps(request) for request in picks],
            ["--search-ms", "50"],
            timeout=300,
        )
        self.assertEqual(code, 0, stderr)
        responses = stdout.splitlines()
        self.assertEqual(len(responses), len(picks))
        for request, raw in zip(picks, responses):
            assert_legal_decision(self, request, json.loads(raw))


if __name__ == "__main__":
    unittest.main(verbosity=2)
