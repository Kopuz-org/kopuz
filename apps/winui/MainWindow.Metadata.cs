using Google.Protobuf;
using Grpc.Core;
using Kopuz.V1;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Windows.Storage;
using Windows.Storage.Pickers;
using WinRT.Interop;

namespace Kopuz;

public sealed partial class MainWindow
{
    private async Task EditMetadataAsync(TrackInfo track)
    {
        var title = new TextBox { Header = "Title", Text = track.Title };
        var artist = new TextBox { Header = "Artist", Text = track.Artist };
        var album = new TextBox { Header = "Album", Text = track.Album };
        var number = TrackNumber("Track number", track.HasTrackNumber ? track.TrackNumber : null);
        var disc = TrackNumber("Disc number", track.HasDiscNumber ? track.DiscNumber : null);
        var cover = new TextBlock { Text = track.Artwork is null ? "No current cover" : "Current cover", TextWrapping = TextWrapping.Wrap };
        var choose = new Button { Content = "Choose cover…" };
        var remove = new Button { Content = "Remove cover", IsEnabled = track.Artwork is not null };
        StorageFile? file = null;
        var removeCover = false;
        choose.Click += async (_, _) =>
        {
            var picker = new FileOpenPicker();
            InitializeWithWindow.Initialize(picker, WindowNative.GetWindowHandle(this));
            foreach (var extension in new[] { ".png", ".jpg", ".jpeg", ".webp" }) picker.FileTypeFilter.Add(extension);
            try
            {
                var selected = await picker.PickSingleFileAsync();
                if (selected is null) return;
                file = selected;
                removeCover = false;
                remove.IsEnabled = true;
                cover.Text = file.Name;
            }
            catch (System.Runtime.InteropServices.COMException error)
            {
                cover.Text = error.Message;
            }
        };
        remove.Click += (_, _) =>
        {
            file = null;
            removeCover = track.Artwork is not null;
            cover.Text = removeCover ? "Cover will be removed" : "No current cover";
            remove.IsEnabled = false;
        };
        var covers = new StackPanel { Spacing = 8, Orientation = Orientation.Horizontal, Children = { choose, remove } };
        var body = new StackPanel { Spacing = 12, Children = { title, artist, album, number, disc, cover, covers } };
        var saved = await EditDialogAsync("Edit track details", body, async token =>
        {
            if (!ValidTrackNumber(number.Value) || !ValidTrackNumber(disc.Value)) return "Enter whole track and disc numbers.";
            var patch = new TrackMetadataPatch { Key = track.Key };
            if (title.Text != track.Title) patch.Title = title.Text;
            if (artist.Text != track.Artist) patch.Artist = artist.Text;
            if (album.Text != track.Album) patch.Album = album.Text;
            if (double.IsNaN(number.Value)) patch.UnsetTrackNumber = track.HasTrackNumber;
            else if (!track.HasTrackNumber || number.Value != track.TrackNumber) patch.TrackNumber = (uint)number.Value;
            if (double.IsNaN(disc.Value)) patch.UnsetDiscNumber = track.HasDiscNumber;
            else if (!track.HasDiscNumber || disc.Value != track.DiscNumber) patch.DiscNumber = (uint)disc.Value;
            if (file is { } selected)
            {
                try
                {
                    using var stream = await selected.OpenStreamForReadAsync();
                    if (stream.Length is 0 or > 32 * 1024 * 1024) return "Choose a cover image no larger than 32 MiB.";
                    var bytes = new byte[(int)stream.Length];
                    await stream.ReadExactlyAsync(bytes, token);
                    patch.Cover = new ArtworkChange { Set = ByteString.CopyFrom(bytes) };
                }
                catch (Exception error) when (error is IOException or UnauthorizedAccessException)
                {
                    return error.Message;
                }
            }
            else if (removeCover) patch.Cover = new ArtworkChange { Remove = new Unit() };
            if (patch.HasTitle || patch.HasArtist || patch.HasAlbum || patch.HasDiscNumber || patch.HasTrackNumber ||
                patch.UnsetDiscNumber || patch.UnsetTrackNumber || patch.Cover is not null)
                await Daemon.Api.UpdateTrackMetadataAsync(patch, cancellationToken: token);
            return null;
        }, "Save");
        if (saved && !_lifetime.IsCancellationRequested) await LoadPageAsync();
    }

    private static NumberBox TrackNumber(string label, uint? value) => new()
    {
        Header = label, Minimum = 0, Maximum = uint.MaxValue, Value = value is uint number ? number : double.NaN,
        SpinButtonPlacementMode = NumberBoxSpinButtonPlacementMode.Inline,
    };

    private static bool ValidTrackNumber(double value) =>
        double.IsNaN(value) || value >= 0 && value <= uint.MaxValue && value == Math.Truncate(value);
}
