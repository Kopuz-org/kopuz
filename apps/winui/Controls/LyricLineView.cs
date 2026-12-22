using System.ComponentModel;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Documents;

namespace Kopuz.Controls;

/// <summary>
/// One lyric line: its words light up as they are sung where the source times them, background vocals sit dimmer and
/// smaller, the other voice of a duet sits on the right, and the romanized reading follows underneath.
/// </summary>
public sealed class LyricLineView : StackPanel
{
    private readonly TextBlock _text = new() { TextWrapping = TextWrapping.WrapWholeWords, FontWeight = FontWeights.SemiBold };
    private readonly TextBlock _romanized = new() { TextWrapping = TextWrapping.WrapWholeWords, Visibility = Visibility.Collapsed };
    private readonly List<(Run Run, ulong Start)> _runs = [];
    private LyricItem? _item;

    public LyricLineView()
    {
        Spacing = 2;
        Children.Add(_text);
        Children.Add(_romanized);
        DataContextChanged += (_, args) => Bind(args.NewValue as LyricItem);
        // Brushes are resolved once per paint, so a theme or palette change repaints with the new ones.
        Loaded += (_, _) => global::Kopuz.Theme.Changed += Paint;
        Unloaded += (_, _) => global::Kopuz.Theme.Changed -= Paint;
        ActualThemeChanged += (_, _) => Paint();
    }

    private void Bind(LyricItem? item)
    {
        if (_item is not null) _item.PropertyChanged -= OnChanged;
        _item = item;
        _text.Inlines.Clear();
        _runs.Clear();
        if (item is null) return;
        item.PropertyChanged += OnChanged;
        var line = item.Line;
        _text.FontSize = item.Size;
        _text.FontStyle = line.Background ? Windows.UI.Text.FontStyle.Italic : Windows.UI.Text.FontStyle.Normal;
        HorizontalAlignment = line.OppositeTurn ? HorizontalAlignment.Right : HorizontalAlignment.Left;
        _text.TextAlignment = _romanized.TextAlignment = line.OppositeTurn ? TextAlignment.Right : TextAlignment.Left;
        Margin = line.OppositeTurn
            ? new Thickness(0, 0, line.Background ? 16 : 0, 0)
            : new Thickness(line.Background ? 16 : 0, 0, 0, 0);
        if (line.Chunks.Count > 1)
        {
            foreach (var chunk in line.Chunks)
            {
                var run = new Run { Text = chunk.Text };
                _text.Inlines.Add(run);
                _runs.Add((run, chunk.StartMs));
            }
        }
        else
        {
            _text.Inlines.Add(new Run { Text = item.Text });
        }
        _romanized.Text = item.Romanized ?? "";
        _romanized.FontSize = Math.Max(12, item.Size * .62);
        _romanized.Visibility = item.Romanized is null ? Visibility.Collapsed : Visibility.Visible;
        Paint();
    }

    private void OnChanged(object? sender, PropertyChangedEventArgs args) => Paint();

    private void Paint()
    {
        if (_item is null) return;
        // The now-playing view is dark whatever the window is, so resolve for this element's own theme.
        var dark = ActualTheme == ElementTheme.Dark;
        var lit = global::Kopuz.Theme.Brush("TextFillColorPrimaryBrush", dark);
        var dim = global::Kopuz.Theme.Brush("TextFillColorTertiaryBrush", dark);
        var baseOpacity = _item.Line.Background ? .75 : 1;
        Opacity = (_item.Current ? 1 : _item.Past ? .45 : .6) * baseOpacity;
        _romanized.Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush", dark);
        if (_item.Interlude && _item.Current && _item.End is { } end && end > _item.Line.StartMs)
        {
            var share = Math.Clamp((double)(_item.Position - (long)_item.Line.StartMs) / (end - _item.Line.StartMs), 0, 1);
            _text.Foreground = lit;
            _text.Opacity = .35 + .65 * share;
            return;
        }
        _text.Opacity = 1;
        if (_runs.Count == 0 || !_item.Current)
        {
            _text.Foreground = lit;
            foreach (var (run, _) in _runs) run.Foreground = lit;
            return;
        }
        foreach (var (run, start) in _runs) run.Foreground = (long)start <= _item.Position ? lit : dim;
    }
}
