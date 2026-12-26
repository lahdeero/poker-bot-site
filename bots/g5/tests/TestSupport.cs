using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text.Json;
using System.Text.Json.Nodes;
using G5.Logic;
using G5.Logic.Estimators;

namespace G5.ProtocolAdapter.Tests;

public static class Check
{
    public static void True(bool condition, string message)
    {
        if (!condition)
        {
            throw new Exception(message);
        }
    }

    public static void Equal<T>(T actual, T expected, string message)
    {
        if (!EqualityComparer<T>.Default.Equals(actual, expected))
        {
            throw new Exception($"{message}: expected {expected}, got {actual}");
        }
    }

    public static T Throws<T>(System.Action action, string message) where T : Exception
    {
        try
        {
            action();
        }
        catch (T error)
        {
            return error;
        }
        catch (Exception error)
        {
            throw new Exception($"{message}: expected {typeof(T).Name}, got {error.GetType().Name}: {error.Message}");
        }
        throw new Exception($"{message}: expected {typeof(T).Name}, but no exception was thrown");
    }
}

public sealed class FakeEstimator : IActionEstimator
{
    public float CheckCallEV { get; set; } = 1.0f;
    public float BetRaiseEV { get; set; } = 0.0f;
    public int NewHandCount { get; private set; }
    public int FlopShownCount { get; private set; }
    public int EstimateCount { get; private set; }
    public int ActionCount { get; private set; }
    public bool Disposed { get; private set; }

    public static FakeEstimator ForMode(string mode) => mode switch
    {
        "prefer_fold" => new FakeEstimator { CheckCallEV = -1.0f, BetRaiseEV = -2.0f },
        "prefer_call" => new FakeEstimator { CheckCallEV = 5.0f, BetRaiseEV = 1.0f },
        "prefer_raise" => new FakeEstimator { CheckCallEV = 1.0f, BetRaiseEV = 5.0f },
        _ => throw new InvalidOperationException($"unknown estimator mode '{mode}'"),
    };

    public void newAction(ActionType actionType, BotGameState gameState)
    {
        ActionCount++;
    }

    public void flopShown(Board board, HoleCards holeCards)
    {
        FlopShownCount++;
    }

    public void newHand(BotGameState gameState)
    {
        NewHandCount++;
    }

    public void estimateEV(out float checkCallEV, out float betRaiseEV, BotGameState gameState)
    {
        EstimateCount++;
        checkCallEV = CheckCallEV;
        betRaiseEV = BetRaiseEV;
    }

    public void Dispose()
    {
        Disposed = true;
    }
}

public sealed record FixtureCase(
    string Name,
    string Description,
    string EstimatorMode,
    ParsedRequest Request,
    string? ExpectedKind,
    int? ExpectedTotal);

public sealed record FixtureSequence(
    string Name,
    string Description,
    string EstimatorMode,
    IReadOnlyList<string> RequestLines,
    IReadOnlyList<string?> ExpectedKinds);

public sealed record MalformedLine(string Name, string Line);

public sealed class Fixtures
{
    private static string Compact(JsonElement element) => JsonNode.Parse(element.GetRawText())!.ToJsonString();

    public IReadOnlyList<FixtureCase> ValidCases { get; }
    public IReadOnlyList<FixtureSequence> Sequences { get; }
    public IReadOnlyList<MalformedLine> MalformedLines { get; }
    public IReadOnlyList<string> ContextValidRequests { get; }
    public IReadOnlyList<string> ContextLegacyRequests { get; }
    public IReadOnlyList<string> ContextAllRequests { get; }

