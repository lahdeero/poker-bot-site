"""Model backends for the CFR-NLHE-6max Protocol v1 adapter."""

from __future__ import annotations

import json
import math
import os
from pathlib import Path
import select
import subprocess
import threading
import time
from typing import Any

from .engine import PreparedHand
from .protocol import (
    ParsedRequest,
    ProtocolError,
    map_raise_target,
    validate_action_for_request,
)

NATIVE_FORMAT = "nplayer-decision-service-v1"


class BackendError(RuntimeError):
    pass


def _sanitize(message: str, limit: int = 500) -> str:
    text = "".join(ch if ch.isprintable() and ch not in "\r\n" else " " for ch in str(message))
    return " ".join(text.split())[:limit]


def safe_fallback(parsed: ParsedRequest) -> tuple[str, int | None]:
    if parsed.legal.can_check:
        return "check", None
    if parsed.legal.can_fold:
        return "fold", None
    return "call", None


def _choose_argmax(probabilities: list[float], menu_size: int) -> int:
    if not isinstance(probabilities, list) or len(probabilities) != menu_size or menu_size == 0:
        raise BackendError("policy returned an invalid action distribution")
    total = 0.0
    best = -1
    best_value = -1.0
    for index, value in enumerate(probabilities):
        if type(value) not in (int, float) or not math.isfinite(value) or value < 0:
            raise BackendError("policy returned a non-finite probability")
        total += value
        if value > best_value:
            best, best_value = index, float(value)
    if best < 0 or abs(total - 1.0) > 1e-6:
        raise BackendError("policy probabilities do not sum to one")
    return best


class PythonAverageBackend:
    def __init__(self, preset: str, assets_dir: Path, model_file: str | None = None):
        self.preset = preset
        self.backend_name = "python-average"
        if preset == "hu20":
            from src.policies import v042

            path = Path(model_file) if model_file else assets_dir / "hu20-v0.4.2" / (
                "O10B-HU20-opponent-sampled-average-seed-2026100601.jsonl.gz"
            )
            self.policy = v042.load_policy(path)
            self.name = self.policy.name
            self.players = 2
            self.small_blind = 50
            self.big_blind = 100
            self.preset_stack = 2000
        elif preset == "hu100":
            from src.policies.hu100_release import load_policy

            bundle = Path(model_file) if model_file else assets_dir / "hu100-v0.5.3"
            release, policy = load_policy(bundle)
            if release != "v0.5.3":
                raise BackendError(f"unsupported HU100 release {release!r}")
            self.policy = policy
            self.name = policy.name
            self.players = 2
            self.small_blind = 50
            self.big_blind = 100
            self.preset_stack = 10000
        else:
            raise BackendError(f"unknown Python preset {preset!r}")

    def _validate_preset(self, prepared: PreparedHand) -> None:
        parsed = prepared.parsed
        if (len(prepared.order) != self.players
                or parsed.small_blind != self.small_blind
                or parsed.big_blind != self.big_blind):
            raise ProtocolError(
                f"unsupported preset: {self.preset} requires {self.players} players, "
                f"blinds {self.small_blind}/{self.big_blind}"
            )

    def _off_preset_stacks(self, prepared: PreparedHand) -> bool:
        return [entry.stack for entry in prepared.order] != [self.preset_stack] * self.players

    def decide(self, prepared: PreparedHand, seed: int) -> tuple[tuple[str, int | None], dict[str, Any]]:
        from src.game.types import ActionKind

        self._validate_preset(prepared)
        if self._off_preset_stacks(prepared):
            action = validate_action_for_request(prepared.parsed, *safe_fallback(prepared.parsed))
            return action, {
                "backend": self.backend_name,
                "preset": self.preset,
                "trained": False,
                "fallback_reason": "model expects exact starting stacks",
                "menu_size": 0,
                "in_preset_stack": False,
            }
        try:
            menu, probabilities, trained = self.policy.distribution(prepared.view)
        except ValueError as error:
            if "Fixed-stack key requires" in str(error):
                action = validate_action_for_request(prepared.parsed, *safe_fallback(prepared.parsed))
                return action, {
                    "backend": self.backend_name,
                    "preset": self.preset,
                    "trained": False,
                    "fallback_reason": "model expects exact starting stacks",
                    "menu_size": 0,
                    "in_preset_stack": False,
                }
            raise ProtocolError("policy rejected the public state") from None
        choice = menu[_choose_argmax(list(probabilities), len(menu))]
        action = choice.action
        if action.kind == ActionKind.FOLD:
            kind, total = "fold", None
        elif action.kind == ActionKind.CHECK:
            kind, total = "check", None
        elif action.kind == ActionKind.CALL:
            kind, total = "call", None
        elif action.kind == ActionKind.RAISE:
            kind, total = map_raise_target(prepared.parsed, action.raise_to)
        else:
            raise BackendError("policy returned an unsupported action kind")
        verified = validate_action_for_request(prepared.parsed, kind, total)
        meta = {
            "backend": self.backend_name,
            "preset": self.preset,
            "trained": bool(trained),
            "menu_size": len(menu),
            "in_preset_stack": True,
        }
        return verified, meta

    def close(self) -> None:
        return None


