using System.Text.Json;
using Grpc.Core;
using Kopuz.V1;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Windows.Storage.Pickers;
using WinRT.Interop;

namespace Kopuz;

public sealed partial class MainWindow
{
    private void OnOpenSources(object sender, RoutedEventArgs args) => Navigate(NavigationRoute("Sources"));

    private async void OnAddMusicFolder(object sender, RoutedEventArgs args)
    {
        if (!Daemon.Connected) return;
        var action = (Control)sender;
        action.IsEnabled = false;
        try
        {
            var services = await Daemon.Api.GetServicesAsync(new GetServicesRequest(), cancellationToken: _lifetime.Token);
            var service = services.Services.FirstOrDefault(item => item.Id == "folders");
            var field = service?.Fields.FirstOrDefault(spec => spec.Kind?.Tag == FieldKindTag.Directories);
            if (service is null || field is null)
            {
                ShowNotice("This daemon does not offer a music folder source.", InfoBarSeverity.Warning);
                return;
            }
            var folder = await PickMusicFolderAsync();
            if (folder is null) return;
            var draft = new SourceDraft { Service = service.Id, Name = folder.Name };
            draft.Values.Add(new FieldValue { Key = field.Key, Value = JsonSerializer.Serialize(new[] { folder.Path }) });
            var source = await Daemon.Api.UpsertSourceAsync(draft, cancellationToken: _lifetime.Token);
            if (!source.Active)
                await Daemon.Api.SelectSourceAsync(new SourceId { Id = source.Id }, cancellationToken: _lifetime.Token);
            await RefreshCatalogAsync();
        }
        catch (RpcException error)
        {
            ShowError(error);
        }
        catch (System.Runtime.InteropServices.COMException error)
        {
            ShowNotice(error.Message, InfoBarSeverity.Error);
        }
        finally
        {
            action.IsEnabled = Daemon.Connected;
        }
    }

    private static MusicRow SourceRow(SourceInfo source)
    {
        var service = WireText.Render(source.Service?.Name);
        var detail = source.Active ? service.Length > 0 ? $"Current source · {service}" : "Current source" : service;
        return new MusicRow(source.Name, detail, "\uE8B7", Value: source);
    }

    private async Task AddSourceAsync(bool selectAfterSaving = false)
    {
        try
        {
            var services = await Daemon.Api.GetServicesAsync(new GetServicesRequest(), cancellationToken: _lifetime.Token);
            var choices = services.Services.Select(service => new ServiceChoice(service)).ToArray();
            var picker = new ComboBox
            {
                Header = "Music service", ItemsSource = choices, SelectedIndex = choices.Length > 0 ? 0 : -1,
                HorizontalAlignment = HorizontalAlignment.Stretch,
            };
            var dialog = SourceDialog("Add a music source", picker, "Continue");
            dialog.IsPrimaryButtonEnabled = choices.Length > 0;
            if (await dialog.ShowAsync() != ContentDialogResult.Primary || picker.SelectedItem is not ServiceChoice selected)
                return;

            var name = new TextBox { Header = "Source name", Text = selected.ToString() };
            var fields = BuildFields(selected.Service.Fields);
            fields.Body.Children.Insert(0, name);
            SourceInfo? created = null;
            await EditSourceDialogAsync("Add music source", fields, async token =>
            {
                var draft = new SourceDraft { Name = name.Text.Trim(), Service = selected.Service.Id };
                draft.Values.AddRange(fields.Answers(secret: false));
                draft.Secrets.AddRange(fields.Answers(secret: true));
                var check = await Daemon.Api.CheckSourceDraftAsync(draft, cancellationToken: token);
                if (check.Problems.Count > 0)
                {
                    return string.Join("\n", check.Problems.Select(problem => WireText.Render(problem.Label, "Check the source settings.")));
                }
                created = await Daemon.Api.UpsertSourceAsync(draft, cancellationToken: token);
                return null;
            });
            if (selectAfterSaving && created is { Active: false })
            {
                await Daemon.Api.SelectSourceAsync(new SourceId { Id = created.Id }, cancellationToken: _lifetime.Token);
                await RefreshCatalogAsync();
            }
        }
        catch (RpcException error)
        {
            ShowError(error);
        }
    }

