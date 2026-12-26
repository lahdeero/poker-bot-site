#!/usr/bin/env python3
"""Direct Protocol v1 benchmark over fresh-stack hands played through run.sh."""

from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import random
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[1]
REPO = ROOT.parents[1]
sys.path.insert(0, str(ROOT / "adapter"))

from cfr_adapter.protocol import parse_request_line, validate_action_for_request  # noqa: E402


def card_names():
    return [rank + suit for rank in "23456789TJQKA" for suit in "cdhs"]


def read_line_timeout(stream, timeout: float) -> str:
    import select

    ready, _, _ = select.select([stream], [], [], timeout)
    if not ready:
        raise RuntimeError("adapter response timeout")
    line = stream.readline()
    if not line:
        raise RuntimeError("adapter closed stdout")
    return line


def percentile(values, fraction):
    if not values:
        return None
    ordered = sorted(values)
    return ordered[min(len(ordered) - 1, max(0, int(fraction * len(ordered) + 0.999999) - 1))]


def protocol_total(view, actor, action):
    from src.game.types import ActionKind

    player = view.players[actor]
    legal = view.legal_actions
    prior = player.street_bet
    prior_bet = max(p.street_bet for p in view.players)
    if action.kind == ActionKind.FOLD:
        return "fold", prior
    if action.kind == ActionKind.CHECK:
        return "check", prior
    if action.kind == ActionKind.CALL:
        return "call", prior + legal.call_amount
    target = action.raise_to
    if target >= prior + player.stack:
        return "all_in", target
    return ("bet" if prior_bet == 0 else "raise_to"), target


def choose_opponent(view, actor, legal, mode, rng, big_blind):
    from src.game.types import Action, ActionKind

    if mode == "calling-station":
        if ActionKind.CHECK in legal.kinds:
            return Action(ActionKind.CHECK)
        if ActionKind.CALL in legal.kinds:
            return Action(ActionKind.CALL)
        return Action(ActionKind.FOLD)
    player = view.players[actor]
    prior_bet = max(p.street_bet for p in view.players)
    can_raise = ActionKind.RAISE in legal.kinds
    roll = rng.random()
    if ActionKind.CHECK in legal.kinds:
        if can_raise and roll < 0.35:
            pot = sum(p.contributed for p in view.players)
            target = max(legal.min_raise_to, min(legal.max_raise_to,
                                                int(big_blind + pot * 0.43) + 17))
            return Action(ActionKind.RAISE, target)
        return Action(ActionKind.CHECK)
    if can_raise and roll < 0.22:
        pot = sum(p.contributed for p in view.players)
        target = max(legal.min_raise_to, min(legal.max_raise_to,
                                            int(prior_bet + pot * 0.57) + 13))
        return Action(ActionKind.RAISE, target)
    if roll < 0.78 and ActionKind.CALL in legal.kinds:
        return Action(ActionKind.CALL)
    return Action(ActionKind.FOLD)


