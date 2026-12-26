using System;
using System.Collections.Generic;

namespace G5.ProtocolAdapter.Tests;

public static class TestProgram
{
    public static int Main()
    {
        var realOutput = Console.Out;
        Console.SetOut(System.IO.TextWriter.Null);
        var tests = new List<(string Name, Action Body)>();
        Fixtures fixtures;
        try
        {
            fixtures = new Fixtures();
        }
        catch (Exception error)
        {
            realOutput.WriteLine($"FAIL fixture load: {error}");
            return 1;
        }

        tests.Add(("action mapper shapes and bounds", ActionMapperTests.Run));
        tests.Add(("in-process conformance fixtures, privacy, previous hands, sequences", () => SessionTests.Run(fixtures)));
        tests.Add(("real G5 subprocess protocol conformance", () => SubprocessTests.Run(fixtures)));

        int failed = 0;
        foreach (var (name, body) in tests)
        {
            try
            {
                body();
                realOutput.WriteLine($"PASS {name}");
            }
            catch (Exception error)
            {
                failed++;
                realOutput.WriteLine($"FAIL {name}: {error}");
            }
        }
        realOutput.WriteLine($"{tests.Count - failed}/{tests.Count} test groups passed");
        return failed == 0 ? 0 : 1;
    }
}
