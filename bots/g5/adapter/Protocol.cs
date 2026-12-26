using System;
using System.Collections.Generic;
using System.Globalization;
using System.Text.Json;
using G5.Logic;

namespace G5.ProtocolAdapter;

public enum ProtocolStreet
{
    Preflop,
    Flop,
    Turn,
    River,
}

public enum PublicActionKind
{
    PostSmallBlind,
    PostBigBlind,
    Fold,
    Check,
    Call,
    Bet,
    RaiseTo,
    AllIn,
}

public readonly record struct CardCode(string Value)
{
    public override string ToString() => Value;

    public Card ToG5Card()
    {
        if (!CardCodeParser.TryParse(Value, out var card))
        {
            throw new FormatException($"Invalid card code '{Value}'.");
        }
        return card;
    }

    public static CardCode Parse(string value)
    {
        if (!CardCodeParser.TryParse(value, out _))
        {
            throw new FormatException($"Invalid card code '{value}'.");
        }
        return new CardCode(value);
    }
}

internal static class CardCodeParser
{
    public static bool TryParse(string? value, out Card card)
    {
        card = default;
        if (value is null || value.Length != 2)
        {
            return false;
        }
        const string ranks = "23456789TJQKA";
        const string suits = "cdhs";
        int rankIndex = ranks.IndexOf(value[0]);
        int suitIndex = suits.IndexOf(value[1]);
        if (rankIndex < 0 || suitIndex < 0)
        {
            return false;
        }
        card = new Card((Card.Suite)suitIndex, (Card.Rank)(rankIndex + 2));
        return true;
    }
}

public sealed record StackEntry(string PlayerId, int Seat, int Stack);

public sealed record PublicAction(ProtocolStreet Street, string PlayerId, PublicActionKind Kind, int Total);

public sealed record HandContext(
    long HandNumber,
    string HandId,
    string ButtonPlayerId,
    int SmallBlind,
    int BigBlind,
    IReadOnlyList<StackEntry> StartingStacks,
    IReadOnlyList<PublicAction> Actions);

public sealed record Award(int Amount, IReadOnlyList<string> Winners);

public sealed record PreviousHand(
    long HandNumber,
    string HandId,
    string ButtonPlayerId,
    int SmallBlind,
    int BigBlind,
    IReadOnlyList<StackEntry> StartingStacks,
    IReadOnlyList<CardCode> Board,
    IReadOnlyList<PublicAction> Actions,
    IReadOnlyList<Award> Awards,
    IReadOnlyList<StackEntry> FinalStacks);

public sealed record PlayerObservation(
    string Id,
    int Seat,
    int Stack,
    int StreetContribution,
    int TotalContribution,
    bool Folded,
    bool AllIn);

public sealed record LegalActions(
    int ToCall,
    bool CanFold,
    bool CanCheck,
    bool CanCall,
    int? MinRaiseTo,
    int? MaxRaiseTo)
{
    public bool CanRaise => MinRaiseTo.HasValue && MaxRaiseTo.HasValue;
}

public sealed record Observation(
    ProtocolStreet Street,
    IReadOnlyList<CardCode> Board,
    int Pot,
    string? Actor,
    IReadOnlyList<PlayerObservation> Players,
    LegalActions LegalActions);

public sealed record ParsedRequest(
    string RequestId,
    string GameId,
    string HandId,
    string PlayerId,
    HandContext Hand,
    IReadOnlyList<PreviousHand> PreviousHands,
    Observation Observation,
    CardCode HoleCard0,
    CardCode HoleCard1);

public static class ProtocolParser
{
    private const int MaxPreviousHands = 10;

