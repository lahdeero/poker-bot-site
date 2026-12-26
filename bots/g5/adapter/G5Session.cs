using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Linq;
using G5.Logic;
using G5.Logic.Estimators;

namespace G5.ProtocolAdapter;

public sealed class G5Session : IDisposable
{
    private sealed record RosterEntry(string PlayerId, int Seat);

    private readonly Func<TableType, IActionEstimator> _estimatorFactory;
    private readonly System.Action<Hand>? _onCompletedHand;
    private readonly System.Action<string>? _debugLog;
    private readonly System.Action? _disposeRuntime;

    private List<RosterEntry>? _roster;
    private Dictionary<string, int>? _indexById;
    private TableType _tableType;
    private int _heroIndex = -1;
    private string? _gameId;
    private string? _playerId;
    private IActionEstimator? _estimator;
    private BotGameState? _botGameState;

    private readonly HashSet<string> _processedPreviousHands = new(StringComparer.Ordinal);

    private string? _currentHandKey;
    private string? _currentHandId;
    private long _currentHandNumber = -1;
    private int _currentSmallBlind;
    private int _currentBigBlind;
    private int[]? _currentStartingStacks;
    private int _buttonIndex = -1;

    private readonly List<PublicAction> _appliedActions = new();
    private int[] _streetContribution = Array.Empty<int>();
    private bool _seenSmallBlind;
    private bool _seenBigBlind;
    private bool _seenNonBlindAction;
    private bool _disposed;

    public G5Session(
        Func<TableType, IActionEstimator> estimatorFactory,
        System.Action<Hand>? onCompletedHand = null,
        System.Action<string>? debugLog = null,
        System.Action? disposeRuntime = null)
    {
        _estimatorFactory = estimatorFactory ?? throw new ArgumentNullException(nameof(estimatorFactory));
        _onCompletedHand = onCompletedHand;
        _debugLog = debugLog;
        _disposeRuntime = disposeRuntime;
    }

    public TableType? ConfiguredTableType => _roster is null ? null : _tableType;

    public ProtocolDecision Process(ParsedRequest request)
    {
        ObjectDisposedException.ThrowIf(_disposed, this);

        EnsureRoster(request);
        EnsureEstimator();
        ProcessPreviousHands(request);

        bool sameHand = _currentHandKey is not null &&
            _currentHandKey == MakeHandKey(request.GameId, request.HandId);
        if (!sameHand)
        {
            if (_currentHandKey is not null)
            {
                TryFinalizeOldHand(request.PreviousHands);
            }
            StartNewHand(request);
        }
        else
        {
            ContinueHand(request);
        }

        ValidateObservationState(request);
        return Decide(request);
    }

    private void EnsureRoster(ParsedRequest request)
    {
        var startingStacks = request.Hand.StartingStacks;
        if (startingStacks.Count < 2 || startingStacks.Count > 6)
        {
            throw new InvalidOperationException(
                $"G5 supports 2 to 6 players, got {startingStacks.Count} in hand starting_stacks");
        }
        if (startingStacks.Count(entry => entry.Stack > 0) < 2)
        {
            throw new InvalidOperationException("hand starting_stacks must contain at least two positive stacks");
        }

        if (_roster is null)
        {
            string? gameId = request.GameId;
            string? playerId = request.PlayerId;
            _gameId = gameId;
            _playerId = playerId;
            _roster = startingStacks.Select(entry => new RosterEntry(entry.PlayerId, entry.Seat)).ToList();
            _indexById = new Dictionary<string, int>(StringComparer.Ordinal);
            for (int i = 0; i < _roster.Count; i++)
            {
                if (!_indexById.TryAdd(_roster[i].PlayerId, i))
                {
                    throw new InvalidOperationException($"duplicate player_id '{_roster[i].PlayerId}' in starting_stacks");
                }
            }
            if (!_indexById.TryGetValue(request.PlayerId, out int heroIndex))
            {
                throw new InvalidOperationException(
                    $"request player_id '{request.PlayerId}' is not present in hand starting_stacks");
            }
            _heroIndex = heroIndex;
            _tableType = _roster.Count == 2 ? TableType.HeadsUp : TableType.SixMax;
            return;
        }

        if (request.GameId != _gameId || request.PlayerId != _playerId)
        {
            throw new InvalidOperationException("a G5 adapter process serves one game_id and player_id");
        }
        if (startingStacks.Count != _roster.Count)
        {
            throw new InvalidOperationException("player roster changed between hands");
        }
        for (int i = 0; i < _roster.Count; i++)
        {
            if (startingStacks[i].PlayerId != _roster[i].PlayerId || startingStacks[i].Seat != _roster[i].Seat)
            {
                throw new InvalidOperationException("player roster changed between hands");
            }
        }
    }

    private void EnsureEstimator()
    {
        if (_estimator is not null)
        {
            return;
        }
        _estimator = _estimatorFactory(_tableType)
            ?? throw new InvalidOperationException("G5 estimator factory returned null");
    }