class NativeService:
    def __init__(
        self,
        *,
        alias: str,
        model_path: Path,
        model_sha256: str,
        card_buckets: Path,
        binary: Path,
        startup_timeout_ms: int,
        request_timeout_ms: int,
    ):
        if not binary.is_file():
            raise BackendError(f"native decision service binary not found: {binary}")
        if not card_buckets.is_dir():
            raise BackendError(f"card bucket directory not found: {card_buckets}")
        if not model_path.is_file():
            raise BackendError(f"native policy file not found: {model_path}")
        self.request_timeout_ms = request_timeout_ms
        self.alias = alias
        command = [
            str(binary), "serve", "--card-buckets", str(card_buckets),
            "--policy", alias, str(model_path), model_sha256,
        ]
        try:
            self.process = subprocess.Popen(
                command,
                stdin=subprocess.PIPE,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                bufsize=0,
            )
        except OSError as error:
            raise BackendError(f"could not start native decision service: {error.strerror}") from None
        self._buffer = bytearray()
        self._stderr = bytearray()
        self._stderr_lock = threading.Lock()
        self._stderr_thread = threading.Thread(target=self._drain_stderr, daemon=True)
        self._stderr_thread.start()
        try:
            line = self._readline(startup_timeout_ms / 1000.0)
            ready = json.loads(line)
        except TimeoutError:
            self._terminate(graceful=False)
            self.close()
            raise BackendError("native decision service failed during startup: timed out") from None
        except (EOFError, ValueError, OSError):
            self._terminate(graceful=False)
            self.close()
            raise BackendError("native decision service failed during startup: closed or invalid output") from None
        if not isinstance(ready, dict) or ready.get("ok") is not True or ready.get("format") != NATIVE_FORMAT:
            self._terminate(graceful=False)
            self.close()
            raise BackendError("native decision service returned an unexpected startup record")
        self.ready = ready

    def _drain_stderr(self) -> None:
        stream = self.process.stderr
        if stream is None:
            return
        while True:
            try:
                chunk = stream.read(4096)
            except (OSError, ValueError):
                return
            if not chunk:
                return
            with self._stderr_lock:
                self._stderr.extend(chunk)
                if len(self._stderr) > 8192:
                    del self._stderr[:-8192]

    def stderr_text(self) -> str:
        with self._stderr_lock:
            return bytes(self._stderr).decode("utf-8", "replace")

    def _readline(self, timeout_seconds: float) -> str:
        deadline = time.monotonic() + timeout_seconds
        stream = self.process.stdout
        if stream is None:
            raise BackendError("native decision service stdout is unavailable")
        while True:
            position = self._buffer.find(b"\n")
            if position >= 0:
                raw = bytes(self._buffer[:position])
                del self._buffer[:position + 1]
                return raw.decode("utf-8")
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                raise TimeoutError(f"native decision service timed out after {int(timeout_seconds * 1000)} ms")
            ready, _, _ = select.select([stream.fileno()], [], [], remaining)
            if not ready:
                raise TimeoutError(f"native decision service timed out after {int(timeout_seconds * 1000)} ms")
            chunk = os.read(stream.fileno(), 65536)
            if not chunk:
                raise EOFError("native decision service closed stdout")
            self._buffer.extend(chunk)

    def _write_request(self, request: dict[str, Any]) -> None:
        stream = self.process.stdin
        if stream is None:
            raise BackendError("native decision service stdin is unavailable")
        data = (json.dumps(request, separators=(",", ":")) + "\n").encode("utf-8")
        view = memoryview(data)
        while view:
            written = os.write(stream.fileno(), view)
            if written <= 0:
                raise BackendError("native decision service write failed")
            view = view[written:]

    def _terminate(self, *, graceful: bool) -> None:
        if self.process.poll() is None:
            if graceful and self.process.stdin is not None:
                try:
                    self.process.stdin.close()
                except OSError:
                    pass
            try:
                self.process.wait(timeout=5 if graceful else 0)
            except subprocess.TimeoutExpired:
                self.process.kill()
                try:
                    self.process.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    pass

    def _call(self, request: dict[str, Any]) -> dict[str, Any]:
        if self.process.poll() is not None:
            raise BackendError("native decision service is not running")
        try:
            self._write_request(request)
            line = self._readline(self.request_timeout_ms / 1000.0)
        except TimeoutError as error:
            self._terminate(graceful=False)
            raise BackendError(f"{error}; process terminated") from None
        except EOFError:
            self._terminate(graceful=False)
            raise BackendError("native decision service stopped unexpectedly") from None
        try:
            response = json.loads(line)
        except (ValueError, TypeError):
            self._terminate(graceful=False)
            raise BackendError("native decision service returned invalid JSON") from None
        if not isinstance(response, dict):
            raise BackendError("native decision service returned a non-object response")
        if response.get("ok") is not True:
            raise BackendError(_sanitize(response.get("error", "native decision failed")))
        return response

    def decide(self, hand: dict[str, Any], seat: int, agent: str, *, seed: int, expect: dict[str, Any]) -> dict[str, Any]:
        return self._call({
            "op": "decide",
            "hand": hand,
            "seat": seat,
            "agent": agent,
            "seed": seed,
            "expect": expect,
        })

    def close(self) -> None:
        if getattr(self, "process", None) is None:
            return
        self._terminate(graceful=True)
        if hasattr(self, "_stderr_thread"):
            self._stderr_thread.join(timeout=2)
        for stream in (self.process.stdin, self.process.stdout, self.process.stderr):
            if stream is not None and not stream.closed:
                try:
                    stream.close()
                except OSError:
                    pass


