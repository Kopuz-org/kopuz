using Grpc.Core;
using Kopuz.V1;

namespace Kopuz;

/// <summary>The star ratings kopuzd keeps, read once per connection and updated as the user rates.</summary>
internal static partial class Session
{
    private static Dictionary<string, uint> _ratings = new();
    private static Dictionary<string, uint> _ratingEdits = new();
    private static bool _ratingsLoaded;
    private static bool _ratingsLoading;
    private static long _ratingsGeneration;

    public static event Action<string>? RatingChanged;
    public static event Action? RatingsLoaded;

    public static bool RatingsKnown => _ratingsLoaded;

    public static uint Rating(string key)
    {
        if (!_ratingsLoaded && !_ratingsLoading) _ = LoadRatingsAsync();
        return _ratings.TryGetValue(key, out var stars) ? stars : 0;
    }

    private static void InvalidateRatings()
    {
        _ratingsGeneration++;
        _ratingsLoading = false;
        _ratingsLoaded = false;
        _ratings = new Dictionary<string, uint>();
        _ratingEdits = new Dictionary<string, uint>();
    }

    /// <summary>Refreshes cached ratings after library invalidation so external edits appear without losing in-flight writes.</summary>
    private static void RefreshRatingsOnLibrary()
    {
        if (!_ratingsLoaded && !_ratingsLoading) return;
        _ratingsGeneration++;
        _ = LoadRatingsAsync();
    }

    private static async Task LoadRatingsAsync()
    {
        var generation = _ratingsGeneration;
        _ratingsLoading = true;
        _ratingEdits = new Dictionary<string, uint>();
        try
        {
            var stats = await Daemon.Api.GetStatsAsync(new GetStatsRequest(), cancellationToken: Lifetime);
            if (generation != _ratingsGeneration) return;
            var merged = new Dictionary<string, uint>(stats.Ratings);
            foreach (var (key, stars) in _ratingEdits)
            {
                if (stars == 0) merged.Remove(key);
                else merged[key] = stars;
            }
            _ratings = merged;
            _ratingsLoaded = true;
            _ratingsLoading = false;
            RatingsLoaded?.Invoke();
        }
        catch (RpcException)
        {
            // Asked again on the next menu.
            if (generation == _ratingsGeneration)
            {
                _ratingsLoading = false;
                _ratingsLoaded = false;
            }
        }
    }

    public static async Task RateAsync(string key, uint stars)
    {
        var generation = _ratingsGeneration;
        if (!await Try(token => Daemon.Api.SetStarRatingAsync(new StarRatingRequest { Key = key, Stars = stars }, cancellationToken: token).ResponseAsync)) return;
        if (generation != _ratingsGeneration) return;
        if (!_ratingsLoaded) _ratingEdits[key] = stars;
        if (stars == 0) _ratings.Remove(key);
        else _ratings[key] = stars;
        RatingChanged?.Invoke(key);
    }
}
