using Microsoft.UI.Xaml.Controls;
using Windows.ApplicationModel.DataTransfer;

namespace Kopuz;

/// <summary>Songs dragged out of any list, so Up next can take them where they are dropped.</summary>
internal static class TrackDrag
{
    private const string TokenProperty = "Kopuz.TrackDragToken";
    private static string? _activeToken;

    public static IReadOnlyList<TrackItem> Items { get; private set; } = [];

    public static bool Active => Items.Count > 0 && _activeToken is not null;

    public static bool IsOwnDrag(DataPackageView? data)
    {
        if (!Active || data is null) return false;
        return data.Properties.TryGetValue(TokenProperty, out var value)
            && value is string token
            && string.Equals(token, _activeToken, StringComparison.Ordinal);
    }

    public static void Clear()
    {
        Items = [];
        _activeToken = null;
    }

    public static void Enable(ListViewBase list)
    {
        list.CanDragItems = true;
        list.DragItemsStarting += (_, args) =>
        {
            Items = args.Items.OfType<TrackItem>().ToList();
            if (Items.Count == 0)
            {
                _activeToken = null;
                return;
            }
            _activeToken = Guid.NewGuid().ToString("N");
            args.Data.Properties[TokenProperty] = _activeToken;
            args.Data.SetText(string.Join(Environment.NewLine, Items.Select(item => $"{item.Artist} - {item.Title}")));
            args.Data.RequestedOperation = DataPackageOperation.Copy;
        };
        list.DragItemsCompleted += (_, _) => Clear();
        list.Unloaded += (_, _) => Clear();
    }
}
