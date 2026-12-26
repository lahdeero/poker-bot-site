"""Strict Protocol v1 JSON Lines parsing and legal-action validation."""

from __future__ import annotations

from dataclasses import dataclass
import re
from typing import Any

PROTOCOL_VERSION = 1
STREETS = ("preflop", "flop", "turn", "river")
BOARD_SIZES = {"preflop": 0, "flop": 3, "turn": 4, "river": 5}
PUBLIC_KINDS = (
    "post_small_blind",
    "post_big_blind",
    "fold",
    "check",
    "call",
    "bet",
    "raise_to",
    "all_in",
)
DECISION_KINDS = ("fold", "check", "call", "bet", "raise_to", "all_in")
_CARD = re.compile(r"^[2-9TJQKA][cdhs]$")
_DECIMAL = re.compile(r"^[0-9]+$")


class ProtocolError(ValueError):
    pass


@dataclass(frozen=True, slots=True)
class StackEntry:
    player_id: str
    seat: int
    stack: int


@dataclass(frozen=True, slots=True)
class PublicAction:
    street: str
    player_id: str
    kind: str
    total: int


@dataclass(frozen=True, slots=True)
class ObservedPlayer:
    player_id: str
    seat: int
    stack: int
    street_contribution: int
    total_contribution: int
    folded: bool
    all_in: bool


@dataclass(frozen=True, slots=True)
class LegalActions:
    to_call: int
    can_fold: bool
    can_check: bool
    can_call: bool
    min_raise_to: int | None
    max_raise_to: int | None


@dataclass(frozen=True, slots=True)
class ParsedRequest:
    request_id: str
    game_id: str
    hand_id: str
    player_id: str
    hand_number: str
    button_player_id: str
    small_blind: int
    big_blind: int
    starting_stacks: tuple[StackEntry, ...]
    actions: tuple[PublicAction, ...]
    street: str
    board: tuple[str, ...]
    pot: int
    actor: str
    players: tuple[ObservedPlayer, ...]
    hole_cards: tuple[str, str]
    legal: LegalActions


def is_decimal(value: Any) -> bool:
    return isinstance(value, str) and bool(_DECIMAL.fullmatch(value))


def is_card(value: Any) -> bool:
    return isinstance(value, str) and bool(_CARD.fullmatch(value))


def card_index(card: str) -> int:
    if not is_card(card):
        raise ProtocolError("Invalid card code")
    return "23456789TJQKA".index(card[0]) * 4 + "cdhs".index(card[1])