    private void ProcessPreviousHands(ParsedRequest request)
    {
        foreach (var summary in request.PreviousHands)
        {
            if (summary.HandNumber >= request.Hand.HandNumber)
            {
                throw new InvalidOperationException(
                    $"previous hand {summary.HandNumber} is not older than current hand {request.Hand.HandNumber}");
            }
            string key = MakeHandKey(request.GameId, summary.HandId);
            if (_processedPreviousHands.Contains(key))
            {
                continue;
            }
            var hand = BuildHandFromSummary(summary);
            _onCompletedHand?.Invoke(hand);
            _processedPreviousHands.Add(key);
        }
    }

    private Hand BuildHandFromSummary(PreviousHand summary)
    {
        if (summary.SmallBlind <= 0 || summary.BigBlind <= 0 || summary.BigBlind < summary.SmallBlind)
        {
            throw new InvalidOperationException(
                $"previous hand {summary.HandNumber} has invalid blinds {summary.SmallBlind}/{summary.BigBlind}");
        }
        if (summary.StartingStacks.Count < 2 || summary.StartingStacks.Count > 6)
        {
            throw new InvalidOperationException(
                $"previous hand {summary.HandNumber} has unsupported player count {summary.StartingStacks.Count}");
        }
        var active = summary.StartingStacks.Where(entry => entry.Stack > 0).ToList();
        if (active.Count < 2)
        {
            throw new InvalidOperationException(
                $"previous hand {summary.HandNumber} has fewer than two positive starting stacks");
        }
        if (active.Count > (int)_tableType)
        {
            throw new InvalidOperationException(
                $"previous hand {summary.HandNumber} has {active.Count} active players, exceeding table type {_tableType}");
        }
        var startingById = summary.StartingStacks.ToDictionary(entry => entry.PlayerId, entry => entry.Stack, StringComparer.Ordinal);
        var finalById = new Dictionary<string, int>(StringComparer.Ordinal);
        foreach (var entry in summary.FinalStacks)
        {
            if (!finalById.TryAdd(entry.PlayerId, entry.Stack))
            {
                throw new InvalidOperationException(
                    $"previous hand {summary.HandNumber} has duplicate final_stacks player_id '{entry.PlayerId}'");
            }
        }
        foreach (var entry in active)
        {
            if (!finalById.ContainsKey(entry.PlayerId))
            {
                throw new InvalidOperationException(
                    $"previous hand {summary.HandNumber} final_stacks is missing player '{entry.PlayerId}'");
            }
        }

        int buttonPos = active.FindIndex(entry => entry.PlayerId == summary.ButtonPlayerId);
        if (buttonPos < 0)
        {
            throw new InvalidOperationException(
                $"previous hand {summary.HandNumber} button player '{summary.ButtonPlayerId}' is not active");
        }

        // G5's PlayerStats assumes PlayersNames starts with the small blind and ends with the
        // button for 3+ handed tables; heads-up lists the button/small blind first.
        var ordered = new List<StackEntry>();
        if (active.Count == 2)
        {
            ordered.Add(active[buttonPos]);
            ordered.Add(active[(buttonPos + 1) % active.Count]);
        }
        else
        {
            for (int step = 1; step <= active.Count; step++)
            {
                ordered.Add(active[(buttonPos + step) % active.Count]);
            }
        }

        var indexById = new Dictionary<string, int>(StringComparer.Ordinal);
        var hand = new Hand
        {
            HandNumber = summary.HandNumber,
            Client = PokerClient.G5,
            GameType = GameType.HoldEm,
            BigBlindSize = summary.BigBlind,
            HeroName = _playerId ?? string.Empty,
        };
        for (int i = 0; i < ordered.Count; i++)
        {
            indexById[ordered[i].PlayerId] = i;
            hand.addPlayer(ordered[i].PlayerId, ordered[i].Stack);
        }
        hand.Board = new Board();
        foreach (var card in summary.Board)
        {
            hand.Board.AddCard(card.ToG5Card());
        }

        int count = ordered.Count;
        var streetTotals = new int[count];
        var cumulative = new int[count];
        ProtocolStreet? currentStreet = null;
        bool sawSmallBlind = false;
        bool sawBigBlind = false;
        bool sawNonBlind = false;

        foreach (var action in summary.Actions)
        {
            if (!indexById.TryGetValue(action.PlayerId, out int idx))
            {
                throw new InvalidOperationException(
                    $"previous hand {summary.HandNumber} action references unknown player '{action.PlayerId}'");
            }
            if (currentStreet is null)
            {
                currentStreet = action.Street;
            }
            else if (action.Street != currentStreet)
            {
                if (action.Street < currentStreet.Value)
                {
                    throw new InvalidOperationException(
                        $"previous hand {summary.HandNumber} actions are out of street order");
                }
                for (int i = 0; i < count; i++)
                {
                    cumulative[i] = checked(cumulative[i] + streetTotals[i]);
                    streetTotals[i] = 0;
                }
                currentStreet = action.Street;
            }

            int prior = streetTotals[idx];
            int after = action.Total;
            if (after < prior)
            {
                throw new InvalidOperationException(
                    $"previous hand {summary.HandNumber} action total regressed for player '{action.PlayerId}'");
            }
            int startingStack = startingById[ordered[idx].PlayerId];
            int cumulativeAfter = checked(cumulative[idx] + after);
            if (cumulativeAfter > startingStack)
            {
                throw new InvalidOperationException(
                    $"previous hand {summary.HandNumber} contribution exceeds starting stack for '{action.PlayerId}'");
            }
            int increment = after - prior;
            var street = ToG5Street(action.Street);
            string name = ordered[idx].PlayerId;

            switch (action.Kind)
            {
                case PublicActionKind.PostSmallBlind:
                case PublicActionKind.PostBigBlind:
                    if (sawNonBlind)
                    {
                        throw new InvalidOperationException(
                            $"previous hand {summary.HandNumber} has a blind post after a non-blind action");
                    }
                    if (action.Street != ProtocolStreet.Preflop)
                    {
                        throw new InvalidOperationException(
                            $"previous hand {summary.HandNumber} has a blind post after preflop");
                    }
                    bool small = action.Kind == PublicActionKind.PostSmallBlind;
                    if ((small && sawSmallBlind) || (!small && sawBigBlind))
                    {
                        throw new InvalidOperationException(
                            $"previous hand {summary.HandNumber} has duplicate blind post");
                    }
                    if (small) sawSmallBlind = true; else sawBigBlind = true;
                    int expectedBlind = Math.Min(small ? summary.SmallBlind : summary.BigBlind, startingStack);
                    if (after != expectedBlind || prior != 0)
                    {
                        throw new InvalidOperationException(
                            $"previous hand {summary.HandNumber} blind post total does not match blinds/short stack");
                    }
                    streetTotals[idx] = after;
                    break;
                case PublicActionKind.Fold:
                    if (after != prior)
                    {
                        throw new InvalidOperationException(
                            $"previous hand {summary.HandNumber} fold action changed contribution");
                    }
                    hand.addAction(street, name, ActionType.Fold, 0);
                    break;
                case PublicActionKind.Check:
                    if (after != prior)
                    {
                        throw new InvalidOperationException(
                            $"previous hand {summary.HandNumber} check action changed contribution");
                    }
                    hand.addAction(street, name, ActionType.Check, 0);
                    break;
                case PublicActionKind.Call:
                    if (increment <= 0)
                    {
                        throw new InvalidOperationException(
                            $"previous hand {summary.HandNumber} call action has zero increment");
                    }
                    streetTotals[idx] = after;
                    hand.addAction(street, name, cumulativeAfter == startingStack ? ActionType.AllIn : ActionType.Call, increment);
                    break;
                case PublicActionKind.Bet:
                    if (increment <= 0)
                    {
                        throw new InvalidOperationException(
                            $"previous hand {summary.HandNumber} bet action has zero increment");
                    }
                    streetTotals[idx] = after;
                    hand.addAction(street, name, cumulativeAfter == startingStack ? ActionType.AllIn : ActionType.Bet, increment);
                    break;
                case PublicActionKind.RaiseTo:
                    if (increment <= 0)
                    {
                        throw new InvalidOperationException(
                            $"previous hand {summary.HandNumber} raise action has zero increment");
                    }
                    streetTotals[idx] = after;
                    hand.addAction(street, name, cumulativeAfter == startingStack ? ActionType.AllIn : ActionType.Raise, increment);
                    break;
                case PublicActionKind.AllIn:
                    if (increment <= 0 || cumulativeAfter != startingStack)
                    {
                        throw new InvalidOperationException(
                            $"previous hand {summary.HandNumber} all_in action does not commit the full stack");
                    }
                    streetTotals[idx] = after;
                    hand.addAction(street, name, ActionType.AllIn, increment);
                    break;
                default:
                    throw new InvalidOperationException(
                        $"previous hand {summary.HandNumber} has unsupported action kind {action.Kind}");
            }
            if (action.Kind != PublicActionKind.PostSmallBlind && action.Kind != PublicActionKind.PostBigBlind)
            {
                sawNonBlind = true;
            }
        }

        var balances = new Dictionary<string, int>(StringComparer.Ordinal);
        foreach (var entry in ordered)
        {
            int final = finalById[entry.PlayerId];
            balances[entry.PlayerId] = checked(final - entry.Stack);
        }
        hand.addPlayerWinnings(balances);
        return hand;
    }

