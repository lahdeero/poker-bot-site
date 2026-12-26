using System;
using G5.Logic;

namespace G5.ProtocolAdapter;

public sealed record ProtocolDecision(string Kind, int? Total);

public static class ActionMapper
{
    public static ProtocolDecision Map(
        ActionType g5Action,
        int byAmount,
        LegalActions legal,
        int heroStreetContribution,
        int currentBet,
        int heroStack,
        Action<string>? warn = null)
    {
        if (heroStack < 0)
        {
            throw new InvalidOperationException("hero stack cannot be negative");
        }
        if (byAmount < 0)
        {
            throw new InvalidOperationException($"G5 returned a negative action amount {byAmount}");
        }

        switch (g5Action)
        {
            case ActionType.Fold:
                if (legal.CanFold)
                {
                    return new ProtocolDecision("fold", null);
                }
                return Fallback(legal, warn, "G5 selected fold but legal_actions.can_fold is false");
            case ActionType.Check:
                if (legal.CanCheck)
                {
                    return new ProtocolDecision("check", null);
                }
                if (legal.CanCall)
                {
                    return new ProtocolDecision("call", null);
                }
                return Fallback(legal, warn, "G5 selected check but neither check nor call is legal");
            case ActionType.Call:
                if (legal.CanCall)
                {
                    return new ProtocolDecision("call", null);
                }
                if (legal.CanCheck)
                {
                    return new ProtocolDecision("check", null);
                }
                return Fallback(legal, warn, "G5 selected call but neither call nor check is legal");
            case ActionType.Raise:
                return MapRaise(byAmount, legal, heroStreetContribution, currentBet, warn);
            case ActionType.AllIn:
                if (heroStack <= 0)
                {
                    return Fallback(legal, warn, "G5 selected all_in but the hero has no chips behind");
                }
                if (!legal.CanRaise && (long)heroStreetContribution + heroStack > currentBet)
                {
                    return Fallback(legal, warn, "G5 selected all_in as a raise but raise bounds are unavailable");
                }
                return new ProtocolDecision("all_in", null);
            default:
                throw new InvalidOperationException($"G5 returned unsupported action type {g5Action}");
        }
    }

    private static ProtocolDecision MapRaise(
        int byAmount,
        LegalActions legal,
        int heroStreetContribution,
        int currentBet,
        Action<string>? warn)
    {
        if (!legal.CanRaise)
        {
            return Fallback(legal, warn, "G5 selected raise but legal_actions has no raise-to bounds");
        }
        int min = legal.MinRaiseTo!.Value;
        int max = legal.MaxRaiseTo!.Value;
        if (min > max)
        {
            throw new InvalidOperationException($"legal_actions min_raise_to {min} exceeds max_raise_to {max}");
        }

        long requested = (long)heroStreetContribution + byAmount;
        int total;
        if (requested > max)
        {
            total = max;
        }
        else if (requested < min)
        {
            total = min;
        }
        else
        {
            total = (int)requested;
        }

        if (total != requested)
        {
            warn?.Invoke($"clamped G5 raise total {requested} to legal bounds [{min}, {max}] -> {total}");
        }
        if (total >= max)
        {
            return new ProtocolDecision("all_in", null);
        }
        if (currentBet == 0)
        {
            return new ProtocolDecision("bet", total);
        }
        return new ProtocolDecision("raise_to", total);
    }

    private static ProtocolDecision Fallback(LegalActions legal, Action<string>? warn, string reason)
    {
        if (legal.CanCheck)
        {
            warn?.Invoke($"{reason}; falling back to legal check");
            return new ProtocolDecision("check", null);
        }
        if (legal.CanCall)
        {
            warn?.Invoke($"{reason}; falling back to legal call");
            return new ProtocolDecision("call", null);
        }
        if (legal.CanFold)
        {
            warn?.Invoke($"{reason}; falling back to legal fold");
            return new ProtocolDecision("fold", null);
        }
        throw new InvalidOperationException($"{reason}; no legal action is available");
    }
}
