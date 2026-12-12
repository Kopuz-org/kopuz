using Microsoft.UI.Xaml.Controls;

namespace Kopuz;

/// <summary>Songs dragged out of any list, so Up next can take them where they are dropped.</summary>
internal static class TrackDrag
{
    public static IReadOnlyList<TrackItem> Items { get; private set; } = [];

    public static bool Active => Items.Count > 0;

    public static void Enable(ListViewBase list)
    {
        list.CanDragItems = true;
        list.DragItemsStarting += (_, args) =>
        {
            Items = args.Items.OfType<TrackItem>().ToList();
            if (Items.Count == 0) return;
            args.Data.SetText(string.Join(Environment.NewLine, Items.Select(item => $"{item.Artist} - {item.Title}")));
            args.Data.RequestedOperation = Windows.ApplicationModel.DataTransfer.DataPackageOperation.Copy;
        };
        list.DragItemsCompleted += (_, _) => Items = [];
    }
}
