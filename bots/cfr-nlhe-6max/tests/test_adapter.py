"""Conformance, privacy, lifecycle, and real-model tests for the CFR-NLHE-6max adapter."""

from __future__ import annotations

import copy
import gzip
import hashlib
import json
import os
from pathlib import Path
import re
import select
import shutil
import signal
import subprocess
import sys
import tempfile
import time
import unittest

ROOT = Path(__file__).resolve().parents[1]
REPO = ROOT.parents[1]
ADAPTER = ROOT / "adapter"
UPSTREAM = Path(os.environ.get("CFR_UPSTREAM_DIR", Path.home() / "poker-external" / "CFR-NLHE-6max")).expanduser()
ASSETS = Path(os.environ.get("CFR_ASSETS_DIR", Path.home() / "poker-external" / "cfr-nlhe-6max-assets")).expanduser()
if str(ADAPTER) not in sys.path:
    sys.path.insert(0, str(ADAPTER))
if str(UPSTREAM) not in sys.path:
    sys.path.insert(0, str(UPSTREAM))

from cfr_adapter import main as adapter_main  # noqa: E402
from cfr_adapter.backends import (  # noqa: E402
    AutoBackend,
    BackendError,
    NativeService,
    PythonAverageBackend,
    _distribution_index,
)
from cfr_adapter.engine import prepare_hand  # noqa: E402
from cfr_adapter.fallback import heuristic_decision, select_preset  # noqa: E402
from cfr_adapter.protocol import (  # noqa: E402
    ProtocolError,
    map_raise_target,
    parse_request_line,
    validate_action_for_request,
)

FIXTURES = json.loads((ROOT / "tests" / "fixtures" / "conformance.json").read_text())
CASES = {case["name"]: case for case in FIXTURES["cases"]}
TWO_PLAYER_CASES = [name for name, case in CASES.items() if len(case["request"]["hand"]["starting_stacks"]) == 2]
K50_SHA = [
    "084e243ded9fe93ad03cd59601f22f16c3210592f51e1e3646a60983b572c111",
    "c0bc6a8aa0535553118109d18a32d3b4dc6880e937c263cdc87472b1ae9f168f",
    "70c1cb5ecf4cd292e4c89dc2200f7c8381100be3b0288ceeb0a12a3e83977629",
]
CARD_PATTERN = re.compile(r"\b[2-9TJQKA][cdhs]\b")


def assert_legal_response(test: unittest.TestCase, request: dict, response: dict) -> None:
    test.assertEqual(response.get("protocol_version"), 1)
    test.assertEqual(response.get("type"), "decision")
    test.assertEqual(response.get("request_id"), request["request_id"])
    action = response.get("action")
    test.assertIsInstance(action, dict)
    kind = action.get("kind")
    legal = request["observation"]["legal_actions"]
    players = request["observation"]["players"]
    hero = next(player for player in players if player["id"] == request["player_id"])
    prior_bet = max(int(player["street_contribution"]) for player in players)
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
        test.assertIsNotNone(legal["min_raise_to"])
        test.assertIsNotNone(legal["max_raise_to"])
        total = action.get("total")
        test.assertIsInstance(total, str)
        test.assertRegex(total, r"^[0-9]+$")
        test.assertGreaterEqual(int(total), int(legal["min_raise_to"]))
        test.assertLessEqual(int(total), int(legal["max_raise_to"]))
        test.assertEqual(kind, "bet" if prior_bet == 0 else "raise_to")
    else:
        test.fail(f"unsupported response action {kind!r}")
    test.assertGreater(int(hero["stack"]), 0)


def adapter_env(**extra: str) -> dict[str, str]:
    env = os.environ.copy()
    env.update({
        "CFR_UPSTREAM_DIR": str(UPSTREAM),
        "CFR_ASSETS_DIR": str(ASSETS),
        "CFR_ADAPTER_DEBUG": "1",
    })
    env.update(extra)
    return env