    private async Task ShowSourceAsync(SourceInfo source)
    {
        var options = new StackPanel { Spacing = 10 };
        if (source.Detail.Length > 0) options.Children.Add(new TextBlock { Text = source.Detail, TextWrapping = TextWrapping.Wrap });
        var detail = new TextBlock { TextWrapping = TextWrapping.Wrap };
        var dialog = SourceDialog(source.Name, options, source.Active ? "" : "Use this source");
        var edit = new Button { Content = "Configure source" };
        var check = new Button { Content = "Test connection" };
        var signIn = new Button { Content = "Sign in" };
        var selected = "";
        edit.Click += (_, _) => { selected = "edit"; dialog.Hide(); };
        signIn.Click += (_, _) => { selected = "sign-in"; dialog.Hide(); };
        check.Click += async (_, _) =>
        {
            check.IsEnabled = false;
            detail.Text = "Testing connection…";
            try
            {
                var report = await Daemon.Api.TestSourceConnectionAsync(new SourceId { Id = source.Id }, cancellationToken: _lifetime.Token);
                detail.Text = report.Checks.Count == 0 ? "No connection checks available." :
                    string.Join("\n", report.Checks.Select(result => $"{result.Step}: {result.Detail}"));
            }
            catch (RpcException error)
            {
                detail.Text = error.Status.Detail;
            }
            finally
            {
                check.IsEnabled = true;
            }
        };
        if (source.Settings.Count > 0) options.Children.Add(edit);
        options.Children.Add(check);
        var signInKind = source.Authenticated ? source.Reauth : source.SignIn;
        if (signInKind is SignInKind.Password or SignInKind.Browser) options.Children.Add(signIn);
        options.Children.Add(detail);

        try
        {
            var result = await dialog.ShowAsync();
            if (result == ContentDialogResult.Primary)
            {
                await Daemon.Api.SelectSourceAsync(new SourceId { Id = source.Id }, cancellationToken: _lifetime.Token);
                await RefreshCatalogAsync();
            }
            else if (selected == "edit")
            {
                var fields = BuildFields(source.Settings.Where(field => field.Kind?.Tag != FieldKindTag.Secret));
                await EditSourceDialogAsync($"Configure {source.Name}", fields, async token =>
                {
                    var values = new SetSourceSettingsRequest { Id = source.Id };
                    values.Values.AddRange(fields.Answers(secret: false, changesOnly: true));
                    if (values.Values.Count > 0) await Daemon.Api.SetSourceSettingsAsync(values, cancellationToken: token);
                    return null;
                });
            }
            else if (selected == "sign-in")
            {
                await SignInAsync(source, signInKind);
            }
        }
        catch (RpcException error)
        {
            ShowError(error);
        }
    }

    private async Task SignInAsync(SourceInfo source, SignInKind signIn)
    {
        if (signIn == SignInKind.Browser)
        {
            await Daemon.Api.AuthenticateSourceAsync(new SourceId { Id = source.Id }, cancellationToken: _lifetime.Token);
            await RefreshCatalogAsync();
            return;
        }

        var user = new TextBox { Header = "Username" };
        var password = new PasswordBox { Header = "Password" };
        var fields = new SourceFields();
        fields.Body.Children.Add(user);
        fields.Body.Children.Add(password);
        await EditSourceDialogAsync($"Sign in to {source.Name}", fields, async token =>
        {
            await Daemon.Api.LoginSourceAsync(new SourceLoginRequest
            {
                ServerId = source.Id, Username = user.Text, Password = password.Password,
            }, cancellationToken: token);
            return null;
        }, "Sign in");
        password.Password = "";
    }

    private ContentDialog SourceDialog(string title, FrameworkElement body, string primary) => new()
    {
        XamlRoot = Shell.XamlRoot, Title = title, Content = body,
        PrimaryButtonText = primary, CloseButtonText = "Cancel",
        DefaultButton = primary.Length > 0 ? ContentDialogButton.Primary : ContentDialogButton.Close,
    };

