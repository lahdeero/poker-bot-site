using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text.Json.Nodes;
using G5.Logic;

namespace G5.ProtocolAdapter.Tests;

public static class SessionTests
{
    private sealed class Harness : IDisposable
    {
        public FakeEstimator Estimator { get; }
        public List<Hand> CompletedHands { get; } = new();
        public List<string> Logs { get; } = new();
        public G5Session Session { get; }
        public bool[] RuntimeDisposed { get; } = new[] { false };
        public bool EstimatorDisposed { get; private set; }

        public Harness(string mode)
        {
            Estimator = FakeEstimator.ForMode(mode);
            Session = new G5Session(
                _ => Estimator,
                hand => CompletedHands.Add(hand),
                Logs.Add,
                () => RuntimeDisposed[0] = true);
        }

        public void Dispose()
        {
            Session.Dispose();
            EstimatorDisposed = Estimator.Disposed;
        }
    }

    public static void Run(Fixtures fixtures)
    {
        RunFixtureCases(fixtures);
        RunContextCases(fixtures);
        RunMalformedLines(fixtures);
        RunPreviousHandsDedupe(fixtures);
        RunSequence(fixtures);
        RunPrivacy(fixtures);
        RunRollback(fixtures);
        RunDisposeOrder(fixtures);
    }

    private static void RunFixtureCases(Fixtures fixtures)
    {
        foreach (var fixture in fixtures.ValidCases)
        {
            using var harness = new Harness(fixture.EstimatorMode);
            var action = harness.Session.Process(fixture.Request);
            Assertions.AssertLegal(action, fixture.Request);
            if (fixture.ExpectedKind is not null)
            {
                Check.Equal(action.Kind, fixture.ExpectedKind, $"{fixture.Name} action kind");
            }
            if (fixture.ExpectedTotal is not null)
            {
                Check.Equal(action.Total, fixture.ExpectedTotal, $"{fixture.Name} action total");
            }
            Check.True(harness.Logs.Count > 0, $"{fixture.Name} debug log emitted");
            Assertions.AssertNoCardCodes(
                harness.Logs,
                new[] { fixture.Request.HoleCard0.Value, fixture.Request.HoleCard1.Value });
            if (fixture.Name == "previous_hands_max_ten")
            {
                Check.Equal(harness.CompletedHands.Count, 10, "previous_hands_max_ten adds 10 model hands");
            }
            if (fixture.Name == "previous_hands_empty_array")
            {
                Check.Equal(harness.CompletedHands.Count, 0, "empty previous_hands adds no model hands");
            }
        }
    }

    private static void RunContextCases(Fixtures fixtures)
    {
        foreach (var line in fixtures.ContextValidRequests)
        {
            var request = ProtocolParser.Parse(line);
            foreach (string mode in new[] { "prefer_call", "prefer_raise" })
            {
                using var harness = new Harness(mode);
                var action = harness.Session.Process(request);
                Assertions.AssertLegal(action, request);
                Assertions.AssertNoCardCodes(
                    harness.Logs,
                    new[] { request.HoleCard0.Value, request.HoleCard1.Value });
            }
        }
    }

    private static void RunMalformedLines(Fixtures fixtures)
    {
        foreach (var malformed in fixtures.MalformedLines)
        {
            bool failed = false;
            try
            {
                var request = ProtocolParser.Parse(malformed.Line);
                using var harness = new Harness("prefer_call");
                harness.Session.Process(request);
            }
            catch (Exception)
            {
                failed = true;
            }
            Check.True(failed, $"malformed case '{malformed.Name}' must fail");
        }
        foreach (var line in fixtures.ContextLegacyRequests)
        {
            Check.Throws<FormatException>(
                () => ProtocolParser.Parse(line),
                "legacy request without hand context must fail explicitly");
        }
    }

    private static void RunPreviousHandsDedupe(Fixtures fixtures)
    {
        var fixture = fixtures.ValidCases.First(item => item.Name == "previous_hands_max_ten");
        using var harness = new Harness("prefer_call");
        var first = harness.Session.Process(fixture.Request);
        Assertions.AssertLegal(first, fixture.Request);
        Check.Equal(harness.CompletedHands.Count, 10, "first request adds all previous hands once");
        for (int i = 0; i < harness.CompletedHands.Count; i++)
        {
            var hand = harness.CompletedHands[i];
            Check.Equal(hand.Client, PokerClient.G5, "previous hand client");
            Check.Equal(hand.GameType, GameType.HoldEm, "previous hand game type");
            Check.Equal(hand.BigBlindSize, 2, "previous hand big blind");
            Check.Equal(hand.HandNumber, 11 + i, "previous hand number order");
            Check.True(hand.PlayersNames.Count >= 2 && hand.PlayersNames.Count <= 6, "previous hand player count");
            Check.Equal(hand.PlayerBalanceChanges.Count, hand.PlayersNames.Count, "balance changes cover all players");
            Check.Equal(hand.PlayerBalanceChanges.Sum(), 0, "balance changes sum to zero");
            Check.Equal(hand.Board.Count, 5, "previous hand final board copied");
            Check.True(hand.ActionList.Count > 0, "previous hand includes modeled actions");
            Check.True(
                hand.ActionList.All(action => action.Street != Street.Unknown),
                "previous hand actions have streets");
            Check.True(
                hand.ActionList.All(action => action.Type != ActionType.Wins),
                "blind posts are not in previous-hand action list");
        }
        var second = harness.Session.Process(fixture.Request);
        Assertions.AssertLegal(second, fixture.Request);
        Check.Equal(harness.CompletedHands.Count, 10, "repeated previous_hands are not added twice");
    }

