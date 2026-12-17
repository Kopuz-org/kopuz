using Grpc.Core;
using Kopuz.V1;

namespace Kopuz;

/// <summary>The star ratings kopuzd keeps, read once per connection and updated as the user rates.</summary>
internal static partial class Session
{
    private static Dictionary<string, uint> _ratings = new();
    private static bool _ratingsLoading;

    public static event Action<string>? RatingChanged;

    public static uint Rating(string key)
    {
        if (!_ratingsLoading) _ = LoadRatingsAsync();
        return _ratings.TryGetValue(key, out var stars) ? stars : 0;
    }

    private static async Task LoadRatingsAsync()
    {
        _ratingsLoading = true;
        try
        {
            var stats = await Daemon.Api.GetStatsAsync(new GetStatsRequest(), cancellationToken: Lifetime);
            _ratings = new Dictionary<string, uint>(stats.Ratings);
        }
        catch (RpcException)
        {
            // Asked again on the next menu.
            _ratingsLoading = false;
        }
    }

    public static async Task RateAsync(string key, uint stars)
    {
        if (!await Try(token => Daemon.Api.SetStarRatingAsync(new StarRatingRequest { Key = key, Stars = stars }, cancellationToken: token).ResponseAsync)) return;
        if (stars == 0) _ratings.Remove(key);
        else _ratings[key] = stars;
        RatingChanged?.Invoke(key);
    }
}
