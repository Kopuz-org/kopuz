using System.Runtime.InteropServices;
using System.Text.Json;
using Grpc.Core;
using Kopuz.V1;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Windows.Storage.Pickers;
using WinRT.Interop;

namespace Kopuz;

internal static class Dialogs
{
    private static readonly SemaphoreSlim DialogGate = new(1, 1);

    /// <summary>Whether any modal dialog is currently open through <see cref="ShowAsync"/>.</summary>
    public static bool IsOpen => DialogGate.CurrentCount == 0;

    public static ContentDialog Create(string title, object body, string primary, string close = "Cancel", bool destructive = false)
    {
        var dialog = new ContentDialog
        {
            XamlRoot = Session.XamlRoot,
            RequestedTheme = Session.Window?.RootTheme ?? ElementTheme.Default,
            FlowDirection = WireText.IsRtl ? FlowDirection.RightToLeft : FlowDirection.LeftToRight,
            Title = WireText.T(title),
            Content = body,
            PrimaryButtonText = WireText.T(primary),
            CloseButtonText = WireText.T(close),
            DefaultButton = primary.Length > 0 && !destructive ? ContentDialogButton.Primary : ContentDialogButton.Close,
            Style = (Style)Application.Current.Resources["DefaultContentDialogStyle"],
        };
        if (destructive && primary.Length > 0)
        {
            var danger = new Style(typeof(Button)) { BasedOn = (Style)Application.Current.Resources["AccentButtonStyle"] };
            danger.Setters.Add(new Setter(Control.BackgroundProperty, global::Kopuz.Theme.Brush("SystemFillColorCriticalBrush")));
            danger.Setters.Add(new Setter(Control.BorderBrushProperty, global::Kopuz.Theme.Brush("SystemFillColorCriticalBrush")));
            danger.Setters.Add(new Setter(Control.ForegroundProperty, new SolidColorBrush(Microsoft.UI.Colors.White)));
            dialog.PrimaryButtonStyle = danger;
        }
        global::Kopuz.Theme.ApplyToDialog(dialog);
        dialog.Opened += (_, _) =>
        {
            if (UiText.Active)
            {
                if (!string.IsNullOrEmpty(dialog.PrimaryButtonText))
                    dialog.PrimaryButtonText = UiText.Localize(dialog, "PrimaryButtonText", dialog.PrimaryButtonText);
                if (!string.IsNullOrEmpty(dialog.SecondaryButtonText))
                    dialog.SecondaryButtonText = UiText.Localize(dialog, "SecondaryButtonText", dialog.SecondaryButtonText);
                if (!string.IsNullOrEmpty(dialog.CloseButtonText))
                    dialog.CloseButtonText = UiText.Localize(dialog, "CloseButtonText", dialog.CloseButtonText);
                UiText.Apply(body as DependencyObject);
            }
        };
        return dialog;
    }

    /// <summary>Serializes all ContentDialog opens so concurrent calls never throw WinRT COMException.</summary>
    public static async Task<ContentDialogResult> ShowAsync(ContentDialog dialog)
    {
        if (Session.WindowClosed || Session.XamlRoot is not { } root) return ContentDialogResult.None;
        await DialogGate.WaitAsync();
        try
        {
            if (Session.WindowClosed || Session.XamlRoot is not { } activeRoot) return ContentDialogResult.None;
            dialog.XamlRoot = activeRoot;
            dialog.RequestedTheme = Session.Window.RootTheme;
            dialog.FlowDirection = WireText.IsRtl ? FlowDirection.RightToLeft : FlowDirection.LeftToRight;
            return await dialog.ShowAsync();
        }
        catch (Exception error) when (error is COMException or ArgumentException or OperationCanceledException or ObjectDisposedException)
        {
            return ContentDialogResult.None;
        }
        finally
        {
            DialogGate.Release();
        }
    }

    public static async Task<bool> ConfirmAsync(string title, string message, string action, bool destructive = false)
    {
        var dialog = Create(title, new TextBlock { Text = WireText.T(message), TextWrapping = TextWrapping.Wrap }, action, destructive: destructive);
        dialog.DefaultButton = ContentDialogButton.Close;
        return await ShowAsync(dialog) == ContentDialogResult.Primary;
    }

    public static Task<bool> ConfirmDestructiveAsync(string title, string message, string action) =>
        ConfirmAsync(title, message, action, destructive: true);

