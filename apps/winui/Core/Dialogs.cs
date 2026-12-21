using System.Text.Json;
using Grpc.Core;
using Kopuz.V1;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Windows.Storage.Pickers;
using WinRT.Interop;

namespace Kopuz;

internal static class Dialogs
{
    public static ContentDialog Create(string title, object body, string primary, string close = "Cancel")
    {
        var dialog = new ContentDialog
        {
            XamlRoot = Session.XamlRoot,
            Title = WireText.T(title),
            Content = body,
            PrimaryButtonText = WireText.T(primary),
            CloseButtonText = WireText.T(close),
            DefaultButton = primary.Length > 0 ? ContentDialogButton.Primary : ContentDialogButton.Close,
            Style = (Style)Application.Current.Resources["DefaultContentDialogStyle"],
        };
        if (UiText.Active)
            dialog.Opened += (_, _) =>
            {
                dialog.SecondaryButtonText = WireText.T(dialog.SecondaryButtonText);
                dialog.CloseButtonText = WireText.T(dialog.CloseButtonText);
                UiText.Apply(body as DependencyObject);
            };
        return dialog;
    }

    public static async Task<bool> ConfirmAsync(string title, string message, string action)
    {
        var dialog = Create(title, new TextBlock { Text = message, TextWrapping = TextWrapping.Wrap }, action);
        dialog.DefaultButton = ContentDialogButton.Close;
        return await dialog.ShowAsync() == ContentDialogResult.Primary;
    }

    /// <summary>A dialog whose primary button runs <paramref name="save"/>; a returned message keeps it open and shows it.</summary>
    public static async Task<bool> EditAsync(string title, StackPanel body, Func<CancellationToken, Task<string?>> save,
        string button = "Save")
    {
        var error = new InfoBar { Severity = InfoBarSeverity.Error, IsClosable = false, IsOpen = false };
        body.Children.Add(error);
        var dialog = Create(title, new ScrollViewer { HorizontalScrollMode = ScrollMode.Disabled, HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled, Content = body, MaxHeight = 480, Padding = new Thickness(0, 0, 16, 0) }, button);
        dialog.PrimaryButtonClick += async (_, args) =>
        {
            var deferral = args.GetDeferral();
            dialog.IsPrimaryButtonEnabled = false;
            error.IsOpen = false;
            try
            {
                var problem = await save(Session.Lifetime);
                args.Cancel = problem is not null;
                error.Message = problem ?? "";
                error.IsOpen = problem is not null;
            }
            catch (RpcException failure)
            {
                args.Cancel = true;
                error.Message = failure.Status.Detail;
                error.IsOpen = true;
            }
            finally
            {
                dialog.IsPrimaryButtonEnabled = true;
                deferral.Complete();
            }
        };
        return await dialog.ShowAsync() == ContentDialogResult.Primary;
    }

    public static async Task<string?> AskNameAsync(string title, string header, string initial, string button)
    {
        var box = new TextBox { Header = header, Text = initial, SelectionStart = 0, SelectionLength = initial.Length };
        string? answer = null;
        var body = new StackPanel { Spacing = 12, MinWidth = 360, Children = { box } };
        var saved = await EditAsync(title, body, token =>
        {
            var value = box.Text.Trim();
            if (value.Length == 0) return Task.FromResult<string?>($"Enter a {header.ToLowerInvariant()}.");
            answer = value;
            return Task.FromResult<string?>(null);
        }, button);
        return saved ? answer : null;
    }

    public static async Task<Windows.Storage.StorageFolder?> PickFolderAsync()
    {
        var picker = new FolderPicker { SuggestedStartLocation = PickerLocationId.MusicLibrary };
        InitializeWithWindow.Initialize(picker, WindowNative.GetWindowHandle(Session.Window));
        picker.FileTypeFilter.Add("*");
        return await picker.PickSingleFolderAsync();
    }