    public static ParsedRequest Parse(string line)
    {
        JsonDocument document;
        try
        {
            document = JsonDocument.Parse(line, new JsonDocumentOptions
            {
                AllowTrailingCommas = false,
                CommentHandling = JsonCommentHandling.Disallow,
            });
        }
        catch (JsonException error)
        {
            throw new FormatException($"invalid JSON: {error.Message}");
        }

        using (document)
        {
            var root = document.RootElement;
            RequireKind(root, JsonValueKind.Object, "request");
            object? protocolVersion = ReadInteger(root, "protocol_version", "request");
            if (protocolVersion is not int version || version != 1)
            {
                throw new FormatException("unsupported protocol_version; expected 1");
            }
            string type = RequiredString(root, "type", "request");
            if (type != "decision_request")
            {
                throw new FormatException($"unsupported message type '{type}'");
            }

            string requestId = RequiredString(root, "request_id", "request");
            string gameId = RequiredDecimalString(root, "game_id", "request");
            string handId = RequiredDecimalString(root, "hand_id", "request");
            string playerId = RequiredDecimalString(root, "player_id", "request");

            var handElement = RequiredProperty(root, "hand", JsonValueKind.Object, "request");
            var hand = ParseHand(handElement, requestId, handId);

            var previousHands = ParsePreviousHands(root);

            var observationElement = RequiredProperty(root, "observation", JsonValueKind.Object, "request");
            var observation = ParseObservation(observationElement, playerId, out var ownCards);

            return new ParsedRequest(
                requestId,
                gameId,
                handId,
                playerId,
                hand,
                previousHands,
                observation,
                ownCards[0],
                ownCards[1]);
        }
    }

    private static HandContext ParseHand(JsonElement element, string requestId, string envelopeHandId)
    {
        const string path = "request.hand";
        long handNumber = RequiredLongDecimal(element, "hand_number", path);
        string handId = RequiredDecimalString(element, "hand_id", path);
        if (handId != envelopeHandId)
        {
            throw new FormatException($"{path}.hand_id does not match request.hand_id");
        }
        string button = RequiredDecimalString(element, "button_player_id", path);
        int smallBlind = RequiredChipAmount(element, "small_blind", path);
        int bigBlind = RequiredChipAmount(element, "big_blind", path);
        var stacks = ParseStacks(element, "starting_stacks", path);
        var actions = ParseActions(element, "actions", path);
        return new HandContext(handNumber, handId, button, smallBlind, bigBlind, stacks, actions);
    }

    private static IReadOnlyList<PreviousHand> ParsePreviousHands(JsonElement root)
    {
        if (!root.TryGetProperty("previous_hands", out var property))
        {
            return Array.Empty<PreviousHand>();
        }
        RequireKind(property, JsonValueKind.Array, "request.previous_hands");
        if (property.GetArrayLength() > MaxPreviousHands)
        {
            throw new FormatException($"request.previous_hands exceeds maximum of {MaxPreviousHands}");
        }
        var list = new List<PreviousHand>();
        int index = 0;
        foreach (var item in property.EnumerateArray())
        {
            string path = $"request.previous_hands[{index}]";
            RequireKind(item, JsonValueKind.Object, path);
            long handNumber = RequiredLongDecimal(item, "hand_number", path);
            string handId = RequiredDecimalString(item, "hand_id", path);
            string button = RequiredDecimalString(item, "button_player_id", path);
            int smallBlind = RequiredChipAmount(item, "small_blind", path);
            int bigBlind = RequiredChipAmount(item, "big_blind", path);
            var startingStacks = ParseStacks(item, "starting_stacks", path);
            var board = ParseCardArray(item, "board", path, maxItems: 5);
            var actions = ParseActions(item, "actions", path);
            var awards = ParseAwards(item, "awards", path);
            var finalStacks = ParseStacks(item, "final_stacks", path);
            list.Add(new PreviousHand(
                handNumber,
                handId,
                button,
                smallBlind,
                bigBlind,
                startingStacks,
                board,
                actions,
                awards,
                finalStacks));
            index++;
        }
        return list;
    }