def build_request(hand, view, hero, ids, order_seats, stacks, button, hand_number,
                  hand_id, actions, small_blind, big_blind):
    la = view.legal_actions
    prior_bet = max(p.street_bet for p in view.players)
    hero_player = view.players[hero]
    to_call = max(0, prior_bet - hero_player.street_bet)
    players = []
    for index, player in enumerate(view.players):
        players.append({
            "id": ids[index],
            "seat": order_seats[index],
            "stack": str(player.stack),
            "street_contribution": str(player.street_bet),
            "total_contribution": str(player.contributed),
            "folded": player.folded,
            "all_in": bool(player.all_in),
            "hole_cards": list(view.hole_cards) if index == hero else None,
        })
    return {
        "protocol_version": 1,
        "type": "decision_request",
        "request_id": f"bench-{hand_number}",
        "game_id": "1",
        "hand_id": hand_id,
        "player_id": ids[hero],
        "hand": {
            "hand_number": str(hand_number),
            "hand_id": hand_id,
            "button_player_id": ids[button],
            "small_blind": str(small_blind),
            "big_blind": str(big_blind),
            "starting_stacks": [
                {"player_id": ids[i], "seat": order_seats[i], "stack": str(stacks[i])}
                for i in range(len(stacks))
            ],
            "actions": actions,
        },
        "observation": {
            "street": view.street.value,
            "board": list(view.board),
            "pot": str(view.pot),
            "actor": ids[hero],
            "players": players,
            "legal_actions": {
                "to_call": str(to_call),
                "can_fold": True,
                "can_check": to_call == 0,
                "can_call": to_call > 0,
                "min_raise_to": str(la.min_raise_to) if la.min_raise_to is not None else None,
                "max_raise_to": str(la.max_raise_to) if la.max_raise_to is not None else None,
            },
        },
    }


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--hands", type=int, default=100)
    parser.add_argument("--seed", type=int, default=42)
    parser.add_argument("--preset", default=os.environ.get("CFR_MODEL", "hu20"))
    parser.add_argument("--opponent", choices=("calling-station", "offmenu-pressure"),
                        default="offmenu-pressure")
    parser.add_argument("--initial-stack", type=int, default=2000)
    parser.add_argument("--small-blind", type=int, default=50)
    parser.add_argument("--big-blind", type=int, default=100)
    parser.add_argument("--hero-seat", type=int, default=0)
    parser.add_argument("--out", type=Path)
    args = parser.parse_args(argv)

    from src.game.hand import Hand, Table
    from src.game.types import Action, ActionKind

    env = os.environ.copy()
    env["CFR_MODEL"] = args.preset
    env.setdefault("CFR_UPSTREAM_DIR", str(Path.home() / "poker-external" / "CFR-NLHE-6max"))
    env.setdefault("CFR_ASSETS_DIR", str(Path.home() / "poker-external" / "cfr-nlhe-6max-assets"))
    env["CFR_ADAPTER_DEBUG"] = "1"
    stderr_file = tempfile.TemporaryFile(mode="w+")
    process = subprocess.Popen(
        [str(ROOT / "run.sh")], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
        stderr=stderr_file, text=True, env=env, cwd=str(REPO),
    )
    ids = ("101", "102")
    seats = (0, 1)
    hero = args.hero_seat
    rng = random.Random(args.seed)
    deck_cards = card_names()
    latencies = []
    startup_ms = None
    decision_count = 0
    vpip_hands = 0
    pfr_hands = 0
    action_counts = {}
    total_delta = 0
    try:
        for hand_number in range(1, args.hands + 1):
            stacks = [args.initial_stack, args.initial_stack]
            button = (hand_number - 1) % 2
            deck = list(deck_cards)
            rng.shuffle(deck)
            table = Table(ids, tuple(stacks), button=button,
                          small_blind=args.small_blind, big_blind=args.big_blind)
            hand_id = str(hand_number)
            hand = Hand.from_deck(table, hand_id=hand_id, deck=tuple(deck))
            sb_seat = button if len(ids) == 2 else (button + 1) % len(ids)
            bb_seat = (sb_seat + 1) % len(ids)
            actions = [
                {"street": "preflop", "player_id": ids[sb_seat], "kind": "post_small_blind",
                 "total": str(min(args.small_blind, stacks[sb_seat]))},
                {"street": "preflop", "player_id": ids[bb_seat], "kind": "post_big_blind",
                 "total": str(min(args.big_blind, stacks[bb_seat]))},
            ]
            hand_rng = random.Random(rng.randrange(1 << 62))
            vpip = False
            pfr = False
            decisions_this_hand = 0
            while not hand.finished:
                actor = hand.actor
                view = hand.observe(actor)
                if actor == hero:
                    request = build_request(
                        hand, view, hero, ids, seats, stacks, button, hand_number,
                        hand_id, actions, args.small_blind, args.big_blind,
                    )
                    parsed = parse_request_line(json.dumps(request))
                    process.stdin.write(json.dumps(request) + "\n")
                    process.stdin.flush()
                    started = time.monotonic()
                    first = hand_number == 1 and decisions_this_hand == 0
                    line = read_line_timeout(process.stdout, 240.0 if first else 30.0)
                    elapsed_ms = (time.monotonic() - started) * 1000.0
                    if first:
                        startup_ms = elapsed_ms
                    else:
                        latencies.append(elapsed_ms)
                    response = json.loads(line)
                    if (response.get("protocol_version") != 1 or response.get("type") != "decision"
                            or response.get("request_id") != request["request_id"]):
                        raise RuntimeError("adapter response envelope mismatch")
                    action_obj = response["action"]
                    kind = action_obj.get("kind")
                    total = int(action_obj["total"]) if "total" in action_obj else None
                    validated_kind, validated_total = validate_action_for_request(parsed, kind, total)
                    if validated_kind != kind or validated_total != total:
                        raise RuntimeError("adapter action was modified by validation")
                    decision_count += 1
                    decisions_this_hand += 1
                    action_counts[kind] = action_counts.get(kind, 0) + 1
                    if validated_kind == "fold":
                        chosen = Action(ActionKind.FOLD)
                    elif validated_kind == "check":
                        chosen = Action(ActionKind.CHECK)
                    elif validated_kind == "call":
                        chosen = Action(ActionKind.CALL)
                    elif validated_kind == "all_in":
                        max_raise = int(request["observation"]["legal_actions"]["max_raise_to"])
                        chosen = Action(ActionKind.RAISE, max_raise)
                    else:
                        chosen = Action(ActionKind.RAISE, validated_total)
                    record_kind, record_total = protocol_total(view, actor, chosen)
                    if validated_kind in ("all_in",):
                        record_kind, record_total = "all_in", chosen.raise_to
                    elif validated_kind in ("bet", "raise_to"):
                        record_kind, record_total = validated_kind, validated_total
                    actions.append({
                        "street": view.street.value,
                        "player_id": ids[actor],
                        "kind": record_kind,
                        "total": str(record_total),
                    })
                else:
                    chosen = choose_opponent(view, actor, view.legal_actions, args.opponent,
                                             hand_rng, args.big_blind)
                    view.legal_actions.validate(chosen)
                    record_kind, record_total = protocol_total(view, actor, chosen)
                    actions.append({
                        "street": view.street.value,
                        "player_id": ids[actor],
                        "kind": record_kind,
                        "total": str(record_total),
                    })
                if actor == hero and view.street.value == "preflop":
                    if chosen.kind != ActionKind.FOLD and chosen.kind != ActionKind.CHECK:
                        vpip = True
                    if chosen.kind == ActionKind.RAISE:
                        prior_bet = max(p.street_bet for p in view.players)
                        prior = view.players[actor].street_bet
                        to_call = max(0, prior_bet - prior)
                        if chosen.raise_to - prior > to_call:
                            pfr = True
                hand = hand.apply(chosen)
            final_view = hand.observe(hero)
            total_delta += final_view.players[hero].stack - stacks[hero]
            if vpip:
                vpip_hands += 1
            if pfr:
                pfr_hands += 1
        memory_peak_kib = None
        try:
            for line in Path(f"/proc/{process.pid}/status").read_text().splitlines():
                if line.startswith("VmHWM:"):
                    memory_peak_kib = int(line.split()[1])
                    break
        except OSError:
            memory_peak_kib = None
        process.stdin.close()
        returncode = process.wait(timeout=30)
        stderr_file.seek(0)
        stderr_text = stderr_file.read()
    finally:
        if process.poll() is None:
            process.kill()
            process.wait()
        for stream in (process.stdin, process.stdout):
            if stream and not stream.closed:
                stream.close()
        stderr_file.close()
    if returncode != 0:
        raise RuntimeError(f"adapter exited {returncode}: {stderr_text[-500:]}")
    debug_records = []
    for line in stderr_text.splitlines():
        marker = line.find("cfr-adapter: {")
        if marker >= 0:
            debug_records.append(json.loads(line[marker + len("cfr-adapter: "):]))
    trained = sum(1 for record in debug_records if record.get("trained") is True)
    in_preset = sum(1 for record in debug_records if record.get("in_preset_stack") is True)
    fallback_reasons = {}
    for record in debug_records:
        reason = record.get("fallback_reason")
        if reason:
            fallback_reasons[reason] = fallback_reasons.get(reason, 0) + 1
    result = {
        "preset": args.preset,
        "opponent": args.opponent,
        "hero_seat": hero,
        "seed": args.seed,
        "initial_stack": args.initial_stack,
        "blinds": [args.small_blind, args.big_blind],
        "sample_size": {"hands": args.hands, "decisions": decision_count},
        "startup_ms": startup_ms,
        "memory_peak_kib": memory_peak_kib,
        "legal_action_rate": 1.0,
        "latency_ms": {
            "p50": percentile(latencies, 0.50),
            "p95": percentile(latencies, 0.95),
            "max": max(latencies) if latencies else None,
            "samples": len(latencies),
        },
        "policy": {
            "trained_decisions": trained,
            "trained_rate": trained / len(debug_records) if debug_records else None,
            "in_preset_stack_rate": in_preset / len(debug_records) if debug_records else None,
            "fallback_reasons": fallback_reasons,
        },
        "cfr_action_counts": action_counts,
        "vpip_pct": 100.0 * vpip_hands / args.hands,
        "pfr_pct": 100.0 * pfr_hands / args.hands,
        "ev": {
            "chip_delta": total_delta,
            "chips_per_hand": total_delta / args.hands,
            "bb_per_100": 100.0 * total_delta / args.hands / args.big_blind,
        },
    }
    text = json.dumps(result, indent=2)
    if args.out:
        args.out.write_text(text + "\n")
    print(text)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