    public Fixtures()
    {
        string fixtureDir = Path.Combine(AppContext.BaseDirectory, "fixtures");
        using var conformance = JsonDocument.Parse(File.ReadAllText(Path.Combine(fixtureDir, "g5-conformance.json")));
        var root = conformance.RootElement;
        var valid = new List<FixtureCase>();
        foreach (var item in root.GetProperty("valid_cases").EnumerateArray())
        {
            string name = item.GetProperty("name").GetString()!;
            string line = item.GetProperty("request").GetRawText();
            var request = ProtocolParser.Parse(line);
            string? expectedKind = null;
            int? expectedTotal = null;
            if (item.TryGetProperty("expected_action", out var expected))
            {
                expectedKind = expected.GetProperty("kind").GetString();
                if (expected.TryGetProperty("total", out var total))
                {
                    expectedTotal = total.ValueKind == JsonValueKind.String
                        ? int.Parse(total.GetString()!)
                        : total.GetInt32();
                }
            }
            valid.Add(new FixtureCase(
                name,
                item.GetProperty("description").GetString()!,
                item.GetProperty("estimator").GetString()!,
                request,
                expectedKind,
                expectedTotal));
        }
        ValidCases = valid;

        var sequences = new List<FixtureSequence>();
        foreach (var item in root.GetProperty("sequences").EnumerateArray())
        {
            var lines = new List<string>();
            foreach (var request in item.GetProperty("requests").EnumerateArray())
            {
                lines.Add(Compact(request));
            }
            var kinds = new List<string?>();
            foreach (var action in item.GetProperty("expected_actions").EnumerateArray())
            {
                kinds.Add(action.GetProperty("kind").GetString());
            }
            sequences.Add(new FixtureSequence(
                item.GetProperty("name").GetString()!,
                item.GetProperty("description").GetString()!,
                item.GetProperty("estimator").GetString()!,
                lines,
                kinds));
        }
        Sequences = sequences;

        var malformed = new List<MalformedLine>();
        foreach (var item in root.GetProperty("malformed_lines").EnumerateArray())
        {
            malformed.Add(new MalformedLine(
                item.GetProperty("name").GetString()!,
                item.GetProperty("line").GetString()!));
        }
        MalformedLines = malformed;

        using var context = JsonDocument.Parse(File.ReadAllText(Path.Combine(fixtureDir, "protocol-context-cases.json")));
        var contextValid = new List<string>();
        var contextLegacy = new List<string>();
        var contextAll = new List<string>();
        foreach (var item in context.RootElement.GetProperty("cases").EnumerateArray())
        {
            var requestElement = item.GetProperty("request");
            string line = Compact(requestElement);
            contextAll.Add(line);
            if (requestElement.TryGetProperty("hand", out _))
            {
                contextValid.Add(line);
            }
            else
            {
                contextLegacy.Add(line);
            }
        }
        ContextValidRequests = contextValid;
        ContextLegacyRequests = contextLegacy;
        ContextAllRequests = contextAll;
    }
}

public static class Assertions
{
    public static void AssertLegal(ProtocolDecision action, ParsedRequest request)
    {
        var observation = request.Observation;
        var own = observation.Players.First(player => player.Id == request.PlayerId);
        int currentBet = observation.Players.Max(player => player.StreetContribution);
        var legal = observation.LegalActions;
        switch (action.Kind)
        {
            case "fold":
                Check.True(legal.CanFold, "fold emitted when can_fold=false");
                Check.True(action.Total is null, "fold must not include total");
                break;
            case "check":
                Check.True(legal.CanCheck, "check emitted when can_check=false");
                Check.True(action.Total is null, "check must not include total");
                break;
            case "call":
                Check.True(legal.CanCall, "call emitted when can_call=false");
                Check.True(action.Total is null, "call must not include total");
                break;
            case "bet":
                Check.True(action.Total.HasValue, "bet requires total");
                Check.True(currentBet == 0, "bet emitted while facing a bet");
                Check.True(legal.CanRaise, "bet emitted without raise bounds");
                Check.True(action.Total!.Value >= legal.MinRaiseTo!.Value, "bet total below min_raise_to");
                Check.True(action.Total!.Value <= legal.MaxRaiseTo!.Value, "bet total above max_raise_to");
                Check.True(action.Total!.Value > own.StreetContribution, "bet total must increase street contribution");
                break;
            case "raise_to":
                Check.True(action.Total.HasValue, "raise_to requires total");
                Check.True(currentBet > 0, "raise_to emitted with no current bet");
                Check.True(legal.CanRaise, "raise_to emitted without raise bounds");
                Check.True(action.Total!.Value > currentBet, "raise_to total must exceed current bet");
                Check.True(action.Total!.Value >= legal.MinRaiseTo!.Value, "raise_to total below min_raise_to");
                Check.True(action.Total!.Value <= legal.MaxRaiseTo!.Value, "raise_to total above max_raise_to");
                break;
            case "all_in":
                Check.True(own.Stack > 0, "all_in emitted when hero has no chips behind");
                Check.True(action.Total is null, "all_in must not include total");
                Check.True(
                    legal.CanRaise || (long)own.StreetContribution + own.Stack <= currentBet,
                    "all_in emitted as a raise while raise bounds are unavailable");
                break;
            default:
                throw new Exception($"unknown response action kind '{action.Kind}'");
        }
    }

    public static void AssertNoCardCodes(IEnumerable<string> lines, IEnumerable<string> forbiddenCodes)
    {
        var codes = forbiddenCodes.ToArray();
        foreach (string line in lines)
        {
            foreach (string code in codes)
            {
                Check.True(!line.Contains(code, StringComparison.Ordinal),
                    $"debug log leaked card code '{code}': {line}");
            }
        }
    }
}