def readline_with_timeout(stream, timeout: float) -> str:
    ready, _, _ = select.select([stream], [], [], timeout)
    if not ready:
        raise TimeoutError("adapter did not respond before timeout")
    line = stream.readline()
    if not line:
        raise EOFError("adapter closed stdout")
    return line


class ProtocolAndEngineTests(unittest.TestCase):
    def test_all_fixtures_parse_and_prepare(self):
        for name, case in CASES.items():
            parsed = parse_request_line(json.dumps(case["request"]))
            prepared = prepare_hand(parsed)
            self.assertEqual(prepared.parsed.request_id, name)
            self.assertEqual(prepared.view.street.value, parsed.street)
            self.assertEqual(tuple(prepared.view.hole_cards), parsed.hole_cards)
            self.assertEqual(len(prepared.order), len(parsed.starting_stacks))
            if name == "allin_only_raise_bound":
                self.assertEqual(parsed.legal.min_raise_to, 200)
                self.assertEqual(parsed.legal.max_raise_to, 200)
            if name == "short_stack_call_all_in":
                self.assertIsNone(parsed.legal.min_raise_to)
                self.assertIsNone(parsed.legal.max_raise_to)
                self.assertTrue(parsed.legal.can_call)
            if name == "river_check_option":
                self.assertTrue(parsed.legal.can_check)
            if name == "river_facing_all_in":
                self.assertFalse(parsed.legal.can_check)
                self.assertTrue(parsed.legal.can_call)
        request = dict(CASES["preflop_open"]["request"])
        request["previous_hands"] = []
        parse_request_line(json.dumps(request))
        prepare_hand(parse_request_line(json.dumps(request)))

    def test_privacy_ignores_opponent_hole_cards(self):
        for name, case in CASES.items():
            request = copy.deepcopy(case["request"])
            for player in request["observation"]["players"]:
                if player["id"] != request["player_id"]:
                    player["hole_cards"] = {"unexpected": ["secret"]}
            parsed = parse_request_line(json.dumps(request))
            prepare_hand(parsed)
            for player in request["observation"]["players"]:
                if player["id"] != request["player_id"]:
                    player["hole_cards"] = "not-a-card-code"
            prepare_hand(parse_request_line(json.dumps(request)))

    def test_own_hole_cards_are_required_and_validated(self):
        base = copy.deepcopy(CASES["preflop_open"]["request"])
        hero = next(player for player in base["observation"]["players"] if player["id"] == base["player_id"])
        for bad in (None, ["As"], ["As", "As"], ["As", "Zz"], "As Kd"):
            request = copy.deepcopy(base)
            next(player for player in request["observation"]["players"] if player["id"] == request["player_id"])["hole_cards"] = bad
            with self.assertRaises(ProtocolError):
                parse_request_line(json.dumps(request))
        flop = copy.deepcopy(CASES["flop_check_offmenu_bet"]["request"])
        next(player for player in flop["observation"]["players"] if player["id"] == flop["player_id"])["hole_cards"] = ["2c", "Kd"]
        with self.assertRaises(ProtocolError):
            parse_request_line(json.dumps(flop))
        self.assertIsNotNone(hero)

    def test_malformed_protocol_requests(self):
        base = copy.deepcopy(CASES["preflop_open"]["request"])

        def mutate(function):
            request = copy.deepcopy(base)
            function(request)
            return request

        malformed_cases = [
            "",
            "{",
            json.dumps([]),
            json.dumps(mutate(lambda r: r.update(protocol_version=2))),
            json.dumps(mutate(lambda r: r.update(protocol_version=True))),
            json.dumps(mutate(lambda r: r.update(type="decision"))),
            json.dumps(mutate(lambda r: r.pop("request_id"))),
            json.dumps(mutate(lambda r: r.update(request_id=""))),
            json.dumps(mutate(lambda r: r.update(game_id="x"))),
            json.dumps(mutate(lambda r: r.pop("hand"))),
            json.dumps(mutate(lambda r: r["hand"].update(hand_id="2"))),
            json.dumps(mutate(lambda r: r.pop("observation"))),
            json.dumps(mutate(lambda r: r["observation"].update(actor="102"))),
            json.dumps(mutate(lambda r: r["observation"].update(street="showdown"))),
            json.dumps(mutate(lambda r: r["observation"].update(board=["2c"]))),
            json.dumps(mutate(lambda r: r["observation"].update(board=["2c", "2c", "3d"]))),
            json.dumps(mutate(lambda r: r["observation"].update(pot="151"))),
            json.dumps(mutate(lambda r: r["observation"]["players"][0].update(stack="1949"))),
            json.dumps(mutate(lambda r: r["observation"]["players"][0].update(folded=True))),
            json.dumps(mutate(lambda r: r["observation"]["legal_actions"].update(can_check=True))),
            json.dumps(mutate(lambda r: r["observation"]["legal_actions"].update(can_call=False))),
            json.dumps(mutate(lambda r: r["observation"]["legal_actions"].update(can_fold=False))),
            json.dumps(mutate(lambda r: r["observation"]["legal_actions"].update(min_raise_to=None))),
            json.dumps(mutate(lambda r: r["observation"]["legal_actions"].update(max_raise_to="1999"))),
            json.dumps(mutate(lambda r: r["observation"]["legal_actions"].update(min_raise_to="2001"))),
            json.dumps(mutate(lambda r: r["hand"].update(starting_stacks=list(reversed(r["hand"]["starting_stacks"]))))),
            json.dumps(mutate(lambda r: r["hand"]["starting_stacks"][1].update(seat=0))),
            json.dumps(mutate(lambda r: r["hand"]["actions"].clear())),
            json.dumps(mutate(lambda r: r["hand"]["actions"][0].update(total="51"))),
            json.dumps(mutate(lambda r: r["hand"]["actions"][1].update(kind="fold"))),
            json.dumps(mutate(lambda r: r["hand"]["actions"][1].update(player_id="999"))),
            json.dumps(mutate(lambda r: r["hand"]["actions"].append({
                "street": "preflop", "player_id": "102", "kind": "fold", "total": "100"}))),
            json.dumps(mutate(lambda r: r["hand"]["actions"].insert(
                2, {"street": "flop", "player_id": "101", "kind": "check", "total": "0"}))),
            json.dumps(mutate(lambda r: r["hand"]["actions"].insert(
                2, {"street": "preflop", "player_id": "102", "kind": "check", "total": "100"}))),
            json.dumps(mutate(lambda r: r["hand"]["actions"].insert(
                2, {"street": "preflop", "player_id": "101", "kind": "raise_to", "total": "150"}))),
            json.dumps(mutate(lambda r: r["observation"].update(pot=150))),
            json.dumps(mutate(lambda r: r["observation"]["players"].pop())),
            json.dumps(mutate(lambda r: r["observation"]["players"][0].update(all_in=True, stack="0"))),
        ]
        for raw in malformed_cases:
            with self.subTest(raw=raw[:100]):
                with self.assertRaises(ProtocolError):
                    prepare_hand(parse_request_line(raw))

    def test_action_mapping_and_bounds(self):
        preflop = parse_request_line(json.dumps(CASES["preflop_open"]["request"]))
        self.assertEqual(map_raise_target(preflop, 150), ("raise_to", 200))
        self.assertEqual(map_raise_target(preflop, 251), ("raise_to", 251))
        self.assertEqual(map_raise_target(preflop, 1999), ("raise_to", 1999))
        self.assertEqual(map_raise_target(preflop, 2000), ("all_in", None))
        self.assertEqual(map_raise_target(preflop, 2500), ("all_in", None))
        self.assertEqual(validate_action_for_request(preflop, "fold", None), ("fold", None))
        self.assertEqual(validate_action_for_request(preflop, "call", None), ("call", None))
        self.assertEqual(validate_action_for_request(preflop, "raise_to", 300), ("raise_to", 300))
        self.assertEqual(validate_action_for_request(preflop, "all_in", None), ("all_in", None))
        with self.assertRaises(ProtocolError):
            validate_action_for_request(preflop, "check", None)
        with self.assertRaises(ProtocolError):
            validate_action_for_request(preflop, "bet", 300)
        with self.assertRaises(ProtocolError):
            validate_action_for_request(preflop, "raise_to", 199)
        with self.assertRaises(ProtocolError):
            validate_action_for_request(preflop, "raise_to", 2001)

        river = parse_request_line(json.dumps(CASES["river_check_option"]["request"]))
        self.assertEqual(validate_action_for_request(river, "check", None), ("check", None))
        self.assertEqual(map_raise_target(river, 100), ("bet", 100))
        with self.assertRaises(ProtocolError):
            validate_action_for_request(river, "call", None)
        with self.assertRaises(ProtocolError):
            validate_action_for_request(river, "raise_to", 200)

        only_allin = parse_request_line(json.dumps(CASES["allin_only_raise_bound"]["request"]))
        self.assertEqual(map_raise_target(only_allin, 200), ("all_in", None))
        self.assertEqual(map_raise_target(only_allin, 150), ("all_in", None))

        facing_allin = parse_request_line(json.dumps(CASES["river_facing_all_in"]["request"]))
        with self.assertRaises(ProtocolError):
            map_raise_target(facing_allin, 0)
        with self.assertRaises(ProtocolError):
            validate_action_for_request(facing_allin, "all_in", None)
        self.assertEqual(validate_action_for_request(facing_allin, "call", None), ("call", None))