    private static void RunSequence(Fixtures fixtures)
    {
        var sequence = fixtures.Sequences.Single();
        var requests = sequence.RequestLines.Select(ProtocolParser.Parse).ToArray();
        using var harness = new Harness(sequence.EstimatorMode);
        for (int i = 0; i < requests.Length; i++)
        {
            var action = harness.Session.Process(requests[i]);
            Assertions.AssertLegal(action, requests[i]);
            Check.Equal(action.Kind, sequence.ExpectedKinds[i]!, $"sequence request {i + 1} action");
            if (i == 0)
            {
                Check.Equal(harness.CompletedHands.Count, 0, "no completed hands before hand 1 ends");
            }
            else
            {
                Check.Equal(harness.CompletedHands.Count, 1, "hand 1 summary added before hand 2 decision");
            }
        }
        Check.Equal(harness.Estimator.NewHandCount, 2, "one newHand callback per hand");
        Check.Equal(harness.CompletedHands.Count, 1, "only completed hand 1 was added");
        var completed = harness.CompletedHands[0];
        Check.Equal(completed.HandNumber, 1, "completed hand number");
        Check.True(
            completed.PlayersNames.SequenceEqual(new[] { "101", "102" }),
            "heads-up hand ordering");
        Check.Equal(completed.Board.Count, 5, "completed hand final board");
        Check.Equal(completed.PlayerBalanceChanges.Sum(), 0, "completed hand balances sum to zero");
        Check.True(completed.ActionList.Any(action => action.Type == ActionType.Fold) == false,
            "checked-down summary has no folds");
        Check.True(completed.ActionList.Any(action => action.Type == ActionType.Check),
            "checked-down summary contains checks");

        // Requesting the same hand again must not add the summary twice.
        var again = harness.Session.Process(requests[1]);
        Assertions.AssertLegal(again, requests[1]);
        Check.Equal(harness.CompletedHands.Count, 1, "duplicate previous hand summary ignored");
    }

    private static void RunPrivacy(Fixtures fixtures)
    {
        string path = Path.Combine(AppContext.BaseDirectory, "fixtures", "g5-conformance.json");
        var root = JsonNode.Parse(File.ReadAllText(path))!;
        JsonNode? requestNode = null;
        foreach (var item in root["valid_cases"]!.AsArray())
        {
            if (item!["name"]!.GetValue<string>() == "flop_heads_up_bet")
            {
                requestNode = item["request"]!;
                break;
            }
        }
        Check.True(requestNode is not null, "flop_heads_up_bet fixture exists");
        var opponent = requestNode!["observation"]!["players"]![1]!;
        opponent["hole_cards"] = new JsonArray("Kc", "Kd");
        string line = requestNode.ToJsonString();
        var request = ProtocolParser.Parse(line);
        using var harness = new Harness("prefer_call");
        var action = harness.Session.Process(request);
        Assertions.AssertLegal(action, request);
        Assertions.AssertNoCardCodes(harness.Logs, new[] { "As", "Ad", "Kc", "Kd" });

        opponent["hole_cards"] = "not-a-card-array";
        var lenient = ProtocolParser.Parse(requestNode.ToJsonString());
        using var lenientHarness = new Harness("prefer_call");
        var secondAction = lenientHarness.Session.Process(lenient);
        Assertions.AssertLegal(secondAction, lenient);
        Assertions.AssertNoCardCodes(lenientHarness.Logs, new[] { "Kc", "Kd" });
    }

    private static void RunRollback(Fixtures fixtures)
    {
        var sequence = fixtures.Sequences.Single();
        var request = ProtocolParser.Parse(sequence.RequestLines[0]);
        using var harness = new Harness("prefer_call");
        harness.Session.Process(request);
        var shortened = request with
        {
            Hand = request.Hand with
            {
                Actions = request.Hand.Actions.Take(request.Hand.Actions.Count - 1).ToList(),
            },
        };
        Check.Throws<InvalidOperationException>(
            () => harness.Session.Process(shortened),
            "current-hand history rollback must fail explicitly");
    }

    private static void RunDisposeOrder(Fixtures fixtures)
    {
        var harness = new Harness("prefer_call");
        var fixture = fixtures.ValidCases.First();
        harness.Session.Process(fixture.Request);
        Check.True(!harness.RuntimeDisposed[0], "runtime not disposed before session");
        harness.Dispose();
        Check.True(harness.EstimatorDisposed, "estimator disposed by session");
        Check.True(harness.RuntimeDisposed[0], "runtime disposed after estimator");
    }
}