def card_name(index: int) -> str:
    return "23456789TJQKA"[index // 4] + "cdhs"[index % 4]


def _decimal(value: Any, path: str, *, minimum: int = 0) -> int:
    if not is_decimal(value):
        raise ProtocolError(f"{path} must be an unsigned decimal string")
    number = int(value)
    if number < minimum:
        raise ProtocolError(f"{path} must be at least {minimum}")
    return number


def _integer(value: Any, path: str, *, minimum: int, maximum: int | None = None) -> int:
    if type(value) is not int:
        raise ProtocolError(f"{path} must be an integer")
    if value < minimum or (maximum is not None and value > maximum):
        raise ProtocolError(f"{path} is out of range")
    return value


def _boolean(value: Any, path: str) -> bool:
    if type(value) is not bool:
        raise ProtocolError(f"{path} must be a boolean")
    return value


def _object(value: Any, path: str) -> dict[str, Any]:
    if not isinstance(value, dict):
        raise ProtocolError(f"{path} must be an object")
    return value


def _required(obj: dict[str, Any], key: str, path: str) -> Any:
    if key not in obj:
        raise ProtocolError(f"{path}.{key} is required")
    return obj[key]


def _parse_stacks(value: Any) -> tuple[StackEntry, ...]:
    if not isinstance(value, list) or not 2 <= len(value) <= 10:
        raise ProtocolError("hand.starting_stacks must list 2 to 10 players")
    entries: list[StackEntry] = []
    seen_ids: set[str] = set()
    seen_seats: set[int] = set()
    previous_seat = -1
    for index, raw in enumerate(value):
        path = f"hand.starting_stacks[{index}]"
        item = _object(raw, path)
        player_id = _required(item, "player_id", path)
        if not is_decimal(player_id):
            raise ProtocolError(f"{path}.player_id must be an unsigned decimal string")
        seat = _integer(_required(item, "seat", path), f"{path}.seat", minimum=0, maximum=65535)
        stack = _decimal(_required(item, "stack", path), f"{path}.stack", minimum=1)
        if player_id in seen_ids:
            raise ProtocolError("hand.starting_stacks player_id values must be unique")
        if seat in seen_seats:
            raise ProtocolError("hand.starting_stacks seat values must be unique")
        if seat <= previous_seat:
            raise ProtocolError("hand.starting_stacks must be sorted by seat")
        previous_seat = seat
        seen_ids.add(player_id)
        seen_seats.add(seat)
        entries.append(StackEntry(player_id, seat, stack))
    return tuple(entries)


def _parse_actions(value: Any, known_players: set[str]) -> tuple[PublicAction, ...]:
    if not isinstance(value, list):
        raise ProtocolError("hand.actions must be an array")
    actions: list[PublicAction] = []
    last_street = 0
    for index, raw in enumerate(value):
        path = f"hand.actions[{index}]"
        item = _object(raw, path)
        street = _required(item, "street", path)
        if street not in STREETS:
            raise ProtocolError(f"{path}.street is unsupported")
        if STREETS.index(street) < last_street:
            raise ProtocolError("hand.actions must be ordered by street")
        last_street = STREETS.index(street)
        player_id = _required(item, "player_id", path)
        if not is_decimal(player_id) or player_id not in known_players:
            raise ProtocolError(f"{path}.player_id is not in the hand")
        kind = _required(item, "kind", path)
        if kind not in PUBLIC_KINDS:
            raise ProtocolError(f"{path}.kind is unsupported")
        total = _decimal(_required(item, "total", path), f"{path}.total")
        actions.append(PublicAction(street, player_id, kind, total))
    return tuple(actions)


def _parse_legal(value: Any, actor_stack: int, actor_street: int) -> LegalActions:
    raw = _object(value, "observation.legal_actions")
    to_call = _decimal(_required(raw, "to_call", "observation.legal_actions"), "observation.legal_actions.to_call")
    can_fold = _boolean(_required(raw, "can_fold", "observation.legal_actions"), "observation.legal_actions.can_fold")
    can_check = _boolean(_required(raw, "can_check", "observation.legal_actions"), "observation.legal_actions.can_check")
    can_call = _boolean(_required(raw, "can_call", "observation.legal_actions"), "observation.legal_actions.can_call")
    min_raw = _required(raw, "min_raise_to", "observation.legal_actions")
    max_raw = _required(raw, "max_raise_to", "observation.legal_actions")
    if (min_raw is None) != (max_raw is None):
        raise ProtocolError("min_raise_to and max_raise_to must both be present or null")
    if min_raw is None:
        minimum = maximum = None
    else:
        minimum = _decimal(min_raw, "observation.legal_actions.min_raise_to", minimum=1)
        maximum = _decimal(max_raw, "observation.legal_actions.max_raise_to", minimum=1)
        if minimum > maximum:
            raise ProtocolError("min_raise_to cannot exceed max_raise_to")
    if not can_fold:
        raise ProtocolError("legal_actions.can_fold must be true when acting")
    if can_check != (to_call == 0):
        raise ProtocolError("legal_actions.can_check must match to_call == 0")
    if can_call != (to_call > 0):
        raise ProtocolError("legal_actions.can_call must match to_call > 0")
    total_max = actor_stack + actor_street
    if maximum is not None and maximum != total_max:
        raise ProtocolError("legal_actions.max_raise_to must equal the actor's street total plus stack")
    return LegalActions(to_call, can_fold, can_check, can_call, minimum, maximum)


def _parse_players(
    value: Any,
    hero_id: str,
    stacks: dict[tuple[str, int], int],
) -> tuple[tuple[ObservedPlayer, ...], tuple[str, str]]:
    if not isinstance(value, list) or not 2 <= len(value) <= 10:
        raise ProtocolError("observation.players must list 2 to 10 players")
    players: list[ObservedPlayer] = []
    seen_ids: set[str] = set()
    seen_seats: set[int] = set()
    hole_cards: tuple[str, str] | None = None
    for index, raw in enumerate(value):
        path = f"observation.players[{index}]"
        item = _object(raw, path)
        player_id = _required(item, "id", path)
        if not is_decimal(player_id):
            raise ProtocolError(f"{path}.id must be an unsigned decimal string")
        seat = _integer(_required(item, "seat", path), f"{path}.seat", minimum=0, maximum=65535)
        stack = _decimal(_required(item, "stack", path), f"{path}.stack")
        street = _decimal(_required(item, "street_contribution", path), f"{path}.street_contribution")
        total = _decimal(_required(item, "total_contribution", path), f"{path}.total_contribution")
        folded = _boolean(_required(item, "folded", path), f"{path}.folded")
        all_in = _boolean(_required(item, "all_in", path), f"{path}.all_in")
        if player_id in seen_ids or seat in seen_seats:
            raise ProtocolError("observation.players ids and seats must be unique")
        seen_ids.add(player_id)
        seen_seats.add(seat)
        start = stacks.get((player_id, seat))
        if start is None:
            raise ProtocolError("observation.players does not match hand.starting_stacks")
        if stack + total != start:
            raise ProtocolError("observation.players stack and total_contribution do not conserve chips")
        if street > total:
            raise ProtocolError("observation.players street_contribution exceeds total_contribution")
        if all_in and (folded or stack != 0):
            raise ProtocolError("observation.players all_in flag is inconsistent")
        if player_id == hero_id:
            raw_cards = _required(item, "hole_cards", path)
            if (not isinstance(raw_cards, list) or len(raw_cards) != 2
                    or not all(is_card(card) for card in raw_cards)
                    or raw_cards[0] == raw_cards[1]):
                raise ProtocolError("hero hole_cards must contain two distinct cards")
            hole_cards = (raw_cards[0], raw_cards[1])
        players.append(ObservedPlayer(player_id, seat, stack, street, total, folded, all_in))
    if len(players) != len(stacks):
        raise ProtocolError("observation.players must match hand.starting_stacks")
    if hole_cards is None:
        raise ProtocolError("acting player is missing from observation.players")
    players.sort(key=lambda player: player.seat)
    return tuple(players), hole_cards


def parse_request_line(line: str) -> ParsedRequest:
    if not isinstance(line, str) or not line.strip():
        raise ProtocolError("empty protocol line")
    import json

    try:
        raw = json.loads(line)
    except (ValueError, TypeError) as error:
        raise ProtocolError(f"invalid JSON: {type(error).__name__}") from None
    request = _object(raw, "request")
    if request.get("protocol_version") != PROTOCOL_VERSION or type(request.get("protocol_version")) is not int:
        raise ProtocolError("protocol_version must be 1")
    if request.get("type") != "decision_request":
        raise ProtocolError("type must be decision_request")
    request_id = request.get("request_id")
    if not isinstance(request_id, str) or not request_id:
        raise ProtocolError("request_id must be a nonempty string")
    game_id = request.get("game_id")
    hand_id = request.get("hand_id")
    player_id = request.get("player_id")
    if not is_decimal(game_id):
        raise ProtocolError("game_id must be an unsigned decimal string")
    if not is_decimal(hand_id):
        raise ProtocolError("hand_id must be an unsigned decimal string")
    if not is_decimal(player_id):
        raise ProtocolError("player_id must be an unsigned decimal string")
    hand_raw = _object(request.get("hand"), "hand")
    hand_number = _required(hand_raw, "hand_number", "hand")
    if not is_decimal(hand_number):
        raise ProtocolError("hand.hand_number must be an unsigned decimal string")
    context_hand_id = _required(hand_raw, "hand_id", "hand")
    if not is_decimal(context_hand_id) or context_hand_id != hand_id:
        raise ProtocolError("hand.hand_id must match hand_id")
    button_player_id = _required(hand_raw, "button_player_id", "hand")
    if not is_decimal(button_player_id):
        raise ProtocolError("hand.button_player_id must be an unsigned decimal string")
    small_blind = _decimal(_required(hand_raw, "small_blind", "hand"), "hand.small_blind", minimum=1)
    big_blind = _decimal(_required(hand_raw, "big_blind", "hand"), "hand.big_blind", minimum=1)
    if small_blind > big_blind:
        raise ProtocolError("hand.small_blind cannot exceed hand.big_blind")
    starting_stacks = _parse_stacks(_required(hand_raw, "starting_stacks", "hand"))
    stack_map = {(entry.player_id, entry.seat): entry.stack for entry in starting_stacks}
    stack_by_id = {entry.player_id: entry for entry in starting_stacks}
    if player_id not in stack_by_id or button_player_id not in stack_by_id:
        raise ProtocolError("player_id and button_player_id must be in hand.starting_stacks")
    actions = _parse_actions(
        _required(hand_raw, "actions", "hand"),
        {entry.player_id for entry in starting_stacks},
    )
    observation = _object(request.get("observation"), "observation")
    street = _required(observation, "street", "observation")
    if street not in STREETS:
        raise ProtocolError("observation.street is unsupported")
    board_raw = _required(observation, "board", "observation")
    if not isinstance(board_raw, list) or not all(is_card(card) for card in board_raw):
        raise ProtocolError("observation.board must contain valid cards")
    board = tuple(board_raw)
    if len(board) != BOARD_SIZES[street]:
        raise ProtocolError("observation.board length does not match street")
    if len(set(board)) != len(board):
        raise ProtocolError("observation.board contains duplicate cards")
    pot = _decimal(_required(observation, "pot", "observation"), "observation.pot")
    actor = _required(observation, "actor", "observation")
    if actor != player_id:
        raise ProtocolError("observation.actor must match player_id")
    players, hole_cards = _parse_players(
        _required(observation, "players", "observation"), player_id, stack_map
    )
    if any(card in board for card in hole_cards):
        raise ProtocolError("hero hole_cards cannot appear on the board")
    if pot != sum(player.total_contribution for player in players):
        raise ProtocolError("observation.pot must equal total contributions")
    hero = next(player for player in players if player.player_id == player_id)
    if hero.folded:
        raise ProtocolError("folded player cannot be acting")
    if hero.all_in:
        raise ProtocolError("all-in player cannot be acting")
    legal = _parse_legal(
        _required(observation, "legal_actions", "observation"),
        hero.stack,
        hero.street_contribution,
    )
    return ParsedRequest(
        request_id=request_id,
        game_id=game_id,
        hand_id=hand_id,
        player_id=player_id,
        hand_number=hand_number,
        button_player_id=button_player_id,
        small_blind=small_blind,
        big_blind=big_blind,
        starting_stacks=starting_stacks,
        actions=actions,
        street=street,
        board=board,
        pot=pot,
        actor=player_id,
        players=players,
        hole_cards=hole_cards,
        legal=legal,
    )


def response_json(request_id: str, action_kind: str, total: int | None = None) -> dict[str, Any]:
    action: dict[str, Any] = {"kind": action_kind}
    if total is not None:
        action["total"] = str(total)
    return {
        "protocol_version": PROTOCOL_VERSION,
        "type": "decision",
        "request_id": request_id,
        "action": action,
    }


def map_raise_target(parsed: ParsedRequest, target: int) -> tuple[str, int | None]:
    legal = parsed.legal
    if legal.min_raise_to is None or legal.max_raise_to is None:
        raise ProtocolError("policy selected a raise when raising is not legal")
    if target <= legal.min_raise_to:
        target = legal.min_raise_to
    if target >= legal.max_raise_to:
        return "all_in", None
    prior_bet = max(player.street_contribution for player in parsed.players)
    return ("bet" if prior_bet == 0 else "raise_to"), target


def validate_action_for_request(parsed: ParsedRequest, kind: str, total: int | None) -> tuple[str, int | None]:
    legal = parsed.legal
    if kind == "fold":
        if not legal.can_fold:
            raise ProtocolError("fold is not legal")
        return kind, None
    if kind == "check":
        if not legal.can_check:
            raise ProtocolError("check is not legal")
        return kind, None
    if kind == "call":
        if not legal.can_call:
            raise ProtocolError("call is not legal")
        return kind, None
    if kind == "all_in":
        if legal.max_raise_to is None:
            raise ProtocolError("all_in is not legal")
        return kind, None
    if kind in ("bet", "raise_to"):
        if legal.min_raise_to is None or legal.max_raise_to is None:
            raise ProtocolError("raise is not legal")
        if type(total) is not int or not legal.min_raise_to <= total <= legal.max_raise_to:
            raise ProtocolError("raise total is outside legal bounds")
        prior_bet = max(player.street_contribution for player in parsed.players)
        expected = "bet" if prior_bet == 0 else "raise_to"
        if kind != expected:
            raise ProtocolError(f"action kind must be {expected}")
        return kind, total
    raise ProtocolError("unsupported decision action kind")
