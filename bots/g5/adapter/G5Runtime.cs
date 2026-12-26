using System;
using System.Globalization;
using System.IO;
using System.Threading.Tasks;
using G5.Logic;
using G5.Logic.Estimators;

namespace G5.ProtocolAdapter;

public sealed class G5Options
{
    public string DataDirectory { get; init; } = AppContext.BaseDirectory;
    public string SixMaxStatsPath { get; init; } = Path.Combine(AppContext.BaseDirectory, "full_stats_list_6max.bin");
    public string HeadsUpStatsPath { get; init; } = Path.Combine(AppContext.BaseDirectory, "full_stats_list_hu.bin");
    public int RecentHandsCount { get; init; } = 1000;
    public bool Debug { get; init; }

    public static G5Options FromEnvironment()
    {
        string dataDirectory = Environment.GetEnvironmentVariable("G5_DATA_DIR") is { Length: > 0 } configured
            ? Path.GetFullPath(configured)
            : AppContext.BaseDirectory;
        string sixMax = Environment.GetEnvironmentVariable("G5_STATS_6MAX") is { Length: > 0 } sixMaxOverride
            ? Path.GetFullPath(sixMaxOverride)
            : Path.Combine(dataDirectory, "full_stats_list_6max.bin");
        string headsUp = Environment.GetEnvironmentVariable("G5_STATS_HU") is { Length: > 0 } huOverride
            ? Path.GetFullPath(huOverride)
            : Path.Combine(dataDirectory, "full_stats_list_hu.bin");
        int recentHands = 1000;
        if (Environment.GetEnvironmentVariable("G5_RECENT_HANDS") is { Length: > 0 } recentRaw)
        {
            if (!int.TryParse(recentRaw, NumberStyles.None, CultureInfo.InvariantCulture, out recentHands) ||
                recentHands < 1 || recentHands > 100_000)
            {
                throw new InvalidOperationException("G5_RECENT_HANDS must be an integer between 1 and 100000");
            }
        }
        string debugRaw = Environment.GetEnvironmentVariable("G5_ADAPTER_DEBUG") ?? string.Empty;
        bool debug = debugRaw == "1" || debugRaw.Equals("true", StringComparison.OrdinalIgnoreCase);
        return new G5Options
        {
            DataDirectory = dataDirectory,
            SixMaxStatsPath = sixMax,
            HeadsUpStatsPath = headsUp,
            RecentHandsCount = recentHands,
            Debug = debug,
        };
    }
}

public sealed class G5Runtime : IDisposable
{
    private readonly G5Options _options;
    private OpponentModeling? _opponentModeling;
    private DecisionMakingContext? _decisionMakingContext;
    private bool _initialized;

    public G5Runtime(G5Options options)
    {
        _options = options ?? throw new ArgumentNullException(nameof(options));
    }

    public static void ValidateStaticFiles()
    {
        string baseDirectory = AppContext.BaseDirectory;
        string native = Path.Combine(baseDirectory, "DecisionMaking.dll");
        if (!File.Exists(native))
        {
            throw new FileNotFoundException(
                $"G5 native library not found at {native}. Run bots/g5/scripts/build.sh first.");
        }
        string equities = Path.Combine(baseDirectory, "PreFlopEquities.txt");
        if (!File.Exists(equities))
        {
            throw new FileNotFoundException(
                $"G5 preflop equity data not found at {equities}. Run bots/g5/scripts/build.sh first.");
        }
    }

    public IActionEstimator CreateEstimator(TableType tableType)
    {
        if (_initialized)
        {
            throw new InvalidOperationException("G5 estimator was already initialized for this process");
        }
        _initialized = true;
        string statsPath = tableType == TableType.HeadsUp ? _options.HeadsUpStatsPath : _options.SixMaxStatsPath;
        if (!File.Exists(statsPath))
        {
            throw new FileNotFoundException(
                $"G5 opponent-model stats file not found at {statsPath}. Check G5_DATA_DIR/G5_STATS_* or run bots/g5/scripts/build.sh.");
        }

        var modelingTask = Task.Run(() =>
        {
            var modelingOptions = new OpponentModeling.Options
            {
                recentHandsCount = _options.RecentHandsCount,
            };
            return new OpponentModeling(statsPath, tableType, modelingOptions);
        });
        var contextTask = Task.Run(() => new DecisionMakingContext());

        OpponentModeling modeling;
        try
        {
            modeling = modelingTask.GetAwaiter().GetResult();
        }
        catch
        {
            if (contextTask.IsCompletedSuccessfully)
            {
                contextTask.Result.Dispose();
            }
            throw;
        }
        DecisionMakingContext context;
        try
        {
            context = contextTask.GetAwaiter().GetResult();
        }
        catch
        {
            throw;
        }

        _opponentModeling = modeling;
        _decisionMakingContext = context;
        return new ModelingEstimator(modeling, PokerClient.G5, context);
    }

    public void AddCompletedHand(Hand hand)
    {
        if (_opponentModeling is null)
        {
            throw new InvalidOperationException("G5 runtime has not been initialized");
        }
        _opponentModeling.addHand(hand);
    }

    public void Dispose()
    {
        _decisionMakingContext?.Dispose();
        _decisionMakingContext = null;
    }
}
