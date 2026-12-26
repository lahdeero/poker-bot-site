"""Translate a parsed Protocol v1 hand into the pinned upstream engine record."""

from __future__ import annotations

from dataclasses import dataclass
from typing import Any

from .protocol import (
    ParsedRequest,
    ProtocolError,
    card_index,
    card_name,
)


@dataclass(slots=True)
class PreparedHand:
    parsed: ParsedRequest
    hand: Any
    view: Any
    hero: int
    order: tuple[Any, ...]
    native_record: dict[str, Any]


def _native_deck(parsed: ParsedRequest, order: tuple[Any, ...], hero: int, button: int) -> list[int]:
    count = len(order)
    deck: list[int | None] = [None] * 52
    offset = (hero - button - 1) % count
    first, second = (card_index(card) for card in parsed.hole_cards)
    deck[offset] = first
    deck[count + offset] = second
    for index, card in enumerate(parsed.board):
        deck[2 * count + index] = card_index(card)
    used = [card for card in deck if card is not None]
    if len(set(used)) != len(used):
        raise ProtocolError("hero cards and board overlap")
    remaining = iter(card for card in range(52) if card not in set(used))
    return [card if card is not None else next(remaining) for card in deck]


def _validate_blinds(parsed: ParsedRequest, order: tuple[Any, ...], button: int) -> None:
    if len(parsed.actions) < 2:
        raise ProtocolError("hand.actions must begin with the posted blinds")
    sb_seat = button if len(order) == 2 else (button + 1) % len(order)
    bb_seat = (sb_seat + 1) % len(order)
    small, big = parsed.actions[0], parsed.actions[1]
    if (small.street != "preflop" or small.kind != "post_small_blind"
            or small.player_id != order[sb_seat].player_id
            or small.total != min(parsed.small_blind, order[sb_seat].stack)):
        raise ProtocolError("first hand action is not the matching small blind post")
    if (big.street != "preflop" or big.kind != "post_big_blind"
            or big.player_id != order[bb_seat].player_id
            or big.total != min(parsed.big_blind, order[bb_seat].stack)):
        raise ProtocolError("second hand action is not the matching big blind post")


def prepare_hand(parsed: ParsedRequest) -> PreparedHand:
    from src.game.hand import Hand, Table
    from src.game.types import Action, ActionKind

    order = parsed.starting_stacks
    count = len(order)
    ids = [entry.player_id for entry in order]
    if len(set(ids)) != count:
        raise ProtocolError("duplicate player ids in hand.starting_stacks")
    index = {entry.player_id: position for position, entry in enumerate(order)}
    hero = index[parsed.player_id]
    button = index[parsed.button_player_id]
    _validate_blinds(parsed, order, button)
    deck = _native_deck(parsed, order, hero, button)
    table = Table(
        tuple(entry.player_id for entry in order),
        tuple(entry.stack for entry in order),
        button=button,
        small_blind=parsed.small_blind,
        big_blind=parsed.big_blind,
    )
    try:
        hand = Hand.from_deck(table, hand_id=parsed.hand_id,
                              deck=tuple(card_name(card) for card in deck))
    except (ValueError, TypeError, RuntimeError) as error:
        raise ProtocolError(f"upstream hand initialization failed: {type(error).__name__}") from None

    for index_action, action in enumerate(parsed.actions[2:], start=2):
        if hand.finished:
            raise ProtocolError("hand history continues after the hand finished")
        actor = index[action.player_id]
        if hand.actor != actor:
            raise ProtocolError(f"hand.actions[{index_action}] is out of turn")
        view = hand.observe(actor)
        if view.street.value != action.street:
            raise ProtocolError(f"hand.actions[{index_action}] street disagrees with the dealt street")
        player = view.players[actor]
        legal = view.legal_actions
        prior = player.street_bet
        if action.kind == "fold":
            expected = prior
            engine_action = Action(ActionKind.FOLD)
        elif action.kind == "check":
            expected = prior
            engine_action = Action(ActionKind.CHECK)
        elif action.kind == "call":
            expected = prior + legal.call_amount
            engine_action = Action(ActionKind.CALL)
        elif action.kind in ("bet", "raise_to"):
            expected = action.total
            engine_action = Action(ActionKind.RAISE, action.total)
        elif action.kind == "all_in":
            expected = prior + player.stack
            engine_action = Action(ActionKind.RAISE, expected)
        else:
            raise ProtocolError(f"unsupported public action kind {action.kind}")
        if action.total != expected:
            raise ProtocolError(f"hand.actions[{index_action}] total disagrees with chip accounting")
        try:
            legal.validate(engine_action)
            next_hand = hand.apply(engine_action)
        except (ValueError, RuntimeError) as error:
            raise ProtocolError(f"hand.actions[{index_action}] is not legal: {type(error).__name__}") from None
        hand = next_hand

    if hand.finished:
        raise ProtocolError("hand is finished and has no acting player")
    if hand.actor != hero:
        raise ProtocolError("hand history does not make the requesting player the actor")
    view = hand.observe(hero)
    _check_parity(parsed, view)
    actions = []
    for action in parsed.actions[2:]:
        if action.kind in ("fold", "check", "call"):
            actions.append([action.kind, 0])
        else:
            actions.append(["raise", action.total])
    native_record = {
        "stacks": [entry.stack for entry in order],
        "sb": parsed.small_blind,
        "bb": parsed.big_blind,
        "button": button,
        "deck": deck,
        "actions": actions,
    }
    return PreparedHand(parsed, hand, view, hero, order, native_record)


def _check_parity(parsed: ParsedRequest, view: Any) -> None:
    from src.game.types import ActionKind

    if view.hole_cards != parsed.hole_cards:
        raise ProtocolError("observation hole_cards disagree with the dealt hero cards")
    if tuple(view.board) != parsed.board:
        raise ProtocolError("observation board disagrees with the dealt board")
    if view.street.value != parsed.street:
        raise ProtocolError("observation street disagrees with the replayed street")
    if view.pot != parsed.pot:
        raise ProtocolError("observation pot disagrees with the replayed pot")
    if len(view.players) != len(parsed.players):
        raise ProtocolError("observation player count disagrees with the replayed hand")
    for engine_player, observed in zip(view.players, parsed.players):
        if (engine_player.stack != observed.stack
                or engine_player.street_bet != observed.street_contribution
                or engine_player.contributed != observed.total_contribution
                or engine_player.folded != observed.folded
                or bool(engine_player.all_in) != observed.all_in):
            raise ProtocolError("observation player state disagrees with the replayed hand")
    legal = view.legal_actions
    protocol_legal = parsed.legal
    hero = view.players[view.seat]
    if (ActionKind.FOLD in legal.kinds) != protocol_legal.can_fold:
        raise ProtocolError("legal_actions.can_fold disagrees with the upstream engine")
    if (ActionKind.CHECK in legal.kinds) != protocol_legal.can_check:
        raise ProtocolError("legal_actions.can_check disagrees with the upstream engine")
    if (ActionKind.CALL in legal.kinds) != protocol_legal.can_call:
        raise ProtocolError("legal_actions.can_call disagrees with the upstream engine")
    if legal.call_amount != min(protocol_legal.to_call, hero.stack):
        raise ProtocolError("legal_actions.to_call disagrees with the upstream engine")
    if legal.min_raise_to != protocol_legal.min_raise_to:
        raise ProtocolError("legal_actions.min_raise_to disagrees with the upstream engine")
    if legal.max_raise_to != protocol_legal.max_raise_to:
        raise ProtocolError("legal_actions.max_raise_to disagrees with the upstream engine")