    private void StartNewHand(ParsedRequest request)
    {
        var hand = request.Hand;
        if (hand.HandNumber <= 0)
        {
            throw new InvalidOperationException("hand_number must be positive");
        }
        if (hand.SmallBlind <= 0 || hand.BigBlind <= 0 || (long)hand.SmallBlind * 2 != hand.BigBlind)
        {
            throw new InvalidOperationException(
                $"G5 adapter requires big_blind == 2 * small_blind; got {hand.SmallBlind}/{hand.BigBlind}");
        }
        var roster = _roster!;
        var indexById = _indexById!;
        if (hand.StartingStacks.Count != roster.Count)
        {
            throw new InvalidOperationException("hand starting_stacks does not match player roster");
        }
        var stacks = new int[roster.Count];
        for (int i = 0; i < roster.Count; i++)
        {
            var entry = hand.StartingStacks[i];
            if (entry.PlayerId != roster[i].PlayerId || entry.Seat != roster[i].Seat)
            {
                throw new InvalidOperationException("hand starting_stacks does not match player roster");
            }
            stacks[i] = entry.Stack;
        }
        if (stacks.Count(stack => stack > 0) < 2)
        {
            throw new InvalidOperationException("hand starting_stacks must contain at least two positive stacks");
        }
        if (!indexById.TryGetValue(hand.ButtonPlayerId, out int buttonIndex))
        {
            throw new InvalidOperationException($"button player '{hand.ButtonPlayerId}' is not at the table");
        }
        if (stacks[buttonIndex] <= 0)
        {
            throw new InvalidOperationException("button player must have a positive stack");
        }

        string[] names = roster.Select(entry => entry.PlayerId).ToArray();
        if (_botGameState is null)
        {
            _botGameState = new BotGameState(
                names,
                stacks,
                _heroIndex,
                buttonIndex,
                hand.BigBlind,
                PokerClient.G5,
                _tableType,
                _estimator!,
                randomlySampleActions: false,
                preFlopChartsLevel: 4,
                preFlopCharts: null,
                loadPreFlopCharts: false,
                rakeEnabled: false);
        }
        else
        {
            var players = _botGameState.getPlayers();
            for (int i = 0; i < players.Count; i++)
            {
                players[i].SetStackSize(stacks[i]);
            }
            _botGameState.setButtonInd(buttonIndex);
        }

        _currentHandKey = MakeHandKey(request.GameId, hand.HandId);
        _currentHandId = hand.HandId;
        _currentHandNumber = hand.HandNumber;
        _currentSmallBlind = hand.SmallBlind;
        _currentBigBlind = hand.BigBlind;
        _currentStartingStacks = stacks;
        _buttonIndex = buttonIndex;
        _appliedActions.Clear();
        _streetContribution = new int[roster.Count];
        _seenSmallBlind = false;
        _seenBigBlind = false;
        _seenNonBlindAction = false;

        var sittingOut = new List<int>();
        for (int i = 0; i < stacks.Length; i++)
        {
            if (stacks[i] == 0)
            {
                sittingOut.Add(i);
            }
        }
        _botGameState.startNewHand(sittingOut);
        _botGameState.dealHoleCards(
            request.HoleCard0.ToG5Card(),
            request.HoleCard1.ToG5Card());

        ApplyActions(hand.Actions, 0, request.Observation.Board);
        AdvanceToStreet(request.Observation.Street, request.Observation.Board);
    }