    /// <summary>A dialog whose primary button runs <paramref name="save"/>; a returned message keeps it open and shows it.</summary>
    public static async Task<bool> EditAsync(string title, StackPanel body, Func<CancellationToken, Task<string?>> save,
        string button = "Save", Action<ContentDialog>? configure = null)
    {
        var error = new InfoBar { Severity = InfoBarSeverity.Error, IsClosable = false, IsOpen = false };
        AutomationProperties.SetLiveSetting(error, AutomationLiveSetting.Assertive);
        var busy = new ProgressBar { IsIndeterminate = false, Visibility = Visibility.Collapsed };
        var scroller = new ScrollViewer
        {
            HorizontalScrollMode = ScrollMode.Disabled,
            HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled,
            Content = body,
            MaxHeight = 460,
            Padding = new Thickness(0, 0, 12, 0),
        };
        var host = new StackPanel { Spacing = 10, Children = { scroller, busy, error } };
        var dialog = Create(title, host, button);
        configure?.Invoke(dialog);
        var saving = false;
        dialog.Closing += (_, args) =>
        {
            if (saving) args.Cancel = true;
        };
        dialog.PrimaryButtonClick += async (_, args) =>
        {
            var deferral = args.GetDeferral();
            saving = true;
            dialog.IsPrimaryButtonEnabled = false;
            busy.IsIndeterminate = true;
            busy.Visibility = Visibility.Visible;
            error.IsOpen = false;
            try
            {
                var problem = await save(Session.Lifetime);
                args.Cancel = problem is not null;
                error.Message = problem is not null ? WireText.T(problem) : "";
                error.IsOpen = problem is not null;
            }
            catch (RpcException failure)
            {
                args.Cancel = true;
                error.Message = Session.DescribeError(failure);
                error.IsOpen = true;
            }
            catch (Exception failure) when (failure is COMException or IOException or UnauthorizedAccessException or OperationCanceledException or ObjectDisposedException)
            {
                args.Cancel = true;
                error.Message = failure is OperationCanceledException or ObjectDisposedException
                    ? WireText.T("Operation cancelled.")
                    : failure.Message;
                error.IsOpen = true;
            }
            finally
            {
                saving = false;
                busy.IsIndeterminate = false;
                busy.Visibility = Visibility.Collapsed;
                dialog.IsPrimaryButtonEnabled = true;
                deferral.Complete();
            }
        };
        return await ShowAsync(dialog) == ContentDialogResult.Primary;
    }

    public static async Task<string?> AskNameAsync(string title, string header, string initial, string button)
    {
        var box = new TextBox { Header = header, Text = initial, SelectionStart = 0, SelectionLength = initial.Length };
        string? answer = null;
        var body = new StackPanel { Spacing = 12, MinWidth = 340, Children = { box } };
        var saved = await EditAsync(title, body, _ =>
        {
            var value = box.Text.Trim();
            if (value.Length == 0) return Task.FromResult<string?>(WireText.T("This field can't be empty."));
            answer = value;
            return Task.FromResult<string?>(null);
        }, button, dialog => dialog.Opened += (_, _) => box.Focus(FocusState.Programmatic));
        return saved ? answer : null;
    }

    public static async Task<Windows.Storage.StorageFolder?> PickFolderAsync()
    {
        try
        {
            var picker = new FolderPicker { SuggestedStartLocation = PickerLocationId.MusicLibrary };
            InitializeWithWindow.Initialize(picker, WindowNative.GetWindowHandle(Session.Window));
            picker.FileTypeFilter.Add("*");
            return await picker.PickSingleFolderAsync();
        }
        catch (COMException)
        {
            Session.Notify("Windows couldn't open the folder picker.", InfoBarSeverity.Error);
            return null;
        }
    }

    public static async Task<Windows.Storage.StorageFile?> PickImageAsync()
    {
        try
        {
            var picker = new FileOpenPicker { SuggestedStartLocation = PickerLocationId.PicturesLibrary };
            InitializeWithWindow.Initialize(picker, WindowNative.GetWindowHandle(Session.Window));
            foreach (var extension in new[] { ".png", ".jpg", ".jpeg", ".webp" }) picker.FileTypeFilter.Add(extension);
            return await picker.PickSingleFileAsync();
        }
        catch (COMException)
        {
            Session.Notify("Windows couldn't open the file picker.", InfoBarSeverity.Error);
            return null;
        }
    }

    public static Task<IReadOnlyList<Windows.Storage.StorageFile>> PickFilesAsync(params string[] extensions) =>
        PickFilesAsync(PickerLocationId.MusicLibrary, extensions);