class NativeBackend:
    def __init__(
        self,
        *,
        alias: str,
        model_path: Path,
        model_sha256: str,
        card_buckets: Path,
        binary: Path,
        startup_timeout_ms: int,
        request_timeout_ms: int,
    ):
        self.alias = alias
        self.backend_name = "native-service"
        self.service = NativeService(
            alias=alias,
            model_path=model_path,
            model_sha256=model_sha256,
            card_buckets=card_buckets,
            binary=binary,
            startup_timeout_ms=startup_timeout_ms,
            request_timeout_ms=request_timeout_ms,
        )
        pin = self.service.ready.get("policies", {}).get(alias)
        if not isinstance(pin, dict):
            self.close()
            raise BackendError(f"native service did not load policy {alias!r}")
        self.name = alias
        identity = pin.get("identity") if isinstance(pin.get("identity"), dict) else {}
        self.players = pin.get("players")
        self.stacks = identity.get("stacks")
        self.small_blind = identity.get("small_blind")
        self.big_blind = identity.get("big_blind")

    def preset_reason(self, prepared: PreparedHand) -> str | None:
        if self.players != len(prepared.order):
            return f"model expects {self.players} players"
        parsed = prepared.parsed
        if self.small_blind is not None and parsed.small_blind != self.small_blind:
            return f"model expects small blind {self.small_blind}"
        if self.big_blind is not None and parsed.big_blind != self.big_blind:
            return f"model expects big blind {self.big_blind}"
        if isinstance(self.stacks, list) and self.stacks != [entry.stack for entry in prepared.order]:
            return "model expects exact starting stacks"
        return None

    def decide(self, prepared: PreparedHand, seed: int) -> tuple[tuple[str, int | None], dict[str, Any]]:
        parsed = prepared.parsed
        reason = self.preset_reason(prepared)
        if reason is not None:
            action = validate_action_for_request(parsed, *safe_fallback(parsed))
            return action, {
                "backend": self.backend_name,
                "policy": self.alias,
                "trained": False,
                "fallback_reason": reason,
            }
        view = prepared.view
        legal = view.legal_actions
        expect = {
            "legal": {
                "check": parsed.legal.can_check,
                "call": legal.call_amount,
                "raise_to": [legal.min_raise_to, legal.max_raise_to]
                if legal.min_raise_to is not None else None,
            },
            "players": [
                [player.stack, player.street_bet, player.contributed, player.folded]
                for player in view.players
            ],
        }
        try:
            response = self.service.decide(
                prepared.native_record,
                prepared.hero,
                f"policy:{self.alias}",
                seed=seed,
                expect=expect,
            )
        except BackendError as error:
            message = str(error)
            if "configuration mismatch" in message:
                action = validate_action_for_request(parsed, *safe_fallback(parsed))
                return action, {
                    "backend": self.backend_name,
                    "policy": self.alias,
                    "trained": False,
                    "fallback_reason": message,
                }
            raise
        menu = response.get("menu")
        probabilities = response.get("probabilities")
        if not isinstance(menu, list) or not menu:
            raise BackendError("native policy returned an empty menu")
        index = _choose_argmax(probabilities, len(menu))
        entry = menu[index]
        if not isinstance(entry, list) or len(entry) != 2 or not isinstance(entry[0], str):
            raise BackendError("native policy returned an invalid menu action")
        native_kind, raise_to = entry
        if native_kind in ("fold", "check", "call"):
            kind, total = native_kind, None
        elif native_kind == "raise":
            if type(raise_to) is not int:
                raise BackendError("native policy return a non-integer raise total")
            kind, total = map_raise_target(parsed, raise_to)
        else:
            raise BackendError("native policy returned an unsupported action kind")
        action = validate_action_for_request(parsed, kind, total)
        meta = {
            "backend": self.backend_name,
            "policy": self.alias,
            "trained": bool(response.get("trained")),
            "menu_size": len(menu),
        }
        return action, meta

    def close(self) -> None:
        self.service.close()