    private static IReadOnlyList<StackEntry> ParseStacks(JsonElement parent, string name, string parentPath)
    {
        string path = $"{parentPath}.{name}";
        var array = RequiredProperty(parent, name, JsonValueKind.Array, parentPath);
        var entries = new List<StackEntry>();
        var ids = new HashSet<string>(StringComparer.Ordinal);
        var seats = new HashSet<int>();
        int index = 0;
        foreach (var item in array.EnumerateArray())
        {
            string itemPath = $"{path}[{index}]";
            RequireKind(item, JsonValueKind.Object, itemPath);
            string playerId = RequiredDecimalString(item, "player_id", itemPath);
            int seat = RequiredSeat(item, "seat", itemPath);
            int stack = RequiredChipAmount(item, "stack", itemPath);
            if (!ids.Add(playerId))
            {
                throw new FormatException($"{path} contains duplicate player_id '{playerId}'");
            }
            if (!seats.Add(seat))
            {
                throw new FormatException($"{path} contains duplicate seat {seat}");
            }
            entries.Add(new StackEntry(playerId, seat, stack));
            index++;
        }
        entries.Sort((left, right) => left.Seat.CompareTo(right.Seat));
        return entries;
    }

    private static IReadOnlyList<PublicAction> ParseActions(JsonElement parent, string name, string parentPath)
    {
        string path = $"{parentPath}.{name}";
        var array = RequiredProperty(parent, name, JsonValueKind.Array, parentPath);
        var actions = new List<PublicAction>();
        int index = 0;
        foreach (var item in array.EnumerateArray())
        {
            string itemPath = $"{path}[{index}]";
            RequireKind(item, JsonValueKind.Object, itemPath);
            ProtocolStreet street = ParseStreetString(RequiredString(item, "street", itemPath), $"{itemPath}.street");
            string playerId = RequiredDecimalString(item, "player_id", itemPath);
            PublicActionKind kind = ParseActionKind(RequiredString(item, "kind", itemPath), $"{itemPath}.kind");
            int total = RequiredChipAmount(item, "total", itemPath);
            actions.Add(new PublicAction(street, playerId, kind, total));
            index++;
        }
        return actions;
    }

    private static IReadOnlyList<Award> ParseAwards(JsonElement parent, string name, string parentPath)
    {
        string path = $"{parentPath}.{name}";
        var array = RequiredProperty(parent, name, JsonValueKind.Array, parentPath);
        var awards = new List<Award>();
        int index = 0;
        foreach (var item in array.EnumerateArray())
        {
            string itemPath = $"{path}[{index}]";
            RequireKind(item, JsonValueKind.Object, itemPath);
            int amount = RequiredChipAmount(item, "amount", itemPath);
            var winnersArray = RequiredProperty(item, "winners", JsonValueKind.Array, itemPath);
            var winners = new List<string>();
            int winnerIndex = 0;
            foreach (var winner in winnersArray.EnumerateArray())
            {
                string winnerPath = $"{itemPath}.winners[{winnerIndex}]";
                RequireKind(winner, JsonValueKind.String, winnerPath);
                string value = winner.GetString() ?? throw new FormatException($"{winnerPath} must be a decimal string");
                ValidateDecimalString(value, winnerPath);
                winners.Add(value);
                winnerIndex++;
            }
            if (winners.Count == 0)
            {
                throw new FormatException($"{itemPath}.winners must not be empty");
            }
            awards.Add(new Award(amount, winners));
            index++;
        }
        return awards;
    }

    private static IReadOnlyList<CardCode> ParseCardArray(JsonElement parent, string name, string parentPath, int maxItems)
    {
        string path = $"{parentPath}.{name}";
        var array = RequiredProperty(parent, name, JsonValueKind.Array, parentPath);
        if (array.GetArrayLength() > maxItems)
        {
            throw new FormatException($"{path} exceeds maximum of {maxItems} cards");
        }
        var cards = new List<CardCode>();
        int index = 0;
        foreach (var item in array.EnumerateArray())
        {
            string itemPath = $"{path}[{index}]";
            RequireKind(item, JsonValueKind.String, itemPath);
            string value = item.GetString() ?? string.Empty;
            if (!CardCodeParser.TryParse(value, out _))
            {
                throw new FormatException($"{itemPath} is not a valid card code");
            }
            cards.Add(new CardCode(value));
            index++;
        }
        return cards;
    }

