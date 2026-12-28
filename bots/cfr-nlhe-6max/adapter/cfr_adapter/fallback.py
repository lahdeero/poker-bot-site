"""Heuristic fallback used when the pinned CFR policy cannot answer.

The published CFR averages are fixed-stack, fixed-history tables: they only
cover equal starting stacks at the preset depth and a finite abstraction of
public actions.  Off-preset hands (e.g. later hands of a carried-stack game)
and missing public-history keys therefore have no trained policy entry.

Previously the adapter answered those states with check-if-legal-else-fold
(or, for uniform missing-key rows, with the first menu entry, which is fold).
That is legal but trivially exploitable.  This module implements a small,
deterministic public-state heuristic based on rough hand strength and pot odds
so fallback decisions actually play poker while staying strictly inside the
authoritative legal-action set.
"""

from __future__ import annotations

from collections import Counter
import hashlib
import random

from .protocol import ParsedRequest, map_raise_target, validate_action_for_request

RANK_VALUES = {rank: value for value, rank in enumerate("23456789TJQKA", start=2)}


def _card_rank(card: str) -> int:
    return RANK_VALUES[card[0]]


def _card_suit(card: str) -> str:
    return card[1]


def _preflop_strength(hole_cards: tuple[str, str]) -> float:
    first, second = sorted((_card_rank(card) for card in hole_cards), reverse=True)
    suited = _card_suit(hole_cards[0]) == _card_suit(hole_cards[1])
    if first == second:
        return 0.50 + (first - 2) / 12.0 * 0.35
    gap = first - second
    score = 0.25 + (first - 2) / 12.0 * 0.27 + (second - 2) / 12.0 * 0.17
    if suited:
        score += 0.04
    if gap == 1:
        score += 0.03
    elif gap == 2:
        score += 0.015
    return max(0.20, min(0.82, score))


def _straight_high(ranks: set[int]) -> int:
    for high in range(14, 4, -1):
        if all(rank in ranks for rank in range(high - 4, high + 1)):
            return high
    if {14, 2, 3, 4, 5} <= ranks:
        return 5
    return 0


def _evaluate_seven(cards: list[str]) -> tuple[int, ...]:
    ranks = [_card_rank(card) for card in cards]
    suits = [_card_suit(card) for card in cards]
    counts = Counter(ranks)
    suit_counts = Counter(suits)
    rank_set = set(ranks)

    flush_suit = next((suit for suit, count in suit_counts.items() if count >= 5), None)
    flush_ranks: list[int] = []
    if flush_suit is not None:
        flush_all_ranks = sorted((_card_rank(card) for card in cards if _card_suit(card) == flush_suit), reverse=True)
        flush_straight = _straight_high(set(flush_all_ranks))
        if flush_straight:
            return (8, flush_straight)
        flush_ranks = flush_all_ranks[:5]
    straight_high = _straight_high(rank_set)

    ordered_counts = sorted(counts.items(), key=lambda item: (item[1], item[0]), reverse=True)
    if ordered_counts[0][1] >= 4:
        quad = ordered_counts[0][0]
        kicker = max(rank for rank in rank_set if rank != quad)
        return (7, quad, kicker)
    trips = [rank for rank, count in ordered_counts if count == 3]
    pairs = [rank for rank, count in ordered_counts if count >= 2]
    if trips:
        trip = trips[0]
        pair = max((rank for rank in pairs if rank != trip), default=0)
        if pair:
            return (6, trip, pair)
    if flush_ranks:
        return (5, *flush_ranks)
    if straight_high:
        return (4, straight_high)
    if trips:
        trip = trips[0]
        kickers = sorted((rank for rank in rank_set if rank != trip), reverse=True)[:2]
        return (3, trip, *kickers)
    if len(pairs) >= 2:
        high_pair, low_pair = sorted(pairs, reverse=True)[:2]
        kicker = max((rank for rank in rank_set if rank not in (high_pair, low_pair)), default=0)
        return (2, high_pair, low_pair, kicker)
    if pairs:
        pair = pairs[0]
        kickers = sorted((rank for rank in rank_set if rank != pair), reverse=True)[:3]
        return (1, pair, *kickers)
    high_cards = sorted(rank_set, reverse=True)[:5]
    return (0, *high_cards)


def _draw_bonus(hole_cards: tuple[str, str], board: tuple[str, ...]) -> float:
    if not board or len(board) >= 5:
        return 0.0
    cards = [*hole_cards, *board]
    bonus = 0.0
    suit_counts = Counter(_card_suit(card) for card in cards)
    hole_suits = {_card_suit(card) for card in hole_cards}
    for suit, count in suit_counts.items():
        if count == 4 and suit in hole_suits:
            bonus += 0.11
            break
    ranks = {_card_rank(card) for card in cards}
    completions = 0
    for candidate in range(2, 15):
        if candidate in ranks:
            continue
        if _straight_high(ranks | {candidate}):
            completions += 1
    if completions >= 2:
        bonus += 0.09
    elif completions == 1:
        bonus += 0.035
    return bonus