    private async Task EditSourceDialogAsync(string title, SourceFields fields,
        Func<CancellationToken, Task<string?>> save, string button = "Save")
    {
        if (await EditDialogAsync(title, fields.Body, save, button)) await RefreshCatalogAsync();
    }

    private async Task<bool> EditDialogAsync(string title, StackPanel body,
        Func<CancellationToken, Task<string?>> save, string button)
    {
        var errorLabel = new TextBlock { TextWrapping = TextWrapping.Wrap };
        body.Children.Add(errorLabel);
        var dialog = SourceDialog(title, new ScrollViewer { Content = body, MaxHeight = 440 }, button);
        dialog.PrimaryButtonClick += async (_, args) =>
        {
            var deferral = args.GetDeferral();
            dialog.IsPrimaryButtonEnabled = false;
            errorLabel.Text = "";
            try
            {
                var error = await save(_lifetime.Token);
                args.Cancel = error is not null;
                errorLabel.Text = error ?? "";
            }
            catch (RpcException error)
            {
                args.Cancel = true;
                errorLabel.Text = error.Status.Detail;
            }
            finally
            {
                dialog.IsPrimaryButtonEnabled = true;
                deferral.Complete();
            }
        };
        return await dialog.ShowAsync() == ContentDialogResult.Primary;
    }

    private SourceFields BuildFields(IEnumerable<FieldSpec> specs)
    {
        var fields = new SourceFields();
        foreach (var spec in specs)
        {
            var row = new StackPanel { Spacing = 6 };
            fields.Body.Children.Add(row);
            if (spec.Section is not null) row.Children.Add(new TextBlock { Text = WireText.Render(spec.Section), FontWeight = Microsoft.UI.Text.FontWeights.SemiBold });
            var label = WireText.Render(spec.Label, spec.Key) + (spec.Required ? " *" : "");
            var kind = spec.Kind?.Tag ?? FieldKindTag.Text;
            switch (kind)
            {
                case FieldKindTag.Note:
                    row.Children.Add(new TextBlock { Text = label, TextWrapping = TextWrapping.Wrap });
                    fields.Add(spec, row, () => "");
                    break;
                case FieldKindTag.Secret:
                    var secret = new PasswordBox { Header = label, PlaceholderText = WireText.Render(spec.Placeholder) };
                    row.Children.Add(secret);
                    fields.Add(spec, row, () => secret.Password);
                    break;
                case FieldKindTag.Toggle:
                    var toggle = new ToggleSwitch { Header = label, IsOn = spec.Value == "true" };
                    row.Children.Add(toggle);
                    fields.Add(spec, row, () => toggle.IsOn ? "true" : "false");
                    toggle.Toggled += (_, _) => fields.RefreshVisibility();
                    break;
                case FieldKindTag.Radio:
                case FieldKindTag.Choice when spec.Kind?.Custom != true:
                    var choices = spec.Kind!.Options.Where(option => option.Unavailable is null || option.Value == spec.Value)
                        .Select(option => new FieldChoice(option)).ToArray();
                    var choice = new ComboBox { Header = label, ItemsSource = choices, HorizontalAlignment = HorizontalAlignment.Stretch };
                    row.Children.Add(choice);
                    choice.SelectedItem = choices.FirstOrDefault(item => item.Option.Value == spec.Value);
                    fields.Add(spec, row, () => (choice.SelectedItem as FieldChoice)?.Option.Value ?? spec.Value);
                    choice.SelectionChanged += (_, _) => fields.RefreshVisibility();
                    break;
                default:
                    var directories = kind == FieldKindTag.Directories;
                    var text = new TextBox
                    {
                        Header = label, PlaceholderText = WireText.Render(spec.Placeholder),
                        Text = directories ? DisplayDirectories(spec.Value) : spec.Value,
                        AcceptsReturn = directories, TextWrapping = directories ? TextWrapping.Wrap : TextWrapping.NoWrap,
                    };
                    row.Children.Add(text);
                    fields.Add(spec, row, () => directories ? SerializeDirectories(text.Text) : text.Text);
                    text.TextChanged += (_, _) => fields.RefreshVisibility();
                    if (kind is FieldKindTag.Directory or FieldKindTag.Directories)
                    {
                        var browse = new Button { Content = directories ? "Add folder…" : "Browse…" };
                        browse.Click += async (_, _) => await BrowseFolderAsync(text, directories);
                        row.Children.Add(browse);
                    }
                    break;
            }
            if (spec.Help is not null)
                row.Children.Add(new TextBlock { Text = WireText.Render(spec.Help), TextWrapping = TextWrapping.Wrap, Opacity = .7 });
        }
        fields.RefreshVisibility();
        return fields;
    }