    private static Observation ParseObservation(JsonElement element, string ownPlayerId, out CardCode[] ownCards)
    {
        const string path = "request.observation";
        ProtocolStreet street = ParseStreetString(RequiredString(element, "street", path), $"{path}.street");
        var board = ParseCardArray(element, "board", path, maxItems: 5);
        ValidateBoardForStreet(board, street, $"{path}.board");
        int pot = RequiredChipAmount(element, "pot", path);
        string? actor = null;
        if (!element.TryGetProperty("actor", out var actorElement))
        {
            throw new FormatException($"{path}.actor is required");
        }
        if (actorElement.ValueKind == JsonValueKind.String)
        {
            actor = actorElement.GetString();
            if (actor is null)
            {
                throw new FormatException($"{path}.actor must be a decimal string or null");
            }
            ValidateDecimalString(actor, $"{path}.actor");
        }
        else if (actorElement.ValueKind != JsonValueKind.Null)
        {
            throw new FormatException($"{path}.actor must be a decimal string or null");
        }

        var playersElement = RequiredProperty(element, "players", JsonValueKind.Array, path);
        if (playersElement.GetArrayLength() < 2)
        {
            throw new FormatException($"{path}.players must contain at least two players");
        }
        var players = new List<PlayerObservation>();
        var ids = new HashSet<string>(StringComparer.Ordinal);
        var seats = new HashSet<int>();
        ownCards = Array.Empty<CardCode>();
        bool foundOwnCards = false;
        int playerIndex = 0;
        foreach (var item in playersElement.EnumerateArray())
        {
            string playerPath = $"{path}.players[{playerIndex}]";
            RequireKind(item, JsonValueKind.Object, playerPath);
            string id = RequiredDecimalString(item, "id", playerPath);
            int seat = RequiredSeat(item, "seat", playerPath);
            int stack = RequiredChipAmount(item, "stack", playerPath);
            int streetContribution = RequiredChipAmount(item, "street_contribution", playerPath);
            int totalContribution = RequiredChipAmount(item, "total_contribution", playerPath);
            bool folded = RequiredBool(item, "folded", playerPath);
            bool allIn = RequiredBool(item, "all_in", playerPath);
            if (!ids.Add(id))
            {
                throw new FormatException($"{path}.players contains duplicate id '{id}'");
            }
            if (!seats.Add(seat))
            {
                throw new FormatException($"{path}.players contains duplicate seat {seat}");
            }
            if (id == ownPlayerId)
            {
                var holeElement = RequiredProperty(item, "hole_cards", JsonValueKind.Array, playerPath);
                if (holeElement.GetArrayLength() != 2)
                {
                    throw new FormatException($"{playerPath}.hole_cards must contain exactly two cards");
                }
                var parsed = new List<CardCode>();
                int cardIndex = 0;
                foreach (var card in holeElement.EnumerateArray())
                {
                    string cardPath = $"{playerPath}.hole_cards[{cardIndex}]";
                    RequireKind(card, JsonValueKind.String, cardPath);
                    string value = card.GetString() ?? string.Empty;
                    if (!CardCodeParser.TryParse(value, out _))
                    {
                        throw new FormatException($"{cardPath} is not a valid card code");
                    }
                    parsed.Add(new CardCode(value));
                    cardIndex++;
                }
                if (parsed[0] == parsed[1])
                {
                    throw new FormatException($"{playerPath}.hole_cards must contain two distinct cards");
                }
                ownCards = parsed.ToArray();
                foundOwnCards = true;
            }
            // Opponent hole_cards are deliberately not read, validated, or retained.
            players.Add(new PlayerObservation(id, seat, stack, streetContribution, totalContribution, folded, allIn));
            playerIndex++;
        }
        if (!foundOwnCards)
        {
            throw new FormatException($"{path}.players does not contain acting player_id '{ownPlayerId}'");
        }
        bool actorMatches = actor == ownPlayerId;
        if (!actorMatches)
        {
            throw new FormatException($"{path}.actor must match request.player_id");
        }

        var legal = ParseLegalActions(RequiredProperty(element, "legal_actions", JsonValueKind.Object, path), $"{path}.legal_actions");
        ValidateOwnCardUniqueness(ownCards, board);
        return new Observation(street, board, pot, actor, players, legal);
    }