def _postflop_strength(hole_cards: tuple[str, str], board: tuple[str, ...]) -> float:
    category, *tiebreak = _evaluate_seven([*hole_cards, *board])
    top = tiebreak[0] if tiebreak else 0
    bases = {
        0: 0.20,
        1: 0.45,
        2: 0.72,
        3: 0.80,
        4: 0.87,
        5: 0.90,
        6: 0.94,
        7: 0.97,
        8: 0.99,
    }
    score = bases[category]
    if category == 0:
        score += top / 14.0 * 0.14
    elif category == 1:
        score += top / 14.0 * 0.18
    elif category in (2, 3, 6):
        score += top / 14.0 * 0.08
    return min(0.995, score + _draw_bonus(hole_cards, board))


def hand_strength(parsed: ParsedRequest) -> float:
    if parsed.street == "preflop":
        return _preflop_strength(parsed.hole_cards)
    return _postflop_strength(parsed.hole_cards, parsed.board)


def deterministic_rng(parsed: ParsedRequest, seed: int, salt: str = "") -> random.Random:
    material = "|".join([
        str(seed), salt,
        parsed.game_id,
        parsed.hand_id,
        parsed.player_id,
        parsed.street,
        ",".join(parsed.hole_cards),
        ",".join(parsed.board),
        ",".join(f"{action.street}:{action.player_id}:{action.kind}:{action.total}" for action in parsed.actions),
    ])
    digest = hashlib.sha256(material.encode("utf-8")).digest()
    return random.Random(int.from_bytes(digest[:8], "big"))


def heuristic_decision(parsed: ParsedRequest, seed: int) -> tuple[tuple[str, int | None], dict[str, object]]:
    legal = parsed.legal
    rng = deterministic_rng(parsed, seed)
    strength = hand_strength(parsed)

    hero = next(player for player in parsed.players if player.player_id == parsed.player_id)
    pot = max(parsed.pot, 1)
    to_call = legal.to_call
    matched = hero.street_contribution + to_call

    def raise_to_fraction(fraction: float) -> tuple[str, int | None] | None:
        if legal.min_raise_to is None or legal.max_raise_to is None:
            return None
        target = matched + int(round(fraction * (pot + to_call)))
        target = max(legal.min_raise_to, min(legal.max_raise_to, target))
        kind, total = map_raise_target(parsed, target)
        return validate_action_for_request(parsed, kind, total)

    action: tuple[str, int | None]
    if to_call == 0:
        if legal.min_raise_to is not None and strength >= 0.76:
            action = raise_to_fraction(0.75) or ("check", None)
        elif legal.min_raise_to is not None and strength >= 0.62:
            action = raise_to_fraction(0.5) if rng.random() < 0.72 else ("check", None)
        elif legal.min_raise_to is not None and strength >= 0.48 and rng.random() < 0.32:
            action = raise_to_fraction(0.35) or ("check", None)
        elif legal.min_raise_to is not None and strength < 0.30 and rng.random() < 0.08:
            action = raise_to_fraction(0.4) or ("check", None)
        else:
            action = ("check", None)
    else:
        pot_odds = to_call / (pot + to_call)
        margin = 0.11 if parsed.street == "preflop" else 0.03
        if strength >= 0.80 and legal.min_raise_to is not None and rng.random() < 0.55:
            action = raise_to_fraction(0.75) or ("call", None)
        elif strength >= pot_odds + margin:
            if (strength >= 0.70 and legal.min_raise_to is not None
                    and rng.random() < 0.22):
                action = raise_to_fraction(0.6) or ("call", None)
            else:
                action = ("call", None)
        elif (strength >= pot_odds - 0.035 and to_call <= max(1, hero.stack // 12)
              and rng.random() < 0.45):
            action = ("call", None)
        elif (legal.min_raise_to is not None and strength >= 0.42
              and rng.random() < 0.04):
            action = raise_to_fraction(0.5) or ("fold", None)
        else:
            action = ("fold", None)

    verified = validate_action_for_request(parsed, *action)
    meta: dict[str, object] = {
        "fallback_policy": "heuristic",
        "strength_estimate": round(strength, 4),
        "to_call": to_call,
        "pot": pot,
    }
    return verified, meta


def select_preset(parsed: ParsedRequest) -> str | None:
    """Pick the matching published preset from the hand's initial context."""
    if len(parsed.starting_stacks) != 2:
        return None
    if parsed.small_blind != 50 or parsed.big_blind != 100:
        return None
    stacks = [entry.stack for entry in parsed.starting_stacks]
    if stacks == [2000, 2000]:
        return "hu20"
    if stacks == [10000, 10000]:
        return "hu100"
    return None