    private void ContinueHand(ParsedRequest request)
    {
        var hand = request.Hand;
        if (hand.HandNumber != _currentHandNumber ||
            hand.HandId != _currentHandId ||
            hand.ButtonPlayerId != _roster![_buttonIndex].PlayerId ||
            hand.SmallBlind != _currentSmallBlind ||
            hand.BigBlind != _currentBigBlind)
        {
            throw new InvalidOperationException("current-hand metadata changed between decision requests");
        }
        if (_currentStartingStacks is null || hand.StartingStacks.Count != _currentStartingStacks.Length)
        {
            throw new InvalidOperationException("current-hand starting_stacks changed between decision requests");
        }
        for (int i = 0; i < _currentStartingStacks.Length; i++)
        {
            var entry = hand.StartingStacks[i];
            if (entry.PlayerId != _roster[i].PlayerId ||
                entry.Seat != _roster[i].Seat ||
                entry.Stack != _currentStartingStacks[i])
            {
                throw new InvalidOperationException("current-hand starting_stacks changed between decision requests");
            }
        }
        if (hand.Actions.Count < _appliedActions.Count)
        {
            throw new InvalidOperationException("current-hand action history regressed");
        }
        for (int i = 0; i < _appliedActions.Count; i++)
        {
            if (!ActionsEquivalent(_appliedActions[i], hand.Actions[i]))
            {
                throw new InvalidOperationException("current-hand action history changed between decision requests");
            }
        }

        ApplyActions(hand.Actions, _appliedActions.Count, request.Observation.Board);
        AdvanceToStreet(request.Observation.Street, request.Observation.Board);
    }

    private void ApplyActions(IReadOnlyList<PublicAction> actions, int startIndex, IReadOnlyList<CardCode> board)
    {
        var roster = _roster!;
        var indexById = _indexById!;
        for (int actionIndex = startIndex; actionIndex < actions.Count; actionIndex++)
        {
            var action = actions[actionIndex];
            if (!indexById.TryGetValue(action.PlayerId, out int actor))
            {
                throw new InvalidOperationException(
                    $"action {actionIndex} references unknown player '{action.PlayerId}'");
            }
            AdvanceToStreet(action.Street, board);
            if (ToProtocolStreet(_botGameState!.getStreet()) != action.Street)
            {
                throw new InvalidOperationException(
                    $"action {actionIndex} street does not match G5 internal street");
            }

            if (action.Kind == PublicActionKind.PostSmallBlind || action.Kind == PublicActionKind.PostBigBlind)
            {
                ApplyBlindPost(action, actionIndex, actor);
                _appliedActions.Add(action);
                continue;
            }

            if (!_seenSmallBlind || !_seenBigBlind)
            {
                throw new InvalidOperationException(
                    $"action {actionIndex} appears before both blind posts were replayed");
            }
            if (_botGameState.getPlayerToActInd() != actor)
            {
                throw new InvalidOperationException(
                    $"action {actionIndex} is for player '{action.PlayerId}' but G5 expects '{roster[_botGameState.getPlayerToActInd()].PlayerId}'");
            }

            _seenNonBlindAction = true;
            ApplyNonBlindAction(action, actionIndex, actor);
            _appliedActions.Add(action);
        }
    }