    private static LegalActions ParseLegalActions(JsonElement element, string path)
    {
        int toCall = RequiredChipAmount(element, "to_call", path);
        bool canFold = RequiredBool(element, "can_fold", path);
        bool canCheck = RequiredBool(element, "can_check", path);
        bool canCall = RequiredBool(element, "can_call", path);
        int? minRaise = OptionalChipAmount(element, "min_raise_to", path);
        int? maxRaise = OptionalChipAmount(element, "max_raise_to", path);
        if (minRaise.HasValue != maxRaise.HasValue)
        {
            throw new FormatException($"{path}.min_raise_to and max_raise_to must both be present or both be null");
        }
        if (minRaise.HasValue && maxRaise.HasValue && minRaise.Value > maxRaise.Value)
        {
            throw new FormatException($"{path}.min_raise_to must not exceed max_raise_to");
        }
        return new LegalActions(toCall, canFold, canCheck, canCall, minRaise, maxRaise);
    }

    private static void ValidateBoardForStreet(IReadOnlyList<CardCode> board, ProtocolStreet street, string path)
    {
        int expected = street switch
        {
            ProtocolStreet.Preflop => 0,
            ProtocolStreet.Flop => 3,
            ProtocolStreet.Turn => 4,
            ProtocolStreet.River => 5,
            _ => throw new FormatException($"{path} has unsupported street"),
        };
        if (board.Count != expected)
        {
            throw new FormatException($"{path} must contain {expected} cards for {street.ToString().ToLowerInvariant()}");
        }
        var seen = new HashSet<string>(StringComparer.Ordinal);
        foreach (var card in board)
        {
            if (!seen.Add(card.Value))
            {
                throw new FormatException($"{path} contains duplicate card '{card.Value}'");
            }
        }
    }

    private static void ValidateOwnCardUniqueness(IReadOnlyList<CardCode> ownCards, IReadOnlyList<CardCode> board)
    {
        var seen = new HashSet<string>(StringComparer.Ordinal);
        foreach (var card in board)
        {
            seen.Add(card.Value);
        }
        foreach (var card in ownCards)
        {
            if (!seen.Add(card.Value))
            {
                throw new FormatException($"{pathForOwnCards()} contains a card already present on the board");
            }
        }
    }

    private static string pathForOwnCards() => "request.observation.players[own].hole_cards";

    private static ProtocolStreet ParseStreetString(string value, string path) => value switch
    {
        "preflop" => ProtocolStreet.Preflop,
        "flop" => ProtocolStreet.Flop,
        "turn" => ProtocolStreet.Turn,
        "river" => ProtocolStreet.River,
        _ => throw new FormatException($"{path} has unsupported street '{value}'"),
    };

    private static PublicActionKind ParseActionKind(string value, string path) => value switch
    {
        "post_small_blind" => PublicActionKind.PostSmallBlind,
        "post_big_blind" => PublicActionKind.PostBigBlind,
        "fold" => PublicActionKind.Fold,
        "check" => PublicActionKind.Check,
        "call" => PublicActionKind.Call,
        "bet" => PublicActionKind.Bet,
        "raise_to" => PublicActionKind.RaiseTo,
        "all_in" => PublicActionKind.AllIn,
        _ => throw new FormatException($"{path} has unsupported action kind '{value}'"),
    };

    private static JsonElement RequiredProperty(JsonElement parent, string name, JsonValueKind kind, string path)
    {
        if (!parent.TryGetProperty(name, out var value))
        {
            throw new FormatException($"{path}.{name} is required");
        }
        RequireKind(value, kind, $"{path}.{name}");
        return value;
    }

    private static void RequireKind(JsonElement value, JsonValueKind kind, string path)
    {
        if (value.ValueKind != kind)
        {
            throw new FormatException($"{path} has unexpected JSON type {value.ValueKind}; expected {kind}");
        }
    }

