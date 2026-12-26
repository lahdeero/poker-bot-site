using System;
using System.Globalization;
using System.IO;
using System.Text;
using System.Text.Json.Nodes;

namespace G5.ProtocolAdapter;

public static class Program
{
    public static int Main(string[] args)
    {
        using var protocolOutput = new StreamWriter(Console.OpenStandardOutput(), new UTF8Encoding(false))
        {
            AutoFlush = false,
            NewLine = "\n",
        };
        Console.SetOut(TextWriter.Null);

        G5Runtime? runtime = null;
        G5Session? session = null;
        try
        {
            var options = G5Options.FromEnvironment();
            G5Runtime.ValidateStaticFiles();
            runtime = new G5Runtime(options);
            Action<string>? debugLog = options.Debug
                ? message => Console.Error.WriteLine($"g5-adapter: {message}")
                : null;
            session = new G5Session(runtime.CreateEstimator, runtime.AddCompletedHand, debugLog, runtime.Dispose);

            using var input = new StreamReader(
                Console.OpenStandardInput(),
                new UTF8Encoding(false),
                detectEncodingFromByteOrderMarks: false);
            int lineNumber = 0;
            string? line;
            while ((line = input.ReadLine()) is not null)
            {
                lineNumber++;
                if (string.IsNullOrWhiteSpace(line))
                {
                    continue;
                }
                try
                {
                    var request = ProtocolParser.Parse(line);
                    var action = session.Process(request);
                    string response = BuildDecisionResponse(request.RequestId, action);
                    protocolOutput.WriteLine(response);
                    protocolOutput.Flush();
                }
                catch (Exception error)
                {
                    Console.Error.WriteLine($"g5-adapter: request line {lineNumber}: {error.Message}");
                    protocolOutput.Flush();
                    return 1;
                }
            }
            protocolOutput.Flush();
            return 0;
        }
        catch (Exception error)
        {
            Console.Error.WriteLine($"g5-adapter: fatal: {error.Message}");
            return 2;
        }
        finally
        {
            if (session is not null)
            {
                session.Dispose();
            }
            else
            {
                runtime?.Dispose();
            }
        }
    }

    private static string BuildDecisionResponse(string requestId, ProtocolDecision action)
    {
        var actionNode = new JsonObject
        {
            ["kind"] = action.Kind,
        };
        if (action.Total.HasValue)
        {
            actionNode["total"] = action.Total.Value.ToString(CultureInfo.InvariantCulture);
        }
        var response = new JsonObject
        {
            ["protocol_version"] = 1,
            ["type"] = "decision",
            ["request_id"] = requestId,
            ["action"] = actionNode,
        };
        return response.ToJsonString();
    }
}