    private void ApplyBlindPost(PublicAction action, int actionIndex, int actor)
    {
        if (action.Street != ProtocolStreet.Preflop)
        {
            throw new InvalidOperationException($"blind post action {actionIndex} is not on preflop");
        }
        if (_seenNonBlindAction)
        {
            throw new InvalidOperationException($"blind post action {actionIndex} appears after non-blind action");
        }
        bool small = action.Kind == PublicActionKind.PostSmallBlind;
        if ((small && _seenSmallBlind) || (!small && _seenBigBlind))
        {
            throw new InvalidOperationException($"duplicate blind post at action {actionIndex}");
        }
        int expectedActor = small ? _botGameState!.smallBlindInd() : _botGameState!.bigBlindInd();
        if (expectedActor < 0 || expectedActor != actor)
        {
            throw new InvalidOperationException(
                $"blind post action {actionIndex} does not match G5 {action.Kind.ToString().ToLowerInvariant()} seat");
        }
        int starting = _currentStartingStacks![actor];
        int expected = Math.Min(small ? _currentSmallBlind : _currentBigBlind, starting);
        if (action.Total != expected)
        {
            throw new InvalidOperationException(
                $"blind post action {actionIndex} total {action.Total} does not match expected {expected}");
        }
        int g5Posted = _botGameState.getPlayers()[actor].MoneyInPot;
        if (g5Posted != action.Total)
        {
            throw new InvalidOperationException(
                $"blind post action {actionIndex} total {action.Total} disagrees with G5 posted amount {g5Posted}");
        }
        if (_streetContribution[actor] != 0)
        {
            throw new InvalidOperationException($"blind post action {actionIndex} duplicate street contribution");
        }
        _streetContribution[actor] = action.Total;
        if (small)
        {
            _seenSmallBlind = true;
        }
        else
        {
            _seenBigBlind = true;
        }
    }

    private void ApplyNonBlindAction(PublicAction action, int actionIndex, int actor)
    {
        int priorStreet = _streetContribution[actor];
        var g5Player = _botGameState!.getPlayers()[actor];
        int priorTotal = g5Player.MoneyInPot;
        int priorStack = g5Player.Stack;
        ActionType result;

        switch (action.Kind)
        {
            case PublicActionKind.Fold:
                if (action.Total != priorStreet)
                {
                    throw new InvalidOperationException(
                        $"fold action {actionIndex} total {action.Total} does not preserve street contribution {priorStreet}");
                }
                result = _botGameState.playerActs(ActionType.Fold, 0);
                if (result != ActionType.Fold)
                {
                    throw new InvalidOperationException($"fold action {actionIndex} was not recorded as fold");
                }
                ExpectPlayerMoney(actor, priorTotal, priorStack, "fold");
                break;
            case PublicActionKind.Check:
                if (action.Total != priorStreet)
                {
                    throw new InvalidOperationException(
                        $"check action {actionIndex} total {action.Total} does not preserve street contribution {priorStreet}");
                }
                if (_botGameState.getAmountToCall() != 0)
                {
                    throw new InvalidOperationException(
                        $"check action {actionIndex} is illegal with {_botGameState.getAmountToCall()} to call");
                }
                result = _botGameState.playerActs(ActionType.Check, 0);
                if (result != ActionType.Check)
                {
                    throw new InvalidOperationException($"check action {actionIndex} was not recorded as check");
                }
                ExpectPlayerMoney(actor, priorTotal, priorStack, "check");
                break;
            case PublicActionKind.Call:
                int callIncrement = action.Total - priorStreet;
                if (callIncrement <= 0)
                {
                    throw new InvalidOperationException($"call action {actionIndex} has zero increment");
                }
                int amountToCall = _botGameState.getAmountToCall();
                if (amountToCall != callIncrement)
                {
                    throw new InvalidOperationException(
                        $"call action {actionIndex} increment {callIncrement} disagrees with G5 amount to call {amountToCall}");
                }
                result = _botGameState.playerActs(ActionType.Call, 0);
                if (result != ActionType.Call && result != ActionType.AllIn)
                {
                    throw new InvalidOperationException(
                        $"call action {actionIndex} was recorded as unexpected {result}");
                }
                ExpectPlayerMoney(actor, priorTotal + callIncrement, priorStack - callIncrement, "call");
                _streetContribution[actor] = action.Total;
                break;
            case PublicActionKind.Bet:
                ApplyAggressiveAction(action, actionIndex, actor, priorStreet, priorTotal, priorStack, isRaise: false);
                break;
            case PublicActionKind.RaiseTo:
                ApplyAggressiveAction(action, actionIndex, actor, priorStreet, priorTotal, priorStack, isRaise: true);
                break;
            case PublicActionKind.AllIn:
                int allInIncrement = action.Total - priorStreet;
                if (allInIncrement <= 0)
                {
                    throw new InvalidOperationException($"all_in action {actionIndex} has zero increment");
                }
                if (allInIncrement != priorStack)
                {
                    throw new InvalidOperationException(
                        $"all_in action {actionIndex} increment {allInIncrement} does not match remaining stack {priorStack}");
                }
                result = _botGameState.playerActs(ActionType.AllIn, allInIncrement);
                if (result != ActionType.AllIn)
                {
                    throw new InvalidOperationException(
                        $"all_in action {actionIndex} was recorded as unexpected {result}");
                }
                ExpectPlayerMoney(actor, priorTotal + allInIncrement, 0, "all_in");
                _streetContribution[actor] = action.Total;
                break;
            default:
                throw new InvalidOperationException($"unsupported action kind {action.Kind}");
        }
    }