    private async Task BrowseFolderAsync(TextBox target, bool append)
    {
        try
        {
            var folder = await PickMusicFolderAsync();
            if (folder is null) return;
            if (!append) target.Text = folder.Path;
            else if (!FolderLines(target.Text).Contains(folder.Path, StringComparer.OrdinalIgnoreCase))
                target.Text = string.Join(Environment.NewLine, FolderLines(target.Text).Append(folder.Path));
        }
        catch (System.Runtime.InteropServices.COMException error)
        {
            ShowNotice(error.Message, InfoBarSeverity.Error);
        }
    }

    private async Task<Windows.Storage.StorageFolder?> PickMusicFolderAsync()
    {
        var picker = new FolderPicker { SuggestedStartLocation = PickerLocationId.MusicLibrary };
        InitializeWithWindow.Initialize(picker, WindowNative.GetWindowHandle(this));
        picker.FileTypeFilter.Add("*");
        return await picker.PickSingleFolderAsync();
    }

    private static string[] FolderLines(string text) =>
        text.Split(['\r', '\n'], StringSplitOptions.TrimEntries | StringSplitOptions.RemoveEmptyEntries);

    private static string DisplayDirectories(string json)
    {
        if (json.Length == 0) return "";
        try { return string.Join(Environment.NewLine, JsonSerializer.Deserialize<string[]>(json) ?? []); }
        catch (JsonException) { return json; }
    }

    private static string SerializeDirectories(string text) => JsonSerializer.Serialize(FolderLines(text));

    private void ShowNotice(string message, InfoBarSeverity severity = InfoBarSeverity.Informational)
    {
        PlaybackError.Severity = severity;
        PlaybackError.Message = message;
        PlaybackError.IsOpen = true;
    }

    private void ShowError(RpcException error)
    {
        if (error.StatusCode != StatusCode.Cancelled) ShowNotice(error.Status.Detail, InfoBarSeverity.Error);
    }

    private sealed record ServiceChoice(ServiceInfo Service)
    {
        public override string ToString() => WireText.Render(Service.Name, Service.Id);
    }

    private sealed record FieldChoice(ChoiceOption Option)
    {
        public override string ToString() => WireText.Render(Option.Label, Option.Value);
    }

    private sealed class SourceFields
    {
        private readonly List<(FieldSpec Spec, StackPanel Row, Func<string> Value)> _fields = [];
        public StackPanel Body { get; } = new() { Spacing = 16 };

        public void Add(FieldSpec spec, StackPanel row, Func<string> read) => _fields.Add((spec, row, read));

        public IEnumerable<FieldValue> Answers(bool secret, bool changesOnly = false)
        {
            foreach (var (spec, row, read) in _fields)
            {
                if (spec.Kind?.Tag == FieldKindTag.Note || (spec.Kind?.Tag == FieldKindTag.Secret) != secret ||
                    row.Visibility == Visibility.Collapsed) continue;
                var value = read();
                var original = spec.Kind?.Tag == FieldKindTag.Directories ? SerializeDirectories(DisplayDirectories(spec.Value)) : spec.Value;
                if ((!secret || value.Length > 0) && (!changesOnly || value != original))
                    yield return new FieldValue { Key = spec.Key, Value = value };
            }
        }

        public void RefreshVisibility()
        {
            foreach (var (spec, row, _) in _fields)
            {
                var predicate = spec.ShowWhen;
                row.Visibility = predicate is null || _fields.Any(field => field.Spec.Key == predicate.Key && field.Value() == predicate.Value)
                    ? Visibility.Visible : Visibility.Collapsed;
            }
        }
    }
}