class PresetAndFallbackTests(unittest.TestCase):
    def test_preset_selection_from_initial_stacks(self):
        def request_for(name):
            return parse_request_line(json.dumps(CASES[name]["request"]))

        self.assertEqual(select_preset(request_for("preflop_open")), "hu20")
        self.assertEqual(select_preset(request_for("hu100_preflop_open")), "hu100")
        self.assertIsNone(select_preset(request_for("multiway_three_players")))
        changed = copy.deepcopy(CASES["preflop_open"]["request"])
        for entry in changed["hand"]["starting_stacks"]:
            entry["stack"] = "3000"
        for player in changed["observation"]["players"]:
            player["stack"] = "2950" if player["id"] == "101" else "2900"
        changed["observation"]["legal_actions"]["max_raise_to"] = "3000"
        self.assertIsNone(select_preset(parse_request_line(json.dumps(changed))))

    def test_heuristic_fallback_is_legal_and_deterministic(self):
        observed_kinds = set()
        for name, case in CASES.items():
            with self.subTest(case=name):
                parsed = parse_request_line(json.dumps(case["request"]))
                action, meta = heuristic_decision(parsed, 0)
                self.assertEqual(validate_action_for_request(parsed, *action), action)
                self.assertEqual(meta["fallback_policy"], "heuristic")
                self.assertGreaterEqual(meta["strength_estimate"], 0.0)
                self.assertLessEqual(meta["strength_estimate"], 1.0)
                observed_kinds.add(action[0])
                retried = copy.deepcopy(case["request"])
                retried["request_id"] = case["request"]["request_id"] + "-retry"
                second, _ = heuristic_decision(parse_request_line(json.dumps(retried)), 0)
                self.assertEqual(action, second)
        self.assertTrue({"call", "raise_to", "fold", "check"} <= observed_kinds)

    def test_uniform_distribution_uses_heuristic_instead_of_first_menu_entry(self):
        prepared = prepare_hand(parse_request_line(json.dumps(CASES["hu100_preflop_open"]["request"])))
        self.assertIsNone(_distribution_index([0.25, 0.25, 0.25, 0.25], 4, prepared, 0))
        self.assertEqual(_distribution_index([0.05, 0.65, 0.30], 3, prepared, 0), 1)
        tied = _distribution_index([0.0, 0.5, 0.5], 3, prepared, 0)
        self.assertIn(tied, (1, 2))

    def test_off_preset_and_multiway_fall_back_to_heuristic(self):
        parsed = parse_request_line(json.dumps(CASES["preflop_open"]["request"]))
        prepared = prepare_hand(parsed)
        backend = object.__new__(PythonAverageBackend)
        backend.preset = "hu20"
        backend.backend_name = "python-average"
        backend.policy = None
        backend.name = "fake"
        backend.players = 2
        backend.small_blind = 50
        backend.big_blind = 100
        backend.preset_stack = 10000
        action, meta = backend.decide(prepared, 0)
        self.assertEqual(validate_action_for_request(parsed, *action), action)
        self.assertEqual(meta["fallback_reason"], "model expects exact starting stacks")
        self.assertEqual(meta["fallback_policy"], "heuristic")
        self.assertFalse(meta["trained"])

        multiway = parse_request_line(json.dumps(CASES["multiway_three_players"]["request"]))
        prepared_multiway = prepare_hand(multiway)
        action, meta = backend.decide(prepared_multiway, 0)
        self.assertEqual(validate_action_for_request(multiway, *action), action)
        self.assertEqual(meta["fallback_reason"], "model expects 2 players")
        self.assertEqual(meta["fallback_policy"], "heuristic")

    def test_auto_backend_uses_heuristic_when_no_preset_matches(self):
        backend = AutoBackend(
            Path("/nonexistent-assets"),
            Path("/nonexistent-hu20"),
            Path("/nonexistent-hu100"),
            cache_dir=None,
        )
        parsed = parse_request_line(json.dumps(CASES["multiway_three_players"]["request"]))
        prepared = prepare_hand(parsed)
        action, meta = backend.decide(prepared, 0)
        self.assertEqual(validate_action_for_request(parsed, *action), action)
        self.assertEqual(backend.preset, "heuristic")
        self.assertEqual(meta["backend"], "heuristic")
        self.assertEqual(meta["fallback_reason"], "no matching CFR preset")
        backend.close()

    def test_default_auto_preset_uses_heuristic_for_unmatched_game(self):
        env = adapter_env(CFR_POLICY_CACHE="off")
        env.pop("CFR_MODEL", None)
        result = subprocess.run(
            [str(ROOT / "run.sh")],
            input=json.dumps(CASES["multiway_three_players"]["request"]) + "\n",
            capture_output=True, text=True, env=env, cwd=str(REPO), timeout=30,
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        responses = [json.loads(line) for line in result.stdout.splitlines()]
        self.assertEqual(len(responses), 1)
        assert_legal_response(self, CASES["multiway_three_players"]["request"], responses[0])
        self.assertIn("preset=heuristic", result.stderr)
        self.assertIn('"warning":"all decisions used fallback"', result.stderr)

    def test_cache_directory_configuration(self):
        old = os.environ.get("CFR_POLICY_CACHE")
        try:
            os.environ.pop("CFR_POLICY_CACHE", None)
            self.assertEqual(adapter_main._cache_dir(), Path.home() / ".cache" / "cfr-nlhe-6max")
            os.environ["CFR_POLICY_CACHE"] = "off"
            self.assertIsNone(adapter_main._cache_dir())
            os.environ["CFR_POLICY_CACHE"] = str(ROOT / "tmp-cache")
            self.assertEqual(adapter_main._cache_dir(), ROOT / "tmp-cache")
        finally:
            if old is None:
                os.environ.pop("CFR_POLICY_CACHE", None)
            else:
                os.environ["CFR_POLICY_CACHE"] = old


class NativeServiceUnitTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.binary = UPSTREAM / "native" / "hu20-trainer" / "target" / "release" / "examples" / "nplayer_serve"
        cls.buckets = ASSETS / "hu100-v0.5.3"
        if not (cls.binary.is_file() and (cls.buckets / "flop-k50.bin").is_file()
                and (cls.buckets / "turn-k50.bin").is_file() and (cls.buckets / "river-k50.bin").is_file()):
            raise unittest.SkipTest("native binary or K50 tables unavailable")
        cls.tmp = tempfile.TemporaryDirectory()
        cls.model = Path(cls.tmp.name) / "empty-policy.jsonl.gz"
        header = {
            "format": "nplayer-policy-v1",
            "identity": {
                "schema": "nplayer-button-live-actor-history-equity-k50-v1",
                "game": "nlhe-cash",
                "players": 2,
                "stacks": [10000, 10000],
                "small_blind": 50,
                "big_blind": 100,
                "menu": "min-pot-conditional-jam-v1",
                "card_tables": K50_SHA,
                "utility_unit": "big-blind",
            },
            "players": 2,
            "entries": 0,
            "strategy": "average",
            "last_average_street": 3,
            "continuation": "none",
            "missing": "uniform",
            "source_checkpoint_sha256": "a" * 64,
        }
        with gzip.open(cls.model, "wt") as stream:
            stream.write(json.dumps(header) + "\n")
        cls.model_sha = hashlib.sha256(cls.model.read_bytes()).hexdigest()

    @classmethod
    def tearDownClass(cls):
        cls.tmp.cleanup()

    def new_service(self, **overrides):
        options = {
            "alias": "tiny",
            "model_path": self.model,
            "model_sha256": self.model_sha,
            "card_buckets": self.buckets,
            "binary": self.binary,
            "startup_timeout_ms": 10000,
            "request_timeout_ms": 5000,
        }
        options.update(overrides)
        return NativeService(**options)

    def test_startup_and_clean_close(self):
        service = self.new_service()
        pid = service.process.pid
        self.assertTrue(service.ready["ok"])
        self.assertEqual(service.ready["format"], "nplayer-decision-service-v1")
        service.close()
        self.assertIsNotNone(service.process.poll())
        with self.assertRaises(ProcessLookupError):
            os.kill(pid, 0)

    def test_startup_timeout_is_sanitized_and_kills_child(self):
        script = Path(self.tmp.name) / "slow-start.sh"
        script.write_text("#!/bin/sh\nexec sleep 5\n")
        script.chmod(0o755)
        started = time.monotonic()
        with self.assertRaises(BackendError) as context:
            self.new_service(binary=script, startup_timeout_ms=100)
        elapsed = time.monotonic() - started
        self.assertLess(elapsed, 2.0)
        self.assertIn("timed out", str(context.exception))
        self.assertNotIn("\n", str(context.exception))

    def test_request_timeout_is_sanitized(self):
        script = Path(self.tmp.name) / "hang-after-ready.sh"
        script.write_text("#!/bin/sh\nprintf '{\"ok\":true,\"format\":\"nplayer-decision-service-v1\"}\\n'\nexec sleep 5\n")
        script.chmod(0o755)
        service = self.new_service(binary=script, request_timeout_ms=100)
        with self.assertRaises(BackendError) as context:
            service.decide({"stacks": [10000, 10000]}, 0, "policy:tiny", seed=0, expect={})
        self.assertIn("timed out", str(context.exception))
        service.close()

    def test_probe_native_adapter_process(self):
        request = json.dumps(CASES["hu100_preflop_open"]["request"]) + "\n"
        env = adapter_env(
            CFR_MODEL="native",
            CFR_NATIVE_POLICY="tiny",
            CFR_NATIVE_MODEL=str(self.model),
            CFR_NATIVE_MODEL_SHA256=self.model_sha,
            CFR_NATIVE_CARD_BUCKETS=str(self.buckets),
            CFR_NATIVE_BIN=str(self.binary),
            CFR_NATIVE_STARTUP_TIMEOUT_MS="10000",
            CFR_NATIVE_REQUEST_TIMEOUT_MS="5000",
        )
        process = subprocess.Popen(
            [str(ROOT / "run.sh")], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
            stderr=subprocess.PIPE, text=True, env=env, cwd=str(REPO),
        )
        try:
            first = process.stdin
            first.write(request)
            first.flush()
            line = readline_with_timeout(process.stdout, 15.0)
            response = json.loads(line)
            assert_legal_response(self, CASES["hu100_preflop_open"]["request"], response)

            off_preset = json.dumps(CASES["preflop_open"]["request"]) + "\n"
            first.write(off_preset)
            first.flush()
            response = json.loads(readline_with_timeout(process.stdout, 5.0))
            assert_legal_response(self, CASES["preflop_open"]["request"], response)

            flop = json.dumps(CASES["hu100_flop_check_offmenu_bet"]["request"]) + "\n"
            first.write(flop)
            first.flush()
            response = json.loads(readline_with_timeout(process.stdout, 5.0))
            assert_legal_response(self, CASES["hu100_flop_check_offmenu_bet"]["request"], response)

            first.close()
            self.assertEqual(process.wait(timeout=15), 0)
            stderr = process.stderr.read()
            self.assertNotIn("Traceback", stderr)
            self.assertIn('"backend":"native-service"', stderr)
            self.assertIn('"fallback_reason":"model expects exact starting stacks"', stderr)
            self.assertIn('"fallback_policy":"heuristic"', stderr)
            self.assertIsNone(CARD_PATTERN.search(stderr))
        finally:
            if process.poll() is None:
                process.kill()
                process.wait()
            for stream in (process.stdin, process.stdout, process.stderr):
                if stream and not stream.closed:
                    stream.close()

    def test_native_adapter_malformed_input_exits_nonzero(self):
        env = adapter_env(
            CFR_MODEL="native",
            CFR_NATIVE_POLICY="tiny",
            CFR_NATIVE_MODEL=str(self.model),
            CFR_NATIVE_MODEL_SHA256=self.model_sha,
            CFR_NATIVE_CARD_BUCKETS=str(self.buckets),
            CFR_NATIVE_BIN=str(self.binary),
            CFR_NATIVE_STARTUP_TIMEOUT_MS="10000",
            CFR_NATIVE_REQUEST_TIMEOUT_MS="5000",
        )
        result = subprocess.run(
            [str(ROOT / "run.sh")], input="{\n", capture_output=True, text=True,
            env=env, cwd=str(REPO), timeout=30,
        )
        self.assertEqual(result.returncode, 1)
        self.assertEqual(result.stdout, "")
        self.assertIn("request line 1", result.stderr)
        self.assertIsNone(CARD_PATTERN.search(result.stderr))

    def test_native_startup_failure_exits_two_with_clean_stdout(self):
        script = Path(self.tmp.name) / "fail-start.sh"
        script.write_text("#!/bin/sh\necho secret-token-argument >&2\nexit 5\n")
        script.chmod(0o755)
        env = adapter_env(
            CFR_MODEL="native",
            CFR_NATIVE_POLICY="tiny",
            CFR_NATIVE_MODEL=str(self.model),
            CFR_NATIVE_MODEL_SHA256=self.model_sha,
            CFR_NATIVE_CARD_BUCKETS=str(self.buckets),
            CFR_NATIVE_BIN=str(script),
        )
        result = subprocess.run(
            [str(ROOT / "run.sh")], input="", capture_output=True, text=True,
            env=env, cwd=str(REPO), timeout=30,
        )
        self.assertEqual(result.returncode, 2)
        self.assertEqual(result.stdout, "")
        self.assertIn("cfr-adapter: fatal:", result.stderr)
        self.assertNotIn("secret-token-argument", result.stderr)


class Hu20IntegrationTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        if not (ASSETS / "hu20-v0.4.2" / "O10B-HU20-opponent-sampled-average-seed-2026100601.jsonl.gz").is_file():
            raise unittest.SkipTest("HU20 v0.4.2 model asset unavailable")

    def test_hu20_process_conformance_privacy_and_lifecycle(self):
        env = adapter_env(CFR_MODEL="hu20")
        process = subprocess.Popen(
            [str(ROOT / "run.sh")], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
            stderr=subprocess.PIPE, text=True, env=env, cwd=str(REPO),
        )
        first_pass: dict[str, dict] = {}
        try:
            for index, name in enumerate(TWO_PLAYER_CASES):
                request = CASES[name]["request"]
                process.stdin.write(json.dumps(request) + "\n")
                process.stdin.flush()
                timeout = 240.0 if index == 0 else 30.0
                line = readline_with_timeout(process.stdout, timeout)
                response = json.loads(line)
                assert_legal_response(self, request, response)
                first_pass[name] = response["action"]

            for name in TWO_PLAYER_CASES:
                request = copy.deepcopy(CASES[name]["request"])
                request["request_id"] = name + "-second"
                for player in request["observation"]["players"]:
                    if player["id"] != request["player_id"]:
                        player["hole_cards"] = {"ignored": ["private-opponent-data"]}
                process.stdin.write(json.dumps(request) + "\n")
                process.stdin.flush()
                response = json.loads(readline_with_timeout(process.stdout, 30.0))
                assert_legal_response(self, request, response)
                self.assertEqual(response["action"], first_pass[name])

            malformed = '{"protocol_version":1,"type":"decision_request"}\n'
            process.stdin.write(malformed)
            process.stdin.flush()
            process.stdin.close()
            returncode = process.wait(timeout=30)
            stdout_rest = process.stdout.read()
            stderr = process.stderr.read()
        finally:
            if process.poll() is None:
                process.kill()
                process.wait()
            for stream in (process.stdin, process.stdout, process.stderr):
                if stream and not stream.closed:
                    stream.close()
        self.assertEqual(returncode, 1)
        self.assertEqual(stdout_rest, "")
        self.assertIn("request line", stderr)
        debug_records = []
        for line in stderr.splitlines():
            marker = line.find("cfr-adapter: {")
            if marker >= 0:
                debug_records.append(json.loads(line[marker + len("cfr-adapter: "):]))
        self.assertEqual(len(debug_records), len(TWO_PLAYER_CASES) * 2)
        summary_records = []
        for line in stderr.splitlines():
            marker = line.find("cfr-adapter: summary ")
            if marker >= 0:
                summary_records.append(json.loads(line[marker + len("cfr-adapter: summary "):]))
        self.assertEqual(len(summary_records), 1)
        self.assertEqual(summary_records[0]["requests"], len(TWO_PLAYER_CASES) * 2)
        self.assertIn("actions", summary_records[0])
        self.assertIn("fallback_reasons", summary_records[0])
        self.assertTrue(all(record["backend"] == "python-average" for record in debug_records))
        self.assertTrue(all(record["preset"] == "hu20" for record in debug_records))
        self.assertTrue(all("elapsed_ms" in record for record in debug_records))
        by_request = {record["request_id"]: record for record in debug_records}
        self.assertFalse(by_request["preflop_facing_offmenu_raise"]["trained"])
        self.assertNotIn("private-opponent-data", stderr)
        self.assertIsNone(CARD_PATTERN.search(stderr))


class Hu100IntegrationTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        if os.environ.get("CFR_TEST_HU100") != "1":
            raise unittest.SkipTest("set CFR_TEST_HU100=1 to run the heavy HU100 bundle test")
        bundle = ASSETS / "hu100-v0.5.3"
        if not (bundle / "release-manifest.json").is_file():
            raise unittest.SkipTest("HU100 v0.5.3 bundle unavailable")

    def test_hu100_process_conformance(self):
        env = adapter_env(CFR_MODEL="hu100")
        names = ("hu100_preflop_open", "hu100_flop_check_offmenu_bet")
        lines = "".join(json.dumps(CASES[name]["request"]) + "\n" for name in names)
        result = subprocess.run(
            [str(ROOT / "run.sh")], input=lines, capture_output=True, text=True,
            env=env, cwd=str(REPO), timeout=1800,
        )
        self.assertEqual(result.returncode, 0, result.stderr[-1000:])
        responses = [json.loads(line) for line in result.stdout.splitlines()]
        self.assertEqual(len(responses), len(names))
        for name, response in zip(names, responses):
            assert_legal_response(self, CASES[name]["request"], response)
        self.assertIn('"preset":"hu100"', result.stderr)
        self.assertIn('"backend":"python-average"', result.stderr)
        self.assertIsNone(CARD_PATTERN.search(result.stderr))


if __name__ == "__main__":
    unittest.main()