    private void ApplyAggressiveAction(
        PublicAction action,
        int actionIndex,
        int actor,
        int priorStreet,
        int priorTotal,
        int priorStack,
        bool isRaise)
    {
        int increment = action.Total - priorStreet;
        if (increment <= 0)
        {
            throw new InvalidOperationException(
                $"{(isRaise ? "raise_to" : "bet")} action {actionIndex} has zero increment");
        }
        int currentBet = CurrentStreetBet();
        if (isRaise)
        {
            if (currentBet <= 0)
            {
                throw new InvalidOperationException($"raise_to action {actionIndex} has no outstanding bet");
            }
            if (action.Total <= currentBet)
            {
                throw new InvalidOperationException(
                    $"raise_to action {actionIndex} total {action.Total} does not exceed current bet {currentBet}");
            }
        }
        else
        {
            if (currentBet != 0)
            {
                throw new InvalidOperationException(
                    $"bet action {actionIndex} cannot face an existing street bet {currentBet}");
            }
        }
        if (increment > priorStack)
        {
            throw new InvalidOperationException(
                $"{(isRaise ? "raise_to" : "bet")} action {actionIndex} increment {increment} exceeds remaining stack {priorStack}");
        }
        int g5AmountToCall = _botGameState!.getAmountToCall();
        ActionType requested = isRaise ? ActionType.Raise : ActionType.Bet;
        ActionType result = _botGameState.playerActs(requested, increment);
        bool accepted = result == requested || result == ActionType.AllIn ||
            (isRaise && result == ActionType.Bet && g5AmountToCall == 0);
        if (!accepted)
        {
            throw new InvalidOperationException(
                $"{(isRaise ? "raise_to" : "bet")} action {actionIndex} was recorded as unexpected {result}");
        }
        ExpectPlayerMoney(actor, priorTotal + increment, priorStack - increment, action.Kind.ToString());
        _streetContribution[actor] = action.Total;
    }

    private void ExpectPlayerMoney(int actor, int expectedTotal, int expectedStack, string context)
    {
        var player = _botGameState!.getPlayers()[actor];
        if (player.MoneyInPot != expectedTotal || player.Stack != expectedStack)
        {
            throw new InvalidOperationException(
                $"{context} left G5 player '{player.Name}' inconsistent: moneyInPot={player.MoneyInPot} expected={expectedTotal}, stack={player.Stack} expected={expectedStack}");
        }
    }

    private int CurrentStreetBet()
    {
        int max = 0;
        foreach (int amount in _streetContribution)
        {
            if (amount > max)
            {
                max = amount;
            }
        }
        return max;
    }

    private void AdvanceToStreet(ProtocolStreet target, IReadOnlyList<CardCode> board)
    {
        int currentIndex = StreetIndex(_botGameState!.getStreet());
        int targetIndex = StreetIndex(target);
        if (targetIndex < currentIndex)
        {
            throw new InvalidOperationException(
                $"G5 internal street {_botGameState.getStreet()} is ahead of request street {target}");
        }
        while (currentIndex < targetIndex)
        {
            if (_botGameState.getPlayerToActInd() != -1)
            {
                throw new InvalidOperationException(
                    $"cannot advance from {_botGameState.getStreet()} to {target}: action is still pending");
            }
            int nextIndex = currentIndex + 1;
            int needed = nextIndex == StreetIndex(ProtocolStreet.Flop) ? 3 : 1;
            int alreadyDealt = _botGameState.getBoard().Count;
            if (board.Count < alreadyDealt + needed)
            {
                throw new InvalidOperationException(
                    $"board has {board.Count} cards but {alreadyDealt + needed} are needed to advance to {target}");
            }
            var cards = new List<Card>(needed);
            for (int i = 0; i < needed; i++)
            {
                cards.Add(board[alreadyDealt + i].ToG5Card());
            }
            _botGameState.goToNextStreet(cards);
            Array.Clear(_streetContribution);
            currentIndex = nextIndex;
        }
    }