    private static string RequiredString(JsonElement parent, string name, string path)
    {
        var value = RequiredProperty(parent, name, JsonValueKind.String, path);
        return value.GetString() ?? throw new FormatException($"{path}.{name} must be a string");
    }

    private static bool RequiredBool(JsonElement parent, string name, string path)
    {
        if (!parent.TryGetProperty(name, out var value))
        {
            throw new FormatException($"{path}.{name} is required");
        }
        if (value.ValueKind != JsonValueKind.True && value.ValueKind != JsonValueKind.False)
        {
            throw new FormatException($"{path}.{name} must be a boolean");
        }
        return value.GetBoolean();
    }

    private static string RequiredDecimalString(JsonElement parent, string name, string path)
    {
        string value = RequiredString(parent, name, path);
        ValidateDecimalString(value, $"{path}.{name}");
        return value;
    }

    private static void ValidateDecimalString(string value, string path)
    {
        if (value.Length == 0)
        {
            throw new FormatException($"{path} must be a non-empty unsigned decimal string");
        }
        for (int i = 0; i < value.Length; i++)
        {
            char c = value[i];
            if (c < '0' || c > '9')
            {
                throw new FormatException($"{path} must be an unsigned decimal string");
            }
        }
    }

    private static int RequiredChipAmount(JsonElement parent, string name, string path)
    {
        string value = RequiredDecimalString(parent, name, path);
        if (!ulong.TryParse(value, NumberStyles.None, CultureInfo.InvariantCulture, out ulong parsed))
        {
            throw new FormatException($"{path}.{name} is not a valid unsigned decimal integer");
        }
        if (parsed > int.MaxValue)
        {
            throw new FormatException($"{path}.{name} exceeds G5's signed 32-bit chip range");
        }
        return (int)parsed;
    }

    private static int? OptionalChipAmount(JsonElement parent, string name, string path)
    {
        if (!parent.TryGetProperty(name, out var value))
        {
            throw new FormatException($"{path}.{name} is required");
        }
        if (value.ValueKind == JsonValueKind.Null)
        {
            return null;
        }
        if (value.ValueKind != JsonValueKind.String)
        {
            throw new FormatException($"{path}.{name} must be a decimal string or null");
        }
        string raw = value.GetString() ?? string.Empty;
        ValidateDecimalString(raw, $"{path}.{name}");
        if (!ulong.TryParse(raw, NumberStyles.None, CultureInfo.InvariantCulture, out ulong parsed))
        {
            throw new FormatException($"{path}.{name} is not a valid unsigned decimal integer");
        }
        if (parsed > int.MaxValue)
        {
            throw new FormatException($"{path}.{name} exceeds G5's signed 32-bit chip range");
        }
        return (int)parsed;
    }

    private static int RequiredSeat(JsonElement parent, string name, string path)
    {
        var value = RequiredProperty(parent, name, JsonValueKind.Number, path);
        if (!value.TryGetInt32(out int seat) || seat < 0 || seat > ushort.MaxValue)
        {
            throw new FormatException($"{path}.{name} must be an integer between 0 and 65535");
        }
        return seat;
    }

    private static long RequiredLongDecimal(JsonElement parent, string name, string path)
    {
        string value = RequiredDecimalString(parent, name, path);
        if (!long.TryParse(value, NumberStyles.None, CultureInfo.InvariantCulture, out long parsed) || parsed < 0)
        {
            throw new FormatException($"{path}.{name} is not a valid non-negative decimal integer");
        }
        return parsed;
    }

    private static object? ReadInteger(JsonElement parent, string name, string path)
    {
        if (!parent.TryGetProperty(name, out var value))
        {
            throw new FormatException($"{path}.{name} is required");
        }
        if (value.ValueKind != JsonValueKind.Number || !value.TryGetInt32(out int parsed))
        {
            throw new FormatException($"{path}.{name} must be an integer");
        }
        return parsed;
    }
}
