using Grpc.Core;
using Kopuz.V1;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Kopuz.Pages;

/// <summary>Where the music comes from: each source as a card with its state and commands, and adding new ones.</summary>
public sealed partial class SourcesPage : KopuzPage
{
    private readonly StackPanel _list = new() { Spacing = 8 };
    private readonly ContentPresenter _state = new();

    public SourcesPage()
    {
        Loaded += (_, _) => Shown = this;
        Unloaded += (_, _) => { if (Shown == this) Shown = null; };
        var title = new TextBlock { Text = WireText.T("Music sources"), Style = (Style)Application.Current.Resources["PageTitle"] };
        var subtitle = new TextBlock
        {
            Text = "Kopuz plays from one source at a time: a folder on this PC, your own server, or a streaming service.",
            Style = (Style)Application.Current.Resources["Secondary"], TextWrapping = TextWrapping.Wrap,
        };
        var addFolder = Command("Add a music folder", "", () => _ = Actions.AddMusicFolderAsync(), accent: true);
        var addService = Command("Connect a service…", "", () => _ = AddSourceAsync());
        var commands = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Margin = new Thickness(0, 8, 0, 8), Children = { addFolder, addService } };
        Content = Column(new StackPanel
        {
            Spacing = 8, Padding = new Thickness(36, 28, 36, 40),
            Children = { title, subtitle, commands, _list, _state },
        });
    }

    public override string? Section => "Sources";

    private static Button Command(string label, string glyph, Action action, bool accent = false)
    {
        var button = new Button
        {
            Content = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Children = { new FontIcon { Glyph = glyph, FontSize = 14 }, new TextBlock { Text = label } } },
        };
        if (accent) button.Style = (Style)Application.Current.Resources["AccentButtonStyle"];
        button.Click += (_, _) => action();
        return button;
    }

    protected override void ShowDisconnected()
    {
        _list.Children.Clear();
        _state.Content = Disconnected();
    }

    protected override async Task LoadAsync(CancellationToken token)
    {
        var sources = await Session.Daemon.Api.GetSourcesAsync(new GetSourcesRequest(), cancellationToken: token);
        token.ThrowIfCancellationRequested();
        _list.Children.Clear();
        _reportBlocks.Clear();
        foreach (var source in sources.Sources.OrderByDescending(source => source.Active)) _list.Children.Add(Card(source));
        _state.Content = sources.Sources.Count == 0
            ? Message("", "No music sources yet", "Add a folder of music on this PC, or connect a service you use.")
            : null;
    }

    private UIElement Card(SourceInfo source)
    {
        var service = WireText.Render(source.Service?.Name);
        var avatar = new Grid { Width = 44, Height = 44, VerticalAlignment = VerticalAlignment.Center };
        avatar.Children.Add(new Border
        {
            CornerRadius = new CornerRadius(8), Background = global::Kopuz.Theme.Brush("CardBackgroundFillColorSecondaryBrush"),
            Child = new FontIcon { Glyph = source.Service?.Id == "folders" ? "" : "", FontSize = 20 },
        });
        var name = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
        name.Children.Add(new TextBlock { Text = source.Name, Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"] });
        if (source.Active)
            name.Children.Add(new Border
            {
                CornerRadius = new CornerRadius(4), Padding = new Thickness(6, 1, 6, 2), VerticalAlignment = VerticalAlignment.Center,
                Background = global::Kopuz.Theme.Brush("AccentFillColorDefaultBrush"),
                Child = new TextBlock
                {
                    Text = "In use", FontSize = 12, FontWeight = Microsoft.UI.Text.FontWeights.SemiBold,
                    Foreground = global::Kopuz.Theme.Brush("TextOnAccentFillColorPrimaryBrush"),
                },
            });
        var signIn = source.Authenticated ? source.Reauth : source.SignIn;
        var status = source.SignIn != SignInKind.None && !source.Authenticated && !source.Anonymous ? "Not signed in" : null;
        var detail = new TextBlock
        {
            Text = Format.Join(service, status, source.HasDetail ? source.Detail : null),
            Style = (Style)Application.Current.Resources["Secondary"], TextWrapping = TextWrapping.Wrap,
        };
        if (source.Capabilities?.StorageQuota == true && source.Authenticated) _ = ShowQuotaAsync(source, detail);
        var text = new StackPanel { Spacing = 2, VerticalAlignment = VerticalAlignment.Center,
            Children = { name, detail, ReportBlock(source.Id, Operation.Test), ReportBlock(source.Id, Operation.Upload) } };

        var commands = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 6, VerticalAlignment = VerticalAlignment.Center };
        if (!source.Active)
            commands.Children.Add(Command("Use", "", async () =>
            {
                if (await Session.Try(token => Session.Daemon.Api.SelectSourceAsync(new SourceId { Id = source.Id }, cancellationToken: token).ResponseAsync))
                {
                    Art.Clear();
                    await Session.RefreshAsync();
                    Reload();
                }
            }, accent: true));
        if (signIn is SignInKind.Password or SignInKind.Browser && !source.Authenticated)
            commands.Children.Add(Command("Sign in", "", () => _ = SignInAsync(source, signIn)));

        var more = new Button { Content = new FontIcon { Glyph = "", FontSize = 14 } };
        AutomationProperties(more, "More options");
        var menu = new MenuFlyout { Placement = Microsoft.UI.Xaml.Controls.Primitives.FlyoutPlacementMode.BottomEdgeAlignedRight };
        if (source.Settings.Count > 0) Actions.Add(menu, "Settings…", "", () => _ = ConfigureAsync(source));
        Actions.Add(menu, "Test connection", "", () => _ = TestAsync(source));
        if (source.Capabilities?.Accounts == true && source.Authenticated) Actions.Add(menu, "Switch account…", "\uE748", () => _ = SwitchAccountAsync(source));
        if (source.Capabilities?.Uploads == true && source.Authenticated) Actions.Add(menu, "Upload songs…", "\uE898", () => _ = UploadAsync(source));
        if (source.Capabilities?.Uploads == true && source.Authenticated) Actions.Add(menu, "Upload an album…", "\uE93C", () => _ = Extras.UploadAlbumAsync(source));
        if (source.Authenticated && signIn is SignInKind.Password or SignInKind.Browser)
            Actions.Add(menu, "Sign in again…", "", () => _ = SignInAsync(source, signIn));
        if (!source.Permanent)
        {
            Actions.Separate(menu);
            Actions.Add(menu, "Remove", "", () => _ = RemoveAsync(source));
        }
        more.Flyout = menu;
        commands.Children.Add(more);

        var grid = new Grid { ColumnSpacing = 16 };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.ColumnDefinitions.Add(new ColumnDefinition());
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        Grid.SetColumn(text, 1);
        Grid.SetColumn(commands, 2);
        grid.Children.Add(avatar);
        grid.Children.Add(text);
        grid.Children.Add(commands);
        return new Border { Style = (Style)Application.Current.Resources["Card"], Child = grid };
    }

    private static void AutomationProperties(UIElement element, string name)
    {
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(element, name);
        ToolTipService.SetToolTip(element, name);
    }

    private static async Task ShowQuotaAsync(SourceInfo source, TextBlock detail)
    {
        try
        {
            var quota = await Session.Daemon.Api.GetStorageQuotaAsync(new SourceId { Id = source.Id }, cancellationToken: Session.Lifetime);
            const double gb = 1024d * 1024 * 1024;
            detail.Text = Format.Join(detail.Text, $"{quota.UsedBytes / gb:0.#} GB of {quota.QuotaBytes / gb:0.#} GB used");
        }
        catch (RpcException)
        {
        }
    }

    private async Task SwitchAccountAsync(SourceInfo source)
    {
        try
        {
            var accounts = await Session.Daemon.Api.GetSourceAccountsAsync(new SourceId { Id = source.Id }, cancellationToken: Session.Lifetime);
            var list = new ListView { SelectionMode = ListViewSelectionMode.Single, MinWidth = 360, MaxHeight = 360,
                ItemsSource = accounts.Accounts.Select(account => new Choice<SourceAccount>(Format.Join(account.Name, account.HasHandle ? account.Handle : null), account)).ToList() };
            list.SelectedIndex = accounts.Accounts.ToList().FindIndex(account => account.Active);
            if (await Dialogs.Create($"Switch {source.Name} account", list, "Switch").ShowAsync() != ContentDialogResult.Primary ||
                list.SelectedItem is not Choice<SourceAccount> { Value: var chosen } || chosen.Active) return;
            var request = new SwitchSourceAccountRequest { Id = source.Id };
            if (chosen.HasId) request.Account = chosen.Id;
            if (await Session.Try(token => Session.Daemon.Api.SwitchSourceAccountAsync(request, cancellationToken: token).ResponseAsync))
            {
                Art.Clear();
                await Session.RefreshAsync();
                Reload();
            }
        }
        catch (RpcException error)
        {
            Session.Error(error);
        }
    }

    /// <summary>Streams picked audio files to the source: a header message, then the audio in chunks, one call per file.</summary>
    private async Task UploadAsync(SourceInfo source)
    {
        var picker = new Windows.Storage.Pickers.FileOpenPicker { SuggestedStartLocation = Windows.Storage.Pickers.PickerLocationId.MusicLibrary };
        WinRT.Interop.InitializeWithWindow.Initialize(picker, WinRT.Interop.WindowNative.GetWindowHandle(Session.Window));
        foreach (var extension in new[] { ".mp3", ".flac", ".m4a", ".ogg", ".opus", ".wav", ".aac", ".wma" }) picker.FileTypeFilter.Add(extension);
        var files = await picker.PickMultipleFilesAsync();
        if (files.Count == 0) return;
        var done = 0;
        foreach (var file in files)
        {
            Report(source.Id, Operation.Upload, $"Uploading {file.Name} ({done + 1} of {files.Count})…");
            try
            {
                using var stream = await file.OpenStreamForReadAsync();
                using var call = Session.Daemon.Api.UploadTrack(cancellationToken: Session.Lifetime);
                // kopuzd takes the first message as metadata only and refuses one that carries audio.
                await call.RequestStream.WriteAsync(new TrackUploadChunk { SourceId = source.Id, Filename = file.Name, TotalBytes = (ulong)stream.Length });
                var buffer = new byte[256 * 1024];
                int read;
                while ((read = await stream.ReadAsync(buffer)) > 0)
                    await call.RequestStream.WriteAsync(new TrackUploadChunk { Content = Google.Protobuf.ByteString.CopyFrom(buffer, 0, read) });
                await call.RequestStream.CompleteAsync();
                await call.ResponseAsync;
                done++;
            }
            catch (Exception error) when (error is RpcException or IOException or UnauthorizedAccessException)
            {
                Report(source.Id, Operation.Upload, $"{file.Name}: {(error is RpcException rpc ? rpc.Status.Detail : error.Message)}");
                return;
            }
        }
        Report(source.Id, Operation.Upload, done == 1 ? "Uploaded 1 song." : $"Uploaded {done} songs.");
    }

    private async Task TestAsync(SourceInfo source)
    {
        Report(source.Id, Operation.Test, "Testing the connection…");
        try
        {
            var result = await Session.Daemon.Api.TestSourceConnectionAsync(new SourceId { Id = source.Id }, cancellationToken: Session.Lifetime);
            Report(source.Id, Operation.Test, result.Checks.Count == 0 ? "Nothing to test for this source." :
                string.Join("\n", result.Checks.Select(check => $"{check.Step}: {check.Detail}")));
        }
        catch (RpcException error)
        {
            Report(source.Id, Operation.Test, error.Status.Detail);
        }
    }

    private enum Operation { Test, Upload }

    // Each operation reports per source, kept here rather than on a card: a library refresh rebuilds the cards while
    // an upload or a test is still running, and its result belongs on the new card.
    private readonly Dictionary<(string Source, Operation Operation), string> _reports = new();
    private readonly Dictionary<(string Source, Operation Operation), TextBlock> _reportBlocks = new();

    private TextBlock ReportBlock(string source, Operation operation)
    {
        var block = new TextBlock { Visibility = Visibility.Collapsed, TextWrapping = TextWrapping.Wrap, Margin = new Thickness(0, 6, 0, 0) };
        _reportBlocks[(source, operation)] = block;
        if (_reports.TryGetValue((source, operation), out var text))
        {
            block.Text = text;
            block.Visibility = Visibility.Visible;
        }
        return block;
    }

    private void Report(string source, Operation operation, string text)
    {
        _reports[(source, operation)] = text;
        if (!_reportBlocks.TryGetValue((source, operation), out var block)) return;
        block.Text = text;
        block.Visibility = Visibility.Visible;
    }

    private async Task ConfigureAsync(SourceInfo source)
    {
        var form = new SchemaForm(source.Settings.Where(field => field.Kind?.Tag != FieldKindTag.Secret));
        var error = new InfoBar { Severity = InfoBarSeverity.Error, IsClosable = false, IsOpen = false };
        form.Body.Children.Add(error);
        var formView = new ScrollViewer
        {
            HorizontalScrollMode = ScrollMode.Disabled, HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled,
            Content = form.Body, MaxHeight = 480, Padding = new Thickness(0, 0, 16, 0),
        };
        var browserHost = new ContentPresenter { Visibility = Visibility.Collapsed };
        var root = new Grid();
        root.Children.Add(formView);
        root.Children.Add(browserHost);
        var dialog = Dialogs.Create($"{source.Name} settings", root, "Save");
        Extras.SourceFolderBrowser? browser = null;
        TaskCompletionSource<string?>? pending = null;
        var title = dialog.Title;
        void ShowForm()
        {
            formView.Visibility = Visibility.Visible;
            browserHost.Visibility = Visibility.Collapsed;
            dialog.Title = title;
            dialog.PrimaryButtonText = WireText.T("Save");
            dialog.CloseButtonText = WireText.T("Cancel");
            dialog.IsPrimaryButtonEnabled = true;
        }
        void SyncBrowserAccept()
        {
            if (pending is not null && browser is not null)
                dialog.IsPrimaryButtonEnabled = !browser.Loading && browser.Path.Length > 0;
        }
        if (source.Capabilities?.BrowseFolders == true)
        {
            form.PickFolder = () =>
            {
                if (browser is null)
                {
                    browser = new Extras.SourceFolderBrowser(source);
                    browser.StateChanged += SyncBrowserAccept;
                }
                browserHost.Content = browser.View;
                formView.Visibility = Visibility.Collapsed;
                browserHost.Visibility = Visibility.Visible;
                dialog.Title = WireText.T($"Choose a folder on {source.Name}");
                dialog.PrimaryButtonText = WireText.T("Use this folder");
                dialog.CloseButtonText = WireText.T("Back");
                pending = new TaskCompletionSource<string?>(TaskCreationOptions.RunContinuationsAsynchronously);
                SyncBrowserAccept();
                return pending.Task;
            };
        }
        dialog.PrimaryButtonClick += async (_, args) =>
        {
            if (pending is not null)
            {
                args.Cancel = true;
                if (browser is null || browser.Loading) return;
                var waiting = pending;
                pending = null;
                var chosen = browser.Path;
                ShowForm();
                waiting.TrySetResult(chosen.Length > 0 ? chosen : null);
                return;
            }
            var deferral = args.GetDeferral();
            dialog.IsPrimaryButtonEnabled = false;
            error.IsOpen = false;
            try
            {
                var values = new SetSourceSettingsRequest { Id = source.Id };
                values.Values.AddRange(form.Answers(secret: false, changesOnly: true));
                if (values.Values.Count > 0) await Session.Daemon.Api.SetSourceSettingsAsync(values, cancellationToken: Session.Lifetime);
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
        dialog.CloseButtonClick += (_, args) =>
        {
            if (pending is null) return;
            args.Cancel = true;
            var waiting = pending;
            pending = null;
            ShowForm();
            waiting.TrySetResult(null);
        };
        dialog.Closed += (_, _) =>
        {
            var waiting = pending;
            pending = null;
            waiting?.TrySetResult(null);
        };
        if (await dialog.ShowAsync() == ContentDialogResult.Primary)
        {
            await Session.RefreshAsync();
            Reload();
        }
    }

    internal static async Task SignInAsync(SourceInfo source, SignInKind signIn)
    {
        if (signIn == SignInKind.Browser)
        {
            var outcome = await Imports.BrowserSessionAsync(source);
            if (outcome == Imports.BrowserSessionOutcome.Imported)
            {
                ReloadShown();
                return;
            }
            if (outcome == Imports.BrowserSessionOutcome.Cancelled) return;
            if (!await Imports.CanOpenBrowserAsync())
            {
                Session.Notify($"Kopuz can't open a browser here. Sign in to {source.Name} in a browser on this PC first, then try again.", InfoBarSeverity.Warning);
                return;
            }
            Session.Notify("Finish signing in in your browser…");
            if (await Session.Try(token => Session.Daemon.Api.AuthenticateSourceAsync(new SourceId { Id = source.Id }, cancellationToken: token).ResponseAsync))
            {
                Session.Notify($"Signed in to {source.Name}", InfoBarSeverity.Success);
                await Session.RefreshAsync();
                ReloadShown();
            }
            return;
        }
        var user = new TextBox { Header = "Username" };
        var password = new PasswordBox { Header = "Password" };
        var body = new StackPanel { Spacing = 12, MinWidth = 360, Children = { user, password } };
        if (await Dialogs.EditAsync($"Sign in to {source.Name}", body, async token =>
            {
                await Session.Daemon.Api.LoginSourceAsync(new SourceLoginRequest
                {
                    ServerId = source.Id, Username = user.Text, Password = password.Password,
                }, cancellationToken: token);
                return null;
            }, "Sign in"))
        {
            await Session.RefreshAsync();
            ReloadShown();
        }
        password.Password = "";
    }

    private async Task RemoveAsync(SourceInfo source)
    {
        if (!await Dialogs.ConfirmAsync($"Remove {source.Name}?",
                "Kopuz forgets this source and its sign-in. Files on disk and on the server are not touched.", "Remove")) return;
        if (await Session.Try(token => Session.Daemon.Api.DeleteSourceAsync(new SourceId { Id = source.Id }, cancellationToken: token).ResponseAsync))
        {
            await Session.RefreshAsync();
            Reload();
        }
    }

    /// <summary>Picks a service, fills its form, signs in and offers to switch to it; first-run setup uses it too.</summary>
    /// <summary>Refreshes the Sources page if it is the one showing.</summary>
    private static void ReloadShown() => Shown?.Reload();

    private static SourcesPage? Shown;

    internal static async Task AddSourceAsync()
    {
        try
        {
            var services = await Session.Daemon.Api.GetServicesAsync(new GetServicesRequest(), cancellationToken: Session.Lifetime);
            var choices = services.Services.Select(service => new Choice<ServiceInfo>(WireText.Render(service.Name, service.Id), service)).ToArray();
            var list = new ListView
            {
                ItemsSource = choices, SelectionMode = ListViewSelectionMode.Single, SelectedIndex = choices.Length > 0 ? 0 : -1,
                MaxHeight = 360, MinWidth = 360,
            };
            var dialog = Dialogs.Create("Connect a service", list, "Continue");
            if (await dialog.ShowAsync() != ContentDialogResult.Primary || list.SelectedItem is not Choice<ServiceInfo> selected) return;
            var service = selected.Value;
            var name = new TextBox { Header = "Name", Text = selected.Label };
            var form = new SchemaForm(service.Fields);
            form.Body.Children.Insert(0, name);
            SourceInfo? created = null;
            if (!await Dialogs.EditAsync($"Connect {selected.Label}", form.Body, async token =>
                {
                    var draft = new SourceDraft { Name = name.Text.Trim(), Service = service.Id };
                    draft.Values.AddRange(form.Answers(secret: false));
                    draft.Secrets.AddRange(form.Answers(secret: true));
                    var check = await Session.Daemon.Api.CheckSourceDraftAsync(draft, cancellationToken: token);
                    if (check.Problems.Count > 0)
                        return string.Join("\n", check.Problems.Select(problem => WireText.Render(problem.Label, "Check the settings.")));
                    if (await Imports.ProbeAsync(draft, token) is { } unreachable) return unreachable;
                    created = await Session.Daemon.Api.UpsertSourceAsync(draft, cancellationToken: token);
                    return null;
                }, "Connect")) return;
            if (created is { Authenticated: false, Anonymous: false } && created.SignIn is SignInKind.Browser or SignInKind.Password)
            {
                await SignInAsync(created, created.SignIn);
                var refreshed = await Session.Daemon.Api.GetSourcesAsync(new GetSourcesRequest(), cancellationToken: Session.Lifetime);
                created = refreshed.Sources.FirstOrDefault(source => source.Id == created.Id) ?? created;
            }
            if (created is { Active: false } &&
                await Dialogs.ConfirmAsync($"Use {created.Name} now?", "Kopuz will switch to it and show its music.", "Use it"))
                await Session.Daemon.Api.SelectSourceAsync(new SourceId { Id = created.Id }, cancellationToken: Session.Lifetime);
            if (created is not null) await Imports.ValidateAsync(created);
            await Session.RefreshAsync();
            ReloadShown();
        }
        catch (RpcException error)
        {
            Session.Error(error);
        }
    }
}