    private void TryFinalizeOldHand(IReadOnlyList<PreviousHand> previousHands)
    {
        var summary = previousHands.FirstOrDefault(candidate =>
            candidate.HandId == _currentHandId && candidate.HandNumber == _currentHandNumber);
        if (summary is null)
        {
            return;
        }
        if (summary.Actions.Count < _appliedActions.Count)
        {
            throw new InvalidOperationException("completed-hand summary is shorter than applied history");
        }
        for (int i = 0; i < _appliedActions.Count; i++)
        {
            if (!ActionsEquivalent(_appliedActions[i], summary.Actions[i]))
            {
                throw new InvalidOperationException("completed-hand summary differs from applied history");
            }
        }
        ApplyActions(summary.Actions, _appliedActions.Count, summary.Board);

        var roster = _roster!;
        var startingById = new Dictionary<string, int>(StringComparer.Ordinal);
        for (int i = 0; i < roster.Count; i++)
        {
            startingById[roster[i].PlayerId] = _currentStartingStacks![i];
        }
        var contributions = ComputeFinalContributions(summary.Actions, roster, _indexById!);
        var finalById = new Dictionary<string, int>(StringComparer.Ordinal);
        foreach (var entry in summary.FinalStacks)
        {
            if (!finalById.TryAdd(entry.PlayerId, entry.Stack))
            {
                throw new InvalidOperationException("completed-hand final_stacks has duplicate player_id");
            }
        }
        var winnings = new List<int>(roster.Count);
        for (int i = 0; i < roster.Count; i++)
        {
            string id = roster[i].PlayerId;
            int starting = startingById[id];
            if (!finalById.TryGetValue(id, out int finalStack))
            {
                throw new InvalidOperationException($"completed-hand final_stacks is missing player '{id}'");
            }
            long payout = (long)finalStack - starting + contributions[i];
            if (payout < 0 || payout > int.MaxValue)
            {
                throw new InvalidOperationException($"completed-hand payout for player '{id}' is out of range");
            }
            winnings.Add((int)payout);
        }

        _botGameState!.finishHand(winnings);
        var players = _botGameState.getPlayers();
        for (int i = 0; i < roster.Count; i++)
        {
            if (players[i].Stack != finalById[roster[i].PlayerId])
            {
                throw new InvalidOperationException(
                    $"completed-hand finishHand left player '{roster[i].PlayerId}' with stack {players[i].Stack}, expected {finalById[roster[i].PlayerId]}");
            }
        }
    }

    private static int[] ComputeFinalContributions(
        IReadOnlyList<PublicAction> actions,
        IReadOnlyList<RosterEntry> roster,
        IReadOnlyDictionary<string, int> indexById)
    {
        var streetTotals = new int[roster.Count];
        var cumulative = new int[roster.Count];
        ProtocolStreet? currentStreet = null;
        foreach (var action in actions)
        {
            if (currentStreet is not null && action.Street != currentStreet)
            {
                for (int i = 0; i < roster.Count; i++)
                {
                    cumulative[i] = checked(cumulative[i] + streetTotals[i]);
                    streetTotals[i] = 0;
                }
                currentStreet = action.Street;
            }
            else if (currentStreet is null)
            {
                currentStreet = action.Street;
            }
            if (!indexById.TryGetValue(action.PlayerId, out int idx))
            {
                throw new InvalidOperationException($"completed-hand action references unknown player '{action.PlayerId}'");
            }
            streetTotals[idx] = action.Total;
        }
        for (int i = 0; i < roster.Count; i++)
        {
            cumulative[i] = checked(cumulative[i] + streetTotals[i]);
        }
        return cumulative;
    }

    private void ValidateObservationState(ParsedRequest request)
    {
        var observation = request.Observation;
        var roster = _roster!;
        var g5 = _botGameState!;

        if (ToProtocolStreet(g5.getStreet()) != observation.Street)
        {
            throw new InvalidOperationException(
                $"replayed G5 street {g5.getStreet()} does not match observation street {observation.Street}");
        }
        var g5Board = g5.getBoard().Cards;
        if (g5Board.Count != observation.Board.Count)
        {
            throw new InvalidOperationException(
                $"replayed board has {g5Board.Count} cards but observation has {observation.Board.Count}");
        }
        for (int i = 0; i < g5Board.Count; i++)
        {
            if (g5Board[i].ToString() != observation.Board[i].Value)
            {
                throw new InvalidOperationException(
                    $"replayed board card {i} '{g5Board[i]}' does not match observation '{observation.Board[i]}'");
            }
        }
        if (g5.potSize() != observation.Pot)
        {
            throw new InvalidOperationException(
                $"replayed pot {g5.potSize()} does not match observation pot {observation.Pot}");
        }
        if (observation.Actor != request.PlayerId)
        {
            throw new InvalidOperationException("observation.actor does not match request player_id");
        }
        if (g5.getPlayerToActInd() != _heroIndex)
        {
            throw new InvalidOperationException(
                $"G5 expects player '{roster[Math.Max(0, g5.getPlayerToActInd())].PlayerId}' to act, not hero '{request.PlayerId}'");
        }
        if (g5.getHero().Name != request.PlayerId)
        {
            throw new InvalidOperationException("G5 hero index does not match request player_id");
        }
        if (observation.Players.Count != roster.Count)
        {
            throw new InvalidOperationException(
                $"observation has {observation.Players.Count} players but roster has {roster.Count}");
        }
        var observedById = new Dictionary<string, PlayerObservation>(StringComparer.Ordinal);
        foreach (var player in observation.Players)
        {
            if (!observedById.TryAdd(player.Id, player))
            {
                throw new InvalidOperationException($"observation contains duplicate player '{player.Id}'");
            }
        }
        var players = g5.getPlayers();
        for (int i = 0; i < roster.Count; i++)
        {
            if (!observedById.TryGetValue(roster[i].PlayerId, out var observed))
            {
                throw new InvalidOperationException(
                    $"observation is missing roster player '{roster[i].PlayerId}'");
            }
            if (observed.Seat != roster[i].Seat)
            {
                throw new InvalidOperationException(
                    $"observation seat for player '{roster[i].PlayerId}' does not match hand context");
            }
            var player = players[i];
            if (observed.Stack != player.Stack ||
                observed.TotalContribution != player.MoneyInPot ||
                observed.StreetContribution != _streetContribution[i])
            {
                throw new InvalidOperationException(
                    $"replayed state for player '{roster[i].PlayerId}' does not match observation: " +
                    $"stack {player.Stack}/{observed.Stack}, total {player.MoneyInPot}/{observed.TotalContribution}, " +
                    $"street {_streetContribution[i]}/{observed.StreetContribution}");
            }
            bool folded = player.StatusInHand == Status.Folded;
            if (observed.Folded != folded)
            {
                throw new InvalidOperationException(
                    $"replayed folded flag for player '{roster[i].PlayerId}' does not match observation");
            }
            if (!observed.Folded)
            {
                bool allIn = player.StatusInHand == Status.AllIn;
                if (observed.AllIn != allIn)
                {
                    throw new InvalidOperationException(
                        $"replayed all_in flag for player '{roster[i].PlayerId}' does not match observation");
                }
            }
        }
    }

