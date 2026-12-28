"""Protocol v1 JSON Lines process adapter for pinned CFR-NLHE-6max policies."""

from __future__ import annotations

from collections import Counter
import json
import os
from pathlib import Path
import signal
import sys
import time
from typing import Any

from .backends import AutoBackend, BackendError, NativeBackend, PythonAverageBackend, _sanitize
from .engine import prepare_hand
from .protocol import ProtocolError, parse_request_line, response_json

DEFAULT_UPSTREAM = Path.home() / "poker-external" / "CFR-NLHE-6max"
DEFAULT_ASSETS = Path.home() / "poker-external" / "cfr-nlhe-6max-assets"
HU20_MODEL_NAME = "O10B-HU20-opponent-sampled-average-seed-2026100601.jsonl.gz"


def _env_bool(name: str, default: bool = False) -> bool:
    raw = os.environ.get(name)
    if raw is None:
        return default
    return raw.strip().lower() in ("1", "true", "yes", "on")


def _env_uint(name: str, default: int, *, minimum: int = 0, maximum: int = 2**63 - 1) -> int:
    raw = os.environ.get(name)
    if raw is None or raw.strip() == "":
        return default
    try:
        value = int(raw.strip(), 10)
    except ValueError:
        raise BackendError(f"{name} must be an unsigned integer") from None
    if not minimum <= value <= maximum:
        raise BackendError(f"{name} must be between {minimum} and {maximum}")
    return value


def _path_env(name: str, default: Path) -> Path:
    raw = os.environ.get(name)
    path = Path(raw).expanduser() if raw else default.expanduser()
    return path


def _cache_dir() -> Path | None:
    raw = os.environ.get("CFR_POLICY_CACHE")
    if raw is None:
        return Path.home() / ".cache" / "cfr-nlhe-6max"
    raw = raw.strip()
    if raw.lower() in ("", "off", "none", "false", "no", "0"):
        return None
    return Path(raw).expanduser()


def _log_backend(backend: Any, cache_dir: Path | None) -> None:
    sys.stderr.write(
        f"cfr-adapter: preset={getattr(backend, 'preset', 'unknown')} "
        f"backend={getattr(backend, 'backend_name', 'unknown')} "
        f"model={getattr(backend, 'name', 'unknown')} "
        f"cache={'enabled' if cache_dir else 'disabled'}\n"
    )
    sys.stderr.flush()


def make_backend() -> tuple[Any, dict[str, Any]]:
    preset = os.environ.get("CFR_MODEL", "auto").strip().lower()
    assets = _path_env("CFR_ASSETS_DIR", DEFAULT_ASSETS)
    upstream = _path_env("CFR_UPSTREAM_DIR", DEFAULT_UPSTREAM)
    cache_dir = _cache_dir()
    debug = _env_bool("CFR_ADAPTER_DEBUG")
    base: dict[str, Any] = {"preset": preset, "debug": debug}
    if preset in ("hu20", "hu100"):
        if preset == "hu20":
            model = _path_env("CFR_HU20_MODEL", assets / "hu20-v0.4.2" / HU20_MODEL_NAME)
            backend = PythonAverageBackend("hu20", assets, str(model), cache_dir=cache_dir)
        else:
            bundle = _path_env("CFR_HU100_BUNDLE", assets / "hu100-v0.5.3")
            backend = PythonAverageBackend("hu100", assets, str(bundle), cache_dir=cache_dir)
        _log_backend(backend, cache_dir)
        return backend, base
    if preset == "auto":
        hu20_model = _path_env("CFR_HU20_MODEL", assets / "hu20-v0.4.2" / HU20_MODEL_NAME)
        hu100_bundle = _path_env("CFR_HU100_BUNDLE", assets / "hu100-v0.5.3")
        backend = AutoBackend(assets, hu20_model, hu100_bundle, cache_dir=cache_dir)
        return backend, base
    if preset == "native":
        alias = os.environ.get("CFR_NATIVE_POLICY", "model").strip()
        if not alias:
            raise BackendError("CFR_NATIVE_POLICY must be nonempty")
        model_raw = os.environ.get("CFR_NATIVE_MODEL")
        sha = os.environ.get("CFR_NATIVE_MODEL_SHA256", "").strip().lower()
        if not model_raw:
            raise BackendError("CFR_NATIVE_MODEL is required for CFR_MODEL=native")
        if not (len(sha) == 64 and all(ch in "0123456789abcdef" for ch in sha)):
            raise BackendError("CFR_NATIVE_MODEL_SHA256 must be a 64-character lowercase hex digest")
        buckets_raw = os.environ.get("CFR_NATIVE_CARD_BUCKETS")
        if not buckets_raw:
            raise BackendError("CFR_NATIVE_CARD_BUCKETS is required for CFR_MODEL=native")
        binary = _path_env(
            "CFR_NATIVE_BIN",
            upstream / "native" / "hu20-trainer" / "target" / "release" / "examples" / "nplayer_serve",
        )
        startup_timeout = _env_uint("CFR_NATIVE_STARTUP_TIMEOUT_MS", 1_200_000, minimum=1, maximum=86_400_000)
        request_timeout = _env_uint("CFR_NATIVE_REQUEST_TIMEOUT_MS", 9_000, minimum=1, maximum=86_400_000)
        backend = NativeBackend(
            alias=alias,
            model_path=Path(model_raw).expanduser(),
            model_sha256=sha,
            card_buckets=Path(buckets_raw).expanduser(),
            binary=binary,
            startup_timeout_ms=startup_timeout,
            request_timeout_ms=request_timeout,
        )
        base["policy"] = alias
        _log_backend(backend, cache_dir)
        return backend, base
    raise BackendError("CFR_MODEL must be auto, hu20, hu100, or native")