    public static async Task<Windows.Storage.StorageFile?> PickImageAsync()
    {
        var picker = new FileOpenPicker { SuggestedStartLocation = PickerLocationId.PicturesLibrary };
        InitializeWithWindow.Initialize(picker, WindowNative.GetWindowHandle(Session.Window));
        foreach (var extension in new[] { ".png", ".jpg", ".jpeg", ".webp" }) picker.FileTypeFilter.Add(extension);
        return await picker.PickSingleFileAsync();
    }

    public static string[] FolderLines(string text) =>
        text.Split(['\r', '\n'], StringSplitOptions.TrimEntries | StringSplitOptions.RemoveEmptyEntries);

    public static string DisplayDirectories(string json)
    {
        if (json.Length == 0) return "";
        try { return string.Join(Environment.NewLine, JsonSerializer.Deserialize<string[]>(json) ?? []); }
        catch (JsonException) { return json; }
    }

    public static string SerializeDirectories(string text) => JsonSerializer.Serialize(FolderLines(text));
}

/// <summary>A form built from the daemon's field specs, with show-when rules, read back as field values.</summary>
internal sealed class SchemaForm
{
    private readonly List<(FieldSpec Spec, StackPanel Row, Func<string> Value)> _fields = [];

    public StackPanel Body { get; } = new() { Spacing = 16, MinWidth = 380 };

    /// <summary>Where a folder field browses: this PC by default, or the source's own folders when it can list them.</summary>
    public Func<Task<string?>>? PickFolder { get; set; }

    public SchemaForm(IEnumerable<FieldSpec> specs)
    {
        foreach (var spec in specs) AddField(spec);
        RefreshVisibility();
    }