    private ProtocolDecision Decide(ParsedRequest request)
    {
        var stopwatch = Stopwatch.StartNew();
        var decision = _botGameState!.calculateHeroAction();
        stopwatch.Stop();
        if (decision.actionType == ActionType.NoAction)
        {
            throw new InvalidOperationException($"G5 did not produce an action: {decision.message}");
        }
        int heroStreetContribution = _streetContribution[_heroIndex];
        int currentBet = CurrentStreetBet();
        var ownView = request.Observation.Players.First(player => player.Id == request.PlayerId);
        int heroStack = ownView.Stack;
        var mapped = ActionMapper.Map(
            decision.actionType,
            decision.byAmount,
            request.Observation.LegalActions,
            heroStreetContribution,
            currentBet,
            heroStack,
            message => _debugLog?.Invoke(message));
        _debugLog?.Invoke(
            $"hand={_currentHandNumber} street={request.Observation.Street.ToString().ToLowerInvariant()} " +
            $"g5={decision.actionType} by={decision.byAmount} g5_seconds={decision.timeSpentSeconds:F3} " +
            $"wall_ms={stopwatch.ElapsedMilliseconds} action={mapped.Kind}" +
            (mapped.Total.HasValue ? $":{mapped.Total.Value}" : string.Empty));
        return mapped;
    }

    private static bool ActionsEquivalent(PublicAction left, PublicAction right) =>
        left.Street == right.Street &&
        left.PlayerId == right.PlayerId &&
        left.Kind == right.Kind &&
        left.Total == right.Total;

    private static string MakeHandKey(string gameId, string handId) => gameId + "\u001f" + handId;

    private static Street ToG5Street(ProtocolStreet street) => street switch
    {
        ProtocolStreet.Preflop => Street.PreFlop,
        ProtocolStreet.Flop => Street.Flop,
        ProtocolStreet.Turn => Street.Turn,
        ProtocolStreet.River => Street.River,
        _ => throw new InvalidOperationException($"unsupported protocol street {street}"),
    };

    private static ProtocolStreet ToProtocolStreet(Street street) => street switch
    {
        Street.PreFlop => ProtocolStreet.Preflop,
        Street.Flop => ProtocolStreet.Flop,
        Street.Turn => ProtocolStreet.Turn,
        Street.River => ProtocolStreet.River,
        _ => throw new InvalidOperationException($"G5 is on unsupported street {street}"),
    };

    private static int StreetIndex(Street street) => street switch
    {
        Street.PreFlop => 0,
        Street.Flop => 1,
        Street.Turn => 2,
        Street.River => 3,
        _ => throw new InvalidOperationException($"G5 is on unsupported street {street}"),
    };

    private static int StreetIndex(ProtocolStreet street) => street switch
    {
        ProtocolStreet.Preflop => 0,
        ProtocolStreet.Flop => 1,
        ProtocolStreet.Turn => 2,
        ProtocolStreet.River => 3,
        _ => throw new InvalidOperationException($"unsupported protocol street {street}"),
    };

    public void Dispose()
    {
        if (_disposed)
        {
            return;
        }
        _disposed = true;
        try
        {
            if (_botGameState is not null)
            {
                _botGameState.Dispose();
            }
            else
            {
                _estimator?.Dispose();
            }
        }
        finally
        {
            _botGameState = null;
            _estimator = null;
            _disposeRuntime?.Invoke();
        }
    }
}