def run(backend: Any, options: dict[str, Any]) -> int:
    base_seed = _env_uint("CFR_SEED", 0, minimum=0, maximum=2**64 - 1)
    debug = bool(options.get("debug"))
    line_number = 0
    stats: dict[str, Any] = {
        "requests": 0,
        "trained": 0,
        "fallback": 0,
        "fallback_reasons": Counter(),
        "actions": Counter(),
        "hands": set(),
        "vpip_hands": set(),
        "pfr_hands": set(),
    }

    def emit_summary() -> None:
        if stats["requests"] == 0:
            return
        summary = {
            "requests": stats["requests"],
            "trained": stats["trained"],
            "fallback": stats["fallback"],
            "fallback_reasons": dict(stats["fallback_reasons"]),
            "actions": dict(stats["actions"]),
            "hands": len(stats["hands"]),
            "vpip_hands": len(stats["vpip_hands"]),
            "pfr_hands": len(stats["pfr_hands"]),
        }
        if stats["fallback"] == stats["requests"]:
            summary["warning"] = "all decisions used fallback"
        sys.stderr.write(
            "cfr-adapter: summary " + json.dumps(summary, separators=(",", ":")) + "\n"
        )
        sys.stderr.flush()

    try:
        for raw_line in sys.stdin:
            line_number += 1
            if not raw_line.strip():
                continue
            started = time.monotonic()
            parsed = parse_request_line(raw_line)
            prepared = prepare_hand(parsed)
            (kind, total), meta = backend.decide(prepared, base_seed)
            response = response_json(parsed.request_id, kind, total)
            sys.stdout.write(json.dumps(response, separators=(",", ":")) + "\n")
            sys.stdout.flush()
            stats["requests"] += 1
            stats["actions"][kind] += 1
            hand_key = (parsed.game_id, parsed.hand_id)
            stats["hands"].add(hand_key)
            if parsed.street == "preflop":
                if kind in ("call", "bet", "raise_to", "all_in"):
                    stats["vpip_hands"].add(hand_key)
                if kind in ("bet", "raise_to", "all_in"):
                    stats["pfr_hands"].add(hand_key)
            if meta.get("fallback_reason"):
                stats["fallback"] += 1
                stats["fallback_reasons"][meta["fallback_reason"]] += 1
            elif meta.get("trained"):
                stats["trained"] += 1
            if debug:
                elapsed_ms = (time.monotonic() - started) * 1000.0
                record = {
                    "request_id": parsed.request_id,
                    "hand_id": parsed.hand_id,
                    "street": parsed.street,
                    "action": kind,
                    "total": total,
                    "elapsed_ms": round(elapsed_ms, 3),
                    **meta,
                }
                sys.stderr.write("cfr-adapter: " + json.dumps(record, separators=(",", ":")) + "\n")
                sys.stderr.flush()
        return 0
    except (ProtocolError, BackendError, OSError, ValueError, RuntimeError) as error:
        sys.stderr.write(
            f"cfr-adapter: request line {line_number}: {_sanitize(str(error))}\n"
        )
        sys.stderr.flush()
        return 1
    finally:
        emit_summary()
        try:
            backend.close()
        except Exception:
            pass


def _install_signal_handlers() -> None:
    def handler(signum, _frame):
        raise SystemExit(128 + signum)

    signal.signal(signal.SIGTERM, handler)
    signal.signal(signal.SIGINT, handler)


def main() -> int:
    _install_signal_handlers()
    try:
        backend, options = make_backend()
    except Exception as error:
        sys.stderr.write(f"cfr-adapter: fatal: {_sanitize(str(error))}\n")
        return 2
    return run(backend, options)


if __name__ == "__main__":
    raise SystemExit(main())
