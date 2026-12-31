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
    private readonly InfoBar _offlineBanner = new()
    {
        Severity = InfoBarSeverity.Warning,
        IsClosable = false,
        IsOpen = false,
        Title = WireText.T("Offline mode"),
        Message = WireText.T("Only downloaded and cached songs are available while offline."),
    };
    private bool _subscribed;

    public SourcesPage()
    {
        var goOnline = new Button { Content = WireText.T("Go online") };
        goOnline.Click += async (_, _) =>
        {
            if (await Session.Try(t => Session.Daemon.Api.SetOfflineAsync(new SetOfflineRequest { Offline = false }, cancellationToken: t).ResponseAsync))
            {
                await Session.RefreshAsync();
                Reload();
            }
        };
        _offlineBanner.ActionButton = goOnline;

        Loaded += (_, _) =>
        {
            Shown = this;
            if (_subscribed) return;
            _subscribed = true;
            Session.SourceChanged += Reload;
            Session.NetworkChanged += SyncOfflineBanner;
        };
        Unloaded += (_, _) =>
        {
            if (Shown == this) Shown = null;
            if (!_subscribed) return;
            _subscribed = false;
            Session.SourceChanged -= Reload;
            Session.NetworkChanged -= SyncOfflineBanner;
        };
        var title = new TextBlock { Text = WireText.T("Music sources"), Style = (Style)Application.Current.Resources["PageTitle"] };
        var subtitle = new TextBlock
        {
            Text = WireText.T("Kopuz plays from one source at a time: a folder on this PC, your own server, or a streaming service."),
            Style = (Style)Application.Current.Resources["Secondary"], TextWrapping = TextWrapping.Wrap,
        };
        var addFolder = Command("Add a music folder", "\uE8F4", () => _ = Actions.AddMusicFolderAsync(), accent: true);
        var addService = Command("Connect a service…", "\uE71B", () => _ = AddSourceAsync());
        var commands = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Margin = new Thickness(0, 8, 0, 8), Children = { addFolder, addService } };
        Content = Column(new StackPanel
        {
            Spacing = 8, Padding = new Thickness(36, 28, 36, 40),
            Children = { title, subtitle, _offlineBanner, commands, _list, _state },
        });
    }

    public override string? Section => "Sources";

    protected override bool ReloadsOnLibrary => false;

    protected override bool ReloadsOnReconnect => true;

    private void SyncOfflineBanner()
    {
        _offlineBanner.IsOpen = Session.Network is { } network && network.OfflineMode != OfflineMode.Off;
    }

    private static Button Command(string label, string glyph, Action action, bool accent = false)
    {
        var button = new Button
        {
            Content = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Children = { new FontIcon { Glyph = glyph, FontSize = 14 }, new TextBlock { Text = WireText.T(label) } } },
        };
        if (accent) button.Style = (Style)Application.Current.Resources["AccentButtonStyle"];
        button.Click += (_, _) => action();
        return button;
    }

    protected override void ShowDisconnected()
    {
        _offlineBanner.IsOpen = false;
        _list.Children.Clear();
        _state.Content = Disconnected();
    }

    protected override void ShowError(RpcException error)
    {
        _list.Children.Clear();
        _state.Content = Message("\uE783", "Couldn't load music sources", Session.DescribeError(error), ("Try again", Reload, true));
    }

    protected override async Task LoadAsync(CancellationToken token)
    {
        SyncOfflineBanner();
        var sources = await Session.Daemon.Api.GetSourcesAsync(new GetSourcesRequest(), cancellationToken: token);
        token.ThrowIfCancellationRequested();
        _list.Children.Clear();
        _reportBlocks.Clear();
        foreach (var source in sources.Sources.OrderByDescending(source => source.Active)) _list.Children.Add(Card(source));
        _state.Content = sources.Sources.Count == 0
            ? Message("\uE8F1", "No music sources yet", "Add a folder of music on this PC, or connect a service you use.")
            : null;
    }

    private UIElement Card(SourceInfo source)
    {
        var service = WireText.Render(source.Service?.Name);
        var avatar = new Grid { Width = 44, Height = 44, VerticalAlignment = VerticalAlignment.Center };
        avatar.Children.Add(new Border
        {
            CornerRadius = new CornerRadius(8), Background = global::Kopuz.Theme.Brush("CardBackgroundFillColorSecondaryBrush"),
            Child = new FontIcon { Glyph = source.Service?.Id == "folders" ? "\uE8B7" : "\uE753", FontSize = 20 },
        });
        var name = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
        name.Children.Add(UiText.Skip(new TextBlock { Text = source.Name, Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"] }));
        if (source.Active)
            name.Children.Add(Badge(WireText.T("In use"), "AccentFillColorDefaultBrush", "TextOnAccentFillColorPrimaryBrush"));
        var authExpired = source.State == SourceState.AuthExpired;
        if (authExpired)
            name.Children.Add(Badge(WireText.T("Sign in expired"), "SystemFillColorCautionBrush", "TextOnAccentFillColorPrimaryBrush"));

        var signIn = source.Authenticated ? source.Reauth : source.SignIn;
        var status = authExpired
            ? WireText.T("Session expired")
            : source.SignIn != SignInKind.None && !source.Authenticated && !source.Anonymous
                ? WireText.T("Not signed in")
                : null;
        var detail = UiText.Skip(new TextBlock
        {
            Text = Format.Join(service, status, source.HasDetail ? source.Detail : null),
            Style = (Style)Application.Current.Resources["Secondary"], TextWrapping = TextWrapping.Wrap,
        });
        if (source.Capabilities?.StorageQuota == true && source.Authenticated) _ = ShowQuotaAsync(source, detail);
        var text = new StackPanel
        {
            Spacing = 2, VerticalAlignment = VerticalAlignment.Center,
            Children = { name, detail, ReportBlock(source.Id, Operation.Test), ReportBlock(source.Id, Operation.Upload) },
        };

        var commands = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 6, VerticalAlignment = VerticalAlignment.Center };
        if (!source.Active)
            commands.Children.Add(Command("Use", "\uE768", async () =>
            {
                if (await Session.Try(token => Session.Daemon.Api.SelectSourceAsync(new SourceId { Id = source.Id }, cancellationToken: token).ResponseAsync))
                {
                    Art.Clear();
                    await Session.RefreshAsync();
                    Reload();
                }
            }, accent: !authExpired));
        if (authExpired && signIn is SignInKind.Password or SignInKind.Browser)
            commands.Children.Add(Command("Sign in again", "\uE77B", () => _ = SignInAsync(source, signIn), accent: true));
        else if (signIn is SignInKind.Password or SignInKind.Browser && !source.Authenticated)
            commands.Children.Add(Command("Sign in", "\uE77B", () => _ = SignInAsync(source, signIn)));

        var more = new Button { Content = new FontIcon { Glyph = "\uE712", FontSize = 14 } };
        AutomationProperties(more, WireText.T("More options"));
        var menu = new MenuFlyout { Placement = Microsoft.UI.Xaml.Controls.Primitives.FlyoutPlacementMode.BottomEdgeAlignedRight };
        if (source.Active && (source.Capabilities?.ScanFolders == true || source.Capabilities?.Sync == true))
            Actions.Add(menu, source.Capabilities.ScanFolders ? "Scan now" : "Sync now", "\uE72C", () => _ = Actions.RefreshLibraryAsync());
        if (source.Settings.Count > 0) Actions.Add(menu, "Settings…", "\uE713", () => _ = ConfigureAsync(source));
        Actions.Add(menu, "Test connection", "\uE703", () => _ = TestAsync(source));
        if (source.Capabilities?.Accounts == true && source.Authenticated) Actions.Add(menu, "Switch account…", "\uE748", () => _ = SwitchAccountAsync(source));
        if (source.Capabilities?.Uploads == true && source.Authenticated) Actions.Add(menu, "Upload songs…", "\uE898", () => _ = UploadAsync(source));
        if (source.Capabilities?.Uploads == true && source.Authenticated) Actions.Add(menu, "Upload an album…", "\uE93C", () => _ = Extras.UploadAlbumAsync(source));
        if (source.Authenticated && signIn is SignInKind.Password or SignInKind.Browser)
            Actions.Add(menu, "Sign in again…", "\uE77B", () => _ = SignInAsync(source, signIn));
        if (source.Authenticated && source.SignIn != SignInKind.None)
            Actions.Add(menu, "Sign out", "\uF3B1", () => _ = SignOutAsync(source));
        if (!source.Permanent)
        {
            Actions.Separate(menu);
            Actions.Add(menu, "Remove", "\uE74D", () => _ = RemoveAsync(source));
        }
        menu.Opening += (_, _) => UiText.Apply(menu);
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

    private static Border Badge(string text, string bgBrush, string fgBrush) => new()
    {
        CornerRadius = new CornerRadius(4),
        Padding = new Thickness(6, 1, 6, 2),
        VerticalAlignment = VerticalAlignment.Center,
        Background = global::Kopuz.Theme.Brush(bgBrush),
        Child = new TextBlock
        {
            Text = text,
            FontSize = 12,
            FontWeight = Microsoft.UI.Text.FontWeights.SemiBold,
            Foreground = global::Kopuz.Theme.Brush(fgBrush),
        },
    };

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
            var list = new ListView
            {
                SelectionMode = ListViewSelectionMode.Single, MinWidth = 360, MaxHeight = 360,
                ItemsSource = accounts.Accounts.Select(account => new Choice<SourceAccount>(Format.Join(account.Name, account.HasHandle ? account.Handle : null), account)).ToList(),
            };
            list.SelectedIndex = accounts.Accounts.ToList().FindIndex(account => account.Active);
            if (await Dialogs.ShowAsync(Dialogs.Create($"Switch {source.Name} account", list, "Switch")) != ContentDialogResult.Primary ||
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
        var files = await Dialogs.PickFilesAsync(".mp3", ".flac", ".m4a", ".ogg", ".opus", ".wav", ".aac", ".wma");
        if (files is null || files.Count == 0) return;
        using var cts = CancellationTokenSource.CreateLinkedTokenSource(Session.Lifetime);
        var settled = false;
        Session.Notify($"Uploading {Format.Count(files.Count, "song")}…", InfoBarSeverity.Informational, "Cancel", () =>
        {
            if (settled) return;
            try { cts.Cancel(); }
            catch (ObjectDisposedException) { }
        }, persistent: true);
        var done = 0;
        var failed = new List<string>();
        try
        {
            foreach (var file in files)
            {
                if (cts.IsCancellationRequested) break;
                Report(source.Id, Operation.Upload, $"Uploading {file.Name} ({done + failed.Count + 1} of {files.Count})…");
                try
                {
                    using var stream = await file.OpenStreamForReadAsync();
                    using var call = Session.Daemon.Api.UploadTrack(cancellationToken: cts.Token);
                    await call.RequestStream.WriteAsync(new TrackUploadChunk { SourceId = source.Id, Filename = file.Name, TotalBytes = (ulong)stream.Length }, cts.Token);
                    var buffer = new byte[256 * 1024];
                    int read;
                    while ((read = await stream.ReadAsync(buffer, cts.Token)) > 0)
                        await call.RequestStream.WriteAsync(new TrackUploadChunk { Content = Google.Protobuf.ByteString.CopyFrom(buffer, 0, read) }, cts.Token);
                    await call.RequestStream.CompleteAsync();
                    await call.ResponseAsync;
                    done++;
                }
                catch (OperationCanceledException)
                {
                    settled = true;
                    Report(source.Id, Operation.Upload, $"Upload cancelled ({done} of {files.Count} uploaded).");
                    Session.Notify("Upload cancelled.", InfoBarSeverity.Informational);
                    return;
                }
                catch (Exception error) when (error is RpcException or IOException or UnauthorizedAccessException)
                {
                    failed.Add($"{file.Name}: {(error is RpcException rpc ? Session.DescribeError(rpc) : error.Message)}");
                }
            }
            settled = true;
            var summary = failed.Count == 0
                ? (done == 1 ? "Uploaded 1 song." : $"Uploaded {done} songs.")
                : $"Uploaded {done} of {files.Count} songs.\n" + string.Join("\n", failed.Take(5));
            Report(source.Id, Operation.Upload, summary);
            Session.Notify(summary, failed.Count == 0 ? InfoBarSeverity.Success : InfoBarSeverity.Warning);
        }
        finally
        {
            settled = true;
        }
    }

    private static string StepLabel(CheckStep step) => step switch
    {
        CheckStep.Reach => WireText.T("Reach server"),
        CheckStep.Session => WireText.T("Session"),
        CheckStep.SignedInPlayback => WireText.T("Signed-in playback"),
        CheckStep.AnonymousPlayback => WireText.T("Anonymous playback"),
        CheckStep.PlaybackToken => WireText.T("Playback token"),
        _ => step.ToString(),
    };

    private static string OutcomePrefix(CheckOutcome outcome) => outcome switch
    {
        CheckOutcome.Passed => "✓",
        CheckOutcome.Failed => "✗",
        CheckOutcome.Skipped => "–",
        _ => "•",
    };

    private async Task TestAsync(SourceInfo source)
    {
        Report(source.Id, Operation.Test, WireText.T("Testing the connection…"));
        try
        {
            var result = await Session.Daemon.Api.TestSourceConnectionAsync(new SourceId { Id = source.Id }, cancellationToken: Session.Lifetime);
            Report(source.Id, Operation.Test, result.Checks.Count == 0
                ? WireText.T("Nothing to test for this source.")
                : string.Join("\n", result.Checks.Select(check => $"{OutcomePrefix(check.Outcome)} {StepLabel(check.Step)}: {check.Detail}")));
        }
        catch (RpcException error)
        {
            Report(source.Id, Operation.Test, Session.DescribeError(error));
        }
    }

    private enum Operation { Test, Upload }

    private readonly Dictionary<(string Source, Operation Operation), string> _reports = new();
    private readonly Dictionary<(string Source, Operation Operation), TextBlock> _reportBlocks = new();

    private TextBlock ReportBlock(string source, Operation operation)
    {
        var block = UiText.Skip(new TextBlock { Visibility = Visibility.Collapsed, TextWrapping = TextWrapping.Wrap, Margin = new Thickness(0, 6, 0, 0) });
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
        var form = new SchemaForm(source.Settings);
        var error = new InfoBar { Severity = InfoBarSeverity.Error, IsClosable = false, IsOpen = false };
        var formView = new ScrollViewer
        {
            HorizontalScrollMode = ScrollMode.Disabled, HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled,
            Content = form.Body, MaxHeight = 460, Padding = new Thickness(0, 0, 16, 0),
        };
        var formStack = new StackPanel { Spacing = 8, Children = { error, formView } };
        var browserHost = new ContentPresenter { Visibility = Visibility.Collapsed };
        var root = new Grid();
        root.Children.Add(formStack);
        root.Children.Add(browserHost);
        var dialog = Dialogs.Create($"{source.Name} settings", root, "Save");
        Extras.SourceFolderBrowser? browser = null;
        TaskCompletionSource<string?>? pending = null;
        var title = dialog.Title;
        void ShowForm()
        {
            formStack.Visibility = Visibility.Visible;
            browserHost.Visibility = Visibility.Collapsed;
            dialog.Title = title;
            dialog.PrimaryButtonText = WireText.T("Save");
            dialog.CloseButtonText = WireText.T("Cancel");
            dialog.IsPrimaryButtonEnabled = true;
        }
        void SyncBrowserAccept()
        {
            if (pending is not null && browser is not null)
                dialog.IsPrimaryButtonEnabled = !browser.Loading && !browser.HasError;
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
                formStack.Visibility = Visibility.Collapsed;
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
                if (browser is null || browser.Loading || browser.HasError) return;
                var waiting = pending;
                pending = null;
                var chosen = browser.Path.Length == 0 ? "/" : browser.Path;
                ShowForm();
                waiting.TrySetResult(chosen);
                return;
            }
            var deferral = args.GetDeferral();
            dialog.IsPrimaryButtonEnabled = false;
            error.IsOpen = false;
            try
            {
                var values = new SetSourceSettingsRequest { Id = source.Id };
                values.Values.AddRange(form.Answers(secret: false, changesOnly: true));
                values.Values.AddRange(form.Answers(secret: true));
                if (values.Values.Count > 0) await Session.Daemon.Api.SetSourceSettingsAsync(values, cancellationToken: Session.Lifetime);
            }
            catch (RpcException failure)
            {
                args.Cancel = true;
                error.Message = Session.DescribeError(failure);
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
        if (await Dialogs.ShowAsync(dialog) == ContentDialogResult.Primary)
        {
            await Session.RefreshAsync();
            Reload();
        }
    }

    private async Task SignOutAsync(SourceInfo source)
    {
        if (!await Dialogs.ConfirmDestructiveAsync($"Sign out of {source.Name}?", "Kopuz forgets your sign-in for this source until you sign in again.", "Sign out"))
            return;
        if (await Session.Try(token => Session.Daemon.Api.ClearCredentialsAsync(new SourceId { Id = source.Id }, cancellationToken: token).ResponseAsync))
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
        var user = new TextBox { Header = WireText.T("Username") };
        var password = new PasswordBox { Header = WireText.T("Password") };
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
        if (!await Dialogs.ConfirmDestructiveAsync($"Remove {source.Name}?",
                "Kopuz forgets this source and its sign-in. Files on disk and on the server are not touched.", "Remove")) return;
        if (await Session.Try(token => Session.Daemon.Api.DeleteSourceAsync(new SourceId { Id = source.Id }, cancellationToken: token).ResponseAsync))
        {
            await Session.RefreshAsync();
            Reload();
        }
    }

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
            if (await Dialogs.ShowAsync(dialog) != ContentDialogResult.Primary || list.SelectedItem is not Choice<ServiceInfo> selected) return;
            var service = selected.Value;
            var name = new TextBox { Header = WireText.T("Name"), Text = selected.Label };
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
                    {
                        form.ShowProblems(check.Problems);
                        return string.Join("\n", check.Problems.Select(problem => WireText.Render(problem.Label, "Check the settings.")));
                    }
                    form.ShowProblems([]);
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