    public static async Task<IReadOnlyList<Windows.Storage.StorageFile>> PickFilesAsync(PickerLocationId start, params string[] extensions)
    {
        try
        {
            var picker = new FileOpenPicker { SuggestedStartLocation = start };
            InitializeWithWindow.Initialize(picker, WindowNative.GetWindowHandle(Session.Window));
            foreach (var extension in extensions) picker.FileTypeFilter.Add(extension);
            return await picker.PickMultipleFilesAsync() ?? [];
        }
        catch (COMException)
        {
            Session.Notify("Windows couldn't open the file picker.", InfoBarSeverity.Error);
            return [];
        }
    }

    public static Task<Windows.Storage.StorageFile?> PickSingleFileAsync(params string[] extensions) =>
        PickSingleFileAsync(PickerLocationId.DocumentsLibrary, extensions);

    public static async Task<Windows.Storage.StorageFile?> PickSingleFileAsync(PickerLocationId start, params string[] extensions)
    {
        try
        {
            var picker = new FileOpenPicker { SuggestedStartLocation = start };
            InitializeWithWindow.Initialize(picker, WindowNative.GetWindowHandle(Session.Window));
            foreach (var extension in extensions) picker.FileTypeFilter.Add(extension);
            return await picker.PickSingleFileAsync();
        }
        catch (COMException)
        {
            Session.Notify("Windows couldn't open the file picker.", InfoBarSeverity.Error);
            return null;
        }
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

/// <summary>A form built from the daemon's field specs, with show-when rules, locks, and inline errors.</summary>
internal sealed class SchemaForm
{
    private readonly List<(FieldSpec Spec, StackPanel Row, Func<string> Value, TextBlock Error)> _fields = [];

    public StackPanel Body { get; } = new() { Spacing = 16, MinWidth = 360 };

    /// <summary>Where a folder field browses: this PC by default, or the source's own folders when it can list them.</summary>
    public Func<Task<string?>>? PickFolder { get; set; }

    public SchemaForm(IEnumerable<FieldSpec> specs, IReadOnlyList<SettingLock>? locks = null)
    {
        var activeLocks = locks ?? Session.ConfigView?.Locks;
        foreach (var spec in specs) AddField(spec, activeLocks);
        RefreshVisibility();
    }

    public void ShowProblems(IEnumerable<Problem> problems)
    {
        foreach (var (_, _, _, err) in _fields)
        {
            err.Text = "";
            err.Visibility = Visibility.Collapsed;
        }
        foreach (var problem in problems)
        {
            if (!problem.HasField) continue;
            var match = _fields.FirstOrDefault(item => item.Spec.Key == problem.Field);
            if (match.Error is null) continue;
            var msg = WireText.Render(problem.Label);
            match.Error.Text = match.Error.Text.Length > 0 ? $"{match.Error.Text}\n{msg}" : msg;
            match.Error.Visibility = Visibility.Visible;
        }
    }

    private void AddField(FieldSpec spec, IReadOnlyList<SettingLock>? locks)
    {
        var row = new StackPanel { Spacing = 6 };
        Body.Children.Add(row);
        if (spec.Section is not null)
            row.Children.Add(new TextBlock { Text = WireText.Render(spec.Section), FontWeight = FontWeights.SemiBold, Margin = new Thickness(0, 8, 0, 0) });

        var rawLabel = spec.Label is not null ? WireText.Render(spec.Label) : "";
        var label = (rawLabel.Length > 0 ? rawLabel : spec.Key) + (spec.Required ? " *" : "");
        var kind = spec.Kind?.Tag ?? FieldKindTag.Text;
        var fieldLock = spec.HasConfigKey && locks is not null
            ? locks.FirstOrDefault(entry => entry.Key.ToString().Equals(spec.ConfigKey.Replace("_", ""), StringComparison.OrdinalIgnoreCase)) : null;
        var locked = fieldLock is not null;
        var fieldError = new TextBlock
        {
            Visibility = Visibility.Collapsed,
            TextWrapping = TextWrapping.Wrap,
            Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"],
            Foreground = global::Kopuz.Theme.Brush("SystemFillColorCriticalBrush"),
        };

        switch (kind)
        {
            case FieldKindTag.Note:
                if (rawLabel.Length > 0)
                    row.Children.Add(new TextBlock { Text = rawLabel, TextWrapping = TextWrapping.Wrap });
                _fields.Add((spec, row, () => "", fieldError));
                break;
            case FieldKindTag.Secret:
                var secret = new PasswordBox
                {
                    Header = label,
                    PlaceholderText = WireText.Render(spec.Placeholder),
                    IsEnabled = !locked,
                };
                row.Children.Add(secret);
                _fields.Add((spec, row, () => secret.Password, fieldError));
                break;
            case FieldKindTag.Toggle:
                var toggle = new ToggleSwitch { Header = label, IsOn = spec.Value == "true", IsEnabled = !locked };
                row.Children.Add(toggle);
                _fields.Add((spec, row, () => toggle.IsOn ? "true" : "false", fieldError));
                toggle.Toggled += (_, _) => RefreshVisibility();
                break;
            case FieldKindTag.Radio:
                var radioOptions = spec.Kind!.Options.Where(option => option.Unavailable is null || option.Value == spec.Value)
                    .Select(option => new Choice<string>(WireText.Render(option.Label, option.Value), option.Value)).ToArray();
                var radios = new RadioButtons { Header = label, IsEnabled = !locked };
                foreach (var opt in radioOptions) radios.Items.Add(opt);
                radios.SelectedItem = radioOptions.FirstOrDefault(item => item.Value == spec.Value);
                row.Children.Add(radios);
                _fields.Add((spec, row, () => (radios.SelectedItem as Choice<string>)?.Value ?? spec.Value, fieldError));
                radios.SelectionChanged += (_, _) => RefreshVisibility();
                break;
            case FieldKindTag.Choice when spec.Kind?.Custom != true:
                var choices = spec.Kind!.Options.Where(option => option.Unavailable is null || option.Value == spec.Value)
                    .Select(option => new Choice<string>(WireText.Render(option.Label, option.Value), option.Value)).ToArray();
                var choice = new ComboBox { Header = label, ItemsSource = choices, HorizontalAlignment = HorizontalAlignment.Stretch, IsEnabled = !locked };
                row.Children.Add(choice);
                choice.SelectedItem = choices.FirstOrDefault(item => item.Value == spec.Value);
                _fields.Add((spec, row, () => (choice.SelectedItem as Choice<string>)?.Value ?? spec.Value, fieldError));
                choice.SelectionChanged += (_, _) => RefreshVisibility();
                break;
            case FieldKindTag.Choice:
                // A custom choice keeps its options and also takes a typed value (a storefront code, say).
                var known = spec.Kind!.Options.Where(option => option.Unavailable is null || option.Value == spec.Value)
                    .Select(option => new Choice<string>(WireText.Render(option.Label, option.Value), option.Value)).ToArray();
                var editable = new ComboBox { Header = label, ItemsSource = known, IsEditable = true, HorizontalAlignment = HorizontalAlignment.Stretch, IsEnabled = !locked };
                row.Children.Add(editable);
                if (known.FirstOrDefault(item => item.Value == spec.Value) is { } current) editable.SelectedItem = current;
                else editable.Text = spec.Value;
                _fields.Add((spec, row, () =>
                {
                    var typed = editable.Text.Trim();
                    return known.FirstOrDefault(item => item.ToString() == typed || item.Value == typed)?.Value ?? typed;
                }, fieldError));
                editable.SelectionChanged += (_, _) => RefreshVisibility();
                editable.TextSubmitted += (_, _) => RefreshVisibility();
                editable.LostFocus += (_, _) => RefreshVisibility();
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
                    IsEnabled = !locked,
                };
                if (kind == FieldKindTag.Url)
                {
                    var scope = new InputScope();
                    scope.Names.Add(new InputScopeName(InputScopeNameValue.Url));
                    text.InputScope = scope;
                }
                row.Children.Add(text);
                _fields.Add((spec, row, () => directories ? Dialogs.SerializeDirectories(text.Text) : text.Text, fieldError));
                text.TextChanged += (_, _) => RefreshVisibility();
                if (kind is FieldKindTag.Directory or FieldKindTag.Directories)
                {
                    var browse = new Button { Content = WireText.T(directories ? "Add folder…" : "Browse…"), IsEnabled = !locked };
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
                        catch (Exception error) when (error is COMException or IOException or UnauthorizedAccessException)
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
                Text = WireText.Render(spec.Help),
                TextWrapping = TextWrapping.Wrap,
                IsTextSelectionEnabled = true,
                Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"],
                Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush"),
            });
        if (locked)
            row.Children.Add(new TextBlock
            {
                Text = Session.DescribeLock(fieldLock),
                TextWrapping = TextWrapping.Wrap,
                Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"],
                Foreground = global::Kopuz.Theme.Brush("SystemFillColorCautionBrush"),
            });
        row.Children.Add(fieldError);
    }

    public IEnumerable<FieldValue> Answers(bool secret, bool changesOnly = false)
    {
        foreach (var (spec, row, read, _) in _fields)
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
        foreach (var (spec, row, _, _) in _fields)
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