    private void AddField(FieldSpec spec)
    {
        var row = new StackPanel { Spacing = 6 };
        Body.Children.Add(row);
        if (spec.Section is not null)
            row.Children.Add(new TextBlock { Text = WireText.Render(spec.Section), FontWeight = FontWeights.SemiBold, Margin = new Thickness(0, 8, 0, 0) });
        var label = WireText.Render(spec.Label, spec.Key) + (spec.Required ? " *" : "");
        var kind = spec.Kind?.Tag ?? FieldKindTag.Text;
        switch (kind)
        {
            case FieldKindTag.Note:
                row.Children.Add(new TextBlock { Text = label, TextWrapping = TextWrapping.Wrap });
                _fields.Add((spec, row, () => ""));
                break;
            case FieldKindTag.Secret:
                var secret = new PasswordBox { Header = label, PlaceholderText = WireText.Render(spec.Placeholder) };
                row.Children.Add(secret);
                _fields.Add((spec, row, () => secret.Password));
                break;
            case FieldKindTag.Toggle:
                var toggle = new ToggleSwitch { Header = label, IsOn = spec.Value == "true" };
                row.Children.Add(toggle);
                _fields.Add((spec, row, () => toggle.IsOn ? "true" : "false"));
                toggle.Toggled += (_, _) => RefreshVisibility();
                break;
            case FieldKindTag.Radio:
            case FieldKindTag.Choice when spec.Kind?.Custom != true:
                var choices = spec.Kind!.Options.Where(option => option.Unavailable is null || option.Value == spec.Value)
                    .Select(option => new Choice<string>(WireText.Render(option.Label, option.Value), option.Value)).ToArray();
                var choice = new ComboBox { Header = label, ItemsSource = choices, HorizontalAlignment = HorizontalAlignment.Stretch };
                row.Children.Add(choice);
                choice.SelectedItem = choices.FirstOrDefault(item => item.Value == spec.Value);
                _fields.Add((spec, row, () => (choice.SelectedItem as Choice<string>)?.Value ?? spec.Value));
                choice.SelectionChanged += (_, _) => RefreshVisibility();
                break;
            case FieldKindTag.Choice:
                // A custom choice keeps its options and also takes a typed value (a storefront code, say).
                var known = spec.Kind!.Options.Where(option => option.Unavailable is null || option.Value == spec.Value)
                    .Select(option => new Choice<string>(WireText.Render(option.Label, option.Value), option.Value)).ToArray();
                var editable = new ComboBox { Header = label, ItemsSource = known, IsEditable = true, HorizontalAlignment = HorizontalAlignment.Stretch };
                row.Children.Add(editable);
                if (known.FirstOrDefault(item => item.Value == spec.Value) is { } current) editable.SelectedItem = current;
                else editable.Text = spec.Value;
                _fields.Add((spec, row, () =>
                {
                    var typed = editable.Text.Trim();
                    // Picking an option shows its label in the box; send the option's value for it.
                    return known.FirstOrDefault(item => item.ToString() == typed || item.Value == typed)?.Value ?? typed;
                }));
                editable.SelectionChanged += (_, _) => RefreshVisibility();
                break;
            default:
                var directories = kind == FieldKindTag.Directories;
                var text = new TextBox
                {
                    Header = label,
                    PlaceholderText = WireText.Render(spec.Placeholder),
                    Text = directories ? Dialogs.DisplayDirectories(spec.Value) : spec.Value,
                    AcceptsReturn = directories,
                    TextWrapping = directories ? TextWrapping.Wrap : TextWrapping.NoWrap,
                };
                row.Children.Add(text);
                _fields.Add((spec, row, () => directories ? Dialogs.SerializeDirectories(text.Text) : text.Text));
                text.TextChanged += (_, _) => RefreshVisibility();
                if (kind is FieldKindTag.Directory or FieldKindTag.Directories)
                {
                    var browse = new Button { Content = directories ? "Add folder…" : "Browse…" };
                    browse.Click += async (_, _) =>
                    {
                        try
                        {
                            var picked = PickFolder is { } pick ? await pick() : (await Dialogs.PickFolderAsync())?.Path;
                            if (picked is null) return;
                            var comparer = PickFolder is not null ? StringComparer.Ordinal : StringComparer.OrdinalIgnoreCase;
                            if (!directories) text.Text = picked;
                            else if (!Dialogs.FolderLines(text.Text).Contains(picked, comparer))
                                text.Text = string.Join(Environment.NewLine, Dialogs.FolderLines(text.Text).Append(picked));
                        }
                        catch (System.Runtime.InteropServices.COMException error)
                        {
                            Session.Notify(error.Message, InfoBarSeverity.Error);
                        }
                    };
                    row.Children.Add(browse);
                }
                break;
        }
        if (spec.Help is not null)
            row.Children.Add(new TextBlock
            {
                Text = WireText.Render(spec.Help), TextWrapping = TextWrapping.Wrap,
                Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"],
                Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush"),
            });
    }

    public IEnumerable<FieldValue> Answers(bool secret, bool changesOnly = false)
    {
        foreach (var (spec, row, read) in _fields)
        {
            if (spec.Kind?.Tag == FieldKindTag.Note || (spec.Kind?.Tag == FieldKindTag.Secret) != secret ||
                row.Visibility == Visibility.Collapsed) continue;
            var value = read();
            var original = spec.Kind?.Tag == FieldKindTag.Directories
                ? Dialogs.SerializeDirectories(Dialogs.DisplayDirectories(spec.Value)) : spec.Value;
            if ((!secret || value.Length > 0) && (!changesOnly || value != original))
                yield return new FieldValue { Key = spec.Key, Value = value };
        }
    }

    private void RefreshVisibility()
    {
        foreach (var (spec, row, _) in _fields)
        {
            var predicate = spec.ShowWhen;
            row.Visibility = predicate is null || _fields.Any(field => field.Spec.Key == predicate.Key && field.Value() == predicate.Value)
                ? Visibility.Visible : Visibility.Collapsed;
        }
    }
}

public sealed record Choice<T>(string Label, T Value)
{
    public override string ToString() => Label;
}
