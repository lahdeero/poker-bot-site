using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Threading.Tasks;

namespace G5.ProtocolAdapter.Tests;

public static class SubprocessTests
{
    private sealed record ProcessResult(int ExitCode, string Stdout, string Stderr);

    private static string? FindAdapter()
    {
        if (Environment.GetEnvironmentVariable("G5_SKIP_SUBPROCESS_TESTS") == "1")
        {
            return null;
        }
        string? configured = Environment.GetEnvironmentVariable("G5_ADAPTER_BIN");
        if (!string.IsNullOrWhiteSpace(configured) && File.Exists(configured))
        {
            return Path.GetFullPath(configured);
        }
        string candidate = Path.GetFullPath(Path.Combine(
            AppContext.BaseDirectory, "..", "..", "..", "..", "dist", "G5.ProtocolAdapter"));
        return File.Exists(candidate) ? candidate : null;
    }

    public static void Run(Fixtures fixtures)
    {
        string? adapter = FindAdapter();
        if (adapter is null)
        {
            Console.WriteLine("SKIP real-G5 subprocess tests (set G5_ADAPTER_BIN or run bots/g5/scripts/build.sh first)");
            return;
        }
        RunContextCases(adapter, fixtures);
        RunFixtureSubset(adapter, fixtures);
        RunSequence(adapter, fixtures);
        RunMalformed(adapter, fixtures);
    }

    private static ProcessResult RunProcess(string adapter, string input)
    {
        var startInfo = new ProcessStartInfo(adapter)
        {
            RedirectStandardInput = true,
            RedirectStandardOutput = true,
            RedirectStandardError = true,
            UseShellExecute = false,
            CreateNoWindow = true,
            WorkingDirectory = Path.GetDirectoryName(adapter)!,
        };
        startInfo.Environment.Remove("G5_ADAPTER_DEBUG");
        using var process = Process.Start(startInfo) ?? throw new Exception("failed to start adapter");
        process.StandardInput.Write(input);
        process.StandardInput.Close();
        var stdoutTask = process.StandardOutput.ReadToEndAsync();
        var stderrTask = process.StandardError.ReadToEndAsync();
        if (!process.WaitForExit(60_000))
        {
            process.Kill(entireProcessTree: true);
            throw new Exception("adapter timed out");
        }
        Task.WaitAll(stdoutTask, stderrTask);
        return new ProcessResult(process.ExitCode, stdoutTask.Result, stderrTask.Result);
    }

    private static string[] NonEmptyLines(string text) =>
        text.Split('\n', StringSplitOptions.RemoveEmptyEntries)
            .Select(line => line.TrimEnd('\r'))
            .Where(line => line.Length > 0)
            .ToArray();

    private static ProtocolDecision ParseResponseLine(string line, ParsedRequest request)
    {
        using var document = JsonDocument.Parse(line);
        var root = document.RootElement;
        Check.Equal(root.ValueKind, JsonValueKind.Object, "response is an object");
        Check.Equal(root.GetProperty("protocol_version").GetInt32(), 1, "response protocol_version");
        Check.Equal(root.GetProperty("type").GetString(), "decision", "response type");
        Check.Equal(root.GetProperty("request_id").GetString(), request.RequestId, "response request_id");
        var action = root.GetProperty("action");
        string kind = action.GetProperty("kind").GetString()!;
        int? total = null;
        if (action.TryGetProperty("total", out var totalElement))
        {
            Check.Equal(totalElement.ValueKind, JsonValueKind.String, "response total is decimal string");
            string raw = totalElement.GetString()!;
            Check.True(raw.Length > 0 && raw.All(c => c >= '0' && c <= '9'), "response total is decimal");
            total = int.Parse(raw);
        }
        var decision = new ProtocolDecision(kind, total);
        Assertions.AssertLegal(decision, request);
        return decision;
    }

    private static void AssertSingleValidResponse(string adapter, string requestLine)
    {
        var request = ProtocolParser.Parse(requestLine);
        var result = RunProcess(adapter, requestLine + "\n");
        Check.True(result.ExitCode == 0, $"valid request exit code: got {result.ExitCode}, stderr={result.Stderr.Trim()}, adapter={adapter}");
        Check.Equal(result.Stderr.Trim(), string.Empty, "valid request keeps stderr quiet");
        var lines = NonEmptyLines(result.Stdout);
        Check.Equal(lines.Length, 1, "one protocol response line per request");
        ParseResponseLine(lines[0], request);
    }

    private static void RunContextCases(string adapter, Fixtures fixtures)
    {
        foreach (var line in fixtures.ContextValidRequests)
        {
            AssertSingleValidResponse(adapter, line);
        }
    }

    private static void RunFixtureSubset(string adapter, Fixtures fixtures)
    {
        string[] names =
        {
            "preflop_raise_to",
            "flop_four_way_call",
            "turn_call",
            "river_allin_call",
            "short_stack_preflop_shove_allin",
            "off_menu_bet_call",
            "six_max_preflop_raise",
            "flop_heads_up_bet",
            "previous_hands_empty_array",
            "previous_hands_max_ten",
        };
        var root = JsonDocument.Parse(File.ReadAllText(
            Path.Combine(AppContext.BaseDirectory, "fixtures", "g5-conformance.json")));
        var byName = new Dictionary<string, string>();
        foreach (var item in root.RootElement.GetProperty("valid_cases").EnumerateArray())
        {
            byName[item.GetProperty("name").GetString()!] = JsonNode.Parse(item.GetProperty("request").GetRawText())!.ToJsonString();
        }
        foreach (string name in names)
        {
            Check.True(byName.ContainsKey(name), $"fixture {name} present");
            AssertSingleValidResponse(adapter, byName[name]);
        }
    }

    private static void RunSequence(string adapter, Fixtures fixtures)
    {
        var sequence = fixtures.Sequences.Single();
        var parsedRequests = sequence.RequestLines.Select(ProtocolParser.Parse).ToArray();
        string input = string.Join('\n', sequence.RequestLines) + "\n";
        var result = RunProcess(adapter, input);
        Check.Equal(result.ExitCode, 0, "two-hand sequence exit code");
        Check.Equal(result.Stderr.Trim(), string.Empty, "two-hand sequence keeps stderr quiet");
        var lines = NonEmptyLines(result.Stdout);
        Check.Equal(lines.Length, 2, "one response per sequence request");
        for (int i = 0; i < lines.Length; i++)
        {
            ParseResponseLine(lines[i], parsedRequests[i]);
        }
    }

    private static void RunMalformed(string adapter, Fixtures fixtures)
    {
        foreach (var malformed in fixtures.MalformedLines)
        {
            var result = RunProcess(adapter, malformed.Line + "\n");
            Check.True(result.ExitCode != 0, $"malformed '{malformed.Name}' exits nonzero");
            Check.Equal(result.Stdout.Trim(), string.Empty, $"malformed '{malformed.Name}' emits no stdout");
            Check.True(result.Stderr.Trim().Length > 0, $"malformed '{malformed.Name}' writes stderr diagnostic");
        }
    }
}
